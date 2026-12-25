//! Non-executing relocation diagnostics. No fake guest bind addresses, file path
//! lookup, native libraries, memory mappings or guest constructors are involved.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RelocationEncoding {
    Rela,
    PltRela,
    Relr,
    AndroidRelr,
    AndroidPackedRela,
}
pub(super) struct RelocationRecord {
    pub encoding: RelocationEncoding,
    pub va: u64,
    pub info: u64,
    pub addend: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRequirement<'a> {
    pub symbol: &'a [u8],
    pub version: Option<VersionRequirement<'a>>,
    pub weak: bool,
    pub tls: bool,
    pub uses: usize,
}
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RelocationInspection<'a> {
    pub encodings: BTreeMap<RelocationEncoding, usize>,
    pub kinds: BTreeMap<u32, usize>,
    /// Actual undefined symbols referenced by currently implemented relocations,
    /// not every undefined dynsym or an assertion of runtime support.
    pub imports: Vec<ImportRequirement<'a>>,
    /// Unknown relocation kinds are reported, not made callable or relocated.
    pub unsupported: BTreeMap<u32, usize>,
    pub static_tls_required: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ImportKey<'a> {
    pub symbol: &'a [u8],
    pub version: Option<(&'a [u8], &'a [u8])>,
    pub weak: bool,
    pub tls: bool,
}
impl<'a> ImportKey<'a> {
    fn requirement(self, uses: usize) -> ImportRequirement<'a> {
        ImportRequirement {
            symbol: self.symbol,
            version: self
                .version
                .map(|(library, version)| VersionRequirement { library, version }),
            weak: self.weak,
            tls: self.tls,
            uses,
        }
    }
}
impl<'a> Dynamic<'a> {
    /// Read actual emitted relocation records via the same decoder as linking.
    /// This is a static inventory, not successful linking or program admission.
    pub fn inspect_relocations(&self) -> Result<RelocationInspection<'a>> {
        let mut report = RelocationInspection {
            static_tls_required: self.load_plan().tls().is_some(),
            ..RelocationInspection::default()
        };
        let mut imports = BTreeMap::<ImportKey<'a>, usize>::new();
        let mut targets = BTreeSet::new();
        self.walk_relocations(|r| {
            let kind = r.info as u32;
            *report.encodings.entry(r.encoding).or_default() += 1;
            *report.kinds.entry(kind).or_default() += 1;
            if !matches!(kind, 257 | 1025 | 1026 | 1027 | 1030) {
                *report.unsupported.entry(kind).or_default() += 1;
                return Ok(());
            }
            let g = add(self.load_plan().load_bias(), r.va)?;
            self.load_plan()
                .region(g, 8, WRITE | if r.addend.is_none() { READ } else { 0 })?;
            let end = add(g, 8)?;
            if targets.range(g.saturating_sub(7)..end).next().is_some() {
                return Err(Error::Relocation);
            }
            targets.insert(g);
            let idx = (r.info >> 32) as u32;
            if kind == 1027 {
                if idx != 0 {
                    return Err(Error::Relocation);
                }
                if let Some(addend) = r.addend {
                    self.load_plan()
                        .load_bias()
                        .checked_add_signed(addend)
                        .ok_or(Error::Overflow)?;
                } else {
                    let mut old = [0; 8];
                    self.load_plan().read(g, &mut old, READ)?;
                    self.load_plan()
                        .load_bias()
                        .checked_add(u64::from_le_bytes(old))
                        .ok_or(Error::Overflow)?;
                }
                return Ok(());
            }
            if kind == 1030 {
                report.static_tls_required = true;
            }
            if let Some(import) = self.inspect_symbol(idx, kind == 1030)? {
                *imports.entry(import).or_default() += 1;
            }
            Ok(())
        })?;
        report.imports = imports
            .into_iter()
            .map(|(key, count)| key.requirement(count))
            .collect();
        Ok(report)
    }
}
