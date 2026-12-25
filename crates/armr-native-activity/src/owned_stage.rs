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
fn read_file(path: &Path, max: usize) -> io::Result<Vec<u8>> {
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
    read_elf(root, hash)
}

fn read_elf(root: &Path, hash: &str) -> io::Result<(Vec<u8>, String)> {
    dir(root)?;
    match fs::symlink_metadata(root.join("INCOMPLETE")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(bad("INCOMPLETE or unreadable stage")),
    }
    let receipt = read_file(&root.join("COMPLETE"), 512)?;
    if receipt!=b"files_crc_verified=4\nforeign_abi_skipped=0\napk_signature=unverified\ncode_execution=not_attempted\n"{return Err(bad("unexpected or incomplete first-party fixture receipt"))}
    let payload = root.join("payload");
    dir(&payload)?;
    let m = armr_package::parse_binary_manifest(&read_file(
        &payload.join("AndroidManifest.xml"),
        1024 * 1024,
    )?)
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
    let mut path = PathBuf::from(&payload);
    for part in ["lib", "arm64-v8a"] {
        path.push(part);
        dir(&path)?
    }
    path.push(format!("lib{}.so", act.lib_name.as_deref().unwrap()));
    let elf = read_file(&path, 1024 * 1024)?;
    // Hash the same capped bytes supplied to the loader using the pinned
    // platform-independent RustCrypto implementation; no subprocess or
    // mutable-path reopen between the digest check and native entry.
    if format!("{:x}", Sha256::digest(&elf)) != hash {
        return Err(bad("ELF digest differs from original built fixture"));
    }

    Ok((elf, entry.to_string()))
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
    let (elf, entry) = read_elf(root, ASSET_ELF_HASH)?;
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
    Ok(AssetFixture { elf, entry, grants })
}
