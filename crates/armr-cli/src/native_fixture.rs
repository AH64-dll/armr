//! Explicit opt-in runner for the self-authored test fixtures only.
//! No APK, game or automated host-service forwarding is enabled.
use armr_cpu::Arg;
use armr_session::native_fixture::{NativeFixtureSession, RejectServices};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::File,
    io::Read,
    path::Path,
};

const MAX_FIXTURE_BYTES: u64 = 4 * 1024 * 1024;
pub fn run(args: &[OsString]) -> Result<()> {
    if !(5..=12).contains(&args.len()) || args[1] != "--trusted-owned-fixture" {
        return Err(ArmrError::new(ErrorKind::InvalidInput,"Usage: armr fixture-run --trusted-owned-fixture <local-elf> <entry-export> <integer-argument> [additional-integers...]"));
    }
    let path = Path::new(&args[2]);
    let export = args[3]
        .to_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 255
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .ok_or_else(|| ArmrError::new(ErrorKind::InvalidInput, "invalid fixture entry export"))?;
    let arguments = args[4..]
        .iter()
        .map(|arg| {
            arg.to_str()
                .and_then(|s| s.parse::<u64>().ok())
                .map(Arg::Gpr)
                .ok_or_else(|| ArmrError::new(ErrorKind::InvalidInput, "expected a decimal u64"))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_FIXTURE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FIXTURE_BYTES {
        return Err(ArmrError::new(ErrorKind::InvalidInput, "fixture too large"));
    }
    // The source file name is not passed to the guest. Other DT_NEEDED
    // libraries and unresolved imports fail, rather than loading host files.
    let catalog = BTreeMap::from([("fixture.so", bytes.as_slice())]);
    let mut engine = NativeFixtureSession::from_catalog(
        "fixture.so",
        &catalog,
        export.as_bytes(),
        &BTreeSet::new(),
        |_| None,
    )?;
    let mut services = RejectServices;
    engine.start(&mut services)?;
    let value = engine.run_entry(&arguments, &mut services)?;
    engine.finish(&mut services)?;
    println!(
        "ARMR_NATIVE_FIXTURE_RETURN x0={} state={:?} apps_playable=unverified",
        value.x0,
        engine.state()
    );
    Ok(())
}
