//! This Linux-only smoke test consumes a user-controlled, private freshly
//! staged fixture. Do not call it on a directory writable by another user.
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
fn read_file(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.is_file() {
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
    if fs::symlink_metadata(p)?.is_dir() {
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
