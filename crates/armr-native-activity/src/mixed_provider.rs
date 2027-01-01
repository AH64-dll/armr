//! Shared provider for the opt-in managed mixed-Activity route. It binds one
//! immutable source DEX/ELF pair to one declared static `(I)I` native method
//! and maps at most one native session for an accepted matching library load.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use armr_dex::{ManagedRun, VerifiedStaticIntNativeProvider};
use armr_package::{ManagedProgram, OwnedMixedActivity};
use armr_types::{ArmrError, ErrorKind, Result};

use crate::OwnedStaticJint;

const SINGLE_JINT: &str = "(I)I";

fn invalid(message: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, message)
}

fn native_error(action: &str, error: impl std::fmt::Debug) -> ArmrError {
    ArmrError::new(ErrorKind::Protocol, format!("{action}: {error:?}"))
}

struct ProviderState {
    session: RefCell<Option<OwnedStaticJint>>,
    invocations: Cell<usize>,
    successful_load_requests: Cell<usize>,
    sessions_opened: Cell<usize>,
}

/// Retained observation handle for one provider/run. `finish` consumes it and
/// performs explicit native cleanup when a session was opened.
pub struct OwnedMixedProviderHandle {
    state: Rc<ProviderState>,
}

impl OwnedMixedProviderHandle {
    pub fn native_calls(&self) -> usize {
        self.state.invocations.get()
    }

    pub fn successful_load_requests(&self) -> usize {
        self.state.successful_load_requests.get()
    }

    pub fn sessions_opened(&self) -> usize {
        self.state.sessions_opened.get()
    }

    /// Finish the opened native session exactly as the run requested. If no
    /// library was ever loaded this is a no-op.
    pub fn finish(self) -> Result<()> {
        let session = self.state.session.borrow_mut().take();
        match session {
            Some(native) => native
                .finish()
                .map_err(|error| native_error("finishing native session", error)),
            None => Ok(()),
        }
    }
}

/// One retained provider for the admitted Activity and its single declared
/// static `(I)I` native method. Internal session/mapping state is never exposed.
pub struct OwnedMixedProvider {
    state: Rc<ProviderState>,
    dex: Vec<u8>,
    elf: Vec<u8>,
    logical: String,
    owner: String,
    method: String,
}

impl OwnedMixedProvider {
    /// Validate the admitted program's single declared static `(I)I` method.
    /// The returned handle observes the same session retained by the provider.
    pub fn from_program(
        program: &ManagedProgram,
        dex: Vec<u8>,
        elf: Vec<u8>,
        logical: String,
    ) -> Result<(Self, OwnedMixedProviderHandle)> {
        if logical.is_empty() {
            return Err(invalid("requested logical library name must not be empty"));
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
        if declaration.class != program.class || declaration.signature != SINGLE_JINT {
            return Err(invalid("JNI declaration is not owned by the app Activity"));
        }
        let owner = declaration.class.clone();
        let method = declaration.name.clone();
        let state = Rc::new(ProviderState {
            session: RefCell::new(None),
            invocations: Cell::new(0),
            successful_load_requests: Cell::new(0),
            sessions_opened: Cell::new(0),
        });
        let handle = OwnedMixedProviderHandle {
            state: Rc::clone(&state),
        };
        Ok((
            Self {
                state,
                dex,
                elf,
                logical,
                owner,
                method,
            },
            handle,
        ))
    }
}

impl VerifiedStaticIntNativeProvider for OwnedMixedProvider {
    fn load_library(&mut self, logical: &str) -> Result<()> {
        if logical != self.logical {
            return Err(invalid(format!(
                "unexpected native library {logical:?}; requested {:?}",
                self.logical
            )));
        }
        if self.state.session.borrow().is_some() {
            self.state
                .successful_load_requests
                .set(self.state.successful_load_requests.get() + 1);
            return Ok(());
        }
        let native = OwnedStaticJint::open(&self.dex, &self.elf, &self.owner, &self.method)
            .map_err(|error| native_error("opening native session", error))?;
        *self.state.session.borrow_mut() = Some(native);
        self.state
            .sessions_opened
            .set(self.state.sessions_opened.get() + 1);
        self.state
            .successful_load_requests
            .set(self.state.successful_load_requests.get() + 1);
        Ok(())
    }

    fn invoke_static_int(&mut self, owner: &str, method: &str, value: i32) -> Result<i32> {
        if owner != self.owner || method != self.method {
            return Err(invalid(format!(
                "unexpected native call {owner}.{method}; declared {}.{}",
                self.owner, self.method
            )));
        }
        let mut slot = self.state.session.borrow_mut();
        let native = slot
            .as_mut()
            .ok_or_else(|| invalid("native call before the declared library was loaded"))?;
        let result = native
            .call(value)
            .map_err(|error| native_error("native static int call", error))?;
        self.state.invocations.set(self.state.invocations.get() + 1);
        Ok(result)
    }
}

/// Result of one already admitted owned mixed-Activity launch. `run` is the
/// observed managed execution; native counts were sampled before session finish.
pub struct OwnedMixedRun {
    pub run: ManagedRun,
    pub manifest_package: String,
    pub logical_name: String,
    pub native_calls: usize,
    pub load_requests_ok: usize,
    pub sessions_opened: usize,
}

/// Run one already admitted `OwnedMixedActivity` through its single verified
/// mixed provider. Native session cleanup is attempted on both the success and
/// failure paths; a finish failure is never discarded or hidden by a run error.
pub fn run_owned_mixed_activity(activity: OwnedMixedActivity) -> Result<OwnedMixedRun> {
    let OwnedMixedActivity {
        program,
        dex,
        elf,
        logical_name,
    } = activity;
    let manifest_package = program
        .manifest_package
        .clone()
        .ok_or_else(|| invalid("admitted mixed Activity has no verified manifest package"))?;
    let (provider, native) =
        OwnedMixedProvider::from_program(&program, dex, elf, logical_name.clone())?;

    let run_result = armr_dex::run_program_with_jint_provider(program, &[], provider);
    let native_calls = native.native_calls();
    let successful_load_requests = native.successful_load_requests();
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
    if run.steps == 0 {
        return Err(invalid("no managed guest instructions were observed"));
    }
    Ok(OwnedMixedRun {
        run,
        manifest_package,
        logical_name,
        native_calls,
        load_requests_ok: successful_load_requests,
        sessions_opened,
    })
}
