#![forbid(unsafe_code)]
#[cfg(feature = "native-fixture")]
mod native_fixture;
use armr_package::{inspect, load_profile, InspectionLimits};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{ffi::OsStr, path::Path, process::ExitCode};

const HELP:&str="ARMR Rust migration candidate (inspection only)\n  armr doctor\n  armr inspect <local-apk-or-zip>\n  armr profile <profile-path>\n  armr list-profiles <games-directory>\nExisting Windows engine: use the original Armr.cmd with the known baseline build.\nThis candidate does not execute APKs yet.";
fn run(args: &[std::ffi::OsString]) -> Result<()> {
    let path = |i: usize| {
        args.get(i)
            .map(Path::new)
            .ok_or_else(|| ArmrError::new(ErrorKind::InvalidInput, "missing path"))
    };
    match (args.first().and_then(|x| x.to_str()), args.len()) {
        (None, 0) | (Some("--help" | "help" | "-h"), 1) => {
            println!("{HELP}");
            #[cfg(feature = "native-fixture")]
            println!("Optional trusted fixture: armr fixture-run --trusted-owned-fixture <local-elf> <entry-export> <decimal-u64> [decimal-u64...]");
        }
        #[cfg(feature = "native-fixture")]
        (Some("fixture-run"), _) => return native_fixture::run(args),
        (Some("doctor"), 1) => {
            println!(
                "host.os={} host.arch={} stage=inspection_only",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            #[cfg(feature = "native-fixture")]
            println!("trusted_synthetic_elf_execution=available");
            println!("guest_execution=unavailable\nrendering=unverified\naudio=unavailable\ngoogle_services=unsupported");
        }
        (Some("inspect"), 2) => {
            let i = inspect(path(1)?, InspectionLimits::default())?;
            println!("archive={:?} entries={} advertised_unpacked_bytes={} manifest={} dex={} abis={:?} nested_apks={} signature=unverified execution=not_attempted",i.kind,i.entries,i.advertised_unpacked_bytes,i.has_manifest,i.has_dex,i.abis,i.nested_apks.len());
        }
        (Some("profile"), 2) => {
            let p = load_profile(path(1)?)?;
            println!("id={:?} name={:?} driver={:?} package={:?} profile_version={:?} timeout_s={} extra_fields={} execution=not_attempted",p.id,p.name,p.driver,p.package_name,p.package_version,p.render_timeout,p.additional.len());
        }
        (Some("list-profiles"), 2) => {
            let mut paths = Vec::new();
            for entry in std::fs::read_dir(path(1)?)? {
                let item = entry?;
                if item.file_type()?.is_file()
                    && item.path().extension() == Some(OsStr::new("profile"))
                {
                    paths.push(item.path());
                }
            }
            paths.sort();
            for p in paths {
                let profile = load_profile(&p)?;
                println!(
                    "{:?} | {:?} | {:?} | {:?}",
                    profile.id, profile.name, profile.driver, profile.package_version
                );
            }
        }
        _ => return Err(ArmrError::new(ErrorKind::InvalidInput, HELP)),
    }
    Ok(())
}
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
