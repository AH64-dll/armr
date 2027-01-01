use std::env;
use std::path::PathBuf;
use std::process;

use armr_native_activity::OwnedMixedProvider;
use armr_types::{ArmrError, ErrorKind};

const EXPECTED_TAG: &str = "ARMR_DEX_OWNED";
const EXPECTED_MESSAGE: &str = "onCreate executed";

fn invalid(message: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, message)
}

fn run() -> armr_types::Result<()> {
    let mut args = env::args_os().skip(1);
    let apk = PathBuf::from(args.next().ok_or_else(|| {
        invalid("usage: owned_mixed_activity APK EXPECTED_PACKAGE EXPECTED_LOGICAL")
    })?);
    let expected_package = args
        .next()
        .and_then(|value| value.into_string().ok())
        .ok_or_else(|| invalid("expected package must be UTF-8"))?;
    let expected_logical = args
        .next()
        .and_then(|value| value.into_string().ok())
        .ok_or_else(|| invalid("expected logical library name must be UTF-8"))?;
    let altered = match args.next() {
        None => false,
        Some(v) if v == "--expect-altered-result" && args.next().is_none() => true,
        _ => {
            return Err(invalid(
                "usage: owned_mixed_activity APK PACKAGE LOGICAL [--expect-altered-result]",
            ))
        }
    };
    if expected_package.is_empty() || expected_logical.is_empty() {
        return Err(invalid(
            "expected package and logical library must not be empty",
        ));
    }

    let armr_package::OwnedMixedActivity {
        program,
        dex,
        extra_dex,
        elf,
        logical_name: logical,
        dependencies,
        binding_roots: _,
    } = armr_package::owned_mixed_activity_for_package(
        &apk,
        Some(expected_package.as_str()),
        &expected_logical,
    )?;
    if logical != expected_logical {
        return Err(invalid(format!(
            "admitted logical library {logical:?} differs from expected {expected_logical:?}"
        )));
    }

    let (provider, native) = OwnedMixedProvider::from_program_with_parts(
        &program,
        dex,
        extra_dex,
        elf,
        expected_logical.clone(),
        dependencies,
    )?;

    let run_result = armr_dex::run_program_with_jint_provider(program, &[], provider);
    let native_calls = native.native_calls();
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

    if native_calls != if altered { 1 } else { 2 } {
        return Err(invalid(
            "managed Activity did not make the expected number of actual guest calls",
        ));
    }
    if run.steps == 0 || !run.finished {
        return Err(invalid(format!(
            "managed Activity did not complete its onCreate/finish lifecycle: steps={} finished={}",
            run.steps, run.finished
        )));
    }
    let expected_logs = run
        .logs
        .iter()
        .filter(|(tag, message)| tag == EXPECTED_TAG && message == EXPECTED_MESSAGE)
        .count();
    if expected_logs != usize::from(!altered) {
        return Err(invalid(format!(
            "unexpected count of real {EXPECTED_TAG} logs containing {EXPECTED_MESSAGE:?}, observed {} logs: {:?}",
            expected_logs, run.logs
        )));
    }

    println!(
        "ARMR_OWNED_MIXED_ACTIVITY PASS package={:?} logical={:?} guest_logs={} finished={} native_calls={}",
        expected_package, expected_logical, expected_logs, run.finished, native_calls
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("owned_mixed_activity: {error}");
        process::exit(1);
    }
}
