use std::cell::{Cell, RefCell};
use std::env;
use std::path::PathBuf;
use std::process;
use std::rc::Rc;

use armr_dex::VerifiedStaticIntNativeProvider;
use armr_native_activity::OwnedStaticJint;
use armr_types::{ArmrError, ErrorKind};

const EXPECTED_TAG: &str = "ARMR_DEX_OWNED";
const EXPECTED_MESSAGE: &str = "onCreate executed";

fn invalid(message: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, message)
}

fn native_error(action: &str, error: impl std::fmt::Debug) -> ArmrError {
    ArmrError::new(ErrorKind::Protocol, format!("{action}: {error:?}"))
}

struct NativeProvider {
    session: Rc<RefCell<Option<OwnedStaticJint>>>,
    invocations: Rc<Cell<usize>>,
    dex: Vec<u8>,
    elf: Vec<u8>,
    logical: String,
    owner: String,
    method: String,
}

impl VerifiedStaticIntNativeProvider for NativeProvider {
    fn load_library(&mut self, logical: &str) -> armr_types::Result<()> {
        if logical != self.logical {
            return Err(invalid(format!(
                "unexpected native library {logical:?}; expected {:?}",
                self.logical
            )));
        }
        if self.session.borrow().is_some() {
            return Ok(()); // Repeated loads of the same mapped library are idempotent.
        }
        let native = OwnedStaticJint::open(&self.dex, &self.elf, &self.owner, &self.method)
            .map_err(|error| native_error("opening native session", error))?;
        *self.session.borrow_mut() = Some(native);
        Ok(())
    }

    fn invoke_static_int(
        &mut self,
        owner: &str,
        method: &str,
        value: i32,
    ) -> armr_types::Result<i32> {
        if owner != self.owner || method != self.method {
            return Err(invalid(format!(
                "unexpected native call {owner}.{method}; expected {}.{}",
                self.owner, self.method
            )));
        }
        let mut slot = self.session.borrow_mut();
        let native = slot
            .as_mut()
            .ok_or_else(|| invalid("native call before the allowed library was loaded"))?;
        let result = native
            .call(value)
            .map_err(|error| native_error("native static int call", error))?;
        self.invocations.set(self.invocations.get() + 1);
        Ok(result)
    }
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
        elf,
        logical_name: logical,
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

    if program.native_jint.len() != 1 {
        return Err(invalid(
            "need exactly one declared static native (I)I method",
        ));
    }
    let id = *program
        .native_jint
        .first()
        .ok_or_else(|| invalid("missing native method"))?;
    let declaration = program
        .refs
        .get(id)
        .ok_or_else(|| invalid("invalid linked method ID"))?;
    if declaration.class != program.class || declaration.signature != "(I)I" {
        return Err(invalid("JNI declaration is not owned by the app Activity"));
    }
    let owner = declaration.class.clone();
    let method = declaration.name.clone();
    let session = Rc::new(RefCell::new(None));
    let invocations = Rc::new(Cell::new(0usize));
    let provider = NativeProvider {
        session: Rc::clone(&session),
        invocations: Rc::clone(&invocations),
        dex,
        elf,
        logical: expected_logical.clone(),
        owner: owner.clone(),
        method: method.clone(),
    };

    let run_result = armr_dex::run_program_with_jint_provider(program, &[], provider);
    let native_calls = invocations.get();
    let finish_result = match session.borrow_mut().take() {
        Some(native) => native
            .finish()
            .map_err(|error| native_error("finishing native session", error)),
        None => Ok(()),
    };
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
