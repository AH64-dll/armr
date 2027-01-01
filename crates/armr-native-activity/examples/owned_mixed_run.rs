//! Explicit opt-in developer runner for one supported same-APK, single-library
//! mixed Activity declaring 1..=8 same-owner static `(I)I` native methods. This is
//! not a general Android framework or arbitrary System.loadLibrary runtime.
use std::env;
use std::path::PathBuf;
use std::process;

use armr_native_activity::run_owned_mixed_activity;
use armr_types::{ArmrError, ErrorKind};

fn invalid(message: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, message)
}

fn run() -> armr_types::Result<()> {
    let usage = "usage: owned_mixed_run --trusted-owned-apk APK [OPTIONAL_LOGICAL_LIBRARY]";
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--trusted-owned-apk")) {
        return Err(invalid(usage));
    }
    let apk = PathBuf::from(args.next().ok_or_else(|| invalid(usage))?);
    let requested_logical = match args.next() {
        None => None,
        Some(value) => Some(
            value
                .into_string()
                .map_err(|_| invalid("requested logical library name must be UTF-8"))?,
        ),
    };
    if args.next().is_some() {
        return Err(invalid(usage));
    }
    if requested_logical.as_deref() == Some("") {
        return Err(invalid("requested logical library name must not be empty"));
    }

    let activity = match requested_logical.as_deref() {
        Some(logical) => armr_package::owned_mixed_activity_for_package(&apk, None, logical)?,
        None => armr_package::owned_mixed_activity_auto_for_package(&apk, None)?,
    };
    if let Some(requested) = requested_logical.as_deref() {
        if activity.logical_name.as_str() != requested {
            return Err(invalid(format!(
                "admitted logical library {:?} differs from requested {requested:?}",
                activity.logical_name
            )));
        }
    }
    let observed = run_owned_mixed_activity(activity)?;
    // A bounded launch observation may end with a resumed Activity. Printing
    // that state is not a claim of ongoing gameplay after this process exits.
    for (tag, message) in &observed.run.logs {
        println!("guest_log tag={tag:?} message={message:?}");
    }
    println!(
        "ARMR_OWNED_MIXED_RUN observed package={:?} logical={:?} steps={} finished={} native_calls={} load_requests_ok={} sessions_opened={} guest_logs={} instance_jni_calls={}",
        observed.manifest_package,
        observed.logical_name,
        observed.run.steps,
        observed.run.finished,
        observed.native_calls,
        observed.load_requests_ok,
        observed.sessions_opened,
        observed.run.logs.len(), observed.instance_jni_calls
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("owned_mixed_run: {error}");
        process::exit(1);
    }
}
