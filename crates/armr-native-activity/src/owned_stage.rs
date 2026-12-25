//! This Linux-only smoke test consumes a user-controlled, private freshly
//! staged fixture. Do not call it on a directory writable by another user.
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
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
    if !cfg!(target_os = "linux") {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "owned staged fixture harness requires Linux coreutils",
        ));
    }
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
    // Hash the same bytes we pass into the loader; never check one path then
    // reopen another. Linux test dependency: distro coreutils, not custom crypto.
    let mut proc = Command::new("/usr/bin/sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    proc.stdin
        .take()
        .ok_or_else(|| bad("hash input"))?
        .write_all(&elf)?;
    let out = proc.wait_with_output()?;
    if !out.status.success()
        || String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .next()
            != Some(hash)
    {
        return Err(bad("ELF digest differs from original built fixture"));
    }

    Ok((elf, entry.to_string()))
}
