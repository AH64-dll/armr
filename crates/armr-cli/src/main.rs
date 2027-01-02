#![forbid(unsafe_code)]
mod games;
#[cfg(feature = "native-fixture")]
mod native_fixture;
#[cfg(feature = "import-apk")]
mod routes;
use armr_package::{inspect_apk_preflight, load_profile, InspectionLimits};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{ffi::OsStr, path::Path, process::ExitCode};

const HELP:&str="Inspection and diagnostics:\n  armr doctor\n  armr inspect <local-apk-or-zip>\n  armr profile <profile-path>\n  armr inspect-compat <legacy.compat>\n  armr list-profiles <games-directory>\n  armr profile-copy-edit <source.profile> <new.profile> <name|desc|render_timeout|host_inflate> <value>";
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
#[cfg(feature = "import-apk")]
fn parse_launch_extras(tail: &[std::ffi::OsString]) -> Result<Vec<(String, i32)>> {
    if tail.len() % 3 != 0 || tail.len() > 48 {
        return Err(ArmrError::new(
            ErrorKind::InvalidInput,
            "Use --int-extra KEY SIGNED_I32, up to sixteen keys",
        ));
    }
    let mut extras = Vec::new();
    for part in tail.chunks_exact(3) {
        if part[0] != "--int-extra" {
            return Err(ArmrError::new(
                ErrorKind::InvalidInput,
                "expected --int-extra",
            ));
        }
        let key = part[1]
            .to_str()
            .ok_or_else(|| ArmrError::new(ErrorKind::InvalidInput, "launch key must be UTF-8"))?;
        let value = part[2]
            .to_str()
            .and_then(|v| v.parse::<i32>().ok())
            .ok_or_else(|| {
                ArmrError::new(
                    ErrorKind::InvalidInput,
                    "launch value must be a signed 32-bit integer",
                )
            })?;
        extras.push((key.to_owned(), value));
    }
    Ok(extras)
}
#[cfg(feature = "import-apk")]
struct ManagedLaunchArgs {
    initial: Vec<(String, i32)>,
    next: Option<Vec<(String, i32)>>,
}
#[cfg(feature = "import-apk")]
fn parse_managed_launch(tail: &[std::ffi::OsString]) -> Result<ManagedLaunchArgs> {
    let mut initial = Vec::new();
    let mut next = Vec::new();
    let mut relaunch = false;
    let mut at = 0;
    while at < tail.len() {
        match tail[at].to_str() {
            Some("--relaunch-single-top") if !relaunch => { relaunch=true; at+=1; }
            Some("--int-extra") if tail.len()-at>=3 => { initial.extend_from_slice(&tail[at..at+3]); at+=3; }
            Some("--next-int-extra") if tail.len()-at>=3 => { next.push("--int-extra".into()); next.extend_from_slice(&tail[at+1..at+3]); at+=3; }
            _ => return Err(ArmrError::new(ErrorKind::InvalidInput,"expected --int-extra KEY VALUE or explicit --relaunch-single-top [--next-int-extra KEY VALUE]")),
        }
    }
    if !relaunch && !next.is_empty() {
        return Err(ArmrError::new(
            ErrorKind::InvalidInput,
            "--next-int-extra requires --relaunch-single-top",
        ));
    }
    Ok(ManagedLaunchArgs {
        initial: parse_launch_extras(&initial)?,
        next: if relaunch {
            Some(parse_launch_extras(&next)?)
        } else {
            None
        },
    })
}
#[cfg(feature = "import-apk")]
fn print_managed(observed: &armr_dex::ManagedRun) {
    for (tag, message) in &observed.logs {
        println!("android_log_info tag={tag:?} message={message:?}");
    }
    if observed.intent_redeliveries > 0 {
        println!(
            "ARMR_OWNED_TOP_INTENT_REUSE delivered={} scope=explicit_local_same_instance",
            observed.intent_redeliveries
        );
    }
    println!(
        "managed_class={:?} dex_instructions={} phase={} display={} backend=rust_bounded_pilot",
        observed.class,
        observed.steps,
        if observed.finished {
            "destroyed_after_finish"
        } else {
            "resumed"
        },
        if observed.surface.is_some() {
            "software_content_available"
        } else {
            "none"
        }
    );
}

