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
    let command = armr_platform::game_lease::GameLease::command(
        &library.root().join(".runtime/game_t.control.lock"),
    )
    .unwrap();
    assert!(run(&library, "t", false, &[])
        .unwrap_err()
        .contains("Another command"));
    assert!(!library.root().join(".runtime/game_t.pid").exists());
    drop(command);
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

#[test]
fn failed_reimport_preserves_extracted_files_and_game_saves() {
    let (_folder, library) = library(
        "save rollback",
        "import_extract = bundle.obb|a.raw|a.out\nimport_extract = bundle.obb|b.raw|nested/b.out\n",
    );
    let data = library.root().join("apps/t/data");
    let file = write(
        &library,
        "good.apk",
        &package_with_data(b"old", b"A1", Some(b"B1")),
    );
    import(&library, "t", &file, false).unwrap();
    fs::write(data.join("progress.sav"), b"owned progress").unwrap();
    let file = write(
        &library,
        "incomplete.apk",
        &package_with_data(b"new", b"A2", None),
    );
    let failure = import(&library, "t", &file, true).unwrap_err();
    assert!(failure.contains("b.raw"), "{failure}");
    assert_eq!(
        fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap(),
        b"old"
    );
    assert_eq!(fs::read(data.join("a.out")).unwrap(), b"A1");
    assert_eq!(fs::read(data.join("nested/b.out")).unwrap(), b"B1");
    assert_eq!(
        fs::read(data.join("progress.sav")).unwrap(),
        b"owned progress"
    );
    let file = write(
        &library,
        "replacement.apk",
        &package_with_data(b"new", b"A2", Some(b"B2")),
    );
    import(&library, "t", &file, true).unwrap();
    assert_eq!(
        fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap(),
        b"new"
    );
    assert_eq!(fs::read(data.join("a.out")).unwrap(), b"A2");
    assert_eq!(fs::read(data.join("nested/b.out")).unwrap(), b"B2");
    assert_eq!(
        fs::read(data.join("progress.sav")).unwrap(),
        b"owned progress"
    );
}

fn package_with_data(lib: &[u8], a: &[u8], b: Option<&[u8]>) -> Vec<u8> {
    let mut records = vec![("a.raw", a)];
    if let Some(b) = b {
        records.push(("b.raw", b));
    }
    zip(&[
        ("lib/arm64-v8a/libt.so", lib),
        ("bundle.obb", &zip(&records)),
    ])
}

#[test]
fn failed_publication_restores_both_payload_and_live_data() {
    let (_folder, library) = library(
        "publish rollback",
        "import_extract = bundle.obb|a.raw|a.out\nimport_extract = bundle.obb|b.raw|b.out\n",
    );
    let prev = write(
        &library,
        "prev.apk",
        &package_with_data(b"old", b"A1", Some(b"B1")),
    );
    let good = write(
        &library,
        "next.apk",
        &package_with_data(b"new", b"A2", Some(b"B2")),
    );
    import(&library, "t", &prev, false).unwrap();
    let data = library.root().join("apps/t/data");
    // A user-owned directory isn't a replaceable derived file. Its existence
    // forces rollback *after* the first derived file has been installed.
    fs::rename(data.join("b.out"), data.join("manual-save")).unwrap();
    fs::create_dir(data.join("b.out")).unwrap();
    fs::write(data.join("b.out/progress.sav"), b"untouched").unwrap();
    let e = import(&library, "t", &good, true).unwrap_err();
    assert!(
        e.contains("Refusing to replace") && e.contains("b.out"),
        "{e}"
    );
    assert_eq!(fs::read(data.join("a.out")).unwrap(), b"A1");
    assert_eq!(fs::read(data.join("manual-save")).unwrap(), b"B1");
    assert_eq!(
        fs::read(data.join("b.out/progress.sav")).unwrap(),
        b"untouched"
    );
    assert_eq!(
        fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap(),
        b"old"
    );
    assert!(!data.join(".armr-data-import").exists());
    assert!(!library.root().join("apps/t/.payload.armr-import").exists());
}

