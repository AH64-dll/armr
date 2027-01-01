//! Native GUI uses the same Rust profile/discovery/launch planner as armr CLI.
//! The GUI uses the same owned Rust launcher as CLI instead of a second pipe/process implementation.
use super::guarded;
use armr_games::{prepare_launch, split_arguments, status, GuiSession, Library, Profile, Status};
use armr_package::GameDriver;
use std::{
    ffi::{c_char, c_int, c_void, CStr, OsString},
    path::Path,
};

#[repr(C)]
struct Text {
    data: *const c_char,
    len: usize,
}
impl From<&str> for Text {
    fn from(s: &str) -> Self {
        Self {
            data: s.as_ptr().cast(),
            len: s.len(),
        }
    }
}
#[repr(C)]
struct Card {
    id: Text,
    name: Text,
    description: Text,
    driver: Text,
    exe: Text,
    root_lib: Text,
    timeout: u64,
    staged: u32,
}
#[repr(C)]
struct Launch {
    exe: Text,
    cwd: Text,
    data_dir: Text,
    windows_args: Text,
}
type ReceiveText = unsafe extern "C" fn(*mut c_void, Text) -> c_int;
type ReceiveCard = unsafe extern "C" fn(*mut c_void, *const Card) -> c_int;
type ReceiveLaunch = unsafe extern "C" fn(*mut c_void, *const Launch) -> c_int;

#[no_mangle]
unsafe extern "C" fn armr_gui_read_library_v1(
    root: Option<ReceiveText>,
    card: Option<ReceiveCard>,
    diagnostic: Option<ReceiveText>,
    out: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: the native caller supplies synchronous callbacks, live output
    // context and the error buffer. All view slices live until callback returns.
    unsafe {
        guarded(error, capacity, || {
            if out.is_null() {
                return Err("missing GUI library destination".into());
            }
            let root = root.ok_or("missing GUI root receiver")?;
            let card = card.ok_or("missing GUI profile receiver")?;
            let diagnostic = diagnostic.ok_or("missing GUI diagnostic receiver")?;
            let library = Library::find()?;
            let path = library.root().to_str().ok_or("library root is not UTF-8")?;
            if root(out, path.into()) == 0 {
                return Err("could not copy library root".into());
            }
            for id in library.ids()? {
                let p = match Profile::load(library.root(), &id) {
                    Ok(p) => p,
                    Err(error) => {
                        let why = format!("{id}: {error}");
                        if diagnostic(out, why.as_str().into()) == 0 {
                            return Err("could not copy profile diagnostic".into());
                        }
                        continue;
                    }
                };
                let driver = if p.arguments.is_some() {
                    ""
                } else {
                    match p.driver {
                        GameDriver::Pvz => "pvz",
                        GameDriver::Unity => "unity",
                        GameDriver::ManagedPilot => "managed_pilot",
                        GameDriver::ManagedMixedPilot => "managed_mixed_pilot",
                        GameDriver::NativeActivity => "native_activity",
                    }
                };
                let view = Card {
                    id: p.id.as_str().into(),
                    name: p.name.as_str().into(),
                    description: p.description.as_str().into(),
                    driver: driver.into(),
                    exe: p
                        .program
                        .as_deref()
                        .unwrap_or("ArmrCtrEntryProbe.exe")
                        .into(),
                    root_lib: p.root_library.as_str().into(),
                    timeout: p.timeout,
                    staged: u32::from(p.imported()),
                };
                if card(out, &view) == 0 {
                    return Err("could not copy profile".into());
                }
            }
            Ok(())
        })
    }
}

unsafe fn input<'a>(text: *const c_char) -> Result<&'a str, String> {
    if text.is_null() {
        return Err("missing GUI launch input".into());
    }
    // SAFETY: caller supplies live terminated UTF-8 throughout the ABI call.
    unsafe { CStr::from_ptr(text) }
        .to_str()
        .map_err(|_| "invalid GUI UTF-8".into())
}

fn gui_options(
    p: &Profile,
    timeout: &str,
    extra: &str,
) -> Result<(Option<u64>, Vec<OsString>), String> {
    if p.arguments.is_some() {
        // Dedicated profile template is authoritative.
        return Ok((None, Vec::new()));
    }
    let timeout = if timeout.is_empty() {
        None
    } else {
        Some(
            timeout
                .parse::<u64>()
                .map_err(|_| "invalid render timeout")?,
        )
    };
    let options = split_arguments(extra)?
        .into_iter()
        .map(OsString::from)
        .collect();
    Ok((timeout, options))
}

/// Serialize argv for Windows' CRT parser. Quote every argument, double
/// trailing backslashes, and escape quotes including preceding backslashes.
/// There is no shell and no second expansion of literal path text.
fn windows_command(args: &[OsString]) -> Result<String, String> {
    let mut cmd = String::new();
    for arg in args {
        let arg = arg.to_str().ok_or("GUI launch argument is not UTF-8")?;
        if !cmd.is_empty() {
            cmd.push(' ');
        }
        cmd.push('"');
        let mut slashes = 0;
        for c in arg.chars() {
            if c == '\\' {
                slashes += 1;
                continue;
            }
            if c == '"' {
                cmd.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
            } else {
                cmd.extend(std::iter::repeat_n('\\', slashes));
            }
            slashes = 0;
            cmd.push(c);
        }
        cmd.extend(std::iter::repeat_n('\\', slashes * 2));
        cmd.push('"');
    }
    Ok(cmd)
}

