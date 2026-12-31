//! Exercise two encodings of the same source-authored APK through the ordinary CLI.
#![cfg(feature = "import-apk")]
use std::{path::Path, process::Command};

#[test]
fn source_built_activity_range_calls_match_packed_calls() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let test = root.join("tests/migration/managed_range_app.py");
    let output = Command::new(if cfg!(windows) { "python" } else { "python3" })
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
