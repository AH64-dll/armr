//! Imports, runs, stops and removes a made-up game with a made-up host.
use armr_games::{import, remove, Library};
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in entries {
        out.start_file(*name, options).unwrap();
        out.write_all(bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn library(name: &str, extra: &str) -> (Folder, Library) {
    let root = std::env::temp_dir().join(format!("armr games {name} {}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("games")).unwrap();
    let text = format!(
        "name = Test\npayload_dir = apps/t/payload\ndata_dir = apps/t/data\n\
         root_lib = lib/arm64-v8a/libt.so\npackage_name = a.b\n{extra}"
    );
    fs::write(root.join("games/t.profile"), text).unwrap();
    (Folder(root.clone()), Library::at(root))
}
fn write(library: &Library, name: &str, bytes: &[u8]) -> PathBuf {
    let path = library.root().join(name);
    fs::write(&path, bytes).unwrap();
    path
}
fn payload(library: &Library, name: &str) -> PathBuf {
    library.root().join("apps/t/payload").join(name)
}

#[test]
fn split_package_with_import_steps() {
    let (_folder, library) = library(
        "split",
        "import_repack_stored = assets/m.obb\nimport_extract = assets/m.obb|deep/m.rsb|m.raw\n",
    );
    let inner = zip(&[("deep/m.rsb", &[7; 5000]), ("x.txt", b"x")]);
    let base = zip(&[("assets/m.obb", &inner), ("AndroidManifest.xml", b"m")]);
    let arm = zip(&[
        ("lib/arm64-v8a/libt.so", b"elf"),
        ("lib/x86/libt.so", b"no"),
    ]);
    let x86 = zip(&[("lib/x86_64/other.so", b"no"), ("assets/x86", b"no")]);
    let package = zip(&[
        ("manifest.json", br#"{"package_name": "a.b"}"#),
        ("config.arm64_v8a.apk", &arm),
        ("config.x86_64.apk", &x86),
        ("a.b.apk", &base),
        ("Android/obb/a.b/main.1.obb", b"obb"),
    ]);
    let package = write(&library, "g.xapk", &package);
    import(&library, "t", &package, false).unwrap();
    assert!(payload(&library, "lib/arm64-v8a/libt.so").is_file());
    assert!(payload(&library, "Android/obb/a.b/main.1.obb").is_file());
    assert!(!payload(&library, "lib/x86").exists());
    assert!(!payload(&library, "assets/x86").exists());
    assert!(!payload(&library, ".armr-split.apk").exists());
    let raw = fs::read(library.root().join("apps/t/data/m.raw")).unwrap();
    assert_eq!(raw, [7; 5000]);
    let stored = File::open(payload(&library, "assets/m.obb")).unwrap();
    let mut stored = ZipArchive::new(stored).unwrap();
    assert_eq!(stored.len(), 2);
    let mut entry = stored.by_name("deep/m.rsb").unwrap();
    assert_eq!(entry.compression(), CompressionMethod::Stored);
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, [7; 5000]);
}

#[test]
fn failed_import_keeps_the_old_game() {
    let (_folder, library) = library("failed", "");
    let good = zip(&[("lib/arm64-v8a/libt.so", b"one")]);
    let good = write(&library, "good.apk", &good);
    import(&library, "t", &good, false).unwrap();
    assert!(import(&library, "t", &good, false).is_err());
    let no_arm = zip(&[("lib/x86/libt.so", b"x")]);
    let escape = zip(&[
        ("lib/arm64-v8a/libt.so", b"two"),
        ("../../../escaped", b"x"),
    ]);
    for (name, bytes) in [
        ("no.apk", no_arm),
        ("up.apk", escape),
        ("bad.apk", vec![1; 99]),
    ] {
        let package = write(&library, name, &bytes);
        assert!(import(&library, "t", &package, true).is_err(), "{name}");
        let kept = fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap();
        assert_eq!(kept, b"one", "{name}");
    }
    assert!(!library.root().join("escaped").exists());
    assert!(!library.root().join("apps/t/payload.armr-partial").exists());
}

#[cfg(unix)]
#[test]
fn run_stop_and_remove() {
    use armr_games::{run, status, stop, Status};
    let (_folder, library) = library("run", "render_timeout = 77\n");
    let host = library.build_folder();
    fs::create_dir_all(&host).unwrap();
    // `sleep` plays the host: it ignores no argument, so give it only times.
    let host = host.join("ArmrCtrEntryProbe");
    fs::copy("/usr/bin/sleep", &host).unwrap();
    let state = |library: &Library| status(library, &library.profile("t").unwrap()).unwrap();
    assert_eq!(state(&library), Status::NotImported);
    assert!(run(&library, "t", false, &[]).is_err());
    let package = write(&library, "g.apk", &zip(&[("lib/arm64-v8a/libt.so", b"e")]));
    import(&library, "t", &package, false).unwrap();
    assert_eq!(state(&library), Status::Stopped);
    // `sleep --game t ...` fails at once, which must be reported.
    let error = run(&library, "t", false, &[]).unwrap_err();
    assert!(error.contains("ended at once"), "{error}");
    let profile = library.root().join("games/t.profile");
    let text = fs::read_to_string(&profile).unwrap();
    fs::write(&profile, format!("{text}args = 60\n")).unwrap();
    run(&library, "t", false, &[]).unwrap();
    assert!(matches!(state(&library), Status::Running(_)));
    assert!(run(&library, "t", false, &[]).is_err());
    assert!(remove(&library, "t", true).is_err());
    assert!(import(&library, "t", &package, true).is_err());
    stop(&library, "t").unwrap();
    assert_eq!(state(&library), Status::Stopped);
    stop(&library, "t").unwrap();
    let data = library.root().join("apps/t/data");
    remove(&library, "t", false).unwrap();
    assert!(data.is_dir() && !payload(&library, "").exists());
    remove(&library, "t", true).unwrap();
    assert!(!data.exists());
}

#[test]
fn never_deletes_the_armr_folder() {
    let (_folder, library) = library("guard", "");
    let profile = library.root().join("games/t.profile");
    let text = fs::read_to_string(&profile).unwrap();
    fs::write(&profile, text.replace("apps/t/payload", "{repo}")).unwrap();
    assert!(remove(&library, "t", false).is_err());
    assert!(Path::new(&profile).exists());
}
