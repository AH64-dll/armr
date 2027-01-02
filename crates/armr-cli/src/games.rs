//! `armr list`, `import`, `run`, `stop` and `remove`.
use armr_games::{Library, Result, Status};
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

pub const HELP: &str = "\
ARMR runs Android games on this computer. You need your own copy of a game.

  armr list                             games and their state
  armr prepare-native --trusted-local-apk APK NEW_LIBRARY [--presentation worker|owner|guest_owner]
                                        stage an eligible app in a new library; no launch (import-apk builds)
  armr prepare-managed --trusted-owned-apk APK NEW_LIBRARY
                                        stage a bounded headless Java app; no launch
  armr prepare-managed --trusted-owned-mixed-apk APK NEW_LIBRARY
                                        stage an owned mixed Java/ARM64 app; no launch
  armr import <game> <package> [--force]
                                        stage an .apk, .xapk or .apks file
  armr run <game> [--wait] [options]    start a game; --wait stays attached
  armr run <managed-profile> --trusted-owned-apk [--int-extra KEY VALUE]
                                        run an owned pilot Activity in this console; --show-view or --capture-view NEW.bmp for supported software content
  armr run <profile> --trusted-owned-mixed-apk [--wait]
                                        run a bounded same-APK app-owned mixed Activity graph (1-4 DEX); not a general Android runtime
  armr stop <game>                      end a running game
  armr remove <game> [--saves]          delete the game files (and saves)";

/// Reports files in the configured installation; no guest, plugin or device
/// is opened. This is distinct from the CLI's optional fixture features.
pub fn describe_installation() {
    let Ok(library) = Library::find() else {
        println!("profile_library=not_found hint=run_in_checkout_or_set_ARMR_HOME");
        println!("profile_host=not_checked audio_helper=not_checked device=untested");
        return;
    };
    match library.ids() {
        Ok(ids) => println!("profile_library=found profiles={}", ids.len()),
        Err(_) => {
            println!("profile_library=not_readable hint=check_ARMR_HOME");
        }
    }
    let build = library.build_folder();
    let host = build.join(format!("ArmrCtrEntryProbe{}", std::env::consts::EXE_SUFFIX));
    println!(
        "profile_host={} scope=generic_profile_host execution=not_attempted",
        if host.is_file() {
            "file_present"
        } else {
            "file_missing"
        }
    );
    // The loader resolves an explicit relative override in the guest host's
    // working directory, not necessarily the invoking CLI's directory.
    let audio = if std::env::var_os("ARMR_AUDIO")
        .is_some_and(|v| v.as_encoded_bytes().first() == Some(&b'0'))
    {
        "disabled"
    } else if std::env::var_os("ARMR_AUDIO_HOST_LIBRARY").is_some_and(|v| !v.is_empty()) {
        "override_set"
    } else if build
        .join(if cfg!(windows) {
            "armr_audio_host.dll"
        } else {
            "libarmr_audio_host.so"
        })
        .is_file()
    {
        "file_present"
    } else {
        "file_missing"
    };
    println!("audio_helper={audio} device=untested");
}

/// Runs a game command; None when `args` is not one.
pub fn run(args: &[OsString]) -> Option<ExitCode> {
    let command = args.first()?.to_str()?;
    let result = match command {
        #[cfg(feature = "import-apk")]
        "prepare-native" => super::routes::prepare::prepare(&args[1..]).map(|_| ExitCode::SUCCESS),
        #[cfg(feature = "import-apk")]
        "prepare-managed" => {
            super::routes::prepare::prepare_managed(&args[1..]).map(|_| ExitCode::SUCCESS)
        }
        "list" => list(&args[1..]),
        "import" => import(&args[1..]),
        "run" => start(&args[1..]),
        "stop" => stop(&args[1..]),
        "remove" => remove(&args[1..]),
        _ => return None,
    };
    Some(result.unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::FAILURE
    }))
}

