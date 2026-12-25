//! Phase two: inspect ELF metadata, resolve symbols, and produce a sparse,
//! read-only relocated view. This does not open files named by DT_NEEDED.
use super::*;
use modules::static_tls::TlsTarget;
use std::collections::BTreeMap;
use versions::{Version, Versions};
const MAX_ITEMS: u64 = 1 << 20;
const MAX_NAME: usize = 65536;
type VersionExports<'a> = BTreeMap<&'a [u8], BTreeMap<&'a [u8], u64>>;
#[derive(Debug)]
pub struct Dynamic<'a> {
    plan: &'a LoadPlan<'a>,
    tags: BTreeMap<u64, u64>,
    strings: &'a [u8],
    symbols: &'a [u8],
    needed: Vec<&'a [u8]>,
    exports: BTreeMap<&'a [u8], u64>,
    versioned_exports: VersionExports<'a>,
    tls_exports: BTreeMap<&'a [u8], u64>,
    tls_versions: VersionExports<'a>,
    versions: Versions<'a>,
}
#[derive(Debug)]
pub struct LinkedImage<'a> {
    plan: &'a LoadPlan<'a>,
    patches: BTreeMap<u64, [u8; 8]>,
    initializers: Vec<u64>,
    finalizers: Vec<u64>,
}
impl<'a> LoadPlan<'a> {
    // Dynamic metadata is required to be file-backed; a guest BSS region is
    // still a valid relocation target and is zero-filled for guest reads.
    pub(crate) fn metadata(&self, va: u64, len: u64) -> Result<&'a [u8]> {
        let (s, d) = self.region(add(self.bias, va)?, len, READ)?;
        if add(d, len)? > s.file_size {
            return Err(Error::Dynamic);
        }
        block(self.bytes, add(s.file_offset, d)?, len)
    }
    pub fn dynamic(&self) -> Result<Dynamic<'_>> {
        Dynamic::new(self)
    }
}
impl<'a> Dynamic<'a> {
    fn new(plan: &'a LoadPlan<'a>) -> Result<Self> {
        let (va, n) = plan.dynamic;
        if n / 16 > MAX_ITEMS {
            return Err(Error::Limit);
        }
        let mut names = Vec::new();
        let mut tags = BTreeMap::new();
        let mut terminated = false;
        for p in plan.metadata(va, n)?.chunks_exact(16) {
            let (t, v) = (u64at(p, 0), u64at(p, 8));
            if t == 0 {
                terminated = true;
                break;
            }
            if t == 1 {
                names.push(v);
                continue;
            }
            // Only retain tags used by this loader. Unknown OS and toolchain
            // metadata are not interpreted as a supported ABI extension.
            if matches!(t,2|4..=13|17..=20|22|23|25..=28|30|32|33|35..=37|0x6ffffef5|0x6fffe000|0x6fffe001|0x6fffe003|0x6000000f..=0x60000012|0x6ffffff0|0x6ffffffc..=0x6fffffff)
                && tags.insert(t, v).is_some()
            {
                return Err(Error::Dynamic);
            }
        }
        let get = |k| tags.get(&k).copied().unwrap_or(0);
        if !terminated || get(5) == 0 || get(10) == 0 || get(6) == 0 || get(11) != 24 {
            return Err(Error::Dynamic);
        }
        // Until those ABIs have an actual implementation, do not silently
        // leave REL targets unrelocated or bind a versioned symbol by name alone.
        for k in [18, 0x60000010] {
            if get(k) != 0 {
                return Err(Error::Unsupported(k as u32));
            }
        }
        // No writable code or executable guest stack. Declared text-relocation
        // and executable pre-init contracts outside the DSOs must not be hidden.
        if tags.contains_key(&22) || get(30) & 4 != 0 {
            return Err(Error::Unsupported(22));
        }
        if get(32) != 0 || get(33) != 0 {
            return Err(Error::Unsupported(32));
        }
        let count = if get(4) != 0 {
            let h = plan.metadata(get(4), 8)?;
            let buckets = u64::from(u32at(h, 0));
            let chains = u64::from(u32at(h, 4));
            if chains == 0 || chains > MAX_ITEMS {
                return Err(Error::Dynamic);
            }
            plan.metadata(get(4), (2 + buckets + chains) * 4)?;
            chains
        } else if get(0x6ffffef5) != 0 {
            Self::gnu_count(plan, get(0x6ffffef5))?
        } else {
            return Err(Error::Dynamic);
        };
        let strings = plan.metadata(get(5), get(10))?;
        let symbols = plan.metadata(get(6), count * 24)?;
        let mut this = Self {
            plan,
            tags,
            strings,
            symbols,
            needed: Vec::new(),
            exports: BTreeMap::new(),
            versioned_exports: BTreeMap::new(),
            tls_exports: BTreeMap::new(),
            tls_versions: BTreeMap::new(),
            versions: Versions::default(),
        };
        for off in names {
            let s = this.name(off)?;
            if s.is_empty() {
                return Err(Error::Dynamic);
            }
            this.needed.push(s);
        }
        this.versions = Versions::parse(&this, count)?;
        for (i, s) in symbols.chunks_exact(24).enumerate() {
            let version = this.versions.get(i as u32, u16at(s, 6) != 0)?;
            if u16at(s, 6) == 0
                || u32at(s, 0) == 0
                || !matches!(s[4] >> 4, 1 | 2)
                || matches!(s[5] & 3, 1 | 2)
                || s[4] & 15 == 10
                || (s[4] & 15 == 6 && plan.tls.is_none())
            {
                continue;
            }
            let name = this.name(u64::from(u32at(s, 0)))?;
            let is_tls = s[4] & 15 == 6;
            let val = if is_tls {
                this.tls_defined(s)?
            } else {
                this.defined(s)?
            };
            let (exports, versioned) = if is_tls {
                (&mut this.tls_exports, &mut this.tls_versions)
            } else {
                (&mut this.exports, &mut this.versioned_exports)
            };
            let explicit_versions = this.versions.indices_present();
            match version {
                Version::Local => {}
                Version::Unversioned => {
                    if let Some(prior) = exports.get(name) {
                        if explicit_versions && *prior != val {
                            return Err(Error::Symbol);
                        }
                    }
                    exports.entry(name).or_insert(val);
                }
                Version::Definition { version, hidden } => {
                    let old = versioned.entry(name).or_default().insert(version, val);
                    if old.is_some_and(|v| v != val) {
                        return Err(Error::Symbol);
                    }
                    if !hidden {
                        if exports.get(name).is_some_and(|&v| v != val) {
                            return Err(Error::Symbol);
                        }
                        exports.entry(name).or_insert(val);
                    }
                }
                Version::Required(_) => return Err(Error::Symbol),
            }
        }
        Ok(this)
    }
    fn gnu_count(p: &LoadPlan<'_>, va: u64) -> Result<u64> {
        let h = p.metadata(va, 16)?;
        let (nb, off, nbloom) = (
            u64::from(u32at(h, 0)),
            u64::from(u32at(h, 4)),
            u64::from(u32at(h, 8)),
        );
        if nb == 0 || nb > MAX_ITEMS || nbloom == 0 || off == 0 || off > MAX_ITEMS {
            return Err(Error::Dynamic);
        }
        let bloom = add(va, 16)?;
        p.metadata(bloom, nbloom * 8)?;
        let buckets = add(bloom, nbloom * 8)?;
        let table = p.metadata(buckets, nb * 4)?;
        let mut highest = 0;
        for b in table.chunks_exact(4) {
            let v = u64::from(u32at(b, 0));
            if v != 0 && (v < off || v >= MAX_ITEMS) {
                return Err(Error::Dynamic);
            }
            highest = highest.max(v);
        }
        if highest == 0 {
            return Ok(off);
        }
        let chain = add(buckets, nb * 4)?;
        for i in highest..MAX_ITEMS {
            if u32at(p.metadata(add(chain, (i - off) * 4)?, 4)?, 0) & 1 != 0 {
                return Ok(i + 1);
            }
        }
        Err(Error::Dynamic)
    }
    pub(crate) fn tag(&self, k: u64) -> u64 {
        self.tags.get(&k).copied().unwrap_or(0)
    }
    pub(crate) fn has_tag(&self, t: u64) -> bool {
        self.tags.contains_key(&t)
    }
    pub fn load_plan(&self) -> &LoadPlan<'a> {
        self.plan
    }
    pub fn needed(&self) -> &[&'a [u8]] {
        &self.needed
    }
    pub fn exports(&self) -> impl Iterator<Item = (&[u8], u64)> + '_ {
        self.exports.iter().map(|(&name, &value)| (name, value))
    }
    pub fn export(&self, name: &[u8]) -> Option<u64> {
        self.exports.get(name).copied()
    }
    pub fn versioned_exports(&self) -> impl Iterator<Item = (&[u8], &[u8], u64)> + '_ {
        self.versioned_exports
            .iter()
            .flat_map(|(&n, versions)| versions.iter().map(move |(&v, &a)| (n, v, a)))
    }
    pub fn versioned_export(&self, name: &[u8], version: &[u8]) -> Option<u64> {
        self.versioned_exports.get(name)?.get(version).copied()
    }
    pub(crate) fn tls_exports(&self) -> impl Iterator<Item = (&[u8], u64)> + '_ {
        self.tls_exports.iter().map(|(&n, &v)| (n, v))
    }
    pub(crate) fn tls_versioned_exports(&self) -> impl Iterator<Item = (&[u8], &[u8], u64)> + '_ {
        self.tls_versions
            .iter()
            .flat_map(|(&n, vs)| vs.iter().map(move |(&v, &a)| (n, v, a)))
    }
    pub(crate) fn tls_export(&self, name: &[u8], version: Option<&[u8]>) -> Option<u64> {
        match version {
            Some(v) => self.tls_versions.get(name)?.get(v).copied(),
            None => self.tls_exports.get(name).copied(),
        }
    }
    fn tls_defined(&self, s: &[u8]) -> Result<u64> {
        let tls = self.plan.tls.ok_or(Error::Symbol)?;
        let offset = u64at(s, 8);
        if s[4] & 15 != 6
            || !matches!(u16at(s, 6), 1..=0xfeff)
            || offset >= tls.memory_size
            || add(offset, u64at(s, 16))? > tls.memory_size
        {
            return Err(Error::Symbol);
        }
        Ok(offset)
    }
    fn tls_resolve(
        &self,
        idx: u32,
        local: Option<TlsTarget>,
        resolver: &mut impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<TlsTarget>,
    ) -> Result<TlsTarget> {
        if idx == 0 {
            return local.ok_or(Error::Symbol);
        }
        let s = block(self.symbols, u64::from(idx) * 24, 24)?;
        if u16at(s, 6) != 0 {
            let mut t = local.ok_or(Error::Symbol)?;
            t.addr = add(t.first, self.tls_defined(s)?)?;
            return Ok(t);
        }
        if s[4] & 15 != 6 || !matches!(s[4] >> 4, 1 | 2) || s[5] & 3 != 0 {
            return Err(Error::Symbol);
        }
        let name = self.name(u64::from(u32at(s, 0)))?;
        if name.is_empty() {
            return Err(Error::Symbol);
        }
        let version = match self.versions.get(idx, false)? {
            Version::Unversioned => None,
            Version::Required(r) => Some(r),
            _ => return Err(Error::Symbol),
        };
        resolver(name, version).ok_or_else(|| Error::Unresolved(name.to_vec()))
    }
    pub(crate) fn name(&self, offset: u64) -> Result<&'a [u8]> {
        let s = self
            .strings
            .get(usize::try_from(offset).map_err(|_| Error::Symbol)?..)
            .ok_or(Error::Symbol)?;
        let n = s
            .iter()
            .take(MAX_NAME)
            .position(|&b| b == 0)
            .ok_or(Error::Symbol)?;
        Ok(&s[..n])
    }
    fn defined(&self, s: &[u8]) -> Result<u64> {
        // TLS values are offsets, and GNU IFUNCs name resolvers, not their result.
        if matches!(s[4] & 15, 6 | 10) {
            return Err(Error::Symbol);
        }
        let value = u64at(s, 8);
        match u16at(s, 6) {
            0 | 0xff00..=0xfff0 | 0xfff2..=0xffff => return Err(Error::Symbol),
            0xfff1 => return Ok(value),
            _ => {}
        }
        let g = add(self.plan.bias, value)?;
        if self.plan.region(g, 1, 0).is_ok()
            || (u64at(s, 16) == 0
                && self
                    .plan
                    .segments
                    .iter()
                    .any(|seg| seg.guest_start + seg.memory_size == g))
        {
            Ok(g)
        } else {
            Err(Error::Symbol)
        }
    }
    fn resolve(
        &self,
        idx: u32,
        resolver: &mut impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
    ) -> Result<u64> {
        let s = block(self.symbols, u64::from(idx) * 24, 24)?;
        if u16at(s, 6) != 0 {
            return self.defined(s);
        }
        if matches!(s[4] & 15, 6 | 10) || s[5] & 3 != 0 {
            return Err(Error::Symbol);
        }
        let binding = s[4] >> 4;
        let name = self.name(u64::from(u32at(s, 0)))?;
        if name.is_empty() || !matches!(binding, 1 | 2) {
            return Err(Error::Symbol);
        }
        let req = match self.versions.get(idx, false)? {
            Version::Required(r) => Some(r),
            Version::Unversioned => None,
            _ => return Err(Error::Symbol),
        };
        match resolver(name, req).filter(|&v| v != 0) {
            Some(v) => Ok(v),
            None if binding == 2 && req.is_none() => Ok(0),
            _ => Err(Error::Unresolved(name.to_vec())),
        }
    }
    pub fn relocate(
        &self,
        mut resolver: impl FnMut(&[u8]) -> Option<u64>,
    ) -> Result<LinkedImage<'a>> {
        self.relocate_versioned(|name, req| if req.is_none() { resolver(name) } else { None })
    }
    pub fn relocate_versioned(
        &self,
        resolver: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
    ) -> Result<LinkedImage<'a>> {
        self.relocate_inner(resolver, false, None, |_, _| None)
    }
    pub(crate) fn relocate_initial_exec(
        &self,
        resolver: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
        local: Option<TlsTarget>,
        tls: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<TlsTarget>,
    ) -> Result<LinkedImage<'a>> {
        self.relocate_inner(resolver, true, local, tls)
    }
    fn relocate_inner(
        &self,
        mut resolver: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
        allow_static_tls: bool,
        local: Option<TlsTarget>,
        mut tls: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<TlsTarget>,
    ) -> Result<LinkedImage<'a>> {
        if self.plan.tls.is_some() && (!allow_static_tls || local.is_none()) {
            return Err(Error::Unsupported(1030));
        }
        let mut out = LinkedImage {
            plan: self.plan,
            patches: BTreeMap::new(),
            initializers: Vec::new(),
            finalizers: Vec::new(),
        };
        let mut apply =
            |out: &mut LinkedImage<'a>, va: u64, info: u64, addend: i64| -> Result<()> {
                let symbol = (info >> 32) as u32;
                if info as u32 == 1030 && allow_static_tls {
                    let t = self.tls_resolve(symbol, local, &mut tls)?;
                    let value = t
                        .addr
                        .checked_add_signed(addend)
                        .filter(|&a| a >= t.first && a < t.end)
                        .ok_or(Error::Relocation)?;
                    return out.patch(va, value);
                }
                let base = match info as u32 {
                    1027 if symbol == 0 => self.plan.bias,
                    257 | 1025 | 1026 => self.resolve(symbol, &mut resolver)?,
                    1027 => return Err(Error::Relocation),
                    other => return Err(Error::Unsupported(other)),
                };
                out.patch(va, base.checked_add_signed(addend).ok_or(Error::Overflow)?)
            };
        for (ptr, size, plt) in [(7, 8, false), (23, 2, true)] {
            let n = self.tag(size);
            if n == 0 {
                continue;
            }
            if self.tag(ptr) == 0
                || !matches!(self.tag(9), 0 | 24)
                || n % 24 != 0
                || n / 24 > MAX_ITEMS
                || (plt && self.tag(20) != 7)
            {
                return Err(Error::Relocation);
            }
            for r in self.plan.metadata(self.tag(ptr), n)?.chunks_exact(24) {
                apply(&mut out, u64at(r, 0), u64at(r, 8), u64at(r, 16) as i64)?;
            }
        }
        // DT_RELR (standard) and Android's older OS-specific encoding.
        if self.tag(35) != 0 && self.tag(0x6fffe001) != 0 {
            return Err(Error::Relocation);
        }
        for (ptr, size, ent) in [(36, 35, 37), (0x6fffe000, 0x6fffe001, 0x6fffe003)] {
            let n = self.tag(size);
            if n == 0 {
                continue;
            }
            if self.tag(ptr) == 0
                || !matches!(self.tag(ent), 0 | 8)
                || n % 8 != 0
                || n / 8 > MAX_ITEMS
            {
                return Err(Error::Relocation);
            }
            let mut next = None;
            for word in self.plan.metadata(self.tag(ptr), n)?.chunks_exact(8) {
                let e = u64at(word, 0);
                if e & 1 == 0 {
                    out.implicit(e)?;
                    next = Some(add(e, 8)?);
                } else {
                    let start = next.ok_or(Error::Relocation)?;
                    for bit in 0..63 {
                        if (e >> (bit + 1)) & 1 != 0 {
                            out.implicit(add(start, bit * 8)?)?;
                        }
                    }
                    next = Some(add(start, 63 * 8)?);
                }
            }
        }
        let n = self.tag(0x60000012);
        if n != 0 {
            let va = self.tag(0x60000011);
            if va == 0 {
                return Err(Error::Relocation);
            }
            super::packed::decode(self.plan.metadata(va, n)?, |va, info, a| {
                apply(&mut out, va, info, a)
            })?;
        }
        // DT_INIT is before the array; DT_FINI follows the reversed fini array.
        let one = |t: u64| -> Result<Option<u64>> {
            let va = self.tag(t);
            if va == 0 {
                return Ok(None);
            }
            let g = add(self.plan.bias, va)?;
            if g & 3 != 0 {
                return Err(Error::Alignment);
            }
            self.plan.region(g, 4, EXECUTE)?;
            Ok(Some(g))
        };
        if let Some(g) = one(12)? {
            out.initializers.push(g);
        }
        for (ptr, size, is_fini) in [(25, 27, false), (26, 28, true)] {
            let n = self.tag(size);
            if n == 0 {
                continue;
            }
            if self.tag(ptr) == 0 || n % 8 != 0 || n / 8 > MAX_ITEMS {
                return Err(Error::Dynamic);
            }
            let va = add(self.plan.bias, self.tag(ptr))?;
            self.plan.region(va, n, READ)?;
            for i in 0..n / 8 {
                let mut raw = [0u8; 8];
                out.read(add(va, i * 8)?, &mut raw, READ)?;
                let g = u64::from_le_bytes(raw);
                if g == 0 || g == u64::MAX {
                    continue;
                }
                if g & 3 != 0 {
                    return Err(Error::Alignment);
                }
                self.plan.region(g, 4, EXECUTE)?;
                if is_fini {
                    out.finalizers.push(g);
                } else {
                    out.initializers.push(g);
                }
            }
        }
        out.finalizers.reverse();
        if let Some(g) = one(13)? {
            out.finalizers.push(g);
        }
        Ok(out)
    }
}
impl LinkedImage<'_> {
    fn patch(&mut self, va: u64, value: u64) -> Result<()> {
        let g = add(self.plan.bias, va)?;
        self.plan.region(g, 8, WRITE)?;
        if self.patches.len() as u64 >= MAX_ITEMS {
            return Err(Error::Limit);
        }
        let end = add(g, 8)?;
        if self
            .patches
            .range(g.saturating_sub(7)..end)
            .next()
            .is_some()
        {
            return Err(Error::Relocation);
        }
        self.patches.insert(g, value.to_le_bytes());
        Ok(())
    }
    fn implicit(&mut self, va: u64) -> Result<()> {
        let mut old = [0u8; 8];
        self.plan.read(add(self.plan.bias, va)?, &mut old, READ)?;
        self.patch(va, add(u64::from_le_bytes(old), self.plan.bias)?)
    }
    pub fn initializers(&self) -> &[u64] {
        &self.initializers
    }
    pub fn finalizers(&self) -> &[u64] {
        &self.finalizers
    }
    pub fn read(&self, g: u64, out: &mut [u8], flags: u32) -> Result<()> {
        self.plan.read(g, out, flags)?;
        let end = add(g, out.len() as u64)?;
        for (&addr, bytes) in self.patches.range(g.saturating_sub(7)..end) {
            let lo = g.max(addr);
            let hi = end.min(addr + 8);
            out[(lo - g) as usize..(hi - g) as usize]
                .copy_from_slice(&bytes[(lo - addr) as usize..(hi - addr) as usize]);
        }
        Ok(())
    }
}