#[test]
fn interrupted_or_concurrent_import_preserves_the_recovery_directory() {
    let (_folder, library) = library("interrupted", "");
    let good = write(
        &library,
        "old.apk",
        &zip(&[("lib/arm64-v8a/libt.so", b"installed")]),
    );
    import(&library, "t", &good, false).unwrap();
    let saved = library.root().join("apps/t/.payload.armr-import");
    fs::create_dir(&saved).unwrap();
    fs::write(saved.join("previous-payload"), b"only copy").unwrap();
    let err = import(&library, "t", &good, true).unwrap_err();
    assert!(err.contains("active or interrupted"), "{err}");
    assert_eq!(
        fs::read(saved.join("previous-payload")).unwrap(),
        b"only copy"
    );
    assert_eq!(
        fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap(),
        b"installed"
    );
}

#[test]
fn import_never_replaces_the_library_root() {
    let (_folder, library) = library("protected root", "");
    let profile = library.root().join("games/t.profile");
    let text = fs::read_to_string(&profile)
        .unwrap()
        .replace("apps/t/payload", "{repo}");
    fs::write(&profile, &text).unwrap();
    let good = write(
        &library,
        "good.apk",
        &zip(&[("lib/arm64-v8a/libt.so", b"ok")]),
    );
    let err = import(&library, "t", &good, true).unwrap_err();
    assert!(err.contains("Refusing"), "{err}");
    assert_eq!(fs::read_to_string(&profile).unwrap(), text);
    assert!(good.is_file());
    let mut sibling = std::ffi::OsString::from(".");
    sibling.push(library.root().file_name().unwrap());
    sibling.push(".armr-import");
    assert!(!library.root().with_file_name(sibling).exists());
}

#[test]
fn import_rejects_nested_save_root_before_creating_it() {
    let (_folder, library) = library("nested root", "");
    let good = write(
        &library,
        "good.apk",
        &zip(&[("lib/arm64-v8a/libt.so", b"original")]),
    );
    import(&library, "t", &good, false).unwrap();
    let profile = library.root().join("games/t.profile");
    let text = fs::read_to_string(&profile)
        .unwrap()
        .replace("apps/t/data", "apps/t/payload/new-directory/child");
    fs::write(&profile, text).unwrap();
    let err = import(&library, "t", &good, true).unwrap_err();
    assert!(err.contains("must be separate"), "{err}");
    assert!(!payload(&library, "new-directory").exists());
    assert_eq!(
        fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap(),
        b"original"
    );
}

#[test]
#[ignore = "started as a separate process by direct_host_guards_game_and_saves"]
fn owned_external_lease_fixture() {
    let home = PathBuf::from(std::env::var_os("ARMR_OWNED_LEASE_TEST_HOME").unwrap());
    let payload = PathBuf::from(std::env::var_os("ARMR_OWNED_LEASE_PAYLOAD").unwrap());
    let _session =
        armr_platform::game_lease::GameLease::acquire(&payload, &home.join("apps/t/data")).unwrap();
    fs::write(home.join("lease-ready"), b"ok").unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while std::time::Instant::now() < end && !home.join("lease-close").exists() {
        std::thread::sleep(std::time::Duration::from_millis(25))
    }
}

