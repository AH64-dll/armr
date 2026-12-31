//! Explicit opt-in developer runner for one supported same-APK, single-library
//! mixed Activity declaring exactly one static `(I)I` native method. This is
//! not a general Android framework or arbitrary System.loadLibrary runtime.
use std::env;
use std::path::PathBuf;
use std::process;

use armr_native_activity::OwnedMixedProvider;
use armr_package::OwnedMixedActivity;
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

    let OwnedMixedActivity {
        program,
        dex,
        elf,
        logical_name,
    } = match requested_logical.as_deref() {
        Some(logical) => armr_package::owned_mixed_activity_for_package(&apk, None, logical)?,
        None => armr_package::owned_mixed_activity_auto_for_package(&apk, None)?,
    };
    if let Some(requested) = requested_logical.as_deref() {
        if logical_name != requested {
            return Err(invalid(format!(
                "admitted logical library {logical_name:?} differs from requested {requested:?}"
            )));
        }
    }
    let admitted_logical = logical_name;
    let manifest_package = program
        .manifest_package
        .clone()
        .ok_or_else(|| invalid("admitted mixed Activity has no verified manifest package"))?;

    let (provider, native) =
        OwnedMixedProvider::from_program(&program, dex, elf, admitted_logical.clone())?;

    let run_result = armr_dex::run_program_with_jint_provider(program, &[], provider);
    let native_calls = native.native_calls();
    let load_requests_ok = native.successful_load_requests();
    let sessions_opened = native.sessions_opened();
    let finish_result = native.finish();
    let run = match (run_result, finish_result) {
        (Ok(run), Ok(())) => run,
        (Ok(_), Err(finish_error)) => return Err(finish_error),
        (Err(run_error), Ok(())) => return Err(run_error),
        (Err(run_error), Err(finish_error)) => {
            return Err(ArmrError::new(
                run_error.kind,
                format!(
                    "{}; native session finish also failed: {}",
                    run_error.message, finish_error.message
                ),
            ));
        }
    };
    // A bounded launch observation may end with a resumed Activity. Printing
    // that state is not a claim of ongoing gameplay after this process exits.
    if run.steps == 0 {
        return Err(invalid("no managed guest instructions were observed"));
    }
    for (tag, message) in &run.logs {
        println!("guest_log tag={tag:?} message={message:?}");
    }
    println!(
        "ARMR_OWNED_MIXED_RUN observed package={manifest_package:?} logical={admitted_logical:?} steps={} finished={} native_calls={} load_requests_ok={} sessions_opened={} guest_logs={}",
        run.steps,
        run.finished,
        native_calls,
        load_requests_ok,
        sessions_opened,
        run.logs.len()
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("owned_mixed_run: {error}");
        process::exit(1);
    }
}
