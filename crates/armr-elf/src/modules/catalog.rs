//! Portable entrypoint and owned-code origin map for a complete ELF dependency
//! graph. Unlike one fixed address window, it also accepts actual code in an
//! admitted dependency. A mapped import trampoline is not a guest callback.
use super::{ModuleSet, EXECUTE, WRITE};
use armr_memory::{AddressSpace, ExecutableKey, Fault, Permissions};
#[derive(Clone)]
struct Executable {
    start: u64,
    end: u64,
    mapping: ExecutableKey,
}
/// Immutable code provenance. Cloning preserves the original allocation keys
/// and address-space owner; it does not bless a new or remapped image.
#[derive(Clone)]
pub struct CodeMap(Vec<Executable>);
impl CodeMap {
    pub(super) fn from_ranges(
        mem: &AddressSpace,
        ranges: impl Iterator<Item = (u64, u64)>,
    ) -> Result<Self, Fault> {
        let mut code = Vec::new();
        for (start, end) in ranges {
            let len = usize::try_from(end.checked_sub(start).ok_or(Fault::Invalid)?)
                .map_err(|_| Fault::Overflow)?;
            if len == 0
                || !matches!(
                    mem.permissions(start, len)?,
                    Permissions::X | Permissions::RX
                )
            {
                return Err(Fault::Denied);
            }
            code.push(Executable {
                start,
                end,
                mapping: mem.executable_key(start, len)?,
            });
        }
        code.sort_unstable_by_key(|r| r.start);
        if code.windows(2).any(|w| w[0].end > w[1].start) {
            return Err(Fault::Overlap);
        }
        Ok(Self(code))
    }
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
        end <= r.end
            && r.mapping.matches(mem, pc, 4)
            && matches!(mem.permissions(pc, 4), Ok(Permissions::X | Permissions::RX))
            && mem.instruction(pc).is_ok()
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
    /// Exact export of the original single root.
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
        self.catalog_image_at(entry, bytes, regions)
    }
    /// Exact named admitted image export. Multi-root caller proves selected
    /// roots and entry ownership separately; no cross-module symbol lookup.
    pub fn catalog_image_for(
        &self,
        root: &str,
        root_export: &[u8],
        bytes: usize,
        regions: usize,
    ) -> Result<CatalogImage, CatalogError> {
        let module = self
            .modules()
            .iter()
            .find(|m| m.name == root)
            .ok_or(CatalogError::Entry)?;
        let entry = module
            .metadata
            .export(root_export)
            .ok_or(CatalogError::Entry)?;
        self.catalog_image_at(entry, bytes, regions)
    }
    fn catalog_image_at(
        &self,
        entry: u64,
        bytes: usize,
        regions: usize,
    ) -> Result<CatalogImage, CatalogError> {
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
                        .executable_key(seg.guest_start, len)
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