#[no_mangle]
unsafe extern "C" fn armr_gui_prepare_launch_v1(
    root: *const c_char,
    id: *const c_char,
    timeout: *const c_char,
    extra: *const c_char,
    receive: Option<ReceiveLaunch>,
    out: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: all inputs/outputs live during this synchronous native call.
    unsafe {
        guarded(error, capacity, || {
            if out.is_null() {
                return Err("missing GUI launch destination".into());
            }
            let receive = receive.ok_or("missing GUI launch receiver")?;
            let library = Library::at(
                std::path::absolute(Path::new(input(root)?)).map_err(|e| e.to_string())?,
            );
            let p = library.profile(input(id)?)?;
            match status(&library, &p)? {
                Status::NotImported => return Err("game is not imported".into()),
                Status::Running(_) | Status::InUse => return Err("game is already in use".into()),
                Status::Stopped => {}
            }
            let (timeout, options) = gui_options(&p, input(timeout)?, input(extra)?)?;
            let spec = prepare_launch(&library, &p, timeout, &options)?;
            let windows_args = windows_command(&spec.arguments)?;
            let view = Launch {
                exe: spec
                    .executable
                    .to_str()
                    .ok_or("host path is not UTF-8")?
                    .into(),
                cwd: library
                    .root()
                    .to_str()
                    .ok_or("library root is not UTF-8")?
                    .into(),
                data_dir: p.data.to_str().ok_or("data path is not UTF-8")?.into(),
                windows_args: windows_args.as_str().into(),
            };
            if receive(out, &view) == 0 {
                return Err("could not copy GUI launch plan".into());
            }
            Ok(())
        })
    }
}

type ReceiveLog = unsafe extern "C" fn(*mut c_void, Text, c_int) -> c_int;

#[no_mangle]
unsafe extern "C" fn armr_gui_start_session_v1(
    root: *const c_char,
    id: *const c_char,
    timeout: *const c_char,
    extra: *const c_char,
    out: *mut *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: caller owns a writable destination and terminated input bytes.
    unsafe {
        guarded(error, capacity, || {
            if out.is_null() {
                return Err("missing session destination".into());
            }
            if !(*out).is_null() {
                return Err("GUI session destination already owns a child".into());
            }
            let library = Library::at(
                std::path::absolute(Path::new(input(root)?)).map_err(|e| e.to_string())?,
            );
            let id = input(id)?;
            let p = library.profile(id)?;
            let (timeout, options) = gui_options(&p, input(timeout)?, input(extra)?)?;
            // The start operation reloads/validates the profile and takes the
            // same control lock as CLI run; a stale preview cannot launch a
            // conflicting process.
            let session = GuiSession::start(&library, id, timeout, &options)?;
            *out = Box::into_raw(Box::new(session)).cast();
            Ok(())
        })
    }
}

#[no_mangle]
unsafe extern "C" fn armr_gui_poll_session_v1(
    session: *mut c_void,
    receive: Option<ReceiveLog>,
    out: *mut c_void,
    running: *mut c_int,
    exit_code: *mut c_int,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: caller retains this exclusively owned session on the GUI
    // thread; the log callback is synchronous and cannot retain slices.
    unsafe {
        guarded(error, capacity, || {
            if session.is_null() || out.is_null() || running.is_null() || exit_code.is_null() {
                return Err("missing session poll destination".into());
            }
            let receive = receive.ok_or("missing session log receiver")?;
            let owned = &mut *session.cast::<GuiSession>();
            let result = owned.poll()?;
            *running = c_int::from(result.running);
            *exit_code = result.exit_code.unwrap_or(0);
            for line in &result.lines {
                if receive(out, line.text.as_str().into(), c_int::from(line.error)) == 0 {
                    return Err("could not copy session log".into());
                }
            }
            Ok(())
        })
    }
}

#[no_mangle]
unsafe extern "C" fn armr_gui_stop_session_v1(
    session: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: caller keeps its exclusively owned session live.
    unsafe {
        guarded(error, capacity, || {
            if session.is_null() {
                return Err("missing GUI session".into());
            }
            let owned = &mut *session.cast::<GuiSession>();
            owned.stop()
        })
    }
}

#[no_mangle]
unsafe extern "C" fn armr_gui_destroy_session_v1(session: *mut c_void) {
    if session.is_null() {
        return;
    }
    // SAFETY: consumes the exact once-issued pointer, never an arbitrary PID.
    // GuiSession Drop has a bounded close budget and cannot unwind across C.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        drop(Box::from_raw(session.cast::<GuiSession>()))
    }));
}
