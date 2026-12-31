//! Exercise source-authored Android samples and their installation with the ordinary CLI.
#![cfg(feature = "import-apk")]
use std::{path::Path, process::Command};

#[test]
fn source_built_activity_range_calls_match_packed_calls() {
    run_python_case("managed_range_app.py");
}

#[test]
fn owned_managed_app_updates_without_replacing_saves() {
    run_python_case("managed_update_app.py");
}

fn run_python_case(name: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let test = root.join("tests/migration").join(name);
    let output = Command::new(if cfg!(windows) { "python" } else { "python3" })
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(test)
        .arg(env!("CARGO_BIN_EXE_armr"))
        .output()
        .expect("Python 3 is required to assemble the source-owned Android fixtures");
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
