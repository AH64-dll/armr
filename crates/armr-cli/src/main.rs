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
            #[cfg(feature = "import-apk")]
            println!(
                "Optional staging: armr stage-apk --authorized-local-apk <apk> <new-directory>\nOptional manifest inspection: armr manifest-apk <local-apk>"
            );
            #[cfg(feature = "native-activity-fixture")]
            println!("Owned staged NativeActivity (headless fixture): armr run-owned-activity --trusted-owned-fixture <fresh-staged-dir>");
            #[cfg(feature = "supervised-activity")]
            println!("Supervised owned activity: armr launch-owned-activity --trusted-owned-fixture <fresh-staged-dir> [timeout-ms]");
            #[cfg(feature = "native-fixture")]
            println!("Optional trusted fixture: armr fixture-run --trusted-owned-fixture <local-elf> <entry-export> <decimal-u64> [decimal-u64...]");
        }
        #[cfg(feature = "native-fixture")]
        (Some("fixture-run"), _) => return native_fixture::run(args),
        #[cfg(feature = "import-apk")]
        (Some("stage-apk"), 4) if args[1] == "--authorized-local-apk" => {
            let r = armr_package::stage_apk(path(2)?, path(3)?, InspectionLimits::default())?;
            println!("staged_crc_verified={} skipped_foreign={} signature=unverified execution=not_attempted",r.files_written,r.skipped_foreign);
        }
        #[cfg(feature = "import-apk")]
        (Some("manifest-apk"), 2) => {
            let m = armr_package::manifest_from_apk(path(1)?, InspectionLimits::default())?;
            println!("package={:?} version_code={:?} version_name={:?} min_sdk={:?} target_sdk={:?} has_code={} native_activities={:?} signature=unverified execution=not_attempted",m.package,m.version_code,m.version_name,m.min_sdk,m.target_sdk,m.has_code,m.native_activities);
        }
        #[cfg(feature = "native-activity-fixture")]
        (Some("run-owned-activity"), 3) if args[1] == "--trusted-owned-fixture" => {
            let receipt = armr_native_activity::owned_cpu::run_staged(path(2)?)
                .map_err(|e| ArmrError::new(ErrorKind::Protocol, format!("owned activity: {e}")))?;
            println!("ARMR_OWNED_STAGED_ACTIVITY PASS posts={} pixels={} handled={} saved={:?} destroyed={} display=cpu_memory_headless signature=unverified general_apk=unsupported", receipt.posts, receipt.pixels, receipt.handled, receipt.saved, receipt.destroyed);
        }
        #[cfg(feature = "supervised-activity")]
        (Some("launch-owned-activity"), 3 | 4) if args[1] == "--trusted-owned-fixture" => {
            use armr_launcher::{Limits, Reason, Stop, Worker};
            use std::{process::Command, time::Duration};
            let timeout = if let Some(value) = args.get(3) {
                value
                    .to_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|n| (1..=60000).contains(n))
                    .ok_or_else(|| {
                        ArmrError::new(ErrorKind::InvalidInput, "timeout must be 1..=60000 ms")
                    })?
            } else {
                20000
            };
            let mut child = Command::new(std::env::current_exe()?);
            child
                .args(["run-owned-activity", "--trusted-owned-fixture"])
                .arg(path(2)?);
            let result = Worker::start(
                child,
                Limits {
                    timeout: Duration::from_millis(timeout),
                    poll: Duration::from_millis(10),
                },
                Stop::default(),
            )?
            .finish()?;
            if result.reason != Reason::Exited || !result.status.success() {
                return Err(ArmrError::new(
                    ErrorKind::Protocol,
                    format!(
                        "owned worker result={:?} exit={}",
                        result.reason, result.status
                    ),
                ));
            }
            println!(
                "ARMR_SUPERVISED_OWNED_ACTIVITY PASS worker=direct_child scope=owned_fixture_only"
            );
        }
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