fn usage<T>(text: &str) -> Result<T> {
    Err(format!("Usage: armr {text}"))
}
/// Splits off `flag`; every other argument that starts with `-` is an error.
fn flag<'a>(args: &'a [OsString], name: &str, text: &str) -> Result<(Vec<&'a OsString>, bool)> {
    let (flags, rest): (Vec<_>, Vec<_>) = args
        .iter()
        .partition(|a| a.to_string_lossy().starts_with('-'));
    if flags.iter().any(|f| *f != name) {
        return usage(text);
    }
    Ok((rest, !flags.is_empty()))
}
fn text(argument: &OsString) -> Result<&str> {
    argument
        .to_str()
        .ok_or_else(|| "Game names are plain text".into())
}

fn list(args: &[OsString]) -> Result<ExitCode> {
    if !args.is_empty() {
        return usage("list");
    }
    let library = Library::find()?;
    let mut status_failed = false;
    for id in library.ids()? {
        match library.profile(&id) {
            Ok(profile) => {
                let state = match armr_games::status(&library, &profile) {
                    Ok(Status::NotImported) => "not imported".into(),
                    Ok(Status::Stopped) => "ready".into(),
                    Ok(Status::InUse) => "in use (other launcher)".into(),
                    Ok(Status::Running(process)) => format!("running ({process})"),
                    Err(error) => {
                        // A damaged game record must not hide other games.
                        println!("{id:<14} unavailable: {error}");
                        status_failed = true;
                        continue;
                    }
                };
                println!(
                    "{id:<14} {state:<16} {} - {}",
                    profile.name, profile.description
                );
            }
            Err(error) => {
                println!("{id:<14} unavailable: {error}");
                status_failed = true;
            }
        }
    }
    Ok(if status_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
fn import(args: &[OsString]) -> Result<ExitCode> {
    // Handshake for the compatibility PowerShell frontend. This command must
    // not discover a library, open game files or need any user configuration.
    if args.len() == 1 && args[0] == "--capabilities" {
        println!("armr-import/1 transactional session-lease");
        return Ok(ExitCode::SUCCESS);
    }
    const USAGE: &str = "import <game> <package> [--force]";
    let (rest, force) = flag(args, "--force", USAGE)?;
    let [id, package] = rest[..] else {
        return usage(USAGE);
    };
    armr_games::import(&Library::find()?, text(id)?, Path::new(package), force)?;
    Ok(ExitCode::SUCCESS)
}
#[cfg(feature = "import-apk")]
#[path = "managed_window.rs"]
mod managed_window;
fn start(args: &[OsString]) -> Result<ExitCode> {
    let Some((id, options)) = args.split_first() else {
        return usage("run <game> [--wait] [options]");
    };
    let mixed = options.iter().any(|s| s == "--trusted-owned-mixed-apk");
    #[cfg(not(feature = "owned-mixed-activity"))]
    {
        if mixed {
            return Err("This CLI was built without owned mixed APK support; enable the owned-mixed-activity feature".into());
        }
    }
    let library = Library::find()?;
    #[cfg(feature = "owned-mixed-activity")]
    {
        if mixed {
            let mut trusted = false;
            let mut wait = false;
            for option in options {
                match option.to_str() {
                    Some("--trusted-owned-mixed-apk") if !trusted => trusted = true,
                    Some("--wait") if !wait => wait = true,
                    _ => return usage("run <profile> --trusted-owned-mixed-apk [--wait]"),
                }
            }
            if !trusted {
                return Err("Owned mixed apps require --trusted-owned-mixed-apk".into());
            }
            let _ = wait;
            let observed = armr_games::with_owned_mixed(&library, text(id)?, |activity| {
                armr_native_activity::run_owned_mixed_activity(activity).map_err(|e| e.to_string())
            })?;
            if observed.run.steps == 0 {
                return Err("No managed guest instructions were observed".into());
            }
            for (tag, message) in &observed.run.logs {
                println!("guest_log tag={tag:?} message={message:?}");
            }
            println!(
                "ARMR_OWNED_MIXED_RUN observed package={:?} logical={:?} steps={} finished={} native_calls={} load_requests_ok={} sessions_opened={} guest_logs={} native_roots={} instance_jni_calls={}",
                observed.manifest_package,
                observed.logical_name,
                observed.run.steps,
                observed.run.finished,
                observed.native_calls,
                observed.load_requests_ok,
                observed.sessions_opened,
                observed.run.logs.len(),
                observed.native_roots,
                observed.instance_jni_calls
            );
            return Ok(ExitCode::SUCCESS);
        }
    }
    if options.iter().any(|s| s == "--trusted-owned-apk") {
        #[cfg(not(feature = "import-apk"))]
        {
            return Err("This CLI was built without managed APK support".into());
        }
        #[cfg(feature = "import-apk")]
        {
            let mut trusted = false;
            let mut wait = false;
            let mut frame: Option<&Path> = None;
            let mut show = false;
            let mut interactive = false;
            let mut extra_args = Vec::new();
            use armr_dex::UserInput;
            let mut events = Vec::new();
            let mut at = 0;
            while at < options.len() {
                match options[at].to_str() {
                    Some("--trusted-owned-apk") if !trusted => {trusted=true;at+=1;}
                    Some("--wait") if !wait => {wait=true;at+=1;}
                    Some("--interact") if !interactive => {interactive=true;at+=1;}
                    Some("--show-view") if !show => {show=true;at+=1;}
                    Some("--capture-view") if frame.is_none() && at+1<options.len() => { frame=Some(Path::new(&options[at+1])); at+=2; }
                    Some("--tap") if options.len()-at>=3 && events.len()<128 => {
                        let n=|i:usize| options[i].to_str().and_then(|v|v.parse::<i32>().ok()).ok_or("Tap coordinates must be integers");
                        events.push(UserInput::Tap(n(at+1)?,n(at+2)?));at+=3;
                    }
                    Some("--type-text") if options.len()-at>=2 => {
                        let text=options[at+1].to_str().ok_or("Expected printable ASCII")?;
                        if text.len()+events.len()>128 || !text.bytes().all(|c|(32..127).contains(&c)){return Err("Rehearsal supports at most 128 printable ASCII keys or taps".into());}
                        events.extend(text.bytes().map(UserInput::Key));at+=2;
                    }
                    Some("--backspace") if events.len()<128=>{events.push(UserInput::Key(8));at+=1;}
                    Some("--int-extra" | "--next-int-extra") if options.len()-at>=3 => {extra_args.extend_from_slice(&options[at..at+3]);at+=3;}
                    Some("--relaunch-single-top") => {extra_args.push(options[at].clone());at+=1;}
                    _=>return usage("run <managed-profile> --trusted-owned-apk [--wait] [--int-extra KEY VALUE] [--tap X Y] [--type-text ASCII] [--backspace]"),
                }
            }
            if !trusted {
                return Err("Managed apps require --trusted-owned-apk".into());
            }
            if interactive && (show || frame.is_some()) {
                return Err("--interact owns its live window; do not also request static capture or preview".into());
            }
            let launch = super::parse_managed_launch(&extra_args).map_err(|e| e.to_string())?;
            if launch.next.is_some()
                && (interactive || show || frame.is_some() || !events.is_empty())
            {
                return Err("explicit same-top relaunch is a headless owned-Activity rehearsal; no window, capture or input events".into());
            }
            let result = armr_games::with_owned_managed(&library, text(id)?, |program| {
                if let Some(next) = launch.next.as_deref() {
                    armr_dex::run_program_with_single_top_relaunch(program, &launch.initial, next)
                        .map_err(|e| e.to_string())
                } else if interactive {
                    let mut window =
                        managed_window::Window::new(&events).map_err(|e| e.to_string())?;
                    let observed = armr_dex::run_program_with_window_events(
                        program,
                        &launch.initial,
                        |surface| window.next(surface),
                    )
                    .map_err(|e| e.to_string())?;
                    window.finish().map_err(|e| e.to_string())?;
                    Ok(observed)
                } else {
                    armr_dex::run_program_with_inputs(program, &launch.initial, &events)
                        .map_err(|e| e.to_string())
                }
            })?;
            super::print_managed(&result);
            if let Some(path) = frame {
                use std::{fs::OpenOptions, io::Write};
                let surface = result
                    .surface
                    .as_ref()
                    .ok_or_else(|| "The guest left no attached View to capture".to_string())?;
                let pixels = surface
                    .encode_bmp(armr_dex::VIEW_WIDTH, armr_dex::VIEW_HEIGHT)
                    .map_err(|e| e.to_string())?;
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let mut file = options
                    .open(path)
                    .map_err(|e| format!("Cannot create new capture: {e}"))?;
                file.write_all(&pixels)
                    .and_then(|()| file.flush())
                    .map_err(|e| format!("Cannot finish capture: {e}"))?;
                println!("managed_view=software_content width=640 height=360 capture={path:?}");
            }
            if show {
                let surface = result
                    .surface
                    .as_ref()
                    .ok_or_else(|| "The guest left no attached View to display".to_string())?;
                let frame = surface
                    .pixels(armr_dex::VIEW_WIDTH, armr_dex::VIEW_HEIGHT)
                    .map_err(|e| e.to_string())?;
                let viewer = std::env::current_exe()
                    .map_err(|e| e.to_string())?
                    .with_file_name(format!("armr-viewer{}", std::env::consts::EXE_SUFFIX));
                use std::{io::Write, process::Stdio};
                let mut child = std::process::Command::new(viewer)
                    .arg("--surface-rgb24")
                    .stdin(Stdio::piped())
                    .spawn()
                    .map_err(|e| format!("Cannot start the packaged managed presenter: {e}"))?;
                let sent = child
                    .stdin
                    .take()
                    .ok_or("Presenter input unavailable")?
                    .write_all(&frame);
                let rc = child
                    .wait()
                    .map_err(|e| format!("Managed View presenter could not finish: {e}"))?;
                sent.map_err(|e| {
                    format!("Cannot deliver the managed frame to its presenter: {e}")
                })?;
                if !rc.success() {
                    return Err(format!("Managed View presenter exited with {rc}"));
                }
            }
            return Ok(ExitCode::SUCCESS);
        }
    }
    let wait = options.iter().any(|option| option == "--wait");
    let options = options
        .iter()
        .filter(|option| *option != "--wait")
        .map(|option| text(option).map(String::from))
        .collect::<Result<Vec<_>>>()?;
    #[cfg(windows)]
    if !wait {
        armr_platform::prepare_detached_cli_pipes()
            .map_err(|e| format!("Cannot detach from caller's standard I/O pipes: {e}"))?;
    }
    let code = armr_games::run(&library, text(id)?, wait, &options)?;
    Ok(match code {
        None | Some(0) => ExitCode::SUCCESS,
        Some(code) => ExitCode::from(u8::try_from(code).unwrap_or(1).max(1)),
    })
}

fn stop(args: &[OsString]) -> Result<ExitCode> {
    let [id] = args else {
        return usage("stop <game>");
    };
    armr_games::stop(&Library::find()?, text(id)?)?;
    Ok(ExitCode::SUCCESS)
}
fn remove(args: &[OsString]) -> Result<ExitCode> {
    const USAGE: &str = "remove <game> [--saves]";
    let (rest, saves) = flag(args, "--saves", USAGE)?;
    let [id] = rest[..] else {
        return usage(USAGE);
    };
    armr_games::remove(&Library::find()?, text(id)?, saves)?;
    Ok(ExitCode::SUCCESS)
}
