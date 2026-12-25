//! Reads a private, freshly staged first-party fixture. This is a cooperative
//! filesystem boundary: the root and its ancestors must be owner-controlled
//! and must not change during the read. Link/reparse checks below are not an
//! OS sandbox or a race-free walker for a concurrently mutable filesystem.
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
const CPU_HASH: &str = "dd513e735a8975283bc509d5552270977ca1d925ad71d1a598179908aef7dc61";
const EGL_HASH: &str = "a000ba13a40f79c2f698df93f2d73c610beba96267d26a2b4fa126262eb578b3";
#[derive(Clone, Copy, Debug)]
pub enum Variant {
    Cpu,
    Egl,
}
fn bad(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}
// Windows junctions and other reparse points need not report is_symlink().
fn plain_meta(p: &Path) -> io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(p)?;
    if meta.file_type().is_symlink() {
        return Err(bad("linked stage path"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(bad("stage reparse point"));
        }
    }
    Ok(meta)
}
pub(crate) fn read_file(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    if !plain_meta(path)?.is_file() {
        return Err(bad("not a regular stage file"));
    }
    let mut b = vec![];
    fs::File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut b)?;
    if b.len() > max {
        return Err(bad("stage file too large"));
    }
    Ok(b)
}
fn dir(p: &Path) -> io::Result<()> {
    if plain_meta(p)?.is_dir() {
        Ok(())
    } else {
        Err(bad("not a stage directory"))
    }
}
pub fn read(root: &Path, variant: Variant) -> io::Result<(Vec<u8>, String)> {
    let hash = match variant {
        Variant::Cpu => CPU_HASH,
        Variant::Egl => EGL_HASH,
    };
    read_elf(root, hash, Layout::Single)
}

/// Exact manifest/ELF from the packaged original worker fixture. Unused
/// assets are not consumed or authenticated by this worker diagnosis.
#[cfg(feature = "worker-jni")]
pub(crate) fn read_worker(root: &Path) -> io::Result<Vec<u8>> {
    read_elf(root, super::owned_worker_activity::PIN, Layout::Worker).map(|(b, _)| b)
}

#[derive(Clone, Copy)]
enum Layout {
    Single,
    StrictSingle,
    #[cfg(feature = "worker-jni")]
    Worker,
    Graph,
}
fn read_elf(root: &Path, hash: &str, layout: Layout) -> io::Result<(Vec<u8>, String)> {
    dir(root)?;
    match fs::symlink_metadata(root.join("INCOMPLETE")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(bad("INCOMPLETE or unreadable stage")),
    }
    let receipt = read_file(&root.join("COMPLETE"), 512)?;
    let files = match layout {
        #[cfg(feature = "worker-jni")]
        Layout::Worker => 4,
        Layout::Single | Layout::StrictSingle => 4,
        Layout::Graph => 5,
    };
    if receipt != format!("files_crc_verified={files}\nforeign_abi_skipped=0\napk_signature=unverified\ncode_execution=not_attempted\n").as_bytes() {
        return Err(bad("unexpected or incomplete first-party fixture receipt"));
    }
    let payload = root.join("payload");
    dir(&payload)?;
    let manifest = read_file(&payload.join("AndroidManifest.xml"), 1024 * 1024)?;
    if !matches!(layout, Layout::Single)
        && ![
            "bc2a3450e54d1e9fd2567c5b8d5bf616ccf6d023d021d2f31a2f4f1964b2e74d",
            "9e3a5496a3cbec110d693a8722864893ae37f362c3aa77482c659bc7f71a35d4",
        ]
        .contains(&format!("{:x}", Sha256::digest(&manifest)).as_str())
    {
        return Err(bad("not an exact original graph manifest"));
    }
    let m = armr_package::parse_binary_manifest(&manifest)
        .map_err(|_| bad("invalid binary Android manifest"))?;
    if m.package != "org.armr.fixture.nativeactivity"
        || m.has_code
        || m.native_activities.len() != 1
    {
        return Err(bad("not the original NativeActivity-only manifest"));
    }
    let act = &m.native_activities[0];
    if act.name != "android.app.NativeActivity" || act.lib_name.as_deref() != Some("armrfixture") {
        return Err(bad("wrong activity or library"));
    }
    let entry = act
        .func_name
        .as_deref()
        .unwrap_or("ANativeActivity_onCreate");
    if entry != "ANativeActivity_onCreate" {
        return Err(bad("unexpected native activity entry"));
    }
    let elf = read_module(root, "libarmrfixture.so", hash)?;
    Ok((elf, entry.to_string()))
}

