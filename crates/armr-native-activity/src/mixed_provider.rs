//! Shared provider for the opt-in managed mixed-Activity route. It binds one
//! immutable source DEX/ELF catalog to 1..=8 selected static primitive methods
//! identified by exact owner/name/descriptor (I/J arguments, I/J/V result, at
//! most five DEX register words) and maps at most one native session for an
//! accepted one-root or narrow two-independent-root load set.
//! A two-root session is deliberately deferred until both real requests.
//! The separate instance-only route uses one exact standalone ELF and borrows
//! the authoritative managed object heap synchronously for JNI field access.
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use armr_dex::{
    ManagedRun, NativeObjectCall, NativeObjectResult, OwnedFields, VerifiedStaticIntNativeProvider,
};
use armr_package::{
    static_primitive_signature, ManagedProgram, OwnedMixedActivity, StaticPrimitiveValue,
    OWNED_STATIC_JINT_MAX_METHODS,
};
use armr_types::{ArmrError, ErrorKind, Result};

use crate::{OwnedInstanceJni, OwnedStaticJint};

enum NativeSession {
    Static(OwnedStaticJint),
    Instance(OwnedInstanceJni),
}
impl NativeSession {
    fn finish(self) -> std::result::Result<(), crate::Fault> {
        match self {
            Self::Static(s) => s.finish(),
            Self::Instance(s) => s.finish(),
        }
    }
}

const SINGLE_JINT: &str = "(I)I";

fn invalid(message: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, message)
}

fn native_error(action: &str, error: impl std::fmt::Debug) -> ArmrError {
    ArmrError::new(ErrorKind::Protocol, format!("{action}: {error:?}"))
}

