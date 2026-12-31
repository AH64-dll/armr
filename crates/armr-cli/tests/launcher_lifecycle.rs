//! Exercise the *real CLI* on both operating systems, with an owned non-Android
//! host and payload. Actual Android execution is a separate native host gate.
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};
use zip::{write::SimpleFileOptions, ZipWriter};

const CHILD_FLAG: &str = "ARMR_TEST_LIFECYCLE_CHILD";

#[test]
#[ignore = "executed as the detached fixture host by cli_tracks_its_own_host"]
fn detached_fixture() {
    assert!(std::env::var_os(CHILD_FLAG).is_some());
    fs::write("fixture-ready", b"running").unwrap();
    // Bound the child even if the test runner disappears or a stop fails.
    let end = Instant::now() + Duration::from_secs(35);
    while Instant::now() < end {
        if Path::new("fixture-exit").exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    fs::write("fixture-natural-exit", b"expired").unwrap();
}

struct Home(PathBuf);
impl Home {
    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_armr"))
            .current_dir(&self.0)
            .env("ARMR_HOME", &self.0)
            .env("ARMR_BUILD_DIR", self.0.join("bin"))
            .env(CHILD_FLAG, "1")
            .args(args)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let out = self.cli(args);
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        // Help a still-running fixture exit even if an assertion failed.
        let _ = fs::write(self.0.join("fixture-exit"), b"stop");
        for _ in 0..30 {
            if fs::remove_dir_all(&self.0).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
fn cli_tracks_its_own_host() {
    let root = std::env::temp_dir().join(format!("armr cli lifecycle {}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let home = Home(root);
    fs::create_dir(home.0.join("games")).unwrap();
    fs::create_dir(home.0.join("bin")).unwrap();
    fs::write(
        home.0.join("games/owned.profile"),
        concat!(
            "name = Owned CLI Fixture\npayload_dir = payload\ndata_dir = data\n",
            "package_name = dev.armr.lifecycle\nroot_lib = lib/arm64-v8a/libfixture.so\nexe = ArmrTestHost\n",
            "args = --exact detached_fixture --ignored\n"
        ),
    )
    .unwrap();
    let host_name = format!("ArmrTestHost{}", std::env::consts::EXE_SUFFIX);
    fs::copy(
        std::env::current_exe().unwrap(),
        home.0.join("bin").join(host_name),
    )
    .unwrap();
    let mut package = ZipWriter::new(fs::File::create(home.0.join("fixture.apk")).unwrap());
    package
        .start_file("lib/arm64-v8a/libfixture.so", SimpleFileOptions::default())
        .unwrap();
    package
        .write_all(b"owned marker only; not executable guest code")
        .unwrap();
    package.finish().unwrap();

    assert!(home.ok(&["list"]).contains("not imported"));
    home.ok(&["import", "owned", "fixture.apk"]);
    assert!(home.ok(&["list"]).contains("ready"));
    fs::write(home.0.join("data/user.sav"), b"keep").unwrap();
    home.ok(&["run", "owned"]);
    assert!(
        !home.0.join("fixture-natural-exit").exists(),
        "detached CLI caller remained blocked on redirected output until its host exited"
    );
    let end = Instant::now() + Duration::from_secs(8);
    while !home.0.join("fixture-ready").is_file() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        home.0.join("fixture-ready").is_file(),
        "detached host didn't reach its main routine"
    );
    assert!(home.ok(&["list"]).contains("running ("));
    assert!(!home.cli(&["run", "owned"]).status.success());
    assert!(!home.cli(&["remove", "owned", "--saves"]).status.success());
    assert!(!home
        .cli(&["import", "owned", "fixture.apk", "--force"])
        .status
        .success());
    home.ok(&["stop", "owned"]);
    assert!(home.ok(&["list"]).contains("ready"));
    home.ok(&["remove", "owned"]);
    assert!(home.ok(&["list"]).contains("not imported"));
    assert_eq!(fs::read(home.0.join("data/user.sav")).unwrap(), b"keep");
    home.ok(&["remove", "owned", "--saves"]);
    assert!(!home.0.join("data").exists());
}
