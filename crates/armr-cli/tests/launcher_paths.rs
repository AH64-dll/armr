//! A profile-driven launch from outside the library. Use the CLI's own
//! profile inspector as a portable, zero-game-payload child process.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn run_resolves_relative_overrides_before_changing_directory() {
    let temp = Temp(std::env::temp_dir().join(format!(
        "armr launcher paths {} {}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )));
    let home_name = Path::new("مكتبة games");
    let build_name = Path::new("host tools");
    let home = temp.0.join(home_name);
    let build = temp.0.join(build_name);
    for dir in [home.join("games"), home.join("payload"), build.clone()] {
        fs::create_dir_all(dir).unwrap();
    }
    let exe = env!("CARGO_BIN_EXE_armr");
    fs::copy(
        exe,
        build.join(format!("probe{}", std::env::consts::EXE_SUFFIX)),
    )
    .unwrap();
    let marker = |id| {
        format!(
            "id={id}\npayload_dir=p\ndata_dir=d\nroot_lib=lib/test.so\npackage_name=test.marker\n"
        )
    };
    fs::write(home.join("payload/entry.profile"), marker("payload_marker")).unwrap();
    fs::write(build.join("build marker.profile"), marker("build_marker")).unwrap();

    let cases = [
        (home_name, build.as_path(), "{rootlib}", "payload_marker"),
        (
            home.as_path(),
            build_name,
            "{build}build marker.profile",
            "build_marker",
        ),
        (
            home_name,
            build_name,
            "{repo}/payload/entry.profile",
            "payload_marker",
        ),
    ];
    for (home_arg, build_arg, source, expected) in cases {
        let profile = format!(
            "name=Local test\npayload_dir={{repo}}/payload\ndata_dir={{repo}}/saves\n\
             package_name=dev.armr.paths\nroot_lib=entry.profile\nexe=probe\nargs=profile \"{source}\"\n"
        );
        fs::write(home.join("games/test.profile"), profile).unwrap();
        let result = Command::new(exe)
            .current_dir(&temp.0)
            .env("ARMR_HOME", home_arg)
            .env("ARMR_BUILD_DIR", build_arg)
            .args(["run", "test", "--wait"])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{source}: {stdout}\n{stderr}");
        assert!(stdout.contains(&format!("id=\"{expected}\"")), "{stdout}");
        assert!(home.join("saves").is_dir());
        assert!(!home.join(".runtime/game_test.pid").exists());
    }
    // No unexpected nested ARMR_HOME was created when expanding {repo}.
    assert!(!home.join(home_name).exists());
}
