//! Live Android ELF images. armr-elf checks the file and computes relocations
//! before any image becomes visible. Guest addresses never become host pointers.
// Keep the versioned ELF allowlist and optional host helper in lockstep.
#[path = "../../../armr-audio-host/src/aaudio/exports.rs"]
mod aaudio_exports;
mod session_mapping;
use armr_elf::{LoadPlan, Segment, VersionRequirement, EXECUTE, READ, WRITE};
pub(crate) use session_mapping::SessionMapping;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};
type Result<T> = std::result::Result<T, String>;
const STRIDE: u64 = 1 << 32;
const MAX_FILE: u64 = 1 << 30;
pub struct Image {
    pub name: String,
    pub base: u64,
    pub bias: u64,
    pub entry: u64,
    pub segments: Vec<Segment>,
    pub headers: Vec<u8>,
    pub needed: Vec<String>,
    pub init: Vec<u64>,
    pub stats: [usize; 5],
    pub size: usize,
    relro: Vec<(u64, u64)>,
    exports: BTreeMap<Vec<u8>, u64>,
    versions: BTreeMap<Vec<u8>, BTreeMap<Vec<u8>, u64>>,
    memory: RwLock<Vec<u8>>,
}
fn failure(e: armr_elf::Error) -> String {
    use armr_elf::Error::*;
    match e {
        Unresolved(n) => format!("unresolved strong import {}", String::from_utf8_lossy(&n)),
        Unsupported(k) => format!("unsupported AArch64 relocation or dynamic tag {k}"),
        Dynamic => "invalid dynamic metadata (DT_HASH or DT_GNU_HASH)".into(),
        _ => format!("ELF validation failed: {e:?}"),
    }
}
fn file(path: &Path) -> Result<Vec<u8>> {
    let f = std::fs::File::open(path).map_err(|_| "cannot open ELF module path")?;
    let info = f.metadata().map_err(|_| "cannot inspect ELF module")?;
    if !info.is_file() || info.len() > MAX_FILE {
        return Err("invalid ELF file size or type".into());
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(info.len() as usize)
        .map_err(|_| "ELF file allocation failed")?;
    f.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read ELF file")?;
    if bytes.len() as u64 != info.len() {
        return Err("ELF file changed during read".into());
    }
    Ok(bytes)
}
pub trait Resolver {
    fn prepare(&mut self, needed: &[String]) -> Result<()>;
    fn resolve(&mut self, symbol: &[u8], version: Option<VersionRequirement<'_>>) -> Option<u64>;
}
impl Image {
    pub fn load(path: &Path, base: u64, resolver: &mut impl Resolver) -> Result<Arc<Self>> {
        let bytes = file(path)?;
        let plan = LoadPlan::parse(&bytes, base).map_err(failure)?;
        let dynamic = plan.dynamic().map_err(failure)?;
        let needed = dynamic
            .needed()
            .iter()
            .map(|n| String::from_utf8(n.to_vec()).map_err(|_| "invalid UTF-8 DT_NEEDED name"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        resolver.prepare(&needed)?;
        let inspection = dynamic.inspect_relocations().map_err(failure)?;
        let mut stats = [0; 5];
        for (i, k) in [1027, 257, 1025, 1026].into_iter().enumerate() {
            stats[i] = inspection.kinds.get(&k).copied().unwrap_or_default();
        }
        let linked = dynamic
            .relocate_versioned(|symbol, version| {
                let result = resolver.resolve(symbol, version).filter(|v| *v != 0);
                stats[4] += usize::from(result.is_some());
                result
            })
            .map_err(failure)?;
        let segments = plan.segments().to_vec();
        let size = segments
            .last()
            .map(|s| s.guest_start - base + s.memory_size)
            .ok_or("no loadable segment")? as usize;
        let mut memory = Vec::new();
        memory
            .try_reserve_exact(size)
            .map_err(|_| "ELF mapping allocation failed")?;
        memory.resize(size, 0);
        for s in &segments {
            let start = (s.guest_start - base) as usize;
            linked
                .read(
                    s.guest_start,
                    &mut memory[start..start + s.memory_size as usize],
                    if s.flags & READ != 0 { READ } else { EXECUTE },
                )
                .map_err(failure)?;
        }
        let mut versions = BTreeMap::<_, BTreeMap<_, _>>::new();
        for (sym, version, value) in dynamic.versioned_exports() {
            versions
                .entry(sym.to_vec())
                .or_default()
                .insert(version.to_vec(), value);
        }
        Ok(Arc::new(Self {
            name: path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("invalid module name")?
                .into(),
            base,
            bias: plan.load_bias(),
            entry: plan.entry().unwrap_or(0),
            size,
            segments,
            headers: plan.program_headers().to_vec(),
            needed,
            init: linked.initializers().to_vec(),
            stats,
            exports: dynamic.exports().map(|(k, v)| (k.to_vec(), v)).collect(),
            versions,
            relro: plan.relro_pages().to_vec(),
            memory: RwLock::new(memory),
        }))
    }
    pub fn export(&self, name: &[u8]) -> Option<u64> {
        self.exports.get(name).copied()
    }
    pub fn offset(&self, a: u64, n: usize, flags: u32) -> Option<usize> {
        let end = a.checked_add(n as u64)?;
        let i = self.segments.partition_point(|s| s.guest_start <= a);
        let segment = self.segments.get(i.checked_sub(1)?)?;
        if end > segment.guest_start + segment.memory_size
            || segment.flags & flags != flags
            || (flags & WRITE != 0 && self.relro.iter().any(|&(lo, hi)| a < hi && lo < end))
        {
            return None;
        }
        Some((a - self.base) as usize)
    }
    pub fn read(&self, a: u64, buf: &mut [u8], code: bool) -> bool {
        let Some(i) = self.offset(a, buf.len(), if code { EXECUTE } else { READ }) else {
            return false;
        };
        let Ok(bytes) = self.memory.read() else {
            return false;
        };
        buf.copy_from_slice(&bytes[i..i + buf.len()]);
        true
    }
    pub fn write(&self, a: u64, buf: &[u8]) -> bool {
        let Some(i) = self.offset(a, buf.len(), WRITE) else {
            return false;
        };
        let Ok(mut bytes) = self.memory.write() else {
            return false;
        };
        bytes[i..i + buf.len()].copy_from_slice(buf);
        true
    }
    pub fn substitute(&self, a: u64, expected: &[u8; 8], replacement: &[u8; 8]) -> Result<()> {
        let i = self
            .offset(a, 8, EXECUTE)
            .filter(|_| a % 4 == 0)
            .ok_or("ELF code patch target is not an executable range")?;
        let mut bytes = self.memory.write().map_err(|_| "ELF image unavailable")?;
        if bytes[i..i + 8] != *expected {
            return Err("ELF code patch signature mismatch".into());
        }
        bytes[i..i + 8].copy_from_slice(replacement);
        Ok(())
    }
}
pub fn safe(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 255
        && !matches!(n, "." | "..")
        && !n.contains(['/', '\\', ':', '\0'])
}
fn canonical(path: &Path) -> Result<PathBuf> {
    path.canonicalize()
        .map_err(|_| "cannot open ELF module path".into())
}
#[derive(Clone)]
struct Snapshot {
    count: usize,
    next: u64,
    used: BTreeSet<String>,
}
#[derive(Default)]
pub struct Graph {
    lifetime: session_mapping::Lifetime,
    pub order: Vec<Arc<Image>>,
    pub root: Option<Arc<Image>>,
    pub allowed: BTreeSet<String>,
    pub used: BTreeSet<String>,
    directory: PathBuf,
    loading: BTreeSet<PathBuf>,
    next: u64,
    pending: Option<Snapshot>,
}
pub type HostResolve<'a> = dyn FnMut(&[u8]) -> Option<u64> + 'a;
struct Dependencies<'a> {
    graph: &'a mut Graph,
    host: &'a mut HostResolve<'a>,
}
impl Resolver for Dependencies<'_> {
    fn prepare(&mut self, needed: &[String]) -> Result<()> {
        for name in needed {
            if !safe(name) {
                return Err("DT_NEEDED name is not a safe sibling filename".into());
            }
            if self.graph.allowed.contains(name) {
                self.graph.used.insert(name.clone());
            } else {
                self.graph
                    .load(&self.graph.directory.join(name), self.host)
                    .map_err(|e| format!("ELF dependency {name} failed: {e}"))?;
            }
        }
        Ok(())
    }
    fn resolve(&mut self, symbol: &[u8], version: Option<VersionRequirement<'_>>) -> Option<u64> {
        if let Some(req) = version {
            let library = std::str::from_utf8(req.library).ok()?;
            if let Some(m) = self.graph.find(library) {
                return m.versions.get(symbol)?.get(req.version).copied();
            }
            if symbol.starts_with(b"AParcel_") || symbol.starts_with(b"AStatus_") {
                return if library == "libbinder_ndk.so"
                    && self.graph.used.contains(library)
                    && crate::binder_parcel::version(symbol) == Some(req.version)
                {
                    (self.host)(symbol)
                } else {
                    None
                };
            }
            if symbol.starts_with(b"AAudio") {
                if library == "libaaudio.so"
                    && req.version == b"LIBAAUDIO"
                    && self.graph.used.contains(library)
                    && aaudio_exports::IMPORTS
                        .iter()
                        .any(|(_, n)| n.to_bytes() == symbol)
                {
                    return (self.host)(symbol);
                }
                return None;
            }
            // NDK libc, libm and libdl expose the LIBC symbol version.
            if self.graph.used.contains(library)
                && matches!(library, "libc.so" | "libm.so" | "libdl.so")
                && req.version == b"LIBC"
            {
                return (self.host)(symbol);
            }
            return None;
        }
        self.graph.export(symbol).or_else(|| (self.host)(symbol))
    }
}
impl Graph {
    pub fn settled(&self) -> bool {
        self.root.is_some() && self.pending.is_none() && self.loading.is_empty()
    }

    pub fn find(&self, name: &str) -> Option<&Arc<Image>> {
        self.order.iter().find(|m| {
            if cfg!(windows) {
                m.name.eq_ignore_ascii_case(name)
            } else {
                m.name == name
            }
        })
    }
    pub fn at(&self, a: u64) -> Option<&Arc<Image>> {
        self.order
            .iter()
            .find(|m| a.wrapping_sub(m.base) < m.size as u64)
    }
    pub fn export(&self, symbol: &[u8]) -> Option<u64> {
        self.order.iter().find_map(|m| m.export(symbol))
    }
    fn load(&mut self, path: &Path, host: &mut HostResolve<'_>) -> Result<Arc<Image>> {
        let path = canonical(path)?;
        if path.parent() != Some(&self.directory) {
            return Err("ELF dependency resolved outside the root module directory".into());
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("invalid ELF filename")?;
        if let Some(image) = self.find(name) {
            return Ok(image.clone());
        }
        if self.order.len() + self.loading.len() >= 64 {
            return Err("ELF dependency graph exceeds the module limit".into());
        }
        if !self.loading.insert(path.clone()) {
            return Err("ELF dependency cycle detected".into());
        }
        let base = self.next;
        self.next = base
            .checked_add(STRIDE)
            .ok_or("ELF guest module address space is exhausted")?;
        let image = Image::load(&path, base, &mut Dependencies { graph: self, host })?;
        self.loading.remove(&path);
        self.order.push(image.clone());
        Ok(image)
    }
    pub fn root(
        &mut self,
        path: &Path,
        base: u64,
        host: &mut HostResolve<'_>,
    ) -> Result<Arc<Image>> {
        *self = Self {
            allowed: std::mem::take(&mut self.allowed),
            ..Self::default()
        };
        let path = canonical(path)?;
        let directory = path
            .parent()
            .ok_or("root ELF module has no parent directory")?
            .to_owned();
        let mut staged = Self {
            allowed: self.allowed.clone(),
            directory,
            next: base,
            ..Self::default()
        };
        let root = staged.load(&path, host)?;
        staged.root = Some(root.clone());
        *self = staged;
        Ok(root)
    }
    pub fn sibling(&mut self, name: &str, host: &mut HostResolve<'_>) -> Result<Arc<Image>> {
        if !self.settled() {
            return Err("ELF module set is not ready for a sibling load".into());
        }
        if !safe(name) {
            return Err("DT_NEEDED name is not a safe sibling filename".into());
        }
        if let Some(image) = self.find(name) {
            return Ok(image.clone());
        }
        let snapshot = Snapshot {
            count: self.order.len(),
            next: self.next,
            used: self.used.clone(),
        };
        let result = self.load(&self.directory.join(name), host);
        if result.is_err() {
            self.restore(snapshot)
        } else if self.order.len() > snapshot.count {
            self.pending = Some(snapshot)
        }
        result
    }
    fn restore(&mut self, snapshot: Snapshot) {
        self.order.truncate(snapshot.count);
        self.next = snapshot.next;
        self.used = snapshot.used;
        self.loading.clear()
    }
    pub fn finish(&mut self, images: &[u64], commit: bool) -> Result<()> {
        let prior = self.pending.as_ref().ok_or("no pending dynamic load")?;
        if self.order[prior.count..]
            .iter()
            .map(|m| m.base)
            .ne(images.iter().copied())
        {
            return Err("ELF dynamic-load modules do not match".into());
        }
        let snapshot = self.pending.take().unwrap();
        if !commit {
            self.restore(snapshot)
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn image(base: u64) -> Arc<Image> {
        Arc::new(Image {
            name: format!("lib{base}.so"),
            base,
            bias: base,
            entry: 0,
            size: 8192,
            segments: vec![Segment {
                virtual_address: 0,
                guest_start: base,
                memory_size: 8192,
                file_size: 0,
                file_offset: 0,
                flags: READ | WRITE,
            }],
            headers: vec![0; 56],
            needed: vec![],
            init: vec![],
            stats: [0; 5],
            relro: vec![(base, base + 4096)],
            exports: BTreeMap::new(),
            versions: BTreeMap::new(),
            memory: RwLock::new(vec![0; 8192]),
        })
    }
    #[test]
    fn relro_disallows_partial_overlap_and_executable_reads() {
        let m = image(0x10000);
        assert!(!m.write(0x10fff, &[1, 2]));
        assert!(m.write(0x11000, &[8]));
        let mut bytes = [0; 2];
        assert!(m.read(0x10fff, &mut bytes, false));
        assert_eq!(bytes, [0, 8]);
        assert!(!m.read(0x11000, &mut bytes, true));
        assert!(!m.read(u64::MAX, &mut bytes, false));
    }
    #[test]
    fn session_cache_checks_range_permissions_lifetime_and_live_bytes() {
        let base = 0x10000;
        let old = image(base);
        let graph = RwLock::new(Graph {
            order: vec![old.clone()],
            root: Some(old.clone()),
            ..Graph::default()
        });
        let mut cache = SessionMapping::default();
        let writable = base + 4096;
        let mut b = [0; 4];
        assert!(cache.write(&graph, writable, &[1, 2, 3, 4]));
        assert!(old.write(writable, &[7, 8, 9, 10]));
        assert!(cache.read(&graph, writable, &mut b));
        assert_eq!(b, [7, 8, 9, 10]);
        assert!(!cache.write(&graph, writable - 1, &[5, 6]));
        assert!(!cache.write(&graph, base, &[9]));
        assert!(!cache.read(&graph, u64::MAX - 1, &mut b));
        // A future session reusing the base must not see the retired bytes.
        let replacement = image(base);
        *graph.write().unwrap() = Graph {
            order: vec![replacement.clone()],
            root: Some(replacement.clone()),
            ..Graph::default()
        };
        assert!(cache.read(&graph, writable, &mut b));
        assert_eq!(b, [0; 4]);
        assert!(cache.write(&graph, writable, &[5; 4]));
        assert!(old.read(writable, &mut b, false));
        assert_eq!(b, [7, 8, 9, 10]);
        // Uncommitted dynamic libraries may be used only via the original
        // checked route: never pin them before link/load interactions commit.
        let extra = image(base + STRIDE);
        {
            let mut g = graph.write().unwrap();
            g.order.push(extra.clone());
            g.pending = Some(Snapshot {
                count: 1,
                next: base + STRIDE,
                used: BTreeSet::new(),
            });
        }
        assert!(!cache.read(&graph, extra.base + 4096, &mut b));
        graph.write().unwrap().finish(&[extra.base], false).unwrap();
        assert!(!cache.write(&graph, extra.base + 4096, &[0]));
    }

    #[test]
    fn fused_mapping_retains_relro_lifetime_and_pending_fallback() {
        use crate::{
            cpu::memory::{fast_read, fast_write},
            heap::{Cache, Heap},
        };
        let base = 0x10000;
        let heap = Heap::new(0x30000, 8192, [0; 3]).unwrap();
        let old = image(base);
        let graph = RwLock::new(Graph {
            order: vec![old.clone()],
            root: Some(old.clone()),
            ..Graph::default()
        });
        let mut mapping = SessionMapping::default();
        let mut cache = Cache::default();
        let writable = base + 4096;
        let mut bytes = [0; 4];
        assert_eq!(
            fast_write(
                Some(&mut mapping),
                &heap,
                &graph,
                writable,
                &[1, 2, 3, 4],
                Some(&mut cache)
            ),
            3
        );
        assert!(old.write(writable, &[7, 8, 9, 10]));
        assert_eq!(
            fast_read(
                Some(&mut mapping),
                &heap,
                &graph,
                writable,
                &mut bytes,
                Some(&mut cache)
            ),
            3
        );
        assert_eq!(bytes, [7, 8, 9, 10]);
        assert_eq!(
            fast_write(
                Some(&mut mapping),
                &heap,
                &graph,
                writable - 1,
                &[5, 6],
                Some(&mut cache)
            ),
            0
        );
        assert_eq!(
            fast_write(
                Some(&mut mapping),
                &heap,
                &graph,
                base,
                &[1],
                Some(&mut cache)
            ),
            0
        );
        assert_eq!(
            fast_read(None, &heap, &graph, writable, &mut bytes, Some(&mut cache)),
            3
        );
        assert_eq!(bytes, [7, 8, 9, 10]);
        let replacement = image(base);
        *graph.write().unwrap() = Graph {
            order: vec![replacement.clone()],
            root: Some(replacement.clone()),
            ..Graph::default()
        };
        assert_eq!(
            fast_read(
                Some(&mut mapping),
                &heap,
                &graph,
                writable,
                &mut bytes,
                Some(&mut cache)
            ),
            3
        );
        assert_eq!(bytes, [0; 4]);
        assert_eq!(
            fast_write(
                Some(&mut mapping),
                &heap,
                &graph,
                writable,
                &[5; 4],
                Some(&mut cache)
            ),
            3
        );
        assert!(old.read(writable, &mut bytes, false));
        assert_eq!(bytes, [7, 8, 9, 10]);
        // No caching of pending images. The old checked fallback is still
        // allowed until rollback; afterward the address is invalid.
        let extra = image(base + STRIDE);
        {
            let mut g = graph.write().unwrap();
            g.order.push(extra.clone());
            g.pending = Some(Snapshot {
                count: 1,
                next: base + STRIDE,
                used: BTreeSet::new(),
            });
        }
        assert_eq!(
            fast_write(
                Some(&mut mapping),
                &heap,
                &graph,
                extra.base + 4096,
                &[1],
                Some(&mut cache)
            ),
            3
        );
        assert_eq!(
            fast_read(
                Some(&mut mapping),
                &heap,
                &graph,
                extra.base + 4096,
                &mut bytes[..1],
                Some(&mut cache)
            ),
            3
        );
        assert_eq!(bytes[0], 1);
        graph.write().unwrap().finish(&[extra.base], false).unwrap();
        assert_eq!(
            fast_write(
                Some(&mut mapping),
                &heap,
                &graph,
                extra.base + 4096,
                &[2],
                Some(&mut cache)
            ),
            0
        );
        let overlapping = Heap::new(base, 8192, [0; 3]).unwrap();
        let baseline = crate::cpu::memory::read(
            &overlapping,
            &graph,
            writable,
            &mut bytes,
            Some(&mut cache),
            None,
        );
        let fused = fast_read(
            Some(&mut mapping),
            &overlapping,
            &graph,
            writable,
            &mut bytes,
            Some(&mut cache),
        );
        assert_eq!(fused, baseline);
        assert_ne!(fused, 3); // never permit a module lookup to bypass heap precedence
    }

    #[test]
    fn transaction_mismatch_keeps_pending_load_until_rollback() {
        let root = image(STRIDE);
        let mut g = Graph {
            root: Some(root.clone()),
            order: vec![root, image(2 * STRIDE)],
            next: 3 * STRIDE,
            used: BTreeSet::from(["libc.so".into()]),
            pending: Some(Snapshot {
                count: 1,
                next: 2 * STRIDE,
                used: BTreeSet::new(),
            }),
            ..Graph::default()
        };
        assert!(g.finish(&[STRIDE], true).is_err());
        assert_eq!(g.order.len(), 2);
        assert!(g.sibling("other.so", &mut |_| None).is_err());
        g.finish(&[2 * STRIDE], false).unwrap();
        assert_eq!(g.order.len(), 1);
        assert!(g.used.is_empty());
        assert_eq!(g.next, 2 * STRIDE);
    }
    #[test]
    fn aaudio_versions_require_the_exact_used_provider_and_registered_symbol() {
        let mut graph = Graph::default();
        let mut resolve = |_: &[u8]| Some(42);
        let lookup =
            |g: &mut Graph, host: &mut HostResolve, name: &[u8], library: &[u8], version: &[u8]| {
                Dependencies { graph: g, host }
                    .resolve(name, Some(VersionRequirement { library, version }))
            };
        assert_eq!(
            lookup(
                &mut graph,
                &mut resolve,
                b"AAudioStream_write",
                b"libaaudio.so",
                b"LIBAAUDIO"
            ),
            None
        );
        for lib in ["libaaudio.so", "libc.so", "libother.so"] {
            graph.used.insert(lib.to_owned());
        }
        for (name, lib, version, accepted) in [
            (
                &b"AAudioStream_write"[..],
                &b"libaaudio.so"[..],
                &b"LIBAAUDIO"[..],
                true,
            ),
            (
                b"AAudioStream_write",
                b"libaaudio.so",
                b"LIBAAUDIO_PRIVATE",
                false,
            ),
            (b"AAudioStream_write", b"libother.so", b"LIBAAUDIO", false),
            (b"AAudioStream_write", b"libc.so", b"LIBC", false),
            (
                b"AAudioStream_internalExperimental",
                b"libaaudio.so",
                b"LIBAAUDIO",
                false,
            ),
            (b"malloc", b"libaaudio.so", b"LIBAAUDIO", false),
        ] {
            assert_eq!(
                lookup(&mut graph, &mut resolve, name, lib, version),
                accepted.then_some(42)
            );
        }
        assert_eq!(
            lookup(
                &mut graph,
                &mut |_| None,
                b"AAudioStream_write",
                b"libaaudio.so",
                b"LIBAAUDIO"
            ),
            None
        );
    }

    #[test]
    fn dependencies_must_be_single_filenames() {
        for name in [
            "",
            "..",
            ".",
            "a/b",
            "a\\b",
            "C:foo",
            "a\0b",
            &"x".repeat(256),
        ] {
            assert!(!safe(name))
        }
        assert!(safe("libfoo.so"));
    }
}
