//! Restricted ELF symbol-version contract (GNU/Android LP64 metadata).
//! Exact provider and version; no silent unversioned fallback. Independently
//! authored from ELF record layouts and Android bionic linker version rules.
use super::*;
use std::collections::BTreeMap;
const CAP: u64 = 4096;
const INDEX_MASK: u16 = 0x7fff;
pub(crate) const VERSYM: u64 = 0x6ffffff0;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionRequirement<'a> {
    pub library: &'a [u8],
    pub version: &'a [u8],
}
#[derive(Debug, Clone, Copy)]
pub(crate) enum Version<'a> {
    Unversioned,
    Local,
    Definition { version: &'a [u8], hidden: bool },
    Required(VersionRequirement<'a>),
}
#[derive(Debug, Default)]
pub(crate) struct Versions<'a> {
    indices: Option<&'a [u8]>,
    defs: BTreeMap<u16, &'a [u8]>,
    needs: BTreeMap<u16, VersionRequirement<'a>>,
}
fn invalid() -> Error {
    Error::Unsupported(VERSYM as u32)
}
fn hash(name: &[u8]) -> u32 {
    let mut h = 0u32;
    for &b in name {
        h = (h << 4).wrapping_add(u32::from(b));
        let g = h & 0xf0000000;
        if g != 0 {
            h ^= g >> 24;
            h &= !g;
        }
    }
    h
}
fn next(current: u64, offset: u32, min: u32) -> Result<u64> {
    if offset < min || offset % 4 != 0 {
        return Err(invalid());
    }
    add(current, u64::from(offset))
}
fn claim(ranges: &mut BTreeMap<u64, u64>, at: u64, len: u64) -> Result<()> {
    let end = add(at, len)?;
    if ranges
        .range(..=at)
        .next_back()
        .is_some_and(|(_, b)| *b > at)
        || ranges.range(at..end).next().is_some()
    {
        return Err(invalid());
    }
    ranges.insert(at, end);
    Ok(())
}
impl<'a> Versions<'a> {
    pub(crate) fn parse(d: &link::Dynamic<'a>, count: u64) -> Result<Self> {
        let get = |t| d.tag(t);
        if !d.has_tag(VERSYM) {
            if [0x6ffffffc, 0x6ffffffd, 0x6ffffffe, 0x6fffffff]
                .into_iter()
                .any(|t| d.has_tag(t))
            {
                return Err(invalid());
            }
            return Ok(Self::default());
        }
        let ptr = get(VERSYM);
        if ptr == 0 {
            return Err(invalid());
        }
        let plan = d.load_plan();
        if ptr & 1 != 0 {
            return Err(invalid());
        }
        let mut ranges = BTreeMap::new();
        claim(&mut ranges, ptr, count * 2)?;
        let mut this = Self {
            indices: Some(plan.metadata(ptr, count * 2)?),
            ..Self::default()
        };
        let def_count = get(0x6ffffffd);
        let need_count = get(0x6fffffff);
        if def_count > CAP || need_count > CAP {
            return Err(Error::Limit);
        }
        let mut aux_total = 0u64;
        let mut at = get(0x6ffffffc);
        if (def_count == 0) != (at == 0) || d.has_tag(0x6ffffffc) != d.has_tag(0x6ffffffd) {
            return Err(invalid());
        }
        let mut base_seen = false;
        for i in 0..def_count {
            if at & 3 != 0 {
                return Err(invalid());
            }
            claim(&mut ranges, at, 20)?;
            let r = plan.metadata(at, 20)?;
            let flags = u16at(r, 2);
            let ndx = u16at(r, 4);
            let n = u16at(r, 6) as u64;
            if u16at(r, 0) != 1 || flags & !3 != 0 || ndx == 0 || ndx >= 0x7f00 || n == 0 {
                return Err(invalid());
            }
            if ndx == 1 {
                if flags & 1 == 0 || base_seen {
                    return Err(invalid());
                }
                base_seen = true;
            } else if flags & 1 != 0 {
                return Err(invalid());
            }
            aux_total = add(aux_total, n)?;
            if aux_total > CAP {
                return Err(Error::Limit);
            }
            let mut aux = next(at, u32at(r, 12), 20)?;
            for j in 0..n {
                claim(&mut ranges, aux, 8)?;
                let a = plan.metadata(aux, 8)?;
                let name = d.name(u64::from(u32at(a, 0)))?;
                if name.is_empty() {
                    return Err(invalid());
                }
                if j == 0 {
                    if hash(name) != u32at(r, 8) {
                        return Err(invalid());
                    }
                    if ndx > 1 && this.defs.insert(ndx, name).is_some() {
                        return Err(invalid());
                    }
                }
                let delta = u32at(a, 4);
                if j + 1 == n {
                    if delta != 0 {
                        return Err(invalid());
                    }
                } else {
                    aux = next(aux, delta, 8)?
                }
            }
            let delta = u32at(r, 16);
            if i + 1 == def_count {
                if delta != 0 {
                    return Err(invalid());
                }
            } else {
                at = next(at, delta, 20)?
            }
        }
        let mut at = get(0x6ffffffe);
        if (need_count == 0) != (at == 0) || d.has_tag(0x6ffffffe) != d.has_tag(0x6fffffff) {
            return Err(invalid());
        }
        for i in 0..need_count {
            if at & 3 != 0 {
                return Err(invalid());
            }
            claim(&mut ranges, at, 16)?;
            let r = plan.metadata(at, 16)?;
            let n = u16at(r, 2) as u64;
            let library = d.name(u64::from(u32at(r, 4)))?;
            if u16at(r, 0) != 1 || n == 0 || library.is_empty() || !d.needed().contains(&library) {
                return Err(invalid());
            }
            aux_total = add(aux_total, n)?;
            if aux_total > CAP {
                return Err(Error::Limit);
            }
            let mut aux = next(at, u32at(r, 8), 16)?;
            for j in 0..n {
                claim(&mut ranges, aux, 16)?;
                let a = plan.metadata(aux, 16)?;
                let flags = u16at(a, 4);
                let ndx = u16at(a, 6);
                let version = d.name(u64::from(u32at(a, 8)))?;
                if flags & !2 != 0
                    || !(2..0x7f00).contains(&ndx)
                    || this.defs.contains_key(&ndx)
                    || version.is_empty()
                    || hash(version) != u32at(a, 0)
                    || this
                        .needs
                        .insert(ndx, VersionRequirement { library, version })
                        .is_some()
                {
                    return Err(invalid());
                }
                let delta = u32at(a, 12);
                if j + 1 == n {
                    if delta != 0 {
                        return Err(invalid());
                    }
                } else {
                    aux = next(aux, delta, 16)?
                }
            }
            let delta = u32at(r, 12);
            if i + 1 == need_count {
                if delta != 0 {
                    return Err(invalid());
                }
            } else {
                at = next(at, delta, 16)?
            }
        }
        Ok(this)
    }
    pub(crate) fn indices_present(&self) -> bool {
        self.indices.is_some()
    }
    pub(crate) fn get(&self, idx: u32, defined: bool) -> Result<Version<'a>> {
        let Some(indices) = self.indices else {
            return Ok(Version::Unversioned);
        };
        let raw = u16at(block(indices, u64::from(idx) * 2, 2)?, 0);
        let n = raw & INDEX_MASK;
        let hidden = raw != n;
        match (n, hidden, defined) {
            (0, false, _) => Ok(Version::Local),
            (1, false, _) => Ok(Version::Unversioned),
            (2..=0x7eff, _, true) => self
                .defs
                .get(&n)
                .map(|&v| Version::Definition { version: v, hidden })
                .ok_or_else(invalid),
            (2..=0x7eff, false, false) => self
                .needs
                .get(&n)
                .copied()
                .map(Version::Required)
                .ok_or_else(invalid),
            _ => Err(invalid()),
        }
    }
}