fn run(args: &[std::ffi::OsString]) -> Result<()> {
    let path = |i: usize| {
        args.get(i)
            .map(Path::new)
            .ok_or_else(|| ArmrError::new(ErrorKind::InvalidInput, "missing path"))
    };
    match (args.first().and_then(|x| x.to_str()), args.len()) {
        (None, 0) | (Some("--help" | "help" | "-h"), 1) => {
            println!("{}\n\n{HELP}", games::HELP);
            #[cfg(feature = "import-apk")]
            println!(
                "Offline compatibility triage (no launch): armr inspect-routes <local-apk> [--imports]\nOptional staging: armr stage-apk --authorized-local-apk <apk> <new-directory>\nOptional manifest inspection: armr manifest-apk <local-apk>\nRead-only source DEX admission: armr inspect-dex-admission <local-apk>\nHeadless managed pilot: armr run-owned-dex --trusted-owned-apk <apk> [--int-extra KEY VALUE] [--relaunch-single-top --next-int-extra KEY VALUE]"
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
        (Some("run-owned-dex"), n) if n >= 3 && args[1] == "--trusted-owned-apk" => {
            let launch = parse_managed_launch(&args[3..])?;
            let observed = if let Some(next) = launch.next.as_deref() {
                armr_dex::run_program_with_single_top_relaunch(
                    armr_package::owned_managed_activity(path(2)?)?,
                    &launch.initial,
                    next,
                )?
            } else {
                armr_dex::run_owned_with_extras(path(2)?, &launch.initial)?
            };
            print_managed(&observed);
        }
        #[cfg(feature = "import-apk")]
        (Some("stage-apk"), 4) if args[1] == "--authorized-local-apk" => {
            let r = armr_package::stage_apk(path(2)?, path(3)?, InspectionLimits::default())?;
            println!("staged_crc_verified={} skipped_foreign={} signature=unverified execution=not_attempted",r.files_written,r.skipped_foreign);
        }
        #[cfg(feature = "import-apk")]
        (Some("manifest-apk"), 2) => {
            let m = armr_package::manifest_from_apk(path(1)?, InspectionLimits::default())?;
            for (field, reference, resolved) in [
                (
                    "version_name",
                    m.version_name_resource,
                    m.version_name.is_some(),
                ),
                ("min_sdk", m.min_sdk_resource, m.min_sdk.is_some()),
                ("target_sdk", m.target_sdk_resource, m.target_sdk.is_some()),
                (
                    "application_enabled",
                    m.application_enabled_resource,
                    m.application_enabled.is_some(),
                ),
            ] {
                if let Some(reference) = reference {
                    let kind = match reference {
                        armr_package::MetadataReference::Static(_) => "static",
                        armr_package::MetadataReference::Dynamic(_) => "dynamic",
                    };
                    println!(
                        "{field}_resource={:#010x} kind={kind} resolution={}",
                        reference.id(),
                        if resolved {
                            "base-invariant"
                        } else {
                            "unavailable"
                        }
                    );
                }
            }
            println!("package={:?} version_code={:?} version_name={:?} min_sdk={:?} target_sdk={:?} has_code={} application_enabled={:?} native_activities={:?} signature=unverified execution=not_attempted",m.package,m.version_code,m.version_name,m.min_sdk,m.target_sdk,m.has_code,m.application_enabled,m.native_activities);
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
            let diagnostics = if cfg!(any(
                feature = "native-fixture",
                feature = "native-activity-fixture"
            )) {
                "owned_fixture_diagnostics"
            } else {
                "inspection"
            };
            println!(
                "host.os={} host.arch={} diagnostics={diagnostics}",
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
            games::describe_installation();
            println!("guest_execution=unavailable scope=general_apk");
            println!("rendering=unverified scope=physical_device");
            println!("google_services=unsupported scope=online_provider offline_availability=SERVICE_MISSING");
        }
        (Some("inspect"), 2) => {
            let p = inspect_apk_preflight(path(1)?, InspectionLimits::default())?;
            let i = &p.archive;
            println!("archive={:?} entries={} advertised_unpacked_bytes={} manifest={} dex={} abis={:?} nested_apks={} signature=unverified execution=not_attempted",i.kind,i.entries,i.advertised_unpacked_bytes,i.has_manifest,i.has_dex,i.abis,i.nested_apks.len());
            println!("code_kind={} prerequisite={} manifest_metadata={} manifest_has_code={:?} dex_header={} dex_checked={}/{} bytecode=not_verified activity_execution=not_attempted",
                p.code.label(), p.code.prerequisite(), p.manifest_metadata.label(), p.manifest_has_code,
                p.dex_header.label(), p.dex_checked, p.dex_entries);
            if let Some(route) = &p.native_activity {
                println!("native_activity=candidate package={:?} root_library={:?} entry={:?} native_loader_verification=pending", route.package, route.root_library, route.entry);
            } else if let Some(reason) = &p.native_activity_refusal {
                println!("native_activity=unavailable reason={reason}");
            }
            for note in &p.notes {
                println!("Note: {note}");
            }
        }
        #[cfg(feature = "import-apk")]
        (Some("inspect-dex-admission"), 2) => {
            println!("ARMR_DEX_ADMISSION_REPORT version=1 scope=read_only_source_index execution=not_attempted extraction=none");
            for line in armr_package::inspect_dex_admission(path(1)?)? {
                println!("{line}");
            }
        }
        #[cfg(feature = "import-apk")]
        (Some("inspect-routes"), 2) => routes::inspect(path(1)?, false)?,
        #[cfg(feature = "import-apk")]
        (Some("inspect-routes"), 3) if args[2] == "--imports" => routes::inspect(path(1)?, true)?,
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
    if let Some(code) = games::run(&args) {
        return code;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
