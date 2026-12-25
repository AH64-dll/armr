//! Portable entrypoint and owned-code origin map for a complete ELF dependency
//! graph. Unlike one fixed address window, it also accepts actual code in an
//! admitted dependency. A mapped import trampoline is not a guest callback.
use super::{ModuleSet, EXECUTE, WRITE};
use armr_memory::{AddressSpace, Fault, MappingKey};
struct Executable {
    start: u64,
    end: u64,
    mapping: MappingKey,
}
pub struct CodeMap(Vec<Executable>);
impl CodeMap {
    pub fn accepts(&self, mem: &AddressSpace, pc: u64) -> bool {
        if pc & 3 != 0 {
            return false;
        }
        let Some(end) = pc.checked_add(4) else {
            return false;
        };
        let i = self.0.partition_point(|r| r.start <= pc);
        let Some(r) = i.checked_sub(1).and_then(|i| self.0.get(i)) else {
            return false;
        };
        end <= r.end && r.mapping.matches(mem, pc, 4) && mem.instruction(pc).is_ok()
    }
}
#[derive(Debug)]
pub enum CatalogError {
    Map(Fault),
    Entry,
    WritableCode,
    Initialization,
}
pub struct CatalogImage {
    pub memory: AddressSpace,
    pub code: CodeMap,
    pub entry: u64,
    pub initializers: Vec<u64>,
    pub finalizers: Vec<u64>,
}
impl ModuleSet<'_> {
    /// Exact export of the original root, an explicit authorized dependency
    /// graph and no assumptions about which 4GiB slot owns a callback.
    pub fn catalog_image(
        &self,
        root_export: &[u8],
        bytes: usize,
        regions: usize,
    ) -> Result<CatalogImage, CatalogError> {
        let entry = self
            .root()
            .metadata
            .export(root_export)
            .ok_or(CatalogError::Entry)?;
        let memory = self
            .address_space(bytes, regions)
            .map_err(CatalogError::Map)?;
        let mut entries = Vec::new();
        for m in self.modules() {
            for seg in m.metadata.segments() {
                if seg.flags & EXECUTE == 0 {
                    continue;
                }
                if seg.flags & WRITE != 0 {
                    return Err(CatalogError::WritableCode);
                }
                let len = usize::try_from(seg.memory_size)
                    .map_err(|_| CatalogError::Map(Fault::Overflow))?;
                entries.push(Executable {
                    start: seg.guest_start,
                    end: seg
                        .guest_start
                        .checked_add(seg.memory_size)
                        .ok_or(CatalogError::Map(Fault::Overflow))?,
                    mapping: memory
                        .mapping_key(seg.guest_start, len)
                        .map_err(CatalogError::Map)?,
                });
            }
        }
        entries.sort_unstable_by_key(|r| r.start);
        let code = CodeMap(entries);
        if !code.accepts(&memory, entry) {
            return Err(CatalogError::Entry);
        }
        let initializers: Vec<_> = self.initializers().collect();
        let finalizers: Vec<_> = self.finalizers().collect();
        if initializers
            .iter()
            .chain(&finalizers)
            .any(|&pc| !code.accepts(&memory, pc))
        {
            return Err(CatalogError::Initialization);
        }
        Ok(CatalogImage {
            memory,
            code,
            entry,
            initializers,
            finalizers,
        })
    }
}