struct ProviderState {
    session: RefCell<Option<NativeSession>>,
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
    pub fn instance_jni_calls(&self) -> u64 {
        match self.state.session.borrow().as_ref() {
            Some(NativeSession::Instance(native)) => native.jni_calls(),
            _ => 0,
        }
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
    binding_roots: Vec<String>,
    logical_roots: BTreeSet<String>,
    loaded_roots: BTreeSet<String>,
    multi_open_failed: bool,
    methods: Vec<(String, String, String)>,
    instance_route: bool,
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
        let binding_roots =
            vec![logical.clone(); program.native_jint.len() + program.native_objects.len()];
        Self::from_program_with_bindings(
            program,
            dex,
            extra_dex,
            elf,
            logical,
            dependencies,
            binding_roots,
        )
    }
    /// Per-declaration exact logical binding, in the linked method ID order.
    pub fn from_program_with_bindings(
        program: &ManagedProgram,
        dex: Vec<u8>,
        extra_dex: Vec<Vec<u8>>,
        elf: Vec<u8>,
        logical: String,
        dependencies: BTreeMap<String, Vec<u8>>,
        binding_roots: Vec<String>,
    ) -> Result<(Self, OwnedMixedProviderHandle)> {
        if logical.is_empty() {
            return Err(invalid("requested logical library name must not be empty"));
        }
        if !program.native_jint_public.is_subset(&program.native_jint) {
            return Err(invalid(
                "public native IDs must be a subset of admitted declarations",
            ));
        }
        let instance_route = !program.native_objects.is_empty();
        if instance_route && (!program.native_jint.is_empty() || !dependencies.is_empty()) {
            return Err(invalid(
                "instance JNI requires one standalone native root and no static bindings",
            ));
        }
        let ids = if instance_route {
            program.native_objects.keys().copied().collect::<Vec<_>>()
        } else {
            program.native_jint.iter().copied().collect::<Vec<_>>()
        };
        if ids.is_empty() || ids.len() > OWNED_STATIC_JINT_MAX_METHODS {
            return Err(invalid(
                "need one to eight declared static primitive native methods",
            ));
        }
        let mut methods: Vec<(String, String, String)> = Vec::with_capacity(ids.len());
        for id in ids {
            let declaration = program
                .refs
                .get(id)
                .ok_or_else(|| invalid("invalid linked method ID"))?;
            if if instance_route {
                armr_package::owned_instance_signature(&declaration.class, &declaration.signature)
                    .is_none()
            } else {
                static_primitive_signature(&declaration.signature).is_none()
            } {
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
        if binding_roots.len() != methods.len() || binding_roots.iter().any(String::is_empty) {
            return Err(invalid(
                "binding roots must align with exact declared static primitive methods",
            ));
        }
        let logical_roots = binding_roots.iter().cloned().collect::<BTreeSet<_>>();
        if !(1..=2).contains(&logical_roots.len())
            || logical_roots.iter().next().map(String::as_str) != Some(logical.as_str())
        {
            return Err(invalid(
                "primary logical root must be first in a one- or two-root binding set",
            ));
        }
        if instance_route && logical_roots.len() != 1 {
            return Err(invalid("instance JNI needs one exact root"));
        }
        if logical_roots.len() == 2 {
            for root in &logical_roots {
                if root.len() > 240
                    || matches!(root.as_str(), "." | "..")
                    || !root.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'.')
                    })
                {
                    return Err(invalid("multi-root logical library name is not canonical"));
                }
                let file = format!("lib{root}.so");
                if (root == &logical && dependencies.contains_key(&file))
                    || (root != &logical && !dependencies.contains_key(&file))
                {
                    return Err(invalid(
                        "missing or conflicting exact multi-root catalog image",
                    ));
                }
            }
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
                binding_roots,
                logical_roots,
                loaded_roots: BTreeSet::new(),
                multi_open_failed: false,
                methods,
                instance_route,
            },
            handle,
        ))
    }
    fn open_native_session(&self) -> Result<NativeSession> {
        let primary_file = format!("lib{}.so", self.logical);
        let mut catalog = self
            .dependencies
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect::<BTreeMap<_, _>>();
        if catalog
            .insert(primary_file.as_str(), self.elf.as_slice())
            .is_some()
        {
            return Err(invalid(format!(
                "dependency basename conflicts with root library {primary_file:?}"
            )));
        }
        let mut root_files = self
            .logical_roots
            .iter()
            .map(|root| format!("lib{root}.so"))
            .collect::<Vec<_>>();
        root_files.sort_unstable();
        let mut parts = Vec::with_capacity(1 + self.extra_dex.len());
        parts.push(self.dex.as_slice());
        parts.extend(self.extra_dex.iter().map(Vec::as_slice));
        if self.instance_route {
            return OwnedInstanceJni::open(&parts, &primary_file, &self.elf, &self.methods)
                .map(NativeSession::Instance)
                .map_err(|error| native_error("opening exact instance JNI session", error));
        }
        let opened = if root_files.len() == 1 {
            OwnedStaticJint::open_primitive_owner_catalog_parts(
                &parts,
                primary_file.as_str(),
                &catalog,
                &self.methods,
            )
        } else {
            let root_views = root_files.iter().map(String::as_str).collect::<Vec<_>>();
            let method_roots = self
                .binding_roots
                .iter()
                .map(|root| format!("lib{root}.so"))
                .collect::<Vec<_>>();
            OwnedStaticJint::open_primitive_owner_multi_catalog_parts(
                &parts,
                &root_views,
                &catalog,
                &self.methods,
                &method_roots,
            )
        };
        opened
            .map(NativeSession::Static)
            .map_err(|error| native_error("opening native session", error))
    }
}

