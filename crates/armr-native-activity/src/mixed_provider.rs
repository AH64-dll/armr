//! Shared provider for the opt-in managed mixed-Activity route. It binds one
//! immutable source DEX/ELF catalog to 1..=8 same-owner static `(I)I` methods
//! and maps at most one native session for an accepted matching library load.
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use armr_dex::{ManagedRun, VerifiedStaticIntNativeProvider};
use armr_package::{ManagedProgram, OwnedMixedActivity, OWNED_STATIC_JINT_MAX_METHODS};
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

/// One retained provider for the admitted Activity and its 1..=8 declared
/// same-owner static `(I)I` native methods. Internal session/mapping state is
/// never exposed.
pub struct OwnedMixedProvider {
    state: Rc<ProviderState>,
    dex: Vec<u8>,
    extra_dex: Vec<Vec<u8>>,
    elf: Vec<u8>,
    logical: String,
    dependencies: BTreeMap<String, Vec<u8>>,
    owner: String,
    methods: Vec<String>,
}

impl OwnedMixedProvider {
    /// Validate the admitted program's 1..=8 declared same-owner static `(I)I`
    /// methods. The returned handle observes the same session retained by the
    /// provider.
    pub fn from_program(
        program: &ManagedProgram,
        dex: Vec<u8>,
        elf: Vec<u8>,
        logical: String,
    ) -> Result<(Self, OwnedMixedProviderHandle)> {
        Self::from_program_with_dependencies(program, dex, elf, logical, BTreeMap::new())
    }

    /// Graph-aware constructor retaining exact dependency basenames and bytes.
    pub fn from_program_with_dependencies(
        program: &ManagedProgram,
        dex: Vec<u8>,
        elf: Vec<u8>,
        logical: String,
        dependencies: BTreeMap<String, Vec<u8>>,
    ) -> Result<(Self, OwnedMixedProviderHandle)> {
        Self::from_program_with_parts(program, dex, Vec::new(), elf, logical, dependencies)
    }

    /// Multi-DEX constructor retaining additional classes.dex parts in order.
    pub fn from_program_with_parts(
        program: &ManagedProgram,
        dex: Vec<u8>,
        extra_dex: Vec<Vec<u8>>,
        elf: Vec<u8>,
        logical: String,
        dependencies: BTreeMap<String, Vec<u8>>,
    ) -> Result<(Self, OwnedMixedProviderHandle)> {
        if logical.is_empty() {
            return Err(invalid("requested logical library name must not be empty"));
        }
        if program.native_jint.is_empty()
            || program.native_jint.len() > OWNED_STATIC_JINT_MAX_METHODS
        {
            return Err(invalid(
                "need one to eight declared static native (I)I methods",
            ));
        }
        let mut methods: Vec<String> = Vec::with_capacity(program.native_jint.len());
        for id in &program.native_jint {
            let declaration = program
                .refs
                .get(*id)
                .ok_or_else(|| invalid("invalid linked method ID"))?;
            if declaration.class != program.class || declaration.signature != SINGLE_JINT {
                return Err(invalid("JNI declaration is not owned by the app Activity"));
            }
            if methods
                .iter()
                .any(|existing| existing.as_str() == declaration.name.as_str())
            {
                return Err(invalid("declared native method names must be distinct"));
            }
            methods.push(declaration.name.clone());
        }
        let owner = program.class.clone();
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
                extra_dex,
                elf,
                logical,
                dependencies,
                owner,
                methods,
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
        let root_file = format!("lib{}.so", self.logical);
        let mut catalog: BTreeMap<&str, &[u8]> = self
            .dependencies
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        if catalog.contains_key(root_file.as_str()) {
            return Err(invalid(format!(
                "dependency basename conflicts with root library {root_file:?}"
            )));
        }
        catalog.extend([(root_file.as_str(), self.elf.as_slice())]);
        let mut parts: Vec<&[u8]> = Vec::with_capacity(1 + self.extra_dex.len());
        parts.push(self.dex.as_slice());
        parts.extend(self.extra_dex.iter().map(Vec::as_slice));
        let native = OwnedStaticJint::open_catalog_parts(
            &parts,
            root_file.as_str(),
            &catalog,
            &self.owner,
            &self.methods,
        )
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
        if owner != self.owner
            || !self
                .methods
                .iter()
                .any(|admitted| admitted.as_str() == method)
        {
            return Err(invalid(format!(
                "unexpected native call {owner}.{method}; declared owner {} methods {:?}",
                self.owner, self.methods
            )));
        }
        let mut slot = self.state.session.borrow_mut();
        let native = slot
            .as_mut()
            .ok_or_else(|| invalid("native call before the declared library was loaded"))?;
        let result = native
            .call_named(method, value)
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
        extra_dex,
        elf,
        logical_name,
        dependencies,
    } = activity;
    let manifest_package = program
        .manifest_package
        .clone()
        .ok_or_else(|| invalid("admitted mixed Activity has no verified manifest package"))?;
    let (provider, native) = OwnedMixedProvider::from_program_with_parts(
        &program,
        dex,
        extra_dex,
        elf,
        logical_name.clone(),
        dependencies,
    )?;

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
