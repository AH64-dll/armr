#![forbid(unsafe_code)]
#[cfg(feature = "native-fixture")]
mod native_fixture;
use armr_package::{inspect, load_profile, InspectionLimits};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{ffi::OsStr, path::Path, process::ExitCode};

const HELP:&str="ARMR Rust migration candidate (default inspection; optional owned diagnostics)\n  armr doctor\n  armr inspect <local-apk-or-zip>\n  armr profile <profile-path>\n  armr inspect-compat <legacy.compat>\n  armr list-profiles <games-directory>\n  armr profile-copy-edit <source.profile> <new.profile> <name|desc|render_timeout|host_inflate> <value>\nExisting Windows engine: use the original Armr.cmd with the known baseline build.\nGeneral Android APK/game execution is not implemented.";
#[cfg(feature = "native-activity-fixture")]
fn owned_route(
    kind: armr_native_activity::owned_stage::OwnedStageKind,
    supervised: bool,
) -> Result<&'static str> {
    use armr_native_activity::owned_stage::OwnedStageKind::*;
    if supervised && !cfg!(feature = "supervised-activity") {
        return Err(ArmrError::new(
            ErrorKind::Unsupported,
            "enable supervised-activity for an owned direct child",
        ));
    }
    Ok(match (kind, supervised) {
        (Cpu, false) => "run-owned-activity", (Cpu, true) => "launch-owned-activity",
        (Assets, false) => "run-owned-assets", (Assets, true) => "launch-owned-assets",
        (JavaAssets, false) => "run-owned-java-assets", (JavaAssets, true) => "launch-owned-java-assets",
        (JavaStreams, false) => "run-owned-java-streams",
        (JavaStreams, true) => "launch-owned-java-streams",
        (Graph, false) => "run-owned-graph", (Graph, true) => "launch-owned-graph",
        (WorkerActivity, false) if cfg!(feature = "worker-activity-fixture") => "run-owned-worker-activity",
        (WorkerActivity, true) if cfg!(feature = "supervised-worker-activity") => "launch-owned-worker-activity",
        (WorkerActivity, _) => return Err(ArmrError::new(ErrorKind::Unsupported, "enable the matching owned worker Activity feature")),
        (Egl, _) => return Err(ArmrError::new(ErrorKind::Unsupported, "exact EGL fixture requires the separate optional desktop or offscreen adapter; no CPU fallback")),
    })
}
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
            println!("Owned stage classification (no guest execution): armr classify-owned-stage --trusted-private-stage <fresh-staged-dir>\nUnified exact owned headless selection: armr run-owned-stage --trusted-owned-fixture <fresh-staged-dir>");
            #[cfg(feature = "supervised-activity")]
            println!("Unified owned child: armr launch-owned-stage --trusted-owned-fixture <fresh-staged-dir> [timeout-ms]");
            #[cfg(feature = "native-activity-fixture")]
            println!("Owned staged NativeActivity (headless fixture): armr run-owned-activity --trusted-owned-fixture <fresh-staged-dir>");
            #[cfg(feature = "native-activity-fixture")]
            println!("Owned staged asset canary: armr run-owned-assets --trusted-owned-fixture <fresh-staged-dir>");
            #[cfg(feature = "native-activity-fixture")]
            println!("Owned staged two-module canary: armr run-owned-graph --trusted-owned-fixture <fresh-staged-dir>");
            #[cfg(feature = "worker-activity-fixture")]
            println!("Owned staged worker Activity: armr run-owned-worker-activity --trusted-owned-fixture <fresh-staged-dir>");
            #[cfg(feature = "supervised-worker-activity")]
            println!("Supervised worker Activity: armr launch-owned-worker-activity --trusted-owned-fixture <fresh-staged-dir> [timeout-ms]");
            #[cfg(feature = "supervised-activity")]
            println!("Supervised owned activity: armr launch-owned-activity --trusted-owned-fixture <fresh-staged-dir> [timeout-ms]\nSupervised owned assets: armr launch-owned-assets --trusted-owned-fixture <fresh-staged-dir> [timeout-ms]\nSupervised owned graph: armr launch-owned-graph --trusted-owned-fixture <fresh-staged-dir> [timeout-ms]");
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
        (Some("classify-owned-stage"), 3) if args[1] == "--trusted-private-stage" => {
            use armr_native_activity::owned_stage::{classify, OwnedStageKind};
            let kind = classify(path(2)?)?;
            let (kind, checked, launch) = match kind {
                OwnedStageKind::WorkerActivity => {
                    if !cfg!(feature = "worker-activity-fixture") {
                        return Err(ArmrError::new(
                            ErrorKind::Unsupported,
                            "enable worker-activity-fixture for this exact canary",
                        ));
                    }
                    (
                        "worker_activity",
                        "exact_elf_manifest_unused_assets_unverified",
                        "run-owned-worker-activity",
                    )
                }

                OwnedStageKind::Cpu => {
                    ("cpu", "exact_elf_manifest_selection", "run-owned-activity")
                }
                OwnedStageKind::Egl => (
                    "egl",
                    "exact_elf_manifest_selection",
                    "optional_desktop_or_offscreen",
                ),
                OwnedStageKind::Assets => (
                    "assets",
                    "exact_elf_two_assets_manifest_selection",
                    "run-owned-assets",
                ),
                OwnedStageKind::JavaAssets => (
                    "java_assets",
                    "exact_elf_two_assets_manifest_selection",
                    "run-owned-java-assets",
                ),
                OwnedStageKind::JavaStreams => (
                    "java_streams",
                    "exact_elf_two_assets_manifest_selection",
                    "run-owned-java-streams",
                ),
                OwnedStageKind::Graph => (
                    "graph",
                    "exact_two_elf_two_assets_manifest",
                    "run-owned-graph",
                ),
            };
            println!("owned_stage_kind={kind} admission_checked={checked} optional_launch={launch} signer=unverified execution=not_attempted general_apk=unsupported");
        }
        #[cfg(feature = "native-activity-fixture")]
        (Some(command @ ("run-owned-stage" | "launch-owned-stage")), 3 | 4)
            if args[1] == "--trusted-owned-fixture"
                && (command == "launch-owned-stage" || args.len() == 3) =>
        {
            // Classify exact approved bytes without executing; then the selected
            // narrow handler repeats admission checks before any guest entry.
            // No guest/user-provided command name, wildcard or fallback.
            let kind = armr_native_activity::owned_stage::classify(path(2)?)?;
            let target = owned_route(kind, command == "launch-owned-stage")?;
            let mut child_args = args.to_vec();
            child_args[0] = target.into();
            return run(&child_args);
        }
        #[cfg(feature = "native-activity-fixture")]
        (Some("run-owned-java-assets"), 3) if args[1] == "--trusted-owned-fixture" => {
            let receipt =
                armr_native_activity::owned_java_assets::run_staged(path(2)?).map_err(|e| {
                    ArmrError::new(ErrorKind::Protocol, format!("owned Java assets: {e}"))
                })?;
            println!("ARMR_OWNED_STAGED_JAVA_ASSETS PASS files={} bytes={} guest_save={:02x?} provenance_refusals={} refs_after={} signer=unverified general_apk=unsupported", receipt.assets, receipt.bytes, receipt.guest_save, receipt.refused_provenance, receipt.references_after);
        }
        #[cfg(feature = "native-activity-fixture")]
        (Some("run-owned-java-streams"), 3) if args[1] == "--trusted-owned-fixture" => {
            let receipt =
                armr_native_activity::owned_java_streams::run_staged(path(2)?).map_err(|e| {
                    ArmrError::new(ErrorKind::Protocol, format!("owned Java streams: {e}"))
                })?;
            println!("ARMR_OWNED_STAGED_JAVA_STREAMS PASS files={} bytes={} saved={:02x?} provenance_refusals={} refs_after={} signer=unverified general_apk=unsupported", receipt.assets, receipt.bytes, receipt.saved, receipt.refused, receipt.references_after);
        }
        #[cfg(feature = "native-activity-fixture")]
        (Some("run-owned-activity"), 3) if args[1] == "--trusted-owned-fixture" => {
            let receipt = armr_native_activity::owned_cpu::run_staged(path(2)?)
                .map_err(|e| ArmrError::new(ErrorKind::Protocol, format!("owned activity: {e}")))?;
            println!("ARMR_OWNED_STAGED_ACTIVITY PASS posts={} pixels={} handled={} saved={:?} destroyed={} display=cpu_memory_headless signature=unverified general_apk=unsupported", receipt.posts, receipt.pixels, receipt.handled, receipt.saved, receipt.destroyed);
        }
        #[cfg(feature = "native-activity-fixture")]
        (Some("run-owned-assets"), 3) if args[1] == "--trusted-owned-fixture" => {
            let receipt = armr_native_activity::owned_assets::run_staged(path(2)?)
                .map_err(|e| ArmrError::new(ErrorKind::Protocol, format!("owned assets: {e}")))?;
            println!("ARMR_OWNED_STAGED_ASSETS PASS files={} bytes={} guest_save={:02x?} signature=unverified general_apk=unsupported", receipt.assets, receipt.bytes, receipt.guest_save);
        }
        #[cfg(feature = "native-activity-fixture")]
        (Some("run-owned-graph"), 3) if args[1] == "--trusted-owned-fixture" => {
            let receipt = armr_native_activity::owned_graph::run_staged(path(2)?)
                .map_err(|e| ArmrError::new(ErrorKind::Protocol, format!("owned graph: {e}")))?;
            println!("ARMR_OWNED_STAGED_GRAPH PASS libraries={} assets={} asset_bytes={} saved={:02x?} constructors={} jni_on_unload={} finalizers={} cancellation_verified={} signature=unverified general_apk=unsupported", receipt.libraries, receipt.files_read_by_guest, receipt.asset_bytes, receipt.saved, receipt.normal_exit.initializers, receipt.normal_exit.jni_on_unload, receipt.normal_exit.finalizers, receipt.cancellation_verified);
        }
        #[cfg(feature = "worker-activity-fixture")]
        (Some("run-owned-worker-activity"), 3) if args[1] == "--trusted-owned-fixture" => {
            let receipt = armr_native_activity::owned_worker_activity::run_staged(path(2)?)
                .map_err(|e| {
                    ArmrError::new(ErrorKind::Protocol, format!("owned worker activity: {e}"))
                })?;
            println!("ARMR_OWNED_STAGED_WORKER_ACTIVITY PASS {receipt:?} signer=unverified general_apk=unsupported");
        }
        #[cfg(feature = "supervised-activity")]
        (
            Some(
                subcommand @ ("launch-owned-activity"
                | "launch-owned-assets"
                | "launch-owned-graph"
                | "launch-owned-java-assets"
                | "launch-owned-java-streams"
                | "launch-owned-worker-activity"),
            ),
            3 | 4,
        ) if args[1] == "--trusted-owned-fixture"
            && (subcommand != "launch-owned-worker-activity"
                || cfg!(feature = "supervised-worker-activity")) =>
        {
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
                .args([
                    match subcommand {
                        "launch-owned-assets" => "run-owned-assets",
                        "launch-owned-graph" => "run-owned-graph",
                        "launch-owned-java-assets" => "run-owned-java-assets",
                        "launch-owned-java-streams" => "run-owned-java-streams",
                        "launch-owned-worker-activity" => "run-owned-worker-activity",
                        _ => "run-owned-activity",
                    },
                    "--trusted-owned-fixture",
                ])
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
            let kind = match subcommand {
                "launch-owned-assets" => "ASSETS",
                "launch-owned-graph" => "GRAPH",
                "launch-owned-java-assets" => "JAVA_ASSETS",
                "launch-owned-java-streams" => "JAVA_STREAMS",
                "launch-owned-worker-activity" => "WORKER_ACTIVITY",
                _ => "ACTIVITY",
            };
            println!(
                "ARMR_SUPERVISED_OWNED_{kind} PASS worker=direct_child scope=owned_fixture_only"
            );
        }
        (Some("doctor"), 1) => {
            let stage = if cfg!(any(
                feature = "native-fixture",
                feature = "native-activity-fixture"
            )) {
                "owned_fixture_diagnostics"
            } else {
                "inspection_only"
            };
            println!(
                "host.os={} host.arch={} stage={stage}",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            #[cfg(feature = "native-fixture")]
            println!("trusted_synthetic_elf_execution=available");
            #[cfg(feature = "import-apk")]
            println!("local_apk_inspection_staging=available signature_verification=unavailable");
            #[cfg(feature = "native-activity-fixture")]
            println!("trusted_owned_activity_execution=compiled scope=headless_memory_fixture");
            #[cfg(feature = "supervised-activity")]
            println!("owned_worker_supervision=compiled");
            // This remains a diagnostic. It does not run any guest or assert
            // that installed devices/dependencies are operational.
            println!("guest_execution=unavailable scope=general_apk\nrendering=unverified scope=physical_device\naudio=unavailable\ngoogle_services=unsupported");
        }
        (Some("inspect"), 2) => {
            let i = inspect(path(1)?, InspectionLimits::default())?;
            println!("archive={:?} entries={} advertised_unpacked_bytes={} manifest={} dex={} abis={:?} nested_apks={} signature=unverified execution=not_attempted",i.kind,i.entries,i.advertised_unpacked_bytes,i.has_manifest,i.has_dex,i.abis,i.nested_apks.len());
        }
        (Some("inspect-compat"), 2) => {
            let info = armr_package::inspect_compat(path(1)?)?;
            println!("legacy_compat_rules={} exact={} wildcard={} nontrailing_wildcard={} repeated_selectors={} activation=unsupported values=not_replayed runtime_api_coverage=unverified",info.rules,info.exact,info.wildcard,info.nontrailing_wildcard,info.repeated_selectors);
        }
        (Some("profile"), 2) => {
            let p = load_profile(path(1)?)?;
            println!("id={:?} name={:?} driver={:?} package={:?} profile_version={:?} timeout_s={} extra_fields={} execution=not_attempted",p.id,p.name,p.driver,p.package_name,p.package_version,p.render_timeout,p.additional.len());
        }
        (Some("profile-copy-edit"), 5) => {
            let text = |i: usize| {
                args.get(i).and_then(|v| v.to_str()).ok_or_else(|| {
                    ArmrError::new(
                        ErrorKind::InvalidInput,
                        "profile edit requires UTF-8 field/value",
                    )
                })
            };
            let profile = armr_package::copy_edit_profile(path(1)?, path(2)?, text(3)?, text(4)?)?;
            println!("profile_copy_created id={:?} name={:?} timeout_s={} host_inflate={} original_unchanged=true execution=not_attempted",profile.id,profile.name,profile.render_timeout,profile.host_inflate);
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