impl VerifiedStaticIntNativeProvider for OwnedMixedProvider {
    fn load_library(&mut self, logical: &str) -> Result<()> {
        if !self.logical_roots.contains(logical) {
            let message = if self.logical_roots.len() == 1 {
                format!(
                    "unexpected native library {logical:?}; requested {:?}",
                    self.logical
                )
            } else {
                format!(
                    "unexpected native library {logical:?}; requested one of {:?}",
                    self.logical_roots
                )
            };
            return Err(invalid(message));
        }
        if self.multi_open_failed {
            return Err(invalid("multi-root native session previously failed"));
        }
        let multi = self.logical_roots.len() > 1;
        if self.state.session.borrow().is_some() || self.loaded_roots.contains(logical) {
            self.state
                .successful_load_requests
                .set(self.state.successful_load_requests.get() + 1);
            return Ok(());
        }
        if self.loaded_roots.len() + 1 < self.logical_roots.len() {
            // No constructors/JNI hooks are admitted; remember this authorized
            // request but never permit native invocation before the full set.
            self.loaded_roots.insert(logical.to_owned());
            self.state
                .successful_load_requests
                .set(self.state.successful_load_requests.get() + 1);
            return Ok(());
        }
        let native = match self.open_native_session() {
            Ok(session) => session,
            Err(error) => {
                self.multi_open_failed = multi;
                return Err(error);
            }
        };
        self.loaded_roots.insert(logical.to_owned());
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
        let method_index = self
            .methods
            .iter()
            .position(|(admitted_owner, name, admitted)| {
                admitted_owner.as_str() == owner
                    && name.as_str() == method
                    && admitted.as_str() == descriptor
            })
            .ok_or_else(|| {
                invalid(format!(
                    "unexpected native call {owner}.{method}{descriptor}; admitted methods {:?}",
                    self.methods
                ))
            })?;
        if self.logical_roots.len() > 1
            && (self.loaded_roots.len() != self.logical_roots.len()
                || !self
                    .loaded_roots
                    .contains(&self.binding_roots[method_index]))
        {
            return Err(invalid(
                "native call before all declared root libraries were loaded",
            ));
        }
        let mut slot = self.state.session.borrow_mut();
        let native = slot
            .as_mut()
            .ok_or_else(|| invalid("native call before the declared library was loaded"))?;
        let NativeSession::Static(native) = native else {
            return Err(invalid("static JNI call on instance session"));
        };
        let result = native
            .call_primitive_owned(owner, method, descriptor, args)
            .map_err(|error| native_error("native static primitive call", error))?;
        self.state.invocations.set(self.state.invocations.get() + 1);
        Ok(result)
    }

    fn invoke_instance_object(
        &mut self,
        call: NativeObjectCall<'_>,
        fields: &mut OwnedFields<'_>,
    ) -> Result<NativeObjectResult> {
        if !self.instance_route
            || !self
                .methods
                .iter()
                .any(|(o, n, d)| o == call.owner() && n == call.method() && d == call.descriptor())
        {
            return Err(invalid("instance JNI method not in exact admitted catalog"));
        }
        if !self.loaded_roots.contains(&self.logical) {
            return Err(invalid("instance JNI call before declared library loaded"));
        }
        let mut slot = self.state.session.borrow_mut();
        let Some(NativeSession::Instance(native)) = slot.as_mut() else {
            return Err(invalid("instance JNI call before declared library loaded"));
        };
        let result = native
            .call(call, fields)
            .map_err(|e| native_error("native instance call", e))?;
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
    pub native_roots: usize,
    pub instance_jni_calls: u64,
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
        binding_roots,
    } = activity;
    let manifest_package = program
        .manifest_package
        .clone()
        .ok_or_else(|| invalid("admitted mixed Activity has no verified manifest package"))?;
    let (provider, native) = OwnedMixedProvider::from_program_with_bindings(
        &program,
        dex,
        extra_dex,
        elf,
        logical_name.clone(),
        dependencies,
        binding_roots,
    )?;
    let native_roots = provider.logical_roots.len();
    let instance_route = provider.instance_route;

    let run_result = armr_dex::run_program_with_jint_provider(program, &[], provider);
    let native_calls = native.native_calls();
    let successful_load_requests = native.successful_load_requests();
    let sessions_opened = native.sessions_opened();
    let instance_jni_calls = native.instance_jni_calls();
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
    if (native_roots > 1 || instance_route) && (sessions_opened != 1 || native_calls == 0) {
        return Err(invalid(
            "managed run did not open one shared native session and execute native calls",
        ));
    }
    Ok(OwnedMixedRun {
        run,
        manifest_package,
        logical_name,
        native_calls,
        load_requests_ok: successful_load_requests,
        sessions_opened,
        native_roots,
        instance_jni_calls,
    })
}