#[cfg(feature = "mapped-memory")]
impl LinkedImage<'_> {
    pub(crate) fn map_into(
        &self,
        mem: &mut armr_memory::AddressSpace,
    ) -> std::result::Result<(), armr_memory::Fault> {
        use armr_memory::{batch::JoinedPart, Fault, Permissions};
        let mut seal = Vec::new();
        for s in self.plan.segments() {
            let perm = Permissions::from_elf(s.flags & 7).ok_or(Fault::Invalid)?;
            let start = s.guest_start;
            let end = start + s.memory_size;
            let mut cuts = vec![start, end];
            if s.flags & WRITE != 0 {
                for &(a, b) in self.plan.relro_pages() {
                    if a < end && start < b {
                        cuts.push(a.max(start));
                        cuts.push(b.min(end));
                    }
                }
            }
            cuts.sort_unstable();
            cuts.dedup();
            let mut parts = Vec::new();
            for pair in cuts.windows(2) {
                let a = pair[0];
                let b = pair[1];
                let delta = a - start;
                let len = b - a;
                let file_len = len.min(s.file_size.saturating_sub(delta));
                let seed = if file_len == 0 {
                    &[][..]
                } else {
                    block(self.plan.bytes, s.file_offset + delta, file_len)
                        .map_err(|_| Fault::Invalid)?
                };
                if s.flags & WRITE != 0
                    && self
                        .plan
                        .relro_pages()
                        .iter()
                        .any(|&(x, y)| x <= a && b <= y)
                {
                    seal.push((
                        a,
                        Permissions::from_elf(s.flags & 7 & !WRITE).ok_or(Fault::Invalid)?,
                    ));
                }
                parts.push(JoinedPart {
                    base: a,
                    len: usize::try_from(len).map_err(|_| Fault::Overflow)?,
                    permissions: perm,
                    seed,
                });
            }
            if let [part] = parts.as_slice() {
                mem.map(part.base, part.len, part.permissions, part.seed)?;
            } else {
                mem.map_joined(&parts)?;
            }
        }
        for (addr, value) in &self.patches {
            mem.write(*addr, value)?;
        }
        for (base, permissions) in seal {
            mem.protect(base, permissions)?;
        }
        Ok(())
    }
    /// Construct a fresh map; any failure drops it without publishing a partial image.
    pub fn address_space(
        &self,
        byte_limit: usize,
        region_limit: usize,
    ) -> std::result::Result<armr_memory::AddressSpace, armr_memory::Fault> {
        let mut mem = armr_memory::AddressSpace::new(byte_limit, region_limit);
        self.map_into(&mut mem)?;
        Ok(mem)
    }
}

impl Dynamic<'_> {
    pub fn segments(&self) -> &[Segment] {
        self.plan.segments()
    }
    pub fn entry(&self) -> Option<u64> {
        self.plan.entry()
    }
}
