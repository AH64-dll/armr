//! Shared provider for the opt-in managed mixed-Activity route. It binds one
//! immutable source DEX/ELF catalog to 1..=8 selected static primitive methods
//! identified by exact owner/name/descriptor (I/J arguments, I/J/V result, at
//! most five DEX register words) and maps at most one native session for an
//! accepted matching library load.
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use armr_dex::{ManagedRun, VerifiedStaticIntNativeProvider};
use armr_package::{
    static_primitive_signature, ManagedProgram, OwnedMixedActivity, StaticPrimitiveValue,
    OWNED_STATIC_JINT_MAX_METHODS,
};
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

/// One retained provider for the admitted Activity and its 1..=8 selected
/// static primitive methods, retaining each exact admitted owner, name and
/// descriptor. Internal session/mapping state is never exposed.
pub struct OwnedMixedProvider {
    state: Rc<ProviderState>,
    dex: Vec<u8>,
    extra_dex: Vec<Vec<u8>>,
    elf: Vec<u8>,
    logical: String,
    dependencies: BTreeMap<String, Vec<u8>>,
    methods: Vec<(String, String, String)>,
}

impl OwnedMixedProvider {
    /// Validate the admitted static primitive native method IDs and retain exact
    /// owner/name/descriptor triples. The handle observes the same native session.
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
        if !program.native_jint_public.is_subset(&program.native_jint) {
            return Err(invalid(
                "public native IDs must be a subset of admitted declarations",
            ));
        }
        let ids = &program.native_jint;
        if ids.is_empty() || ids.len() > OWNED_STATIC_JINT_MAX_METHODS {
            return Err(invalid(
                "need one to eight declared static primitive native methods",
            ));
        }
        let mut methods: Vec<(String, String, String)> = Vec::with_capacity(ids.len());
        for id in ids {
            let declaration = program
                .refs
                .get(*id)
                .ok_or_else(|| invalid("invalid linked method ID"))?;
            if static_primitive_signature(&declaration.signature).is_none() {
                return Err(invalid(
                    "JNI declaration is not an owned static primitive method",
                ));
            }
            if methods
                .iter()
                .any(|(owner, name, _)| owner == &declaration.class && name == &declaration.name)
            {
                return Err(invalid(
                    "declared native methods must have distinct owner/name pairs",
                ));
            }
            methods.push((
                declaration.class.clone(),
                declaration.name.clone(),
                declaration.signature.clone(),
            ));
        }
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
        let native = OwnedStaticJint::open_primitive_owner_catalog_parts(
            &parts,
            root_file.as_str(),
            &catalog,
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

    fn invoke_static_primitive(
        &mut self,
        owner: &str,
        method: &str,
        descriptor: &str,
        args: &[StaticPrimitiveValue],
    ) -> Result<Option<StaticPrimitiveValue>> {
        if !self.methods.iter().any(|(admitted_owner, name, admitted)| {
            admitted_owner.as_str() == owner
                && name.as_str() == method
                && admitted.as_str() == descriptor
        }) {
            return Err(invalid(format!(
                "unexpected native call {owner}.{method}{descriptor}; admitted methods {:?}",
                self.methods
            )));
        }
        let mut slot = self.state.session.borrow_mut();
        let native = slot
            .as_mut()
            .ok_or_else(|| invalid("native call before the declared library was loaded"))?;
        let result = native
            .call_primitive_owned(owner, method, descriptor, args)
            .map_err(|error| native_error("native static primitive call", error))?;
        self.state.invocations.set(self.state.invocations.get() + 1);
        Ok(result)
    }

    fn invoke_static_int(&mut self, owner: &str, method: &str, value: i32) -> Result<i32> {
        let result = self.invoke_static_primitive(
            owner,
            method,
            SINGLE_JINT,
            &[StaticPrimitiveValue::Int(value)],
        )?;
        match result {
            Some(StaticPrimitiveValue::Int(value)) => Ok(value),
            Some(StaticPrimitiveValue::Long(_)) | None => Err(ArmrError::new(
                ErrorKind::Protocol,
                format!("{SINGLE_JINT} native call did not return an int"),
            )),
        }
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