// Both file names below are fixed by host code. No guest-supplied paths.
fn read_module(root: &Path, name: &str, hash: &str) -> io::Result<Vec<u8>> {
    let mut p = PathBuf::from(root);
    for part in ["payload", "lib", "arm64-v8a"] {
        p.push(part);
        dir(&p)?;
    }
    let bytes = read_file(&p.join(name), 1024 * 1024)?;
    if format!("{:x}", Sha256::digest(&bytes)) != hash {
        return Err(bad("ELF digest differs from original built fixture"));
    }
    Ok(bytes)
}
const ASSET_ELF_HASH: &str = "85cdef414e7ff5112c7998471f298d20682c7045566a3dd6192e30fa3bfaa450";
struct AssetSpec {
    name: &'static str,
    len: usize,
    hash: &'static str,
}
const ASSET_SPECS: [AssetSpec; 2] = [
    AssetSpec {
        name: "marker.bin",
        len: 14,
        hash: "2fc97de7cb0dfbff6369078bc67981c4690057124565121d1dd92d82ed6ddeaf",
    },
    AssetSpec {
        name: "notes/scene.txt",
        len: 63,
        hash: "6226bb7cf5cbc1e37d9eddbee809796293634d57fb12e5f09ab3cffa9804287d",
    },
];
pub(crate) struct AssetFixture {
    pub elf: Vec<u8>,
    pub entry: String,
    pub grants: Vec<(&'static str, Vec<u8>)>,
}
/// Load only the pinned, source-owned canary and its two immutable allowed
/// asset files. Never discover other names, expose a directory or chase links.
pub(crate) fn read_assets(root: &Path) -> io::Result<AssetFixture> {
    let (elf, entry) = read_elf(root, ASSET_ELF_HASH, Layout::Single)?;
    let grants = read_grants(root)?;
    Ok(AssetFixture { elf, entry, grants })
}
/// Authenticate the original four Java-to-native fixture payloads in
/// memory before entering any guest. No package discovery or host paths.
pub(crate) fn read_java_assets(root: &Path) -> io::Result<AssetFixture> {
    let (elf, entry) = read_elf(
        root,
        "9da03ffa800e4ef7bea17f6c008b43fb5aecdaf4d8109e061382d026cea0fbde",
        Layout::StrictSingle,
    )?;
    let grants = read_grants(root)?;
    Ok(AssetFixture { elf, entry, grants })
}
pub(crate) fn read_java_streams(root: &Path) -> io::Result<AssetFixture> {
    let (elf, entry) = read_elf(
        root,
        "77e7ebdb4d858179c41573d071253bfa674b507bb66102aff2296d91e3f3a9f2",
        Layout::StrictSingle,
    )?;
    let grants = read_grants(root)?;
    Ok(AssetFixture { elf, entry, grants })
}
type Grant = (&'static str, Vec<u8>);
fn read_grants(root: &Path) -> io::Result<Vec<Grant>> {
    let base = root.join("payload").join("assets");
    dir(&base)?;
    let mut grants = Vec::with_capacity(ASSET_SPECS.len());
    for spec in &ASSET_SPECS {
        let mut path = base.clone();
        let mut components = spec.name.split('/').peekable();
        while let Some(part) = components.next() {
            path.push(part);
            if components.peek().is_some() {
                dir(&path)?
            }
        }
        let bytes = read_file(&path, spec.len)?;
        if bytes.len() != spec.len || format!("{:x}", Sha256::digest(&bytes)) != spec.hash {
            return Err(bad("staged asset length or digest mismatch"));
        }
        grants.push((spec.name, bytes))
    }
    Ok(grants)
}

const GRAPH_ROOT: &str = "5c5b2ac2e947df7b4a59231f4445a9de268e030d13cb8d52ecdb4efad77c8316";
const GRAPH_HELPER: &str = "d2d24670944af758d6b895bf92b2c60aeba9ac0ef2708125420b912e4e17385c";
pub(crate) struct GraphFixture {
    pub root: Vec<u8>,
    pub helper: Vec<u8>,
    pub entry: String,
    pub grants: Vec<Grant>,
}
pub(crate) fn read_graph(path: &Path) -> io::Result<GraphFixture> {
    // All five payloads authenticated in memory BEFORE a single native ctor.
    let (root, entry) = read_elf(path, GRAPH_ROOT, Layout::Graph)?;
    let helper = read_module(path, "libarmrprocess.so", GRAPH_HELPER)?;
    let grants = read_grants(path)?;
    Ok(GraphFixture {
        root,
        entry,
        helper,
        grants,
    })
}

/// Identify only the currently admitted private stage canaries without
/// executing a single guest instruction. All admission checks are repeated
/// independently by a subsequent explicit launch. No arbitrary discovery or
/// generic eligibility is inferred from the classification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnedStageKind {
    WorkerActivity,
    Cpu,
    Egl,
    Assets,
    JavaAssets,
    JavaStreams,
    Graph,
}
pub fn classify(root: &Path) -> io::Result<OwnedStageKind> {
    #[cfg(feature = "worker-jni")]
    if read_worker(root).is_ok() {
        return Ok(OwnedStageKind::WorkerActivity);
    }
    if read(root, Variant::Cpu).is_ok() {
        return Ok(OwnedStageKind::Cpu);
    }
    if read(root, Variant::Egl).is_ok() {
        return Ok(OwnedStageKind::Egl);
    }
    if read_assets(root).is_ok() {
        return Ok(OwnedStageKind::Assets);
    }
    if read_java_assets(root).is_ok() {
        return Ok(OwnedStageKind::JavaAssets);
    }
    if read_java_streams(root).is_ok() {
        return Ok(OwnedStageKind::JavaStreams);
    }
    if read_graph(root).is_ok() {
        return Ok(OwnedStageKind::Graph);
    }
    Err(bad(
        "stage does not satisfy any exact owned canary admission recipe",
    ))
}