#[test]
fn direct_host_guards_game_and_saves() {
    use armr_games::{status, stop, Status};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let (_folder, library) = library("external owner", "");
    let old = write(
        &library,
        "owned.apk",
        &zip(&[("lib/arm64-v8a/libt.so", b"old")]),
    );
    let new = write(
        &library,
        "update.apk",
        &zip(&[("lib/arm64-v8a/libt.so", b"new")]),
    );
    import(&library, "t", &old, false).unwrap();
    let root = library.root();
    let profile = library.profile("t").unwrap();
    fs::write(profile.data.join("slot.sav"), b"do not delete").unwrap();
    let alias = root.join("apps/t/./payload");
    #[cfg(unix)]
    let alias = {
        let link = root.join("owned-payload-alias");
        std::os::unix::fs::symlink(alias, &link).unwrap();
        link
    };
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "owned_external_lease_fixture"])
        .env("ARMR_OWNED_LEASE_TEST_HOME", root)
        .env("ARMR_OWNED_LEASE_PAYLOAD", alias)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while !root.join("lease-ready").is_file() && Instant::now() < deadline {
        assert!(
            child.try_wait().unwrap().is_none(),
            "fixture host exited before acquiring lock"
        );
        std::thread::sleep(Duration::from_millis(25))
    }
    assert!(root.join("lease-ready").is_file());
    assert_eq!(status(&library, &profile).unwrap(), Status::InUse);
    assert!(stop(&library, "t")
        .unwrap_err()
        .contains("another launcher"));
    assert!(
        child.try_wait().unwrap().is_none(),
        "stop affected an externally owned host"
    );
    assert!(import(&library, "t", &new, true).is_err());
    assert!(remove(&library, "t", true).is_err());
    // A different profile shares these saves but has a separate payload.
    let other = fs::read_to_string(root.join("games/t.profile"))
        .unwrap()
        .replace("apps/t/payload", "apps/u/payload");
    fs::write(root.join("games/u.profile"), other).unwrap();
    assert_eq!(
        status(&library, &library.profile("u").unwrap()).unwrap(),
        Status::InUse
    );
    assert!(remove(&library, "u", true).is_err());
    assert_eq!(
        fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap(),
        b"old"
    );
    assert_eq!(
        fs::read(profile.data.join("slot.sav")).unwrap(),
        b"do not delete"
    );
    fs::write(root.join("lease-close"), b"close normally").unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(status(&library, &profile).unwrap(), Status::Stopped);
    assert!(root.join("apps/t/.payload.armr-session.lock").is_file());
    import(&library, "t", &new, true).unwrap();
    assert_eq!(
        fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap(),
        b"new"
    );
    assert_eq!(
        fs::read(profile.data.join("slot.sav")).unwrap(),
        b"do not delete"
    );
}

#[test]
fn unknown_owner_records_remain_untouched() {
    use armr_games::{status, stop};
    let (_folder, library) = library("old owner", "");
    let old = write(
        &library,
        "owned.apk",
        &zip(&[("lib/arm64-v8a/libt.so", b"old")]),
    );
    import(&library, "t", &old, false).unwrap();
    let runtime = library.root().join(".runtime");
    fs::create_dir_all(&runtime).unwrap();
    let record = runtime.join("game_t.pid");
    for bad in ["0\nlegacy-host", "unknown version"] {
        fs::write(&record, bad).unwrap();
        assert!(status(&library, &library.profile("t").unwrap()).is_err());
        assert!(stop(&library, "t").is_err());
        assert!(remove(&library, "t", true).is_err());
        assert!(import(&library, "t", &old, true).is_err());
        assert_eq!(fs::read_to_string(&record).unwrap(), bad);
        assert_eq!(
            fs::read(payload(&library, "lib/arm64-v8a/libt.so")).unwrap(),
            b"old"
        );
    }
}

#[test]
fn incompatible_lock_marker_is_not_claimed_or_removed() {
    let (_folder, library) = library("foreign lock", "");
    let old = write(
        &library,
        "owned.apk",
        &zip(&[("lib/arm64-v8a/libt.so", b"old")]),
    );
    import(&library, "t", &old, false).unwrap();
    let marker = library.root().join("apps/t/.payload.armr-session.lock");
    fs::write(&marker, b"owner annotation").unwrap();
    assert!(remove(&library, "t", true).is_err());
    assert_eq!(fs::read(marker).unwrap(), b"owner annotation");
}
