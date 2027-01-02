//! Explicit, bounded headless DEX pilot for an owned Activity, stateless companions and selected ordinary app-object classes.
//! No native jumps, filesystem, network, arbitrary host lookup, or GMS bridge.
#![forbid(unsafe_code)]
use armr_android::{Activity, Event};
use armr_package::{
    managed_call_signature, static_primitive_signature, ManagedBody, ManagedObjectType,
    ManagedProgram, ManagedRef, ResourceLocale, StaticPrimitiveSignature, StaticPrimitiveType,
    StaticPrimitiveValue,
};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{collections::BTreeMap, path::Path, rc::Rc};
mod arrays;
#[cfg(test)]
mod bench_helper_layout;
mod control;
mod family;
mod fields;
mod framework_text;
mod interfaces;
mod objects;
pub use objects::{NativeFieldValue, OwnedArrayId, OwnedFieldId, OwnedFields, OwnedStaticFieldId};
mod view_types;
mod views;
pub use views::Surface;
pub const VIEW_WIDTH: u32 = 640;
pub const VIEW_HEIGHT: u32 = 360;
const MAIN: u64 = 1;
const BASE: &str = "android/app/Activity";
#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    Inflater,
    PackageManager,
    OwnPackage,
    PackageInfo,
    ApplicationInfo,
    OwnVersionName,
    Exception(JavaException),
    Unset,
    Activity,
    Application,
    NullBundle,
    PrimitiveArray(usize),
    ObjectArray(usize),
    Object(usize),
    ObjectNull,
    Intent(usize),
    Int(i32),
    Long(i64),
    WideHigh,
    Str(usize),
    /// Canonical admitted Class literal identity; never a guest pointer or reflective loader.
    Class(usize),
    Resources,
    ResourceText(u32),
    View(usize),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum JavaException {
    MissingPackage,
    MissingResource,
    ClassCast,
    ArrayBounds,
    ArrayStore,
    Arithmetic,
    NullPointer,
    NegativeArraySize,
}
impl JavaException {
    fn class(self) -> &'static str {
        match self {
            Self::ClassCast => "java/lang/ClassCastException",
            Self::ArrayBounds => "java/lang/ArrayIndexOutOfBoundsException",
            Self::ArrayStore => "java/lang/ArrayStoreException",
            Self::Arithmetic => "java/lang/ArithmeticException",
            Self::NullPointer => "java/lang/NullPointerException",
            Self::NegativeArraySize => "java/lang/NegativeArraySizeException",
            Self::MissingPackage => "android/content/pm/PackageManager$NameNotFoundException",
            Self::MissingResource => "android/content/res/Resources$NotFoundException",
        }
    }
    fn is(self, ty: &str) -> bool {
        ty == self.class()
            || matches!(ty, "java/lang/Throwable" | "java/lang/Exception")
            || match self {
                Self::MissingPackage => ty == "android/util/AndroidException",
                Self::ArrayBounds => matches!(
                    ty,
                    "java/lang/RuntimeException" | "java/lang/IndexOutOfBoundsException"
                ),
                Self::ClassCast
                | Self::MissingResource
                | Self::ArrayStore
                | Self::Arithmetic
                | Self::NullPointer
                | Self::NegativeArraySize => ty == "java/lang/RuntimeException",
            }
    }
}
fn catch_target(body: &ManagedBody, pc: usize, exception: JavaException) -> Option<usize> {
    body.tries
        .iter()
        .find(|r| (r.start..r.end).contains(&pc))?
        .handlers
        .iter()
        .find(|(ty, _)| ty.as_ref().is_none_or(|ty| exception.is(ty)))
        .map(|(_, pc)| *pc)
}
fn invalid(msg: &str) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, msg)
}
fn unsupported(msg: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::Unsupported, msg)
}

/// Per-launch provider for the narrow declared-JNI route. The package linker
/// supplies the implementation only after validating explicitly loaded
/// libraries and DEX declarations. There is no default or fake provider.
/// Opaque per-launch managed identities, minted only by the checked managed
/// interpreter. These are not JNI handles or guest addresses.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct OwnedObjectId {
    index: usize,
    generation: u64,
}
impl OwnedObjectId {
    pub fn index(self) -> usize {
        self.index
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeObjectResult {
    Int(i32),
    Ref(Option<OwnedObjectId>),
}
#[derive(Clone, Copy)]
pub struct NativeObjectCall<'a> {
    owner: &'a str,
    method: &'a str,
    descriptor: &'a str,
    receiver: OwnedObjectId,
    argument: Option<OwnedObjectId>,
    selector: i32,
}
impl<'a> NativeObjectCall<'a> {
    pub fn owner(self) -> &'a str {
        self.owner
    }
    pub fn method(self) -> &'a str {
        self.method
    }
    pub fn descriptor(self) -> &'a str {
        self.descriptor
    }
    pub fn receiver(self) -> OwnedObjectId {
        self.receiver
    }
    pub fn argument(self) -> Option<OwnedObjectId> {
        self.argument
    }
    pub fn selector(self) -> i32 {
        self.selector
    }
}
pub trait VerifiedStaticIntNativeProvider {
    fn load_library(&mut self, logical: &str) -> Result<()>;
    fn invoke_instance_object(
        &mut self,
        _call: NativeObjectCall<'_>,
        _fields: &mut OwnedFields<'_>,
    ) -> Result<NativeObjectResult> {
        Err(unsupported(
            "native provider has no owned instance JNI binding",
        ))
    }
    fn invoke_static_int(&mut self, owner: &str, method: &str, argument: i32) -> Result<i32>;
    /// Descriptor-aware entry point for admitted static primitive natives.
    /// The default preserves providers that implement only the legacy `(I)I`
    /// contract; it is not a wildcard fallback for wider descriptors.
    fn invoke_static_primitive(
        &mut self,
        owner: &str,
        method: &str,
        descriptor: &str,
        args: &[StaticPrimitiveValue],
    ) -> Result<Option<StaticPrimitiveValue>> {
        if descriptor != "(I)I" {
            return Err(unsupported(format!(
                "native provider does not support static primitive descriptor {descriptor}"
            )));
        }
        let [StaticPrimitiveValue::Int(argument)] = args else {
            return Err(invalid("legacy native provider requires one int argument"));
        };
        self.invoke_static_int(owner, method, *argument)
            .map(|value| Some(StaticPrimitiveValue::Int(value)))
    }
}

fn system_load_call(opcode: u8, target: &ManagedRef) -> bool {
    opcode == 0x71
        && target.class == "java/lang/System"
        && target.name == "loadLibrary"
        && target.signature == "(Ljava/lang/String;)V"
}

fn primitive_parameter_words(signature: &StaticPrimitiveSignature) -> usize {
    signature.words()
}

fn admitted_static_primitive(
    opcode: u8,
    caller: &str,
    owner: &str,
    name: &str,
    descriptor: &str,
    count: usize,
    public: bool,
) -> Option<StaticPrimitiveSignature> {
    if opcode != 0x71
        || caller.is_empty()
        || owner.is_empty()
        || name.is_empty()
        || count > 5
        || (caller != owner && !public)
    {
        return None;
    }
    let signature = static_primitive_signature(descriptor)?;
    (count == primitive_parameter_words(&signature)).then_some(signature)
}

fn primitive_argument_slots(
    signature: &StaticPrimitiveSignature,
    count: usize,
    slots: &[usize; 5],
) -> Result<()> {
    let mut at = 0;
    for ty in &signature.params {
        let width = match ty {
            StaticPrimitiveType::Int => 1,
            StaticPrimitiveType::Long => 2,
            StaticPrimitiveType::Void => 0,
        };
        if width == 0 || at + width > count || at + width > slots.len() {
            return Err(invalid(
                "static primitive argument count does not match descriptor",
            ));
        }
        if matches!(ty, StaticPrimitiveType::Long)
            && slots[at].checked_add(1) != Some(slots[at + 1])
        {
            return Err(invalid(
                "wide static primitive argument requires adjacent low/high DEX registers",
            ));
        }
        at += width;
    }
    if at != count {
        return Err(invalid(
            "static primitive argument count does not match descriptor",
        ));
    }
    Ok(())
}

fn static_primitive_arguments(
    signature: &StaticPrimitiveSignature,
    count: usize,
    slots: &[usize; 5],
    values: &[Value; 5],
) -> Result<Vec<StaticPrimitiveValue>> {
    primitive_argument_slots(signature, count, slots)?;
    let mut args = Vec::new();
    let mut at = 0;
    for ty in &signature.params {
        match ty {
            StaticPrimitiveType::Int => {
                let Some(Value::Int(value)) = values.get(at) else {
                    return Err(invalid(
                        "static primitive int argument is missing or not an int",
                    ));
                };
                args.push(StaticPrimitiveValue::Int(*value));
                at += 1;
            }
            StaticPrimitiveType::Long => {
                let Some(Value::Long(value)) = values.get(at) else {
                    return Err(invalid(
                        "static primitive long argument requires a wide long register pair",
                    ));
                };
                if !matches!(values.get(at + 1), Some(Value::WideHigh)) {
                    return Err(invalid(
                        "static primitive long argument requires a wide long register pair",
                    ));
                }
                args.push(StaticPrimitiveValue::Long(*value));
                at += 2;
            }
            StaticPrimitiveType::Void => {
                return Err(invalid("void cannot be a static primitive argument"));
            }
        }
    }
    if at != count {
        return Err(invalid(
            "static primitive argument count does not match descriptor",
        ));
    }
    Ok(args)
}

fn static_primitive_result(
    expected: StaticPrimitiveType,
    value: Option<StaticPrimitiveValue>,
) -> Result<Option<Value>> {
    match (expected, value) {
        (StaticPrimitiveType::Void, None) => Ok(None),
        (StaticPrimitiveType::Int, Some(StaticPrimitiveValue::Int(value))) => {
            Ok(Some(Value::Int(value)))
        }
        (StaticPrimitiveType::Long, Some(StaticPrimitiveValue::Long(value))) => {
            Ok(Some(Value::Long(value)))
        }
        _ => Err(invalid(
            "native static primitive result does not match declared descriptor",
        )),
    }
}

#[derive(Clone, Copy, Debug)]
pub enum UserInput {
    Tap(i32, i32),
    Key(u8),
}
impl UserInput {
    pub fn valid(self) -> bool {
        match self {
            Self::Tap(x, y) => {
                (0..VIEW_WIDTH as i32).contains(&x) && (0..VIEW_HEIGHT as i32).contains(&y)
            }
            Self::Key(k) => k == 8 || (32..127).contains(&k),
        }
    }
}
pub struct ManagedRun {
    pub class: String,
    pub steps: usize,
    pub logs: Vec<(String, String)>,
    pub finished: bool,
    /// Explicit local same-instance delivery count (zero or one).
    pub intent_redeliveries: usize,
    pub surface: Option<Surface>,
}
#[derive(Clone, Copy, PartialEq)]
enum Frame {
    Constructor,
    BaseConstructor,
    Create,
    Destroy,
    StaticInt,
    StaticVoid,
    ObjectConstructor(usize),
    Reference(ManagedObjectType),
    ClassInitializer,
    /// Exact read-only int helper running within its own active initializer.
    InitializerHelperInt,
    Foreground(usize),
    NewIntent(usize),
    Click,
}
fn cached_helper_layout(
    cache: &mut BTreeMap<usize, Rc<control::Layout>>,
    id: usize,
    code: &ManagedBody,
) -> Result<Rc<control::Layout>> {
    if let Some(layout) = cache.get(&id) {
        return Ok(Rc::clone(layout));
    }
    let layout = Rc::new(control::Layout::new(&code.insns)?);
    layout.validate_tries(code)?;
    cache.insert(id, Rc::clone(&layout));
    Ok(layout)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum StaticInitState {
    Initializing,
    Ready,
    Failed,
}
fn static_initial_value(slot: &armr_package::ManagedStaticSlot) -> Result<Value> {
    use armr_package::ManagedFieldKind as K;
    let n = slot.initial;
    match slot.kind {
        K::Long => Ok(Value::Long(n)),
        K::Int => i32::try_from(n)
            .map(Value::Int)
            .map_err(|_| invalid("invalid encoded static int")),
        K::Boolean if matches!(n, 0 | 1) => Ok(Value::Int(n as i32)),
        K::Byte => i8::try_from(n)
            .map(|v| Value::Int(i32::from(v)))
            .map_err(|_| invalid("invalid encoded static byte")),
        K::Char => u16::try_from(n)
            .map(|v| Value::Int(i32::from(v)))
            .map_err(|_| invalid("invalid encoded static char")),
        K::Short => i16::try_from(n)
            .map(|v| Value::Int(i32::from(v)))
            .map_err(|_| invalid("invalid encoded static short")),
        K::ObjectRef(_) if n == 0 => Ok(Value::ObjectNull),
        _ => Err(invalid("unsupported static field kind or initial value")),
    }
}
struct Host {
    app: Activity,
    constructed: bool,
    base_started: std::collections::BTreeSet<usize>,
    base_completed: std::collections::BTreeSet<usize>,
    super_created: bool,
    super_destroyed: bool,
    super_foreground: bool,
    family_lifecycle_started: std::collections::BTreeSet<(u8, usize)>,
    finish_requested: bool,
    steps: usize,
    logs: Vec<(String, String)>,
    log_bytes: usize,
    locale: Option<ResourceLocale>,
    intents: Vec<BTreeMap<String, i32>>,
    current_intent: Option<usize>,
    super_new_intent: bool,
    intent_redeliveries: usize,
    fields: Vec<Value>,
    static_values: Vec<Value>,
    static_states: BTreeMap<String, StaticInitState>,
    arrays: arrays::Heap,
    objects: objects::Heap,
    views: views::Views,
    helper_layouts: BTreeMap<usize, Rc<control::Layout>>,
    cache_helpers: bool,
    jint_provider: Option<Box<dyn VerifiedStaticIntNativeProvider>>,
}
// The inspector and executor share the exact external method signatures.
// Recognition is not execution: the caller must still satisfy register,
// lifecycle, visibility and budget rules.
#[derive(Clone, Copy)]
enum HostMethod {
    FindView,
    GetInflater,
    Inflate,
    ContentResource,
    GetApplicationContext,
    GetPackageManager,
    GetPackageName,
    GetApplicationInfo,
    LookupInfo,
    LongVersion,
    ViewInit,
    TextInit,
    SetTextId,
    SetTextString,
    FrameInit,
    ParamsInit,
    AddView,
    RemoveView,
    ViewBackground,
    SetId,
    GetId,
    Listener,
    SetContent,
    Init,
    Create,
    Destroy,
    Foreground(usize),
    IsFinishing,
    IsDestroyed,
    GetIntent,
    SetIntent,
    NewIntent,
    IntExtra,
    HasExtra,
    GetResources,
    ReadString,
    ReadInt,
    ReadBool,
    Finish,
    LogInfo,
    WallMillis,
    MonotonicNanos,
    ArrayCopy,
}
fn host_method(op: u8, target: &ManagedRef, program: &ManagedProgram) -> Option<HostMethod> {
    use HostMethod::*;
    let app = program.class.as_str();
    let owner = if target.name != "<init>" && is_activity_base(program, &target.class) {
        // The admitted base has no modeled platform overrides. Its actual
        // constructor runs separately, while framework calls are inherited.
        BASE
    } else {
        target.class.as_str()
    };
    Some(
        match (op, owner, target.name.as_str(), target.signature.as_str()) {
            (0x6e, owner, "findViewById", "(I)Landroid/view/View;")
                if owner == app || owner == BASE || view_types::known(owner) =>
            {
                FindView
            }
            (0x6e, owner, "getApplicationContext", "()Landroid/content/Context;")
                if owner == app
                    || owner == BASE
                    || owner == "android/content/Context"
                    || owner == "android/app/Application" =>
            {
                GetApplicationContext
            }
            (0x6e, owner, "getPackageManager", "()Landroid/content/pm/PackageManager;")
                if owner == app
                    || owner == BASE
                    || owner == "android/content/Context"
                    || owner == "android/app/Application" =>
            {
                GetPackageManager
            }
            (0x6e, owner, "getPackageName", "()Ljava/lang/String;")
                if owner == app
                    || owner == BASE
                    || owner == "android/content/Context"
                    || owner == "android/app/Application" =>
            {
                GetPackageName
            }
            (0x6e, owner, "getApplicationInfo", "()Landroid/content/pm/ApplicationInfo;")
                if owner == app
                    || owner == BASE
                    || owner == "android/content/Context"
                    || owner == "android/app/Application" =>
            {
                GetApplicationInfo
            }
            (
                0x6e,
                "android/content/pm/PackageManager",
                "getPackageInfo",
                "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
            ) => LookupInfo,
            (0x6e, "android/content/pm/PackageInfo", "getLongVersionCode", "()J") => LongVersion,
            (0x6e, owner, "getLayoutInflater", "()Landroid/view/LayoutInflater;")
                if owner == BASE || owner == app =>
            {
                GetInflater
            }
            (
                0x6e,
                "android/view/LayoutInflater",
                "inflate",
                "(ILandroid/view/ViewGroup;)Landroid/view/View;",
            ) => Inflate,
            (0x6e, owner, "setContentView", "(I)V") if owner == BASE || owner == app => {
                ContentResource
            }
            (0x70, BASE, "<init>", "()V") => Init,
            (0x70, "android/widget/TextView", "<init>", "(Landroid/content/Context;)V") => TextInit,
            (0x6e, "android/widget/TextView" | "android/widget/EditText", "setText", "(I)V") => {
                SetTextId
            }
            (
                0x6e,
                "android/widget/TextView" | "android/widget/EditText",
                "setText",
                "(Ljava/lang/CharSequence;)V",
            ) => SetTextString,
            (0x70, "android/view/View", "<init>", "(Landroid/content/Context;)V") => ViewInit,
            (0x70, "android/widget/FrameLayout", "<init>", "(Landroid/content/Context;)V") => {
                FrameInit
            }
            (0x70, "android/widget/FrameLayout$LayoutParams", "<init>", "(III)V") => ParamsInit,
            (
                0x6e,
                "android/view/View"
                | "android/widget/TextView"
                | "android/widget/FrameLayout"
                | "android/view/ViewGroup",
                "setBackgroundColor",
                "(I)V",
            ) => ViewBackground,
            (
                0x6e,
                "android/widget/FrameLayout" | "android/view/ViewGroup",
                "addView",
                "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
            ) => AddView,
            (
                0x6e,
                "android/widget/FrameLayout" | "android/view/ViewGroup",
                "removeView",
                "(Landroid/view/View;)V",
            ) => RemoveView,
            (0x6e, owner, "setContentView", "(Landroid/view/View;)V")
                if owner == BASE || owner == app =>
            {
                SetContent
            }
            (
                0x6e,
                "android/view/View" | "android/widget/TextView" | "android/widget/FrameLayout",
                "setId",
                "(I)V",
            ) => SetId,
            (
                0x6e,
                "android/view/View" | "android/widget/TextView" | "android/widget/FrameLayout",
                "getId",
                "()I",
            ) => GetId,
            (
                0x6e,
                "android/view/View" | "android/widget/TextView" | "android/widget/FrameLayout",
                "setOnClickListener",
                "(Landroid/view/View$OnClickListener;)V",
            ) => Listener,
            (0x6f, BASE, "onCreate", "(Landroid/os/Bundle;)V") => Create,
            (0x6f, BASE, "onDestroy", "()V") => Destroy,
            (0x6f, BASE, "onNewIntent", "(Landroid/content/Intent;)V") => NewIntent,
            (0x6f, BASE, "onStart", "()V") => Foreground(0),
            (0x6f, BASE, "onResume", "()V") => Foreground(1),
            (0x6f, BASE, "onPause", "()V") => Foreground(2),
            (0x6f, BASE, "onStop", "()V") => Foreground(3),
            (0x6e, owner, "isFinishing", "()Z") if owner == BASE || owner == app => IsFinishing,
            (0x6e, owner, "isDestroyed", "()Z") if owner == BASE || owner == app => IsDestroyed,
            (0x6e, owner, "getIntent", "()Landroid/content/Intent;")
                if owner == BASE || owner == app =>
            {
                GetIntent
            }
            (0x6e, owner, "setIntent", "(Landroid/content/Intent;)V")
                if owner == BASE || owner == app =>
            {
                SetIntent
            }
            (0x6e, owner, "getResources", "()Landroid/content/res/Resources;")
                if owner == BASE
                    || owner == app
                    || owner == "android/content/Context"
                    || owner == "android/app/Application" =>
            {
                GetResources
            }
            (0x6e, owner, "getString", "(I)Ljava/lang/String;")
                if owner == BASE
                    || owner == app
                    || owner == "android/content/Context"
                    || owner == "android/content/res/Resources" =>
            {
                ReadString
            }
            (0x6e, "android/content/res/Resources", "getInteger", "(I)I") => ReadInt,
            (0x6e, "android/content/res/Resources", "getBoolean", "(I)Z") => ReadBool,
            (0x6e, "android/content/Intent", "getIntExtra", "(Ljava/lang/String;I)I") => IntExtra,
            (0x6e, "android/content/Intent", "hasExtra", "(Ljava/lang/String;)Z") => HasExtra,
            (0x6e, owner, "finish", "()V") if owner == BASE || owner == app => Finish,
            (0x71, "android/util/Log", "i", "(Ljava/lang/String;Ljava/lang/String;)I") => LogInfo,
            (0x71, "java/lang/System", "currentTimeMillis", "()J") => WallMillis,
            (0x71, "java/lang/System", "nanoTime", "()J") => MonotonicNanos,
            (
                0x71,
                "java/lang/System",
                "arraycopy",
                "(Ljava/lang/Object;ILjava/lang/Object;II)V",
            ) => ArrayCopy,
            _ => return None,
        },
    )
}
// Host aliases are already restricted by their exact modeled descriptor.
// Check the declared argument word count during layout admission as well as
// runtime value/category checks: a malformed host call cannot slip through
// transactional staging merely because its target name/descriptor is modeled.
fn modeled_argument_words(op: u8, signature: &str) -> Option<usize> {
    let (params, _) = signature.strip_prefix('(')?.split_once(')')?;
    let bytes = params.as_bytes();
    let mut i = 0;
    let mut words = usize::from(op != 0x71);
    while i < bytes.len() {
        let mut array = false;
        while bytes.get(i) == Some(&b'[') {
            array = true;
            i += 1;
        }
        let ty = *bytes.get(i)?;
        i += 1;
        match ty {
            b'L' => {
                let end = bytes[i..].iter().position(|&c| c == b';')?;
                if end == 0 {
                    return None;
                }
                i += end + 1;
                words += 1;
            }
            b'J' | b'D' if !array => words += 2,
            b'Z' | b'B' | b'C' | b'S' | b'I' | b'F' | b'J' | b'D' => words += 1,
            _ => return None,
        }
    }
    Some(words)
}
fn is_activity_base(p: &ManagedProgram, owner: &str) -> bool {
    p.family_index(owner).is_some_and(|index| index > 0)
}
fn constructor_layer(p: &ManagedProgram, body: &ManagedBody) -> Option<usize> {
    if std::ptr::eq(body, &p.constructor) {
        Some(0)
    } else {
        p.base_constructors
            .iter()
            .position(|b| std::ptr::eq(b, body))
            .map(|i| i + 1)
    }
}
fn expected_family_super(p: &ManagedProgram, body: &ManagedBody) -> Option<usize> {
    let layer = constructor_layer(p, body)?;
    if layer == 0 {
        p.activity_bases.first().map(|base| base.constructor)
    } else {
        p.activity_bases
            .get(layer - 1)
            .map(|base| base.super_constructor)
    }
}
fn is_terminal_base_constructor(p: &ManagedProgram, body: &ManagedBody) -> bool {
    !p.activity_bases.is_empty() && constructor_layer(p, body) == Some(p.activity_bases.len())
}
fn resolve_app_helper(
    p: &ManagedProgram,
    caller: &str,
    op: u8,
    id: usize,
) -> Result<Option<usize>> {
    let target = p
        .refs
        .get(id)
        .ok_or_else(|| invalid("invalid DEX helper method reference"))?;
    let exact = p.helpers.get(&id).map(|(body, _)| body);
    let caller_layer = p.family_index(caller);
    let symbolic = p.family_index(&target.class);
    if is_activity_base(p, caller)
        && (caller_layer.zip(symbolic).is_some_and(|(c, t)| t < c)
            || exact.is_some_and(|body| p.family_index(&body.owner).is_none()))
    {
        return Err(invalid(
            "base helper cannot target a root or foreign app method symbolically",
        ));
    }
    if let Some(&selected) = p.ordinary_static_dispatch.get(&id) {
        let (callee, sig) = p
            .helpers
            .get(&selected)
            .ok_or_else(|| invalid("missing exact ordinary static helper body"))?;
        let symbolic = p
            .app_objects
            .iter()
            .find(|c| c.owner == target.class)
            .ok_or_else(|| invalid("missing admitted ordinary static symbol"))?;
        let declaring = p
            .app_objects
            .iter()
            .find(|c| c.owner == callee.owner)
            .ok_or_else(|| invalid("missing admitted ordinary static declaration"))?;
        let access = p
            .helper_access
            .get(&selected)
            .copied()
            .ok_or_else(|| invalid("missing ordinary static access flags"))?;
        if is_activity_base(p, caller)
            || op != 0x71
            || !callee.is_static
            || !sig.is_primitive()
            || !objects::class_accessible(caller, symbolic)
            || !objects::class_accessible(caller, declaring)
            || !objects::accessible(caller, &declaring.owner, access)
        {
            return Err(invalid(
                "ordinary static call requires exact opcode and accessible declaration",
            ));
        }
        return Ok(Some(selected));
    }
    if exact.is_some_and(|body| p.is_ordinary_abstract(&body.owner)) {
        return Err(invalid(
            "ordinary base static helper requires exact static dispatch witness",
        ));
    }
    // Keep exact legacy static/private helper behavior without inferred aliases.
    if p.activity_bases.is_empty() || symbolic.is_none() || exact.is_some_and(|body| body.is_static)
    {
        if let Some(callee) = exact {
            if p.family_dispatch.is_some() {
                if let Some(class) = p.app_objects.iter().find(|c| c.owner == callee.owner) {
                    let access =
                        p.helper_access.get(&id).copied().ok_or_else(|| {
                            invalid("missing exact ordinary static helper access")
                        })?;
                    if !objects::class_accessible(caller, class)
                        || !objects::accessible(caller, &class.owner, access)
                    {
                        return Err(invalid("inaccessible ordinary static helper"));
                    }
                }
            }
            if op != if callee.is_static { 0x71 } else { 0x70 }
                || (callee.private && callee.owner != caller)
            {
                return Err(invalid("helper invocation or visibility is invalid"));
            }
            return Ok(Some(id));
        }
        return Ok(None);
    }
    let symbolic = symbolic.ok_or_else(|| invalid("missing symbolic family owner"))?;
    let declaration = |layer: usize| -> Option<usize> {
        let owner = p.family_name(layer)?;
        p.helpers.iter().find_map(|(&key, (body, _))| {
            let r = p.refs.get(key)?;
            (body.owner == owner
                && r.class == owner
                && r.name == target.name
                && r.signature == target.signature
                && !body.is_static)
                .then_some(key)
        })
    };
    let last = p.activity_bases.len();
    let any = (0..=last).find_map(declaration);
    if any.is_none() {
        return Ok(None);
    }
    let caller_layer =
        caller_layer.ok_or_else(|| invalid("instance helper outside verified Activity family"))?;
    if symbolic < caller_layer {
        return Err(invalid("base body cannot symbolically target descendant"));
    }
    let visibility = |key: usize| {
        p.helper_access
            .get(&key)
            .copied()
            .ok_or_else(|| invalid("missing exact helper access flags"))
    };
    let accessible = |key: usize| -> Result<bool> {
        let body = &p.helpers[&key].0;
        let access = visibility(key)?;
        Ok(body.owner == caller
            || access & 1 != 0
            || (access & 4 != 0 && p.is_ancestor(caller, &body.owner)))
    };
    let lookup = |start: usize| (start..=last).find_map(declaration);
    let resolved = match op {
        0x70 => {
            if symbolic != caller_layer {
                return Err(invalid("private helper must target caller's exact owner"));
            }
            let decl =
                declaration(symbolic).ok_or_else(|| invalid("unresolved exact private helper"))?;
            if visibility(decl)? & 2 == 0 || !accessible(decl)? {
                return Err(invalid("invoke-direct requires caller's private helper"));
            }
            decl
        }
        0x6f => {
            if symbolic <= caller_layer {
                return Err(invalid("invoke-super must target a verified ancestor"));
            }
            // Resolve the symbolic declaration first, then ACC_SUPER selects
            // the nearest declaration above the executing caller.
            let declared =
                lookup(symbolic).ok_or_else(|| invalid("missing exact base super helper"))?;
            if visibility(declared)? & 2 != 0 || !accessible(declared)? {
                return Err(invalid("inaccessible super helper"));
            }
            let selected =
                lookup(caller_layer + 1).ok_or_else(|| invalid("missing superclass helper"))?;
            if visibility(selected)? & 2 != 0 || !accessible(selected)? {
                return Err(invalid("inaccessible selected super helper"));
            }
            selected
        }
        0x6e => {
            // Symbolic resolution never searches descendants. After an exact
            // accessible declaration is proven, use the concrete root
            // receiver's most-derived verified non-private override.
            let declared =
                lookup(symbolic).ok_or_else(|| invalid("unresolved virtual helper reference"))?;
            if visibility(declared)? & 2 != 0 || !accessible(declared)? {
                return Err(invalid("inaccessible/private virtual helper"));
            }
            let declaring = p
                .family_index(&p.helpers[&declared].0.owner)
                .ok_or_else(|| invalid("missing declaration layer"))?;
            let mut selected = declared;
            for layer in 0..=declaring {
                if let Some(candidate) = declaration(layer) {
                    if visibility(candidate)? & 2 == 0 {
                        selected = candidate;
                        break;
                    }
                }
            }
            selected
        }
        _ => {
            return Err(invalid(
                "Activity instance helper requires direct, super or virtual invoke",
            ))
        }
    };
    Ok(Some(resolved))
}

fn missing_resource(id: u32) -> ArmrError {
    unsupported(format!("Resources$NotFoundException: missing or incompatible resource {id:#010x} (resource not resolved)"))
}
fn text(p: &ManagedProgram, value: Value, locale: Option<ResourceLocale>) -> Result<&str> {
    match value {
        Value::OwnPackage => p
            .manifest_package
            .as_deref()
            .ok_or_else(|| invalid("missing application package")),
        Value::OwnVersionName => p
            .version_name
            .as_deref()
            .ok_or_else(|| invalid("missing application version name")),
        Value::Str(i) => p
            .strings
            .get(i)
            .map(String::as_str)
            .ok_or_else(|| invalid("invalid DEX string")),
        Value::ResourceText(id) if id >> 24 == 1 => framework_text::get(id, locale)
            .ok_or_else(|| unsupported("framework string or locale not modeled")),
        Value::ResourceText(id) => p
            .resources
            .as_ref()
            .and_then(|r| r.get_for_locale(id, locale))
            .map(|t| t.text)
            .ok_or_else(|| missing_resource(id)),
        _ => Err(invalid("managed argument is not a String")),
    }
}
impl Host {
    fn ensure_static_init(
        &mut self,
        program: &ManagedProgram,
        class: &str,
        own_initializer_access: bool,
        depth: usize,
    ) -> Result<()> {
        use StaticInitState::{Failed, Initializing, Ready};
        // Old stateless helper paths have no initializer state to create.
        if program.static_slots.is_empty() && program.class_initializers.is_empty() {
            return Ok(());
        }
        match self.static_states.get(class).copied() {
            Some(Ready) => return Ok(()),
            Some(Failed) => return Err(invalid("class initialization previously failed")),
            Some(Initializing) if own_initializer_access => return Ok(()),
            Some(Initializing) => {
                return Err(invalid(
                    "recursive class initialization outside its own initializer",
                ))
            }
            None => {}
        }
        self.static_states.insert(class.to_owned(), Initializing);
        let result = (|| {
            // The proven immediate superclass must complete before the
            // root's encoded fields and initializer. A failure is latched
            // in both classes, not bypassed by a later root active use.
            if let Some(base) = program.verified_static_base(class) {
                self.ensure_static_init(program, base, false, depth + 1)?;
            }
            // DEX encoded values are assigned exactly once before this class's
            // own initializer. No field storage from a prior launch is reused.
            for (index, slot) in program
                .static_slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.owner == class)
            {
                *self
                    .static_values
                    .get_mut(index)
                    .ok_or_else(|| invalid("invalid static field storage"))? =
                    static_initial_value(slot)?;
            }
            // Only the exact declaring class's bounded initializer runs.
            // Deeper inheritance and platform side effects remain unsupported.
            if let Some(init) = program.class_initializers.get(class) {
                if init.owner != class
                    || !init.is_static
                    || init.inputs != 0
                    || !init.tries.is_empty()
                {
                    return Err(invalid("invalid class initializer body"));
                }
                if self
                    .method(program, init, Frame::ClassInitializer, &[], depth)?
                    .is_some()
                {
                    return Err(invalid("class initializer must return void"));
                }
            }
            Ok(())
        })();
        self.static_states.insert(
            class.to_owned(),
            if result.is_ok() { Ready } else { Failed },
        );
        result
    }
    fn require_static_ready(&self, class: &str) -> Result<()> {
        match self.static_states.get(class).copied() {
            Some(StaticInitState::Ready) => Ok(()),
            Some(StaticInitState::Failed) => Err(invalid("class initialization previously failed")),
            _ => Err(invalid("base class is not initialized")),
        }
    }

    fn inflate(&mut self, p: &ManagedProgram, id: u32) -> Result<usize> {
        let resources = p
            .resources
            .as_ref()
            .ok_or_else(|| unsupported("layout needs an APK resource table"))?;
        let path = resources
            .layout_path(id, self.locale)
            .ok_or_else(|| unsupported("unresolved layout resource"))?;
        let bytes = p
            .layouts
            .get(path)
            .ok_or_else(|| unsupported("compiled layout not in same bounded APK"))?;
        if let Some(weighted) = armr_package::read_weighted_layout(
            bytes,
            resources,
            self.locale,
            p.explicit_window_theme,
        )? {
            return self.views.inflate_weighted(weighted);
        }
        let layout = armr_package::read_text_layout(bytes, resources, self.locale)?;
        self.views.inflated_text(layout)
    }
    fn invoke(
        &mut self,
        opcode: u8,
        target: &ManagedRef,
        params: &[Value],
        program: &ManagedProgram,
        frame: Frame,
    ) -> Result<Option<Value>> {
        use HostMethod::*;
        use Value::*;
        let constructor = matches!(frame, Frame::Constructor | Frame::BaseConstructor);
        let activity_owner = target.class == program.class
            || target.class == BASE
            || is_activity_base(program, &target.class);
        let host = host_method(opcode, target, program);
        if let Some(provider) = self
            .jint_provider
            .as_mut()
            .filter(|_| system_load_call(opcode, target))
        {
            let [value] = params else {
                return Err(invalid("System.loadLibrary requires one String argument"));
            };
            let logical = text(program, *value, self.locale)?;
            if logical.is_empty() {
                return Err(invalid("empty library name"));
            }
            provider.load_library(logical)?;
            return Ok(None);
        }
        // The verified virtual target exists, but the runtime receiver can be null.
        if opcode == 0x6e && host.is_some() && matches!(params.first(), Some(Int(0) | NullBundle)) {
            return Ok(Some(Exception(JavaException::NullPointer)));
        }
        // An Application inherits Context, not Activity. Keep exact owner and
        // receiver compatibility even though these methods share implementation.
        let context_receiver = match params.first() {
            Some(Activity) => activity_owner || target.class == "android/content/Context",
            Some(Application) => matches!(
                target.class.as_str(),
                "android/app/Application" | "android/content/Context"
            ),
            _ => false,
        };
        match (host, params) {
            (Some(FindView), [Activity, Int(id)]) if activity_owner => {
                return Ok(Some(self.views.find(None, *id)?.map_or(NullBundle, View)))
            }
            (Some(FindView), [View(i), Int(id)]) if self.views.class_is(*i, &target.class)? => {
                return Ok(Some(
                    self.views.find(Some(*i), *id)?.map_or(NullBundle, View),
                ))
            }
            (Some(GetInflater), [Activity]) if self.super_created => return Ok(Some(Inflater)),
            (Some(Inflate), [Inflater, Int(id), Int(0)]) if self.super_created => {
                return Ok(Some(View(self.inflate(program, *id as u32)?)))
            }
            (Some(ContentResource), [Activity, Int(id)]) if self.super_created => {
                let view = self.inflate(program, *id as u32)?;
                self.views.attach(view)?;
            }
            (Some(GetApplicationContext), [_]) if self.constructed && context_receiver => {
                return Ok(Some(Application));
            }
            (Some(GetPackageManager), [_]) if self.constructed && context_receiver => {
                return Ok(Some(PackageManager));
            }
            (Some(GetPackageName), [_]) if self.constructed && context_receiver => {
                return Ok(Some(OwnPackage));
            }
            (Some(GetApplicationInfo), [_]) if self.constructed && context_receiver => {
                if program.manifest_package.is_none() {
                    return Err(invalid("missing application package"));
                }
                return Ok(Some(ApplicationInfo));
            }
            (Some(LongVersion), [PackageInfo]) => return Ok(Some(Long(program.version as i64))),
            (Some(LookupInfo), [PackageManager, requested, Int(0)]) => {
                let name = text(program, *requested, self.locale)?;
                return Ok(Some(if Some(name) == program.manifest_package.as_deref() {
                    PackageInfo
                } else {
                    Exception(JavaException::MissingPackage)
                }));
            }
            (Some(LookupInfo), [PackageManager, _, Int(_)]) => {
                return Err(unsupported(
                    "package lookup flags beyond zero are not modeled",
                ))
            }
            (Some(TextInit), [View(i), Activity]) if self.constructed && self.super_created => {
                self.views.initialize(*i, views::Kind::Text)?;
                self.views.text(*i, "")?;
            }
            (Some(SetTextId), [View(i), Int(id)]) => {
                let id = *id as u32;
                let label = match text(program, ResourceText(id), self.locale) {
                    Ok(s) => s,
                    Err(e) if id >> 24 == 1 => return Err(e),
                    Err(_) => return Ok(Some(Exception(JavaException::MissingResource))),
                };
                self.views.text(*i, label)?;
            }
            (Some(SetTextString), [View(i), value]) => {
                let label = if *value == Int(0) {
                    ""
                } else {
                    text(program, *value, self.locale)?
                };
                self.views.text(*i, label)?;
            }
            (Some(ViewInit), [View(i), Activity]) if self.constructed && self.super_created => {
                self.views.initialize(*i, views::Kind::Base)?;
            }
            (Some(FrameInit), [View(i), Activity]) if self.constructed && self.super_created => {
                self.views.initialize(*i, views::Kind::Frame)?;
            }
            (Some(ParamsInit), [View(i), Int(w), Int(h), Int(g)]) => {
                self.views.params(*i, *w, *h, *g)?;
            }
            (Some(AddView), [View(p), View(child), View(params)]) => {
                self.views.add(*p, *child, *params)?;
            }
            (Some(RemoveView), [View(p), View(child)]) => {
                self.views.remove(*p, *child)?;
            }
            (Some(ViewBackground), [View(i), Int(color)])
                if self.views.class_is(*i, &target.class)? =>
            {
                self.views.background(*i, *color)?;
            }
            (Some(SetId), [View(i), Int(id)]) if self.views.class_is(*i, &target.class)? => {
                self.views.set_id(*i, *id)?
            }
            (Some(GetId), [View(i)]) if self.views.class_is(*i, &target.class)? => {
                return Ok(Some(Int(self.views.id(*i)?)))
            }
            (Some(Listener), [View(i), owner]) if self.views.class_is(*i, &target.class)? => {
                let on =
                    match owner {
                        Activity if program.on_click.is_some() => true,
                        Int(0) | NullBundle => false,
                        _ => return Err(unsupported(
                            "listener must be the Activity implementing OnClickListener or null",
                        )),
                    };
                self.views.listen(*i, on)?;
            }
            (Some(SetContent), [Activity, View(i)])
                if self.super_created && self.app.phase() != armr_android::Phase::Destroyed =>
            {
                self.views.attach(*i)?;
            }
            (Some(ArrayCopy), [src, Int(a), dst, Int(b), Int(count)]) => {
                match self.arrays.copy(*src, *a, *dst, *b, *count) {
                    Ok(()) => (),
                    Err(arrays::Fault::Java(e)) => return Ok(Some(Exception(e))),
                    Err(arrays::Fault::Model(e)) => return Err(e),
                }
            }
            (Some(WallMillis), []) => {
                use std::time::{SystemTime, UNIX_EPOCH};
                let now = match SystemTime::now().duration_since(UNIX_EPOCH) {
                    Ok(d) => d.as_millis() as i64,
                    Err(e) => -(e.duration().as_millis() as i64),
                };
                return Ok(Some(Long(now)));
            }
            (Some(MonotonicNanos), []) => {
                use std::{sync::OnceLock, time::Instant};
                static ORIGIN: OnceLock<Instant> = OnceLock::new();
                return Ok(Some(Long(
                    ORIGIN.get_or_init(Instant::now).elapsed().as_nanos() as i64,
                )));
            }
            (Some(Init), [Activity])
                if !self.constructed
                    && ((frame == Frame::Constructor && program.activity_bases.is_empty())
                        || (frame == Frame::BaseConstructor && !self.base_started.is_empty())) =>
            {
                self.constructed = true;
            }
            (Some(Create), [Activity, NullBundle])
                if frame == Frame::Create && self.constructed && !self.super_created =>
            {
                self.app
                    .transition(MAIN, Event::Create)
                    .map_err(|_| invalid("invalid Activity create transition"))?;
                self.super_created = true;
            }
            (Some(Destroy), [Activity]) if frame == Frame::Destroy && !self.super_destroyed => {
                self.super_destroyed = true
            }
            (Some(Foreground(level)), [Activity])
                if frame == Frame::Foreground(level) && !self.super_foreground =>
            {
                self.super_foreground = true;
            }
            (Some(IsFinishing), [Activity]) if self.constructed => {
                return Ok(Some(Int(i32::from(self.finish_requested))));
            }
            (Some(IsDestroyed), [Activity]) if self.constructed => {
                return Ok(Some(Int(i32::from(
                    self.app.phase() == armr_android::Phase::Destroyed,
                ))));
            }
            (Some(GetIntent), [Activity]) if !constructor && self.constructed => {
                return Ok(Some(
                    self.current_intent
                        .map(Value::Intent)
                        .unwrap_or(Value::ObjectNull),
                ))
            }
            (Some(SetIntent), [Activity, value]) if !constructor && self.constructed => {
                self.current_intent = if objects::is_null(*value) {
                    None
                } else if let Intent(id) = *value {
                    if id >= self.intents.len() {
                        return Err(invalid("invalid Intent identity"));
                    }
                    Some(id)
                } else {
                    return Err(invalid(
                        "setIntent requires an exact delivered Intent or null",
                    ));
                };
            }
            (Some(NewIntent), [Activity, Intent(id)])
                if frame == Frame::NewIntent(*id)
                    && self.app.phase() == armr_android::Phase::Paused
                    && !self.super_new_intent
                    && *id < self.intents.len() =>
            {
                self.super_new_intent = true;
            }
            (Some(GetResources), [_]) if self.constructed && context_receiver => {
                return Ok(Some(Resources))
            }
            (Some(ReadString), [receiver, Int(id)])
                if (target.class == "android/content/res/Resources" && *receiver == Resources)
                    || (target.class != "android/content/res/Resources"
                        && *receiver == Activity
                        && self.constructed) =>
            {
                let value = ResourceText(*id as u32);
                if text(program, value, self.locale).is_err() {
                    if (*id as u32) >> 24 == 1 {
                        return Err(unsupported("framework resource not modeled"));
                    }
                    return Ok(Some(Exception(JavaException::MissingResource)));
                }
                return Ok(Some(value));
            }
            (Some(ReadInt), [Resources, Int(id)]) => {
                let id = *id as u32;
                let Some(v) = program
                    .resources
                    .as_ref()
                    .and_then(|r| r.integer_for_locale(id, self.locale))
                else {
                    if id >> 24 == 1 {
                        return Err(unsupported("framework resource not modeled"));
                    }
                    return Ok(Some(Exception(JavaException::MissingResource)));
                };
                return Ok(Some(Int(v as i32)));
            }
            (Some(ReadBool), [Resources, Int(id)]) => {
                let id = *id as u32;
                let Some(v) = program
                    .resources
                    .as_ref()
                    .and_then(|r| r.boolean_for_locale(id, self.locale))
                else {
                    if id >> 24 == 1 {
                        return Err(unsupported("framework resource not modeled"));
                    }
                    return Ok(Some(Exception(JavaException::MissingResource)));
                };
                return Ok(Some(Int(i32::from(v))));
            }
            (Some(IntExtra), [Intent(id), key, Int(fallback)]) => {
                let extras = self
                    .intents
                    .get(*id)
                    .ok_or_else(|| invalid("invalid Intent identity"))?;
                let value = if objects::is_null(*key) {
                    *fallback
                } else {
                    extras
                        .get(text(program, *key, self.locale)?)
                        .copied()
                        .unwrap_or(*fallback)
                };
                return Ok(Some(Int(value)));
            }
            (Some(HasExtra), [Intent(id), key]) => {
                let extras = self
                    .intents
                    .get(*id)
                    .ok_or_else(|| invalid("invalid Intent identity"))?;
                let present = !objects::is_null(*key)
                    && extras.contains_key(text(program, *key, self.locale)?);
                return Ok(Some(Int(i32::from(present))));
            }
            (Some(IntExtra | HasExtra), [receiver, ..]) if objects::is_null(*receiver) => {
                return Ok(Some(Exception(JavaException::NullPointer)))
            }
            (Some(Finish), [Activity]) if !constructor && self.constructed => {
                self.finish_requested = true
            }
            (Some(LogInfo), [tag, message]) => {
                let a = text(program, *tag, self.locale)?;
                let b = text(program, *message, self.locale)?;
                self.log_bytes += a.len() + b.len();
                if self.logs.len() >= 32 || self.log_bytes > 32 * 1024 {
                    return Err(unsupported("managed pilot log budget exceeded"));
                }
                self.logs.push((a.to_owned(), b.to_owned()));
                // An immediately consumed Java integer result is unsupported;
                // no invented Android log return value is exposed.
            }
            _ => {
                return Err(unsupported(format!(
                "unsupported managed invocation or register types: {}.{}{} (opcode {opcode:#x})",
                target.class, target.name, target.signature
            )))
            }
        }
        Ok(None)
    }
    fn lifecycle(
        &mut self,
        program: &ManagedProgram,
        idx: usize,
        event: Event,
        name: &str,
    ) -> Result<()> {
        self.app
            .transition(MAIN, event)
            .map_err(|_| invalid("invalid Activity foreground transition"))?;
        if let Some(body) = program.foreground.get(idx).and_then(Option::as_ref) {
            self.family_lifecycle_started
                .retain(|(phase, _)| *phase != idx as u8 + 1);
            self.super_foreground = false;
            self.method(program, body, Frame::Foreground(idx), &[Value::Activity], 0)?;
            if !self.super_foreground {
                return Err(invalid(&format!(
                    "SuperNotCalledException: Activity.{name}() not called"
                )));
            }
        }
        Ok(())
    }
    fn deliver_top_intent(
        &mut self,
        p: &ManagedProgram,
        extras: BTreeMap<String, i32>,
    ) -> Result<()> {
        if self.app.phase() != armr_android::Phase::Paused
            || self.finish_requested
            || self.intents.len() != 1
        {
            return Err(invalid(
                "same-top Intent delivery requires one live paused Activity and one new Intent",
            ));
        }
        let id = self.intents.len();
        self.intents.push(extras);
        self.super_new_intent = false;
        self.family_lifecycle_started
            .retain(|(phase, _)| *phase != 6);
        if let Some(body) = &p.on_new_intent {
            self.method(
                p,
                body,
                Frame::NewIntent(id),
                &[Value::Activity, Value::Intent(id)],
                0,
            )?;
        }
        // Unlike onResume/onPause, the AOSP callback does not require super.
        // No implicit replacement of getIntent; the guest controls setIntent.
        self.intent_redeliveries += 1;
        Ok(())
    }
    fn invoke_native_object(
        &mut self,
        p: &ManagedProgram,
        body: &ManagedBody,
        op: u8,
        id: usize,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use armr_package::ManagedObjectType as T;
        let m = objects::admit_native_call(p, &body.owner, op, id, args.len())?;
        if objects::is_null(args[0]) {
            return Ok(Some(Value::Exception(JavaException::NullPointer)));
        }
        let Value::Object(receiver) = args[0] else {
            return Err(invalid(
                "native instance requires exact initialized managed receiver",
            ));
        };
        self.objects.ready(receiver, m.class)?;
        let argument = match self.objects.typed_value(T::Ref(m.class), args[1])? {
            Value::Object(id) => Some(id),
            Value::ObjectNull => None,
            _ => return Err(invalid("native instance wrong reference argument")),
        };
        let Value::Int(selector) = args[2] else {
            return Err(invalid("native instance requires exact int selector"));
        };
        let target = &p.refs[id];
        let call = NativeObjectCall {
            owner: &target.class,
            method: &target.name,
            descriptor: &target.signature,
            receiver: self.objects.native_id(receiver)?,
            argument: argument.map(|id| self.objects.native_id(id)).transpose()?,
            selector,
        };
        let mut fields = OwnedFields::new(
            p,
            &mut self.objects,
            &mut self.static_values,
            &self.static_states,
            call.receiver,
            call.argument,
        );
        let result = self
            .jint_provider
            .as_mut()
            .ok_or_else(|| unsupported("missing instance JNI provider"))?
            .invoke_instance_object(call, &mut fields)?;
        let value = match (m.returns_ref, result) {
            (false, NativeObjectResult::Int(n)) => Value::Int(n),
            (true, NativeObjectResult::Ref(None)) => Value::ObjectNull,
            (true, NativeObjectResult::Ref(Some(id))) => {
                fields.result_ready(id, m.class)?;
                Value::Object(id.index())
            }
            _ => {
                return Err(invalid(
                    "native instance result is not exact declared kind or exposed identity",
                ))
            }
        };
        Ok(Some(value))
    }
    fn typed_call_value(
        &self,
        program: &ManagedProgram,
        ty: ManagedObjectType,
        value: Value,
    ) -> Result<Value> {
        if ty == ManagedObjectType::String {
            if objects::is_null(value) {
                return Ok(Value::ObjectNull);
            }
            text(program, value, self.locale)?;
            return Ok(value);
        }
        self.objects.typed_value(ty, value)
    }
    fn typed_frame(ty: ManagedObjectType) -> Frame {
        match ty {
            ManagedObjectType::Void => Frame::StaticVoid,
            ManagedObjectType::Int => Frame::StaticInt,
            ty @ (ManagedObjectType::String
            | ManagedObjectType::Ref(_)
            | ManagedObjectType::ArrayRef(_)) => Frame::Reference(ty),
        }
    }
    fn invoke_exact_helper(
        &mut self,
        program: &ManagedProgram,
        id: usize,
        args: &[Value],
        depth: usize,
    ) -> Result<Option<Value>> {
        let (body, sig) = program
            .helpers
            .get(&id)
            .ok_or_else(|| invalid("missing exact app helper body"))?;
        let receiver = usize::from(!body.is_static);
        if args.len() != body.inputs
            || args.len() != receiver + sig.params.len()
            || (!body.is_static && (!self.constructed || args.first() != Some(&Value::Activity)))
        {
            return Err(invalid(
                "app helper called with wrong opcode, receiver, or arguments",
            ));
        }
        let mut values = [Value::Unset; 5];
        let values = values
            .get_mut(..args.len())
            .ok_or_else(|| invalid("helper argument words exceed call bound"))?;
        values[..receiver].copy_from_slice(&args[..receiver]);
        for ((&ty, &arg), dst) in sig
            .params
            .iter()
            .zip(&args[receiver..])
            .zip(&mut values[receiver..])
        {
            *dst = self.typed_call_value(program, ty, arg)?;
        }
        // No callee initialization or effects before all args are checked.
        if body.is_static {
            self.ensure_static_init(program, &body.owner, false, depth + 1)?;
        }
        self.method_internal_id(
            program,
            body,
            Self::typed_frame(sig.result),
            values,
            depth + 1,
            Some(id),
        )
    }
    fn invoke_initializer_helper(
        &mut self,
        program: &ManagedProgram,
        caller: &ManagedBody,
        op: u8,
        id: usize,
        args: &[Value],
        depth: usize,
    ) -> Result<Option<Value>> {
        let allowed = program
            .ordinary_initializer_helpers
            .get(&caller.owner)
            .ok_or_else(|| invalid("missing ordinary initializer helper closure"))?;
        let root = program
            .class_initializers
            .get(&caller.owner)
            .is_some_and(|b| std::ptr::eq(b, caller));
        let caller_helper = allowed.iter().any(|key| {
            program
                .helpers
                .get(key)
                .is_some_and(|(b, _)| std::ptr::eq(b, caller))
        });
        let (body, sig) = program
            .helpers
            .get(&id)
            .ok_or_else(|| invalid("missing exact ordinary initializer helper"))?;
        if op != 0x71
            || !(root || caller_helper)
            || !allowed.contains(&id)
            || body.owner != caller.owner
            || !body.is_static
            || !sig.is_primitive()
            || sig.result != ManagedObjectType::Int
            || args.len() != body.inputs
            || args.len() != sig.params.len()
            || self.static_states.get(&caller.owner) != Some(&StaticInitState::Initializing)
            || self.jint_provider.is_some()
        {
            return Err(invalid(
                "ordinary initializer helper requires exact active same-class primitive call",
            ));
        }
        let mut values = [Value::Unset; 5];
        let values = values
            .get_mut(..args.len())
            .ok_or_else(|| invalid("ordinary initializer helper exceeds argument bound"))?;
        for (dst, &arg) in values.iter_mut().zip(args) {
            *dst = self.typed_call_value(program, ManagedObjectType::Int, arg)?;
        }
        // Already in this precise owner's initializer. Never start, finish or
        // clear class initialization from the helper; the root latches failure.
        self.method_internal_id(
            program,
            body,
            Frame::InitializerHelperInt,
            values,
            depth + 1,
            Some(id),
        )
    }

    fn invoke_interface(
        &mut self,
        program: &ManagedProgram,
        caller: &ManagedBody,
        call: (usize, usize, Frame),
        args: &[Value],
        depth: usize,
    ) -> Result<Option<Value>> {
        let (id, site, frame) = call;
        let targets = interfaces::admit(program, id, args.len())?;
        let receiver = args[0];
        if objects::is_null(receiver) {
            return Ok(Some(Value::Exception(JavaException::NullPointer)));
        }
        match receiver {
            Value::Activity if self.constructed => {
                let method = targets.activity.ok_or_else(|| {
                    invalid("Activity does not implement exact selected interface")
                })?;
                self.invoke_exact_helper(program, method, args, depth)
            }
            Value::Object(object) => {
                let class = self.objects.class(object)?;
                let method = *targets.objects.get(&class).ok_or_else(|| {
                    invalid("ordinary receiver does not implement exact selected interface")
                })?;
                // The chosen ID is exact, public and validated as a concrete
                // ordinary method. Reuse its established typed invocation.
                self.invoke_object(
                    program,
                    caller,
                    (0x6e, method, site, frame, false),
                    args,
                    depth,
                )
            }
            _ => Err(invalid(
                "interface call requires initialized exact app receiver",
            )),
        }
    }
    fn invoke_ordinary_virtual(
        &mut self,
        program: &ManagedProgram,
        caller: &ManagedBody,
        call: (u8, usize, usize, Frame),
        args: &[Value],
        depth: usize,
    ) -> Result<Option<Value>> {
        let (op, id, site, frame) = call;
        let witness = objects::admit_ordinary_virtual(program, &caller.owner, op, id, args.len())?;
        if objects::is_null(args[0]) {
            return Ok(Some(Value::Exception(JavaException::NullPointer)));
        }
        let Value::Object(receiver) = args[0] else {
            return Err(invalid(
                "ordinary virtual requires exact ready ordinary receiver",
            ));
        };
        let actual = self.objects.class(receiver)?;
        let method = *witness.targets.get(&actual).ok_or_else(|| {
            invalid("ordinary virtual receiver has wrong exact symbolic leaf or identity")
        })?;
        self.invoke_object(
            program,
            caller,
            (0x6e, method, site, frame, true),
            args,
            depth,
        )
    }

    fn invoke_object(
        &mut self,
        program: &ManagedProgram,
        caller: &ManagedBody,
        call: (u8, usize, usize, Frame, bool),
        args: &[Value],
        depth: usize,
    ) -> Result<Option<Value>> {
        use armr_package::ManagedObjectType as T;
        let (op, id, site, frame, virtual_selected) = call;
        let method = objects::admit_call(program, &caller.owner, op, id, args.len())?;
        let receiver = args[0];
        if objects::is_null(receiver) {
            if method.constructor {
                return Err(invalid(
                    "ordinary object constructor needs a fresh allocated receiver",
                ));
            }
            return Ok(Some(Value::Exception(JavaException::NullPointer)));
        }
        let Value::Object(object) = receiver else {
            return Err(invalid(
                "ordinary object invocation requires exact app receiver",
            ));
        };
        let mut values = Vec::with_capacity(args.len());
        values.push(receiver);
        for (&ty, &arg) in method.params.iter().zip(&args[1..]) {
            values.push(self.typed_call_value(program, ty, arg)?);
        }
        if method.constructor {
            let nested = if let Frame::ObjectConstructor(active) = frame {
                let source = objects::body_method(program, caller)
                    .ok_or_else(|| invalid("missing exact active constructor body"))?;
                let plan = source
                    .constructor_plan
                    .as_ref()
                    .ok_or_else(|| invalid("missing exact active constructor witness"))?;
                if active == object {
                    let exact_edge = if plan.super_call {
                        program.app_objects[source.class].parent == Some(method.class)
                    } else {
                        source.class == method.class
                    };
                    if !source.constructor
                        || !exact_edge
                        || !plan.delegated
                        || plan.site != site
                        || plan.target != id
                    {
                        return Err(invalid("delegated constructor requires exact same receiver and verified call site"));
                    }
                    self.objects.require_initializing(object, method.class)?;
                    true
                } else {
                    if !source.constructor
                        || !plan.children.iter().any(|child| {
                            child.call_site == site
                                && child.target == id
                                && program.object_type(child.allocation_type) == Some(method.class)
                        })
                    {
                        return Err(invalid("child constructor requires exact paired allocation and verified call site"));
                    }
                    self.objects.require_parent_ready(active, source.class)?;
                    // begin independently proves the distinct child's exact
                    // dynamic class and fresh Allocated identity.
                    self.objects.begin(object, method.class)?;
                    false
                }
            } else {
                self.objects.begin(object, method.class)?;
                false
            };
            let result = self.method_internal_id(
                program,
                &method.body,
                Frame::ObjectConstructor(object),
                &values,
                depth + 1,
                Some(id),
            );
            match result {
                Ok(None) => {
                    // Keep ParentReady until the outermost constructor returns.
                    // This prevents a delegated return from exposing a partially
                    // initialized object as Ready to an ordinary call or field.
                    let ready = if nested {
                        self.objects.require_parent_ready(object, method.class)
                    } else {
                        self.objects.finish(object, method.class)
                    };
                    if let Err(e) = ready {
                        self.objects.fail(object);
                        return Err(e);
                    }
                    Ok(None)
                }
                Ok(Some(Value::Exception(e))) => {
                    self.objects.fail(object);
                    Ok(Some(Value::Exception(e)))
                }
                Ok(Some(_)) => {
                    self.objects.fail(object);
                    Err(invalid("ordinary object constructor returned a value"))
                }
                Err(e) => {
                    self.objects.fail(object);
                    Err(e)
                }
            }
        } else {
            if virtual_selected {
                if !self.objects.reference_is(object, method.class)? {
                    return Err(invalid(
                        "ordinary virtual receiver has wrong exact declaring class or identity",
                    ));
                }
            } else {
                self.objects.ready(object, method.class)?;
            }
            let frame = Self::typed_frame(method.result);
            let result = self.method_internal_id(
                program,
                &method.body,
                frame,
                &values,
                depth + 1,
                Some(id),
            )?;
            match (method.result, result) {
                (_, Some(Value::Exception(e))) => Ok(Some(Value::Exception(e))),
                (T::Void, None) => Ok(None),
                (ty, Some(value)) => Ok(Some(self.typed_call_value(program, ty, value)?)),
                _ => Err(invalid("ordinary object method result mismatch")),
            }
        }
    }
    fn method(
        &mut self,
        program: &ManagedProgram,
        code: &ManagedBody,
        frame: Frame,
        params: &[Value],
        depth: usize,
    ) -> Result<Option<Value>> {
        let result = self.method_internal(program, code, frame, params, depth)?;
        if let Some(Value::Exception(e)) = result {
            return Err(unsupported(format!(
                "uncaught Java exception: {}",
                e.class()
            )));
        }
        Ok(result)
    }
    fn method_internal(
        &mut self,
        program: &ManagedProgram,
        code: &ManagedBody,
        frame: Frame,
        params: &[Value],
        depth: usize,
    ) -> Result<Option<Value>> {
        self.method_internal_id(program, code, frame, params, depth, None)
    }
    fn method_internal_id(
        &mut self,
        program: &ManagedProgram,
        code: &ManagedBody,
        frame: Frame,
        params: &[Value],
        depth: usize,
        helper_id: Option<usize>,
    ) -> Result<Option<Value>> {
        if depth >= 24 {
            return Err(unsupported("managed call-depth budget exhausted"));
        }
        if params.len() != code.inputs || code.inputs > code.registers {
            return Err(invalid("managed frame argument count mismatch"));
        }
        let mut regs = vec![Value::Unset; code.registers];
        regs[code.registers - code.inputs..].copy_from_slice(params);
        let (cached, fresh);
        let layout: &control::Layout = match helper_id {
            Some(id) if self.cache_helpers => {
                cached = cached_helper_layout(&mut self.helper_layouts, id, code)?;
                cached.as_ref()
            }
            _ => {
                fresh = control::Layout::new(&code.insns)?;
                fresh.validate_tries(code)?;
                &fresh
            }
        };
        let initializer_helper = frame == Frame::InitializerHelperInt;
        let initializer_composition = initializer_helper
            || (frame == Frame::ClassInitializer
                && program
                    .ordinary_initializer_helpers
                    .contains_key(&code.owner));
        if initializer_helper
            && (!helper_id.is_some_and(|id| {
                program
                    .ordinary_initializer_helpers
                    .get(&code.owner)
                    .is_some_and(|set| set.contains(&id))
            }) || self.static_states.get(&code.owner) != Some(&StaticInitState::Initializing))
        {
            return Err(invalid(
                "ordinary initializer helper frame lacks active same-class witness",
            ));
        }
        let mut delivered: Option<JavaException> = None;
        let mut pending: Option<Value> = None;
        let mut pos = 0;
        let fetch = |at: usize| {
            code.insns
                .get(at)
                .copied()
                .ok_or_else(|| invalid("truncated DEX instruction"))
        };
        while pos < code.insns.len() {
            if !layout.is_instruction(pos) {
                return Err(invalid("DEX execution entered data"));
            }
            let site = pos;
            let previous = pending.take();
            let exceptional_entry = delivered.take();
            let w = fetch(pos)?;
            pos += 1;
            self.steps += 1;
            if self.steps > 2048 {
                return Err(unsupported("managed execution budget exhausted"));
            }
            let op = w as u8;
            if (initializer_composition
                && !armr_package::ordinary_initializer_composition_opcode(w, initializer_helper))
                || (!initializer_composition
                    && frame == Frame::ClassInitializer
                    && (!armr_package::managed_class_initializer_opcode(w)
                        || (program.is_ordinary_abstract(&code.owner)
                            && matches!(op, 0x22 | 0x70 | 0x76))))
            {
                return Err(invalid("class initializer attempted unsupported operation"));
            }
            match control::division_step(&mut regs, &code.insns, site, &mut pos)? {
                None => {}
                Some(true) => continue,
                Some(false) => {
                    let e = JavaException::Arithmetic;
                    if let Some(target) = catch_target(code, site, e) {
                        pos = target;
                        delivered = Some(e);
                        continue;
                    }
                    return Ok(Some(Value::Exception(e)));
                }
            }
            // Moving an allocated handle can create an alias for its exact
            // constructor; comparing it before initialization is not permitted.
            if !program.app_objects.is_empty() && matches!(op, 0x32..=0x3d) {
                let ids = if matches!(op, 0x32..=0x37) {
                    [Some(usize::from((w >> 8) & 15)), Some(usize::from(w >> 12))]
                } else {
                    [Some(usize::from(w >> 8)), None]
                };
                for index in ids.into_iter().flatten() {
                    if let Some(Value::Object(id)) = regs.get(index) {
                        self.objects.class(*id)?;
                    }
                }
            }
            if control::step(&mut regs, &code.insns, site, &mut pos, layout)? {
                continue;
            }
            let objects = self
                .objects
                .array_step(program, w, &mut regs, &code.insns, &mut pos);
            let array_step = match objects {
                Ok(false) => self
                    .arrays
                    .step(w, &mut regs, &code.insns, &mut pos, program, layout),
                other => other,
            };
            match array_step {
                Ok(true) => continue,
                Ok(false) => (),
                Err(arrays::Fault::Model(e)) => return Err(e),
                Err(arrays::Fault::Java(e)) => {
                    if let Some(target) = catch_target(code, site, e) {
                        pos = target;
                        delivered = Some(e);
                        continue;
                    }
                    return Ok(Some(Value::Exception(e)));
                }
            }
            match op {
                0x1f | 0x20 => {
                    let type_id = fetch(pos)?;
                    pos += 1;
                    let src = if op == 0x1f { w >> 8 } else { w >> 12 };
                    let v = *regs
                        .get(usize::from(src))
                        .ok_or_else(|| invalid("invalid reference type source register"))?;
                    let is_null = objects::is_null(v);
                    let matches = if let Some(class) =
                        program.object_reference_type(usize::from(type_id))
                    {
                        if !objects::class_accessible(&code.owner, &program.app_objects[class]) {
                            return Err(invalid("inaccessible ordinary object reference class"));
                        }
                        match v {
                            Value::Object(id) => self.objects.reference_is(id, class)?,
                            v if objects::is_null(v) => false,
                            Value::Long(_) | Value::Int(_) | Value::Unset | Value::WideHigh => {
                                return Err(invalid(
                                    "primitive used as an ordinary object reference",
                                ))
                            }
                            _ => false,
                        }
                    } else {
                        let ty = view_types::target(program, type_id)?;
                        match v {
                            Value::View(i) => self.views.class_is(i, ty)?,
                            v if objects::is_null(v) => false,
                            Value::Long(_) | Value::Int(_) | Value::Unset | Value::WideHigh => {
                                return Err(invalid("primitive used as a View reference"))
                            }
                            _ => false,
                        }
                    };
                    if op == 0x20 {
                        *regs
                            .get_mut(usize::from((w >> 8) & 15))
                            .ok_or_else(|| invalid("invalid instanceof destination"))? =
                            Value::Int(i32::from(matches));
                    } else if !is_null && !matches {
                        let e = JavaException::ClassCast;
                        if let Some(to) = catch_target(code, site, e) {
                            delivered = Some(e);
                            pos = to;
                            continue;
                        }
                        return Ok(Some(Value::Exception(e)));
                    }
                }
                0x0d => {
                    let e = exceptional_entry.ok_or_else(|| {
                        invalid("move-exception outside exceptional handler entry")
                    })?;
                    *regs
                        .get_mut(usize::from(w >> 8))
                        .ok_or_else(|| invalid("bad exception register"))? = Value::Exception(e);
                }
                0x27 => {
                    let Some(Value::Exception(e)) = regs.get(usize::from(w >> 8)).copied() else {
                        return Err(unsupported("throw needs a modeled Throwable"));
                    };
                    if let Some(target) = catch_target(code, site, e) {
                        pos = target;
                        delivered = Some(e);
                    } else {
                        return Ok(Some(Value::Exception(e)));
                    }
                }
                0x52..=0x6d => {
                    let id = usize::from(fetch(pos)?);
                    pos += 1;
                    let ordinary_field = if program.app_objects.is_empty() {
                        None
                    } else {
                        program.fields.get(id).copied()
                    };
                    if let Some(armr_package::ManagedField::Object { .. }) = ordinary_field {
                        fields::admit(program, code, op, id)?;
                        if let Some(e) =
                            self.objects
                                .field_step(program, (frame, code), id, op, w, &mut regs)?
                        {
                            if let Some(target) = catch_target(code, site, e) {
                                pos = target;
                                delivered = Some(e);
                                continue;
                            }
                            return Ok(Some(Value::Exception(e)));
                        }
                    } else {
                        fields::step(
                            self,
                            program,
                            code,
                            op,
                            w,
                            (id, depth, initializer_helper),
                            &mut regs,
                        )?;
                    }
                }
                0x0b => {
                    let Some(Value::Long(v)) = previous else {
                        return Err(invalid(
                            "move-result-wide requires an immediately preceding long result",
                        ));
                    };
                    control::put_long(&mut regs, w >> 8, v)?;
                }
                0x0a | 0x0c => {
                    let value = previous.ok_or_else(|| {
                        invalid("move-result must immediately follow a matching result")
                    })?;
                    if !matches!(
                        (op, value),
                        (0x0a, Value::Int(_))
                            | (
                                0x0c,
                                Value::Inflater
                                    | Value::OwnPackage
                                    | Value::PackageManager
                                    | Value::PackageInfo
                                    | Value::ApplicationInfo
                                    | Value::OwnVersionName
                                    | Value::Intent(_)
                                    | Value::Activity
                                    | Value::Application
                                    | Value::Resources
                                    | Value::ResourceText(_)
                                    | Value::Str(_)
                                    | Value::View(_)
                                    | Value::PrimitiveArray(_)
                                    | Value::ObjectArray(_)
                                    | Value::Object(_)
                                    | Value::ObjectNull
                                    | Value::NullBundle
                            )
                    ) {
                        return Err(invalid(
                            "move-result kind does not match managed return type",
                        ));
                    }
                    *regs
                        .get_mut(usize::from(w >> 8))
                        .ok_or_else(|| invalid("invalid move-result register"))? = value;
                }
                0x00 if w == 0 => (), // nop
                0x0e if w == 0x000e
                    && !matches!(
                        frame,
                        Frame::StaticInt | Frame::InitializerHelperInt | Frame::Reference(_)
                    ) =>
                {
                    return Ok(None)
                }
                0x0f if matches!(frame, Frame::StaticInt | Frame::InitializerHelperInt) => {
                    match regs.get(usize::from(w >> 8)) {
                        Some(v @ Value::Int(_)) => return Ok(Some(*v)),
                        _ => {
                            return Err(invalid("static helper did not return an initialized int"))
                        }
                    }
                }
                0x11 if matches!(frame, Frame::Reference(_)) => {
                    let Frame::Reference(ty) = frame else {
                        unreachable!()
                    };
                    let value = *regs
                        .get(usize::from(w >> 8))
                        .ok_or_else(|| invalid("bad exact reference return register"))?;
                    return Ok(Some(self.typed_call_value(program, ty, value)?));
                }
                0x0e | 0x0f | 0x11 => {
                    return Err(invalid(
                        "managed return does not match declared method signature",
                    ))
                }
                0x22 => {
                    let type_id = fetch(pos)?;
                    pos += 1;
                    if regs.get(usize::from(w >> 8)).is_none() {
                        return Err(invalid("invalid new-instance destination"));
                    }
                    if let Frame::ObjectConstructor(active) = frame {
                        let method = objects::body_method(program, code)
                            .filter(|m| m.constructor)
                            .ok_or_else(|| {
                                invalid("missing exact allocating ordinary constructor")
                            })?;
                        if !method.constructor_plan.as_ref().is_some_and(|p| {
                            p.children.iter().any(|child| {
                                child.allocation_site == site
                                    && child.allocation_type == usize::from(type_id)
                                    && child.register == usize::from(w >> 8)
                            })
                        }) || program.object_type(usize::from(type_id)).is_none()
                        {
                            return Err(invalid(
                                "ordinary constructor allocation lacks exact paired child witness",
                            ));
                        }
                        self.objects.require_parent_ready(active, method.class)?;
                    }
                    let value = if let Some(class) = program.object_type(usize::from(type_id)) {
                        let info = &program.app_objects[class];
                        if !objects::class_accessible(&code.owner, info) {
                            return Err(invalid("inaccessible ordinary object allocation class"));
                        }
                        if frame == Frame::BaseConstructor && !self.constructed {
                            return Err(invalid(
                                "ordinary allocation before exact Activity parent constructor",
                            ));
                        }
                        let own_init = frame == Frame::ClassInitializer && info.owner == code.owner;
                        self.ensure_static_init(program, &info.owner, own_init, depth + 1)?;
                        self.objects
                            .allocate_in_program(class, &program.app_objects)?
                    } else {
                        if matches!(frame, Frame::ClassInitializer | Frame::BaseConstructor) {
                            return Err(invalid("class initializer or Activity base constructor cannot allocate host View"));
                        }
                        let kind = views::view_type(program, type_id)?;
                        Value::View(self.views.allocate(kind)?)
                    };
                    *regs
                        .get_mut(usize::from(w >> 8))
                        .ok_or_else(|| invalid("invalid new-instance destination"))? = value;
                }
                0x1c => {
                    let id = usize::from(fetch(pos)?);
                    pos += 1;
                    let class = *program.class_literals.get(&id).ok_or_else(|| {
                        invalid("const-class has no admitted exact class identity")
                    })?;
                    *regs
                        .get_mut(usize::from(w >> 8))
                        .ok_or_else(|| invalid("invalid const-class destination register"))? =
                        Value::Class(class);
                }
                0x1a => {
                    // const-string 21c
                    let id = usize::from(fetch(pos)?);
                    pos += 1;
                    if id >= program.strings.len() {
                        return Err(invalid("invalid DEX string reference"));
                    }
                    *regs
                        .get_mut(usize::from(w >> 8))
                        .ok_or_else(|| invalid("invalid string destination register"))? =
                        Value::Str(id);
                }
                0x6e..=0x72 | 0x74..=0x78 => {
                    let id = usize::from(fetch(pos)?);
                    let target = program
                        .refs
                        .get(id)
                        .ok_or_else(|| invalid("invalid DEX method reference"))?;
                    let third = fetch(pos + 1)?;
                    pos += 2;
                    let (call_op, count, slots) =
                        control::invoke_registers(op, w, third, code.outputs)?;
                    let values = control::invoke_arguments(&regs, &slots, count)?;
                    if frame == Frame::ClassInitializer
                        && !initializer_composition
                        && !(call_op == 0x70
                            && program
                                .object_methods
                                .get(&id)
                                .is_some_and(|m| m.constructor))
                    {
                        return Err(invalid(
                            "class initializer may invoke only exact ordinary object constructor",
                        ));
                    }
                    if is_activity_base(program, &code.owner)
                        && (program.native_jint.contains(&id) || system_load_call(call_op, target))
                    {
                        return Err(invalid(
                            "base body cannot call native provider in this managed subset",
                        ));
                    }
                    if frame == Frame::BaseConstructor
                        && expected_family_super(program, code) != Some(id)
                        && !(program.family_dispatch.is_some()
                            && self.constructed
                            && call_op == 0x70
                            && program
                                .object_methods
                                .get(&id)
                                .is_some_and(|m| m.constructor))
                    {
                        return Err(invalid("base constructor cannot call app or host helpers"));
                    }
                    if target.class == BASE
                        && target.name == "<init>"
                        && target.signature == "()V"
                        && !program.activity_bases.is_empty()
                        && !(is_terminal_base_constructor(program, code)
                            && frame == Frame::BaseConstructor
                            && expected_family_super(program, code) == Some(id))
                    {
                        return Err(invalid("root cannot bypass the actual base constructor"));
                    }
                    if program.native_jint.contains(&id) && program.helpers.contains_key(&id) {
                        return Err(invalid(
                            "method reference is both an app helper and a JNI native",
                        ));
                    }
                    pending = if initializer_composition {
                        self.invoke_initializer_helper(
                            program,
                            code,
                            call_op,
                            id,
                            &values[..count],
                            depth,
                        )?
                    } else if let Some(index) = program
                        .activity_bases
                        .iter()
                        .position(|base| base.constructor == id)
                    {
                        let proper_frame = if index == 0 {
                            frame == Frame::Constructor
                        } else {
                            frame == Frame::BaseConstructor
                        };
                        if !proper_frame
                            || constructor_layer(program, code) != Some(index)
                            || expected_family_super(program, code) != Some(id)
                            || call_op != 0x70
                            || count != 1
                            || values[0] != Value::Activity
                            || self.constructed
                            || !self.base_started.insert(index)
                        {
                            return Err(invalid("base constructor requires exact child constructor and the same receiver once"));
                        }
                        let base = program
                            .base_constructors
                            .get(index)
                            .ok_or_else(|| invalid("missing admitted base constructor body"))?;
                        let result = self.method_internal(
                            program,
                            base,
                            Frame::BaseConstructor,
                            &[Value::Activity],
                            depth + 1,
                        )?;
                        if result.is_none()
                            && self.constructed
                            && (index + 1..program.activity_bases.len())
                                .all(|n| self.base_completed.contains(&n))
                        {
                            self.base_completed.insert(index);
                        } else if !matches!(result, Some(Value::Exception(_))) {
                            return Err(invalid(
                                "base constructor did not initialize its verified ancestor chain",
                            ));
                        }
                        result
                    } else if matches!(frame, Frame::ObjectConstructor(_))
                        && target.class == "java/lang/Object"
                        && target.name == "<init>"
                        && target.signature == "()V"
                    {
                        let Frame::ObjectConstructor(receiver) = frame else {
                            unreachable!()
                        };
                        let method = objects::body_method(program, code).ok_or_else(|| {
                            invalid("missing ordinary object constructor body identity")
                        })?;
                        if !method.constructor
                            || !method.constructor_plan.as_ref().is_some_and(|plan| {
                                !plan.delegated && plan.site == site && plan.target == id
                            })
                            || call_op != 0x70
                            || count != 1
                            || values[0] != Value::Object(receiver)
                        {
                            return Err(invalid("Object.<init> requires exact active ordinary object constructor receiver"));
                        }
                        self.objects.parent(receiver, method.class)?;
                        None
                    } else if call_op == 0x72 {
                        self.invoke_interface(
                            program,
                            code,
                            (id, site, frame),
                            &values[..count],
                            depth,
                        )?
                    } else if program.interface_dispatch.contains_key(&id) {
                        return Err(invalid("interface declaration requires invoke-interface"));
                    } else if call_op == 0x6f && program.ordinary_super_dispatch.contains_key(&id) {
                        let caller_class = objects::admit_ordinary_super(
                            program, code, call_op, id, count, slots[0],
                        )?;
                        if values.first() != params.first() {
                            return Err(invalid(
                                "ordinary super requires the original frame receiver identity",
                            ));
                        }
                        let Value::Object(receiver) = values[0] else {
                            return Err(invalid(
                                "ordinary super requires the original ready ordinary leaf receiver",
                            ));
                        };
                        self.objects.ready(receiver, caller_class)?;
                        // Witness selects the direct parent method, not the
                        // most-derived virtual implementation. Preserve this.
                        self.invoke_object(
                            program,
                            code,
                            (0x6e, id, site, frame, true),
                            &values[..count],
                            depth,
                        )?
                    } else if program.ordinary_virtual_dispatch.contains_key(&id) {
                        self.invoke_ordinary_virtual(
                            program,
                            code,
                            (call_op, id, site, frame),
                            &values[..count],
                            depth,
                        )?
                    } else if program.native_objects.contains_key(&id) {
                        self.invoke_native_object(program, code, call_op, id, &values[..count])?
                    } else if program.object_methods.contains_key(&id) {
                        self.invoke_object(
                            program,
                            code,
                            (call_op, id, site, frame, false),
                            &values[..count],
                            depth,
                        )?
                    } else if let Some(call) = family::admit(program, code, call_op, id, count)? {
                        use armr_package::ManagedFamilyTarget;
                        match call.target {
                            ManagedFamilyTarget::Host => {
                                self.invoke(call_op, target, &values[..count], program, frame)?
                            }
                            ManagedFamilyTarget::Helper(resolved) => self.invoke_exact_helper(
                                program,
                                resolved,
                                &values[..count],
                                depth,
                            )?,
                            ManagedFamilyTarget::Lifecycle { method, phase } => {
                                let (_, body) =
                                    program.family_lifecycles.get(&method).ok_or_else(|| {
                                        invalid("missing source-selected lifecycle body")
                                    })?;
                                if family::frame_phase(frame) != Some(phase)
                                    || values.first() != Some(&Value::Activity)
                                    || (phase == 0 && values.get(1) != Some(&Value::NullBundle))
                                    || (phase == 6
                                        && !matches!(frame, Frame::NewIntent(id) if values.get(1) == Some(&Value::Intent(id))))
                                    || !self.family_lifecycle_started.insert((phase, method))
                                {
                                    return Err(invalid("selected family lifecycle requires exact phase/receiver and once-only super call"));
                                }
                                self.method_internal(
                                    program,
                                    body,
                                    frame,
                                    &values[..count],
                                    depth + 1,
                                )?
                            }
                        }
                    } else if let Some(resolved) =
                        resolve_app_helper(program, &code.owner, call_op, id)?
                    {
                        self.invoke_exact_helper(program, resolved, &values[..count], depth)?
                    } else if program.native_jint.contains(&id) {
                        let signature = admitted_static_primitive(
                            call_op,
                            &code.owner,
                            &target.class,
                            &target.name,
                            &target.signature,
                            count,
                            program.native_jint_public.contains(&id),
                        )
                        .ok_or_else(|| invalid("invalid static primitive native call"))?;
                        let args = static_primitive_arguments(&signature, count, &slots, &values)?;
                        self.ensure_static_init(program, &target.class, false, depth + 1)?;
                        let provider = self
                            .jint_provider
                            .as_mut()
                            .ok_or_else(|| unsupported("no native provider"))?;
                        let returned = provider.invoke_static_primitive(
                            &target.class,
                            &target.name,
                            &target.signature,
                            &args,
                        )?;
                        static_primitive_result(signature.result, returned)?
                    } else {
                        self.invoke(call_op, target, &values[..count], program, frame)?
                    };
                    if let Some(Value::Exception(e)) = pending {
                        if let Some(target) = catch_target(code, site, e) {
                            pending = None;
                            pos = target;
                            delivered = Some(e);
                        } else {
                            return Ok(Some(Value::Exception(e)));
                        }
                    }
                }
                _ => {
                    return Err(unsupported(format!(
                        "unsupported managed opcode {op:#04x} at code unit {}",
                        pos - 1
                    )))
                }
            }
        }
        Err(invalid("managed method ended without a final return"))
    }
}
/// Non-executing admission for the pilot's method layouts. This validates
/// widths, branch boundaries and referenced call targets. Runtime register types,
/// path reachability and lifecycle behavior still require running the Activity.
pub fn inspect_owned_layout(path: &Path) -> Result<(String, usize)> {
    let (_, class, count) = inspect_owned_identity_layout(path)?;
    Ok((class, count))
}
/// Reads manifest identity and bytecode from the same opened APK. DEX layout
/// admission is strictly bounded and is not a claim about runtime success.
fn validate_program_layouts(p: &ManagedProgram, allow_jint_provider: bool) -> Result<()> {
    objects::validate_metadata(p, allow_jint_provider)?;
    interfaces::validate(p, allow_jint_provider)?;
    family::validate(p, allow_jint_provider)?;
    if (allow_jint_provider && !p.ordinary_initializer_helpers.is_empty())
        || p.verify_ordinary_initializer_helpers()? != p.ordinary_initializer_helpers
    {
        return Err(invalid(
            "inconsistent exact ordinary initializer helper closure",
        ));
    }
    for (&id, (body, sig)) in &p.helpers {
        let r = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("missing exact helper method reference"))?;
        if r.class != body.owner
            || body.inputs != sig.params.len() + usize::from(!body.is_static)
            || managed_call_signature(
                &r.signature,
                &p.app_objects,
                5 - usize::from(!body.is_static),
                !allow_jint_provider,
            )
            .as_ref()
                != Some(sig)
            || (allow_jint_provider && !sig.is_primitive())
        {
            return Err(invalid("inconsistent exact typed app helper metadata"));
        }
    }
    if p.activity_bases.len() != p.base_constructors.len() || p.activity_bases.len() >= 8 {
        return Err(invalid("inconsistent verified Activity family metadata"));
    }
    let mut owners = std::collections::BTreeSet::from([p.class.as_str()]);
    for (index, base) in p.activity_bases.iter().enumerate() {
        let body = &p.base_constructors[index];
        let next = p
            .activity_bases
            .get(index + 1)
            .map_or(BASE, |b| b.class.as_str());
        let exact_ctor = |id, owner: &str| {
            p.refs.get(id).is_some_and(|r: &ManagedRef| {
                r.class == owner && r.name == "<init>" && r.signature == "()V"
            })
        };
        if !owners.insert(base.class.as_str())
            || body.owner != base.class
            || body.inputs != 1
            || body.is_static
            || body.private
            || body.registers == 0
            || !exact_ctor(base.constructor, &base.class)
            || !exact_ctor(base.super_constructor, next)
            || p.activity_bases
                .get(index + 1)
                .is_some_and(|b| b.constructor != base.super_constructor)
        {
            return Err(invalid(
                "inconsistent exact Activity family constructor chain",
            ));
        }
        armr_package::verify_managed_activity_layer_constructor(
            &base.class,
            next,
            body,
            &p.refs,
            p.family_dispatch.is_some(),
        )?;
        let Some(first) = body.insns.get(..3) else {
            return Err(invalid("missing base constructor first call"));
        };
        let (op, count, slots) =
            control::invoke_registers(first[0] as u8, first[0], first[2], body.outputs)?;
        if op != 0x70
            || count != 1
            || slots[0] != body.registers - 1
            || usize::from(first[1]) != base.super_constructor
        {
            return Err(invalid(
                "base constructor must invoke its exact immediate parent first",
            ));
        }
    }
    if let Some(body) = &p.on_new_intent {
        if allow_jint_provider
            || p.family_index(&body.owner).is_none()
            || body.inputs != 2
            || body.is_static
            || body.private
        {
            return Err(invalid(
                "inconsistent exact managed-only onNewIntent callback",
            ));
        }
    }
    for body in [&p.constructor, &p.on_create]
        .into_iter()
        .chain(p.on_destroy.as_ref())
        .chain(p.on_click.as_ref())
        .chain(p.on_new_intent.as_ref())
        .chain(p.foreground.iter().flatten())
        .chain(p.helpers.values().map(|(body, _)| body))
        .chain(p.object_methods.values().map(|m| &m.body))
        .chain(p.base_constructors.iter())
        .chain(p.family_lifecycles.values().map(|(_, b)| b))
        .chain(p.class_initializers.values())
    {
        control::Layout::new(&body.insns)?.validate_tries(body)?;
        let mut at = 0;
        while at < body.insns.len() {
            let (width, data) = control::span(&body.insns, at)?;
            if data {
                at += width;
                continue;
            }
            let word = body.insns[at];
            let op = word as u8;
            if p.class_initializers
                .get(&body.owner)
                .is_some_and(|init| std::ptr::eq(init, body))
                && (if p.ordinary_initializer_helpers.contains_key(&body.owner) {
                    !armr_package::ordinary_initializer_composition_opcode(word, false)
                } else {
                    !armr_package::managed_class_initializer_opcode(word)
                        || (p.is_ordinary_abstract(&body.owner) && matches!(op, 0x22 | 0x70 | 0x76))
                })
            {
                return Err(invalid("class initializer attempted unsupported operation"));
            }
            if (0x01..=0x09).contains(&op) {
                let (dst, src) =
                    control::move_registers(op, word, &body.insns[at + 1..at + width])?;
                let words = if (0x04..=0x06).contains(&op) { 2 } else { 1 };
                if [dst, src]
                    .iter()
                    .any(|&reg| usize::from(reg) + words > body.registers)
                {
                    return Err(invalid("managed move register exceeds its frame"));
                }
            }
            if (0x52..=0x6d).contains(&op) {
                fields::admit(p, body, op, usize::from(body.insns[at + 1]))?;
            }
            if (0x60..=0x6d).contains(&op) {
                let register = usize::from(word >> 8);
                let width = if matches!(op, 0x61 | 0x68) { 2 } else { 1 };
                if register + width > body.registers {
                    return Err(invalid("static field register exceeds its frame"));
                }
            }
            if op == 0x11 {
                let result = objects::body_method(p, body).map(|m| m.result).or_else(|| {
                    p.helpers
                        .values()
                        .find(|(b, _)| std::ptr::eq(b, body))
                        .map(|(_, s)| s.result)
                });
                if !matches!(
                    result,
                    Some(
                        ManagedObjectType::String
                            | ManagedObjectType::Ref(_)
                            | ManagedObjectType::ArrayRef(_)
                    )
                ) {
                    return Err(invalid("return-object requires an exact typed app method"));
                }
            }
            if op == 0x1c {
                let id = usize::from(body.insns[at + 1]);
                if usize::from(word >> 8) >= body.registers
                    || !p.class_literals.get(&id).is_some_and(|&canonical| {
                        p.types.get(id).is_some()
                            && p.types.get(id) == p.types.get(canonical)
                            && p.class_literals.get(&canonical) == Some(&canonical)
                    })
                {
                    return Err(invalid("invalid const-class register or exact identity"));
                }
            }
            if matches!(op, 0x1f | 0x20) {
                if let Some(class) = p.object_reference_type(usize::from(body.insns[at + 1])) {
                    if !objects::class_accessible(&body.owner, &p.app_objects[class]) {
                        return Err(invalid("inaccessible ordinary object reference class"));
                    }
                } else {
                    view_types::target(p, body.insns[at + 1])?;
                }
            }
            let in_initializer = p
                .class_initializers
                .get(&body.owner)
                .is_some_and(|init| std::ptr::eq(init, body));
            if op == 0x22 {
                if let Some(method) = objects::body_method(p, body).filter(|m| m.constructor) {
                    let allocation_type = usize::from(body.insns[at + 1]);
                    if !method.constructor_plan.as_ref().is_some_and(|plan| {
                        plan.children.iter().any(|child| {
                            child.allocation_site == at
                                && child.allocation_type == allocation_type
                                && child.register == usize::from(word >> 8)
                        })
                    }) || p.object_type(allocation_type).is_none()
                    {
                        return Err(invalid(
                            "ordinary constructor allocation lacks exact paired child witness",
                        ));
                    }
                }
                if let Some(class) = p.object_type(usize::from(body.insns[at + 1])) {
                    if !objects::class_accessible(&body.owner, &p.app_objects[class]) {
                        return Err(invalid("inaccessible ordinary object allocation class"));
                    }
                } else {
                    if in_initializer || constructor_layer(p, body).is_some_and(|i| i > 0) {
                        return Err(invalid(
                            "class initializer cannot allocate unmodeled object",
                        ));
                    }
                    views::view_type(p, body.insns[at + 1])?;
                }
            }
            if op == 0x23 {
                if let Some(component) = p.object_array_type(usize::from(body.insns[at + 1])) {
                    if !objects::class_accessible(&body.owner, &p.app_objects[component]) {
                        return Err(invalid("inaccessible ordinary array component class"));
                    }
                } else {
                    arrays::array_type(p, body.insns[at + 1])?;
                }
                if usize::from((word >> 8) & 15) >= body.registers
                    || usize::from(word >> 12) >= body.registers
                {
                    return Err(invalid("array allocation register exceeds its frame"));
                }
            }
            if matches!(op, 0x46 | 0x4d) {
                if p.app_objects.is_empty() {
                    return Err(unsupported(
                        "object array requires admitted ordinary app objects",
                    ));
                }
                let spec = body.insns[at + 1];
                if [word >> 8, spec & 0xff, spec >> 8]
                    .into_iter()
                    .any(|r| usize::from(r) >= body.registers)
                {
                    return Err(invalid("object array register exceeds its frame"));
                }
            }
            if let Some(call_op) = control::invoke_kind(op) {
                let (_, count, slots) =
                    control::invoke_registers(op, word, body.insns[at + 2], body.outputs)?;
                if slots[..count].iter().any(|&r| r >= body.registers) {
                    return Err(invalid("invoke references a register outside its frame"));
                }
                let id = usize::from(body.insns[at + 1]);
                let target = p
                    .refs
                    .get(id)
                    .ok_or_else(|| invalid("invalid DEX method reference"))?;
                if allow_jint_provider
                    && matches!(
                        host_method(call_op, target, p),
                        Some(HostMethod::SetIntent | HostMethod::HasExtra | HostMethod::NewIntent)
                    )
                {
                    return Err(unsupported(
                        "new Intent operations require the explicit managed-only route",
                    ));
                }
                if target.name == "onNewIntent"
                    && target.signature == "(Landroid/content/Intent;)V"
                    && (allow_jint_provider
                        || call_op != 0x6f
                        || family::phase_of(p, body) != Some(6))
                {
                    return Err(invalid("onNewIntent super call outside exact callback"));
                }
                if in_initializer
                    && !(if let Some(allowed) = p.ordinary_initializer_helpers.get(&body.owner) {
                        call_op == 0x71 && allowed.contains(&id)
                    } else {
                        call_op == 0x70 && p.object_methods.get(&id).is_some_and(|m| m.constructor)
                    })
                {
                    return Err(invalid(
                        "class initializer may invoke only exact ordinary object constructor",
                    ));
                }
                if is_activity_base(p, &body.owner)
                    && (p.native_jint.contains(&id) || system_load_call(call_op, target))
                {
                    return Err(invalid(
                        "base body cannot call native provider in this managed subset",
                    ));
                }
                if constructor_layer(p, body).is_some_and(|i| i > 0)
                    && expected_family_super(p, body) != Some(id)
                    && !(p.family_dispatch.is_some()
                        && call_op == 0x70
                        && p.object_methods.get(&id).is_some_and(|m| m.constructor))
                {
                    return Err(invalid("base constructor cannot call app or host helpers"));
                }
                if p.native_jint.contains(&id) && p.helpers.contains_key(&id) {
                    return Err(invalid(
                        "method reference is both an app helper and a JNI native",
                    ));
                }
                if let Some(index) = p
                    .activity_bases
                    .iter()
                    .position(|base| base.constructor == id)
                {
                    if constructor_layer(p, body) != Some(index)
                        || expected_family_super(p, body) != Some(id)
                        || call_op != 0x70
                        || count != 1
                        || slots[0] != body.registers - body.inputs
                        || p.base_constructors.get(index).is_none()
                        || p.helpers.contains_key(&id)
                        || p.native_jint.contains(&id)
                    {
                        return Err(invalid(
                            "base constructor must be invoked directly once on exact child this",
                        ));
                    }
                } else if target.class == BASE
                    && target.name == "<init>"
                    && target.signature == "()V"
                    && !p.activity_bases.is_empty()
                    && !(is_terminal_base_constructor(p, body)
                        && expected_family_super(p, body) == Some(id)
                        && call_op == 0x70
                        && count == 1
                        && slots[0] == body.registers - body.inputs)
                {
                    return Err(invalid("root cannot bypass the actual base constructor"));
                } else if target.class == "java/lang/Object"
                    && target.name == "<init>"
                    && target.signature == "()V"
                    && objects::body_method(p, body).is_some_and(|m| m.constructor)
                {
                    if !objects::body_method(p, body)
                        .and_then(|m| m.constructor_plan.as_ref())
                        .is_some_and(|plan| !plan.delegated && plan.site == at && plan.target == id)
                        || call_op != 0x70
                        || count != 1
                        || slots[0] != body.registers - body.inputs
                    {
                        return Err(invalid("ordinary object constructor must first invoke Object.<init> on exact this"));
                    }
                } else if call_op == 0x72 {
                    interfaces::admit(p, id, count)?;
                } else if p.interface_dispatch.contains_key(&id) {
                    return Err(invalid("interface declaration requires invoke-interface"));
                } else if call_op == 0x6f && p.ordinary_super_dispatch.contains_key(&id) {
                    objects::admit_ordinary_super(p, body, call_op, id, count, slots[0])?;
                } else if p.ordinary_virtual_dispatch.contains_key(&id) {
                    objects::admit_ordinary_virtual(p, &body.owner, call_op, id, count)?;
                    if objects::body_method(p, body).is_some_and(|m| m.constructor) {
                        return Err(invalid(
                            "ordinary inherited virtual call is not admitted in constructor",
                        ));
                    }
                } else if p.native_objects.contains_key(&id) {
                    if !allow_jint_provider {
                        return Err(unsupported(
                            "instance JNI requires explicit native provider",
                        ));
                    }
                    objects::admit_native_call(p, &body.owner, call_op, id, count)?;
                } else if p.object_methods.contains_key(&id) {
                    let callee = objects::admit_call(p, &body.owner, call_op, id, count)?;
                    if !callee.constructor && p.app_objects[callee.class].access & 0x400 != 0 {
                        return Err(invalid(
                            "ordinary inherited method requires exact virtual dispatch witness",
                        ));
                    }
                    if let Some(caller) = objects::body_method(p, body).filter(|m| m.constructor) {
                        let plan = caller
                            .constructor_plan
                            .as_ref()
                            .ok_or_else(|| invalid("missing exact ordinary constructor witness"))?;
                        let exact_edge = if plan.super_call {
                            p.app_objects[caller.class].parent == Some(callee.class)
                        } else {
                            caller.class == callee.class
                        };
                        let delegation = exact_edge
                            && plan.delegated
                            && plan.target == id
                            && plan.site == at
                            && slots[0] == body.registers - body.inputs;
                        let child = plan.children.iter().any(|child| {
                            child.target == id
                                && child.call_site == at
                                && child.register == slots[0]
                                && p.object_type(child.allocation_type) == Some(callee.class)
                        });
                        if !callee.constructor || !(delegation || child) {
                            return Err(invalid("ordinary constructor must call verified same-class delegation or exact paired child constructor"));
                        }
                    }
                } else if family::admit(p, body, call_op, id, count)?.is_some() {
                    // Complete source-resolved call witness validated above.
                } else if let Some(resolved) = resolve_app_helper(p, &body.owner, call_op, id)? {
                    if count != p.helpers[&resolved].0.inputs {
                        return Err(invalid("helper argument count does not match declaration"));
                    }
                } else if p.native_jint.contains(&id) {
                    if !allow_jint_provider {
                        return Err(unsupported(format!(
                            "method body references an unmodeled call: {}.{}{}",
                            target.class, target.name, target.signature
                        )));
                    }
                    let signature = admitted_static_primitive(
                        call_op,
                        &body.owner,
                        &target.class,
                        &target.name,
                        &target.signature,
                        count,
                        p.native_jint_public.contains(&id),
                    )
                    .ok_or_else(|| {
                        invalid(
                            "static native invocation must use invoke-static, an exact descriptor/count, and same-owner or public cross-owner visibility",
                        )
                    })?;
                    primitive_argument_slots(&signature, count, &slots)?;
                } else if host_method(call_op, target, p).is_some() {
                    if modeled_argument_words(call_op, &target.signature) != Some(count) {
                        return Err(invalid(
                            "modeled host call argument count does not match its exact descriptor",
                        ));
                    }
                } else if !(allow_jint_provider && system_load_call(call_op, target) && count == 1)
                {
                    return Err(unsupported(format!(
                        "method body references an unmodeled call: {}.{}{}",
                        target.class, target.name, target.signature
                    )));
                }
            }
            at += width;
        }
    }
    Ok(())
}

/// Validate the exact copied managed-only program without invoking it or a
/// native provider. Initial staging and atomic reimport use this same gate.
pub fn validate_program_without_jint_provider(program: &ManagedProgram) -> Result<()> {
    validate_program_layouts(program, false)
}

/// Opt-in admission for the explicit JNI provider route. Ordinary inspection
/// remains strict; this accepts only exact `System.loadLibrary` calls and
/// linker-declared own static primitive method-ids with canonical signatures
/// accepted by the shared bounded primitive parser.
pub fn validate_program_with_jint_provider(program: &ManagedProgram) -> Result<()> {
    validate_program_layouts(program, true)
}

pub fn inspect_owned_identity_layout(path: &Path) -> Result<(String, String, usize)> {
    let p = armr_package::owned_managed_activity(path)?;
    validate_program_without_jint_provider(&p)?;
    Ok((
        p.manifest_package
            .ok_or_else(|| invalid("Missing APK manifest identity"))?,
        p.class,
        2 + usize::from(p.on_destroy.is_some())
            + usize::from(p.on_click.is_some())
            + usize::from(p.on_new_intent.is_some())
            + p.foreground.iter().flatten().count()
            + p.helpers.len()
            + p.family_lifecycles.len()
            + p.object_methods.len()
            + p.base_constructors.len()
            + p.class_initializers.len(),
    ))
}

pub fn run_owned(path: &Path) -> Result<ManagedRun> {
    run_owned_with_extras(path, &[])
}
pub fn run_owned_with_extras(path: &Path, launch: &[(String, i32)]) -> Result<ManagedRun> {
    run_program(armr_package::owned_managed_activity(path)?, launch)
}
pub fn run_program(program: ManagedProgram, launch: &[(String, i32)]) -> Result<ManagedRun> {
    run_program_with_taps(program, launch, &[])
}
/// Opt-in per-launch run with an explicit JNI provider. Only programs admitted
/// by `validate_program_with_jint_provider` can reach the provider hooks.
pub fn run_program_with_jint_provider<P>(
    program: ManagedProgram,
    launch: &[(String, i32)],
    provider: P,
) -> Result<ManagedRun>
where
    P: VerifiedStaticIntNativeProvider + 'static,
{
    validate_program_with_jint_provider(&program)?;
    run_program_input_mode_with_provider(
        program,
        launch,
        false,
        |_| Ok(None),
        true,
        Some(Box::new(provider)),
        None,
    )
}
pub fn run_program_with_taps(
    program: ManagedProgram,
    launch: &[(String, i32)],
    taps: &[(i32, i32)],
) -> Result<ManagedRun> {
    if taps.len() > 16
        || taps.iter().any(|&(x, y)| {
            !(0..VIEW_WIDTH as i32).contains(&x) || !(0..VIEW_HEIGHT as i32).contains(&y)
        })
    {
        return Err(invalid(
            "at most 16 taps inside the logical 640x360 screen are supported",
        ));
    }
    let keys = taps
        .iter()
        .map(|&(x, y)| UserInput::Tap(x, y))
        .collect::<Vec<_>>();
    run_program_with_inputs(program, launch, &keys)
}
pub fn run_program_with_inputs(
    program: ManagedProgram,
    launch: &[(String, i32)],
    events: &[UserInput],
) -> Result<ManagedRun> {
    if events.len() > 128 || events.iter().any(|e| !e.valid()) {
        return Err(invalid("invalid managed input rehearsal"));
    }
    let mut supplied = events.iter().copied();
    run_program_input(program, launch, false, |_| Ok(supplied.next()))
}
/// Compatibility wrapper for clients which supply only pointer taps.
pub fn run_program_with_window<F>(
    program: ManagedProgram,
    launch: &[(String, i32)],
    mut input: F,
) -> Result<ManagedRun>
where
    F: FnMut(&Surface) -> Result<Option<(i32, i32)>>,
{
    run_program_with_window_events(program, launch, |surface| {
        Ok(input(surface)?.map(|(x, y)| UserInput::Tap(x, y)))
    })
}
pub fn run_program_with_window_events<F>(
    program: ManagedProgram,
    launch: &[(String, i32)],
    input: F,
) -> Result<ManagedRun>
where
    F: FnMut(&Surface) -> Result<Option<UserInput>>,
{
    run_program_input(program, launch, true, input)
}
fn run_program_input<F>(
    program: ManagedProgram,
    launch: &[(String, i32)],
    window: bool,
    input: F,
) -> Result<ManagedRun>
where
    F: FnMut(&Surface) -> Result<Option<UserInput>>,
{
    run_program_input_mode(program, launch, window, input, true)
}
fn run_program_input_mode<F>(
    program: ManagedProgram,
    launch: &[(String, i32)],
    window: bool,
    input: F,
    cache_helpers: bool,
) -> Result<ManagedRun>
where
    F: FnMut(&Surface) -> Result<Option<UserInput>>,
{
    run_program_input_mode_with_provider(program, launch, window, input, cache_helpers, None, None)
}
/// Explicit owned-app rehearsal of one FLAG_ACTIVITY_SINGLE_TOP-equivalent
/// local relaunch to the same live top Activity. No external task resolver.
pub fn run_program_with_single_top_relaunch(
    program: ManagedProgram,
    launch: &[(String, i32)],
    next: &[(String, i32)],
) -> Result<ManagedRun> {
    validate_program_without_jint_provider(&program)?;
    run_program_input_mode_with_provider(
        program,
        launch,
        false,
        |_| Ok(None),
        true,
        None,
        Some(next),
    )
}
fn validated_extras(launch: &[(String, i32)]) -> Result<BTreeMap<String, i32>> {
    if launch.len() > 16 {
        return Err(invalid(
            "at most 16 local integer launch extras are supported",
        ));
    }
    let mut extras = BTreeMap::new();
    for (key, value) in launch {
        if key.is_empty()
            || key.len() > 128
            || key.chars().any(char::is_control)
            || extras.insert(key.clone(), *value).is_some()
        {
            return Err(invalid(
                "empty, oversized, control-character or duplicate launch-extra name",
            ));
        }
    }
    Ok(extras)
}
fn run_program_input_mode_with_provider<F>(
    program: ManagedProgram,
    launch: &[(String, i32)],
    window: bool,
    mut input: F,
    cache_helpers: bool,
    jint_provider: Option<Box<dyn VerifiedStaticIntNativeProvider>>,
    relaunch: Option<&[(String, i32)]>,
) -> Result<ManagedRun>
where
    F: FnMut(&Surface) -> Result<Option<UserInput>>,
{
    if !program.app_objects.is_empty() || !program.object_methods.is_empty() {
        validate_program_layouts(&program, jint_provider.is_some())?;
    }
    let extras = validated_extras(launch)?;
    let mut next = relaunch.map(validated_extras).transpose()?;
    let locale = if program.resources.is_some()
        || program.used_calls.iter().any(|&i| {
            let r = &program.refs[i];
            r.name == "getString" || (r.name == "setText" && r.signature == "(I)V")
        }) {
        match std::env::var("ARMR_RESOURCE_LOCALE") {
            Ok(value) => Some(ResourceLocale::parse(&value).ok_or_else(|| invalid("ARMR_RESOURCE_LOCALE must be a two-letter language optionally followed by an uppercase region (ar or ar-EG)"))?),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => return Err(invalid("ARMR_RESOURCE_LOCALE is not valid Unicode")),
        }
    } else {
        None
    };
    let mut h = Host {
        locale,
        app: Activity::new(MAIN),
        constructed: false,
        base_started: Default::default(),
        base_completed: Default::default(),
        super_created: false,
        super_destroyed: false,
        super_foreground: false,
        family_lifecycle_started: Default::default(),
        finish_requested: false,
        steps: 0,
        logs: Vec::new(),
        log_bytes: 0,
        intents: vec![extras],
        current_intent: Some(0),
        super_new_intent: false,
        intent_redeliveries: 0,
        fields: vec![Value::Unset; program.instance_slots],
        static_values: vec![Value::Unset; program.static_slots.len()],
        static_states: BTreeMap::new(),
        arrays: arrays::Heap::default(),
        objects: objects::Heap::default(),
        views: views::Views::default(),
        helper_layouts: BTreeMap::new(),
        cache_helpers,
        jint_provider,
    };
    h.ensure_static_init(&program, &program.class, false, 0)?;
    h.method(
        &program,
        &program.constructor,
        Frame::Constructor,
        &[Value::Activity],
        0,
    )?;
    if !h.constructed || h.base_completed.len() != program.activity_bases.len() {
        return Err(invalid(
            "constructor did not initialize its Activity receiver through its exact base",
        ));
    }
    h.method(
        &program,
        &program.on_create,
        Frame::Create,
        &[Value::Activity, Value::NullBundle],
        0,
    )?;
    if !h.super_created {
        return Err(invalid("onCreate did not call Activity.onCreate"));
    }
    if !h.finish_requested {
        h.lifecycle(&program, 0, Event::Start, "onStart")?;
        if !h.finish_requested {
            h.lifecycle(&program, 1, Event::Resume, "onResume")?;
            if next.is_some() && !h.finish_requested {
                h.lifecycle(&program, 2, Event::Pause, "onPause")?;
                if !h.finish_requested {
                    let extras = next
                        .take()
                        .ok_or_else(|| invalid("missing requested relaunch"))?;
                    h.deliver_top_intent(&program, extras)?;
                    if !h.finish_requested {
                        h.lifecycle(&program, 1, Event::Resume, "onResume")?;
                    }
                }
            }
            let mut count = 0;
            while !h.finish_requested {
                let Some(surface) = h.views.snapshot(false) else {
                    if window {
                        return Err(unsupported(
                            "the managed Activity did not attach a View for an interactive window",
                        ));
                    }
                    break;
                };
                let Some(event) = input(&surface)? else {
                    if window {
                        h.finish_requested = true;
                    }
                    break;
                };
                if count >= 1024 || !event.valid() {
                    return Err(invalid("managed input exceeded event or viewport bounds"));
                }
                count += 1;
                let (x, y) = match event {
                    UserInput::Key(k) => {
                        h.views.key(k)?;
                        continue;
                    }
                    UserInput::Tap(x, y) => {
                        h.views.focus_at(x, y);
                        (x, y)
                    }
                };
                if let Some(id) = h.views.hit(x, y) {
                    let callback = program
                        .on_click
                        .as_ref()
                        .ok_or_else(|| invalid("missing registered Activity click method"))?;
                    h.method(
                        &program,
                        callback,
                        Frame::Click,
                        &[Value::Activity, Value::View(id)],
                        0,
                    )?;
                }
            }
            if h.finish_requested && h.app.phase() == armr_android::Phase::Resumed {
                h.lifecycle(&program, 2, Event::Pause, "onPause")?;
            }
        }
        if h.finish_requested {
            h.lifecycle(&program, 3, Event::Stop, "onStop")?;
        }
    }
    if h.finish_requested {
        h.app
            .transition(MAIN, Event::Destroy)
            .map_err(|_| invalid("invalid Activity finish transition"))?;
        // Android performDestroy marks the Activity destroyed before invoking its
        // callback. A finish requested inside onCreate runs onDestroy only after
        // onCreate returns without running later phases. A finish in onStart
        // or onResume instead unwinds only the phases which actually ran.
        if let Some(body) = &program.on_destroy {
            h.method(&program, body, Frame::Destroy, &[Value::Activity], 0)?;
            if !h.super_destroyed {
                return Err(invalid(
                    "SuperNotCalledException: Activity.onDestroy() not called",
                ));
            }
        }
    }
    if next.is_some() {
        return Err(invalid(
            "explicit same-top relaunch was not delivered: Activity finished before delivery",
        ));
    }
    if !h.objects.all_ready() {
        return Err(invalid(
            "ordinary object launch ended with an incomplete or failed constructor",
        ));
    }
    Ok(ManagedRun {
        class: program.class,
        steps: h.steps,
        logs: h.logs,
        finished: h.finish_requested,
        intent_redeliveries: h.intent_redeliveries,
        surface: h.views.snapshot(h.finish_requested),
    })
}

#[cfg(test)]
mod helper_cache_tests {
    use super::*;

    fn body(insns: Vec<u16>) -> ManagedBody {
        ManagedBody {
            tries: Vec::new(),
            owner: "A".to_owned(),
            private: false,
            is_static: true,
            registers: 1,
            inputs: 0,
            outputs: 0,
            insns,
        }
    }

    #[test]
    fn helper_layout_cache_reuses_valid_layouts_and_skips_invalid_ones() {
        let valid = body(vec![0x000e]);
        let mut cache = BTreeMap::new();
        let first = cached_helper_layout(&mut cache, 42, &valid).unwrap();
        let second = cached_helper_layout(&mut cache, 42, &valid).unwrap();
        assert!(Rc::ptr_eq(&first, &second));
        let other = cached_helper_layout(&mut cache, 43, &valid).unwrap();
        assert!(!Rc::ptr_eq(&first, &other));

        let malformed = body(vec![0x0078]);
        assert!(cached_helper_layout(&mut cache, 44, &malformed).is_err());
        assert!(!cache.contains_key(&44));
        assert_eq!(cache.len(), 2);
    }
}

#[cfg(test)]
mod transparent_base_tests {
    use super::*;
    use armr_package::{ManagedBody, ManagedProgram, ManagedRef};
    use std::collections::{BTreeMap, BTreeSet};

    fn body(registers: usize, inputs: usize, outputs: usize, insns: Vec<u16>) -> ManagedBody {
        ManagedBody {
            tries: Vec::new(),
            owner: "test/App".into(),
            private: false,
            is_static: false,
            registers,
            inputs,
            outputs,
            insns,
        }
    }

    fn method(class: &str, name: &str, signature: &str) -> ManagedRef {
        ManagedRef {
            class: class.into(),
            name: name.into(),
            signature: signature.into(),
        }
    }

    pub(super) fn program(base: Option<&str>, repeat_create_super: bool) -> ManagedProgram {
        let refs = vec![
            method("test/Middle", "<init>", "()V"),
            method("test/Middle", "onCreate", "(Landroid/os/Bundle;)V"),
            method("test/Middle", "onStart", "()V"),
            method("test/Middle", "onResume", "()V"),
            method("test/Middle", "onPause", "()V"),
            method("test/Middle", "onStop", "()V"),
            method("test/Middle", "onDestroy", "()V"),
            method("test/App", "finish", "()V"),
            method(BASE, "<init>", "()V"),
        ];
        let constructor = body(1, 1, 1, vec![0x1070, 0, 0, 0x000e]);
        let mut create = vec![0x206f, 1, 0x0010];
        if repeat_create_super {
            create.extend_from_slice(&[0x206f, 1, 0x0010]);
        }
        create.push(0x000e);
        let on_create = body(2, 2, 2, create);
        let foreground = [
            body(1, 1, 1, vec![0x106f, 2, 0, 0x000e]),
            body(1, 1, 1, vec![0x106f, 3, 0, 0x106e, 7, 0, 0x000e]),
            body(1, 1, 1, vec![0x106f, 4, 0, 0x000e]),
            body(1, 1, 1, vec![0x106f, 5, 0, 0x000e]),
        ];
        let on_destroy = body(1, 1, 1, vec![0x106f, 6, 0, 0x000e]);
        ManagedProgram {
            used_calls: BTreeSet::new(),
            manifest_package: None,
            manifest_min_sdk: None,
            manifest_target_sdk: None,
            version_name: None,
            version_name_unresolved: false,
            layouts: BTreeMap::new(),
            version: 0,
            explicit_window_theme: None,
            fields: Vec::new(),
            field_symbolic_owners: Vec::new(),
            instance_slots: 0,
            activity_ref_types: Vec::new(),
            class_literals: BTreeMap::new(),
            activity_interfaces: Default::default(),
            interface_dispatch: Default::default(),
            ordinary_virtual_dispatch: Default::default(),
            ordinary_super_dispatch: Default::default(),
            ordinary_static_dispatch: Default::default(),
            app_objects: vec![],
            object_methods: BTreeMap::new(),
            native_objects: BTreeMap::new(),
            static_slots: Vec::new(),
            class_initializers: BTreeMap::new(),
            ordinary_initializer_helpers: BTreeMap::new(),
            class: "test/App".into(),
            strings: Vec::new(),
            types: Vec::new(),
            resources: None,
            refs,
            constructor,
            on_create,
            on_destroy: Some(on_destroy),
            on_click: None,
            on_new_intent: None,
            foreground: foreground.map(Some),
            helpers: BTreeMap::new(),
            helper_access: BTreeMap::new(),
            native_jint: BTreeSet::new(),
            native_jint_public: BTreeSet::new(),
            activity_bases: base
                .map(|c| armr_package::ManagedActivityBase {
                    class: c.to_owned(),
                    constructor: 0,
                    super_constructor: 8,
                })
                .into_iter()
                .collect(),
            family_dispatch: None,
            family_lifecycles: Default::default(),
            base_constructors: base
                .map(|class| {
                    let mut code = body(1, 1, 1, vec![0x1070, 8, 0, 0x000e]);
                    code.owner = class.to_owned();
                    code
                })
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn verified_transparent_base_forwards_activity_hooks_once() {
        let run = run_program_input(program(Some("test/Middle"), false), &[], false, |_| {
            Ok(None)
        })
        .expect("verified transparent base should execute");
        assert!(run.finished);
    }

    #[test]
    fn unverified_transparent_calls_are_rejected() {
        assert!(validate_program_layouts(&program(None, false), false).is_err());
        assert!(validate_program_layouts(&program(Some("test/Other"), false), false).is_err());
        assert!(
            run_program_input(program(Some("test/Middle"), true), &[], false, |_| Ok(None))
                .is_err()
        );
    }

    struct LegacyJintProvider;

    impl super::VerifiedStaticIntNativeProvider for LegacyJintProvider {
        fn load_library(&mut self, _logical: &str) -> armr_types::Result<()> {
            Ok(())
        }

        fn invoke_static_int(
            &mut self,
            _owner: &str,
            _method: &str,
            argument: i32,
        ) -> armr_types::Result<i32> {
            Ok(argument.wrapping_add(1))
        }
    }

    #[test]
    fn inherited_instance_field_preflight_checks_owner_access_and_opcode() {
        use armr_package::{ManagedField, ManagedFieldKind};
        let mut p = program(Some("test/Middle"), false);
        p.instance_slots = 1;
        p.field_symbolic_owners = vec!["test/Middle".into()];
        p.fields = vec![ManagedField::Inherited {
            slot: 0,
            kind: ManagedFieldKind::Long,
            declaring: 1,
            access: 0x4,
        }];
        assert!(super::fields::admit(&p, &p.on_create, 0x53, 0).is_ok());
        assert!(super::fields::admit(&p, &p.on_create, 0x5a, 0).is_ok());
        assert!(super::fields::admit(&p, &p.on_create, 0x52, 0).is_err());
        let mut foreign = body(1, 1, 0, vec![0x000e]);
        foreign.owner = "test/Helper".into();
        assert!(super::fields::admit(&p, &foreign, 0x53, 0).is_err());
        p.fields[0] = ManagedField::Inherited {
            slot: 0,
            kind: ManagedFieldKind::Long,
            declaring: 1,
            access: 0x2,
        };
        assert!(super::fields::admit(&p, &p.on_create, 0x53, 0).is_err());
        p.fields[0] = ManagedField::Inherited {
            slot: 0,
            kind: ManagedFieldKind::View,
            declaring: 1,
            access: 0x4,
        };
        assert!(super::fields::admit(&p, &p.on_create, 0x54, 0).is_err());
    }

    #[test]
    fn helper_dispatch_requires_exact_declaring_owner_and_resolved_body() {
        let mut p = program(Some("test/Middle"), false);
        let first = p.refs.len();
        p.refs.extend([
            method("test/Middle", "adjust", "(I)I"),
            method("test/App", "adjust", "(I)I"),
            method("test/Middle", "secret", "(I)I"),
            method("test/Middle", "inherited", "(I)I"),
            method("test/App", "inherited", "(I)I"),
            method("test/App", "childOnly", "(I)I"),
        ]);
        for (offset, owner, flags) in [
            (0, "test/Middle", 4),
            (1, "test/App", 4),
            (2, "test/Middle", 2),
            (3, "test/Middle", 4),
            (5, "test/App", 1),
        ] {
            let mut callee = body(2, 2, 0, vec![0x010f]);
            callee.owner = owner.into();
            callee.private = flags == 2;
            p.helpers.insert(
                first + offset,
                (
                    callee,
                    armr_package::ManagedCallSignature {
                        params: vec![armr_package::ManagedObjectType::Int],
                        result: armr_package::ManagedObjectType::Int,
                    },
                ),
            );
            p.helper_access.insert(first + offset, flags);
        }
        let resolved =
            |caller, op, offset| super::resolve_app_helper(&p, caller, op, first + offset);
        assert_eq!(resolved("test/Middle", 0x6e, 0).unwrap(), Some(first + 1));
        assert_eq!(resolved("test/App", 0x6f, 0).unwrap(), Some(first));
        assert_eq!(resolved("test/App", 0x6e, 4).unwrap(), Some(first + 3));
        assert_eq!(resolved("test/Middle", 0x70, 2).unwrap(), Some(first + 2));
        for (caller, op, offset) in [
            ("test/App", 0x70, 2),
            ("test/Middle", 0x6e, 2),
            ("test/Middle", 0x6e, 5),
            ("test/App", 0x6f, 1),
            ("test/App", 0x71, 0),
            ("test/Utility", 0x6e, 0),
        ] {
            assert!(resolved(caller, op, offset).is_err());
        }
    }

    #[test]
    fn primitive_native_requires_adjacent_wide_pair_and_exact_types() {
        let signature = armr_package::StaticPrimitiveSignature {
            params: vec![
                armr_package::StaticPrimitiveType::Long,
                armr_package::StaticPrimitiveType::Int,
            ],
            result: armr_package::StaticPrimitiveType::Long,
        };
        let mut values = [super::Value::Unset; 5];
        values[0] = super::Value::Long(-7);
        values[1] = super::Value::WideHigh;
        values[2] = super::Value::Int(3);
        let args = super::static_primitive_arguments(&signature, 3, &[1, 2, 4, 0, 0], &values)
            .expect("adjacent wide pair and int should be admitted");
        match args.as_slice() {
            [armr_package::StaticPrimitiveValue::Long(long), armr_package::StaticPrimitiveValue::Int(int)] =>
            {
                assert_eq!((*long, *int), (-7, 3))
            }
            _ => panic!("unexpected primitive argument shape"),
        }
        assert!(super::primitive_argument_slots(&signature, 3, &[1, 3, 4, 0, 0]).is_err());
        values[1] = super::Value::Int(0);
        assert!(
            super::static_primitive_arguments(&signature, 3, &[1, 2, 4, 0, 0], &values).is_err()
        );
    }

    #[test]
    fn primitive_result_matches_declared_type_exactly() {
        assert!(
            super::static_primitive_result(armr_package::StaticPrimitiveType::Void, None)
                .expect("void should accept no value")
                .is_none()
        );
        assert!(super::static_primitive_result(
            armr_package::StaticPrimitiveType::Void,
            Some(armr_package::StaticPrimitiveValue::Int(1))
        )
        .is_err());
        let value = super::static_primitive_result(
            armr_package::StaticPrimitiveType::Long,
            Some(armr_package::StaticPrimitiveValue::Long(9)),
        )
        .expect("long result should be accepted");
        assert!(matches!(value, Some(super::Value::Long(9))));
    }

    #[test]
    fn static_admission_preserves_init_visibility_width_and_field_identity() {
        use armr_package::{ManagedField, ManagedFieldKind as K, ManagedStaticSlot};
        let mut p = program(Some("test/Middle"), false);
        p.static_slots = vec![ManagedStaticSlot {
            owner: "test/App".into(),
            name: "testField".into(),
            descriptor: "J".into(),
            kind: K::Long,
            access: 0x8 | 0x2 | 0x10, // private static final
            initial: 0x100000002,
        }];
        p.fields = vec![ManagedField::Static { slot: 0 }];
        let mut init = body(2, 0, 0, vec![0x0068, 0, 0x000e]);
        init.is_static = true;
        p.class_initializers.insert("test/App".into(), init);
        let init = p.class_initializers.get("test/App").unwrap();
        assert!(super::fields::admit(&p, init, 0x68, 0).is_ok());
        assert!(super::fields::admit(&p, &p.on_create, 0x61, 0).is_ok());
        assert!(super::fields::admit(&p, &p.on_create, 0x68, 0).is_err());
        assert!(super::fields::admit(&p, &p.on_create, 0x60, 0).is_err());
        assert!(super::fields::admit(&p, &p.on_create, 0x53, 0).is_err());
        let mut foreign = body(2, 0, 0, vec![0x000e]);
        foreign.owner = "test/Helper".into();
        assert!(super::fields::admit(&p, &foreign, 0x61, 0).is_err());
        p.static_slots[0].access = 0x8; // default package visibility
        assert!(super::fields::admit(&p, &foreign, 0x61, 0).is_ok());
        foreign.owner = "other/Helper".into();
        assert!(super::fields::admit(&p, &foreign, 0x61, 0).is_err());
        p.static_slots[0].kind = K::Byte;
        p.static_slots[0].initial = 256;
        assert!(static_initial_value(&p.static_slots[0]).is_err());
        p.static_slots[0].initial = -5;
        assert!(matches!(
            static_initial_value(&p.static_slots[0]),
            Ok(Value::Int(-5))
        ));
    }

    #[test]
    fn failing_base_initializer_latches_both_classes_without_running_child() {
        use armr_package::{ManagedField, ManagedFieldKind as K, ManagedStaticSlot};
        let mut p = program(Some("test/Middle"), false);
        p.static_slots = vec![
            ManagedStaticSlot {
                owner: "test/Middle".into(),
                name: "testField".into(),
                descriptor: "I".into(),
                kind: K::Int,
                access: 0x8,
                initial: 0,
            },
            ManagedStaticSlot {
                owner: "test/App".into(),
                name: "testField".into(),
                descriptor: "I".into(),
                kind: K::Int,
                access: 0x8,
                initial: 0,
            },
        ];
        p.field_symbolic_owners = vec!["test/Middle".into(), "test/App".into()];
        p.fields = vec![
            ManagedField::Static { slot: 0 },
            ManagedField::Static { slot: 1 },
        ];
        let mut base = body(
            2,
            0,
            0,
            vec![0x1012, 0x0067, 0, 0x0112, 0x0093, 0x0100, 0x000e],
        );
        base.owner = "test/Middle".into();
        base.is_static = true;
        let mut root = body(1, 0, 0, vec![0x7012, 0x0067, 1, 0x000e]);
        root.is_static = true;
        p.class_initializers =
            BTreeMap::from([(base.owner.clone(), base), (root.owner.clone(), root)]);
        let mut h = Host {
            locale: None,
            app: Activity::new(MAIN),
            constructed: false,
            base_started: Default::default(),
            base_completed: Default::default(),
            super_created: false,
            super_destroyed: false,
            super_foreground: false,
            family_lifecycle_started: Default::default(),
            finish_requested: false,
            steps: 0,
            logs: Vec::new(),
            log_bytes: 0,
            intents: vec![BTreeMap::new()],
            current_intent: Some(0),
            super_new_intent: false,
            intent_redeliveries: 0,
            fields: vec![],
            static_values: vec![Value::Unset; 2],
            static_states: BTreeMap::new(),
            arrays: arrays::Heap::default(),
            objects: objects::Heap::default(),
            views: views::Views::default(),
            helper_layouts: BTreeMap::new(),
            cache_helpers: true,
            jint_provider: None,
        };
        let error = h.ensure_static_init(&p, &p.class, false, 0).unwrap_err();
        assert!(error.to_string().contains("ArithmeticException"));
        assert!(matches!(
            h.static_states.get("test/Middle"),
            Some(StaticInitState::Failed)
        ));
        assert!(matches!(
            h.static_states.get("test/App"),
            Some(StaticInitState::Failed)
        ));
        assert!(matches!(h.static_values[0], Value::Int(1)));
        assert!(matches!(h.static_values[1], Value::Unset)); // no root copy or body yet
        let steps = h.steps;
        assert!(h
            .ensure_static_init(&p, &p.class, false, 0)
            .unwrap_err()
            .to_string()
            .contains("previously failed"));
        assert_eq!(h.steps, steps);
        assert!(h.require_static_ready("test/Middle").is_err());
    }

    #[test]
    fn failing_ordinary_base_initializer_latches_parent_and_leaf_without_running_leaf() {
        use armr_package::{ManagedField, ManagedFieldKind as K, ManagedStaticSlot};
        let mut p = program(None, false);
        p.app_objects = vec![
            armr_package::ManagedObjectClass {
                owner: "test/OrdinaryBase".into(),
                access: 0x401,
                parent: None,
                interfaces: vec![],
                instance_fields: vec![],
            },
            armr_package::ManagedObjectClass {
                owner: "test/Leaf".into(),
                access: 0x11,
                parent: Some(0),
                interfaces: vec![],
                instance_fields: vec![],
            },
        ];
        p.static_slots = vec![
            ManagedStaticSlot {
                owner: "test/OrdinaryBase".into(),
                name: "testField".into(),
                descriptor: "I".into(),
                kind: K::Int,
                access: 0x8,
                initial: 0,
            },
            ManagedStaticSlot {
                owner: "test/Leaf".into(),
                name: "testField".into(),
                descriptor: "I".into(),
                kind: K::Int,
                access: 0x8,
                initial: 0,
            },
        ];
        p.field_symbolic_owners = vec!["test/OrdinaryBase".into(), "test/Leaf".into()];
        p.fields = vec![
            ManagedField::Static { slot: 0 },
            ManagedField::Static { slot: 1 },
        ];
        let mut base = body(
            2,
            0,
            0,
            vec![0x1012, 0x0067, 0, 0x0112, 0x0093, 0x0100, 0x000e],
        );
        base.owner = "test/OrdinaryBase".into();
        base.is_static = true;
        let mut root = body(1, 0, 0, vec![0x7012, 0x0067, 1, 0x000e]);
        root.owner = "test/Leaf".into();
        root.is_static = true;
        p.class_initializers =
            BTreeMap::from([(base.owner.clone(), base), (root.owner.clone(), root)]);
        let mut h = Host {
            locale: None,
            app: Activity::new(MAIN),
            constructed: false,
            base_started: Default::default(),
            base_completed: Default::default(),
            super_created: false,
            super_destroyed: false,
            super_foreground: false,
            family_lifecycle_started: Default::default(),
            finish_requested: false,
            steps: 0,
            logs: Vec::new(),
            log_bytes: 0,
            intents: vec![BTreeMap::new()],
            current_intent: Some(0),
            super_new_intent: false,
            intent_redeliveries: 0,
            fields: vec![],
            static_values: vec![Value::Unset; 2],
            static_states: BTreeMap::new(),
            arrays: arrays::Heap::default(),
            objects: objects::Heap::default(),
            views: views::Views::default(),
            helper_layouts: BTreeMap::new(),
            cache_helpers: true,
            jint_provider: None,
        };
        let error = h.ensure_static_init(&p, "test/Leaf", false, 0).unwrap_err();
        assert!(error.to_string().contains("ArithmeticException"));
        assert!(matches!(
            h.static_states.get("test/OrdinaryBase"),
            Some(StaticInitState::Failed)
        ));
        assert!(matches!(
            h.static_states.get("test/Leaf"),
            Some(StaticInitState::Failed)
        ));
        assert!(matches!(h.static_values[0], Value::Int(1)));
        assert!(matches!(h.static_values[1], Value::Unset)); // no root copy or body yet
        let steps = h.steps;
        assert!(h
            .ensure_static_init(&p, "test/Leaf", false, 0)
            .unwrap_err()
            .to_string()
            .contains("previously failed"));
        assert_eq!(h.steps, steps);
        assert!(h.require_static_ready("test/OrdinaryBase").is_err());
        assert!(!h.static_states.contains_key(&p.class));
    }

    #[test]
    fn failing_ordinary_initializer_helper_latches_parent_and_leaf_without_running_leaf() {
        use armr_package::{ManagedField, ManagedFieldKind as K, ManagedStaticSlot};
        let mut p = program(None, false);
        p.app_objects = vec![
            armr_package::ManagedObjectClass {
                owner: "test/OrdinaryBase".into(),
                access: 0x401,
                parent: None,
                interfaces: vec![],
                instance_fields: vec![],
            },
            armr_package::ManagedObjectClass {
                owner: "test/Leaf".into(),
                access: 0x11,
                parent: Some(0),
                interfaces: vec![],
                instance_fields: vec![],
            },
        ];
        p.static_slots = vec![
            ManagedStaticSlot {
                owner: "test/OrdinaryBase".into(),
                name: "testField".into(),
                descriptor: "I".into(),
                kind: K::Int,
                access: 0x8,
                initial: 0,
            },
            ManagedStaticSlot {
                owner: "test/Leaf".into(),
                name: "testField".into(),
                descriptor: "I".into(),
                kind: K::Int,
                access: 0x8,
                initial: 0,
            },
        ];
        p.field_symbolic_owners = vec!["test/OrdinaryBase".into(), "test/Leaf".into()];
        p.fields = vec![
            ManagedField::Static { slot: 0 },
            ManagedField::Static { slot: 1 },
        ];
        let id = p.refs.len();
        p.refs
            .push(method("test/OrdinaryBase", "exactFailure", "()I"));
        let mut helper = body(2, 0, 0, vec![0x1012, 0x0112, 0x0093, 0x0100, 0x000f]);
        helper.owner = "test/OrdinaryBase".into();
        helper.is_static = true;
        p.helpers.insert(
            id,
            (
                helper,
                armr_package::ManagedCallSignature {
                    params: vec![],
                    result: ManagedObjectType::Int,
                },
            ),
        );
        p.helper_access.insert(id, 0x9);
        p.ordinary_static_dispatch.insert(id, id);
        p.used_calls.insert(id);
        let mut base = body(
            1,
            0,
            0,
            vec![0x1012, 0x0067, 0, 0x0071, id as u16, 0, 0x000a, 0x000e],
        );
        base.owner = "test/OrdinaryBase".into();
        base.is_static = true;
        let mut root = body(1, 0, 0, vec![0x7012, 0x0067, 1, 0x000e]);
        root.owner = "test/Leaf".into();
        root.is_static = true;
        p.class_initializers =
            BTreeMap::from([(base.owner.clone(), base), (root.owner.clone(), root)]);
        p.ordinary_initializer_helpers = p.verify_ordinary_initializer_helpers().unwrap();
        assert_eq!(
            p.ordinary_initializer_helpers["test/OrdinaryBase"],
            BTreeSet::from([id])
        );
        let mut h = Host {
            locale: None,
            app: Activity::new(MAIN),
            constructed: false,
            base_started: Default::default(),
            base_completed: Default::default(),
            super_created: false,
            super_destroyed: false,
            super_foreground: false,
            family_lifecycle_started: Default::default(),
            finish_requested: false,
            steps: 0,
            logs: Vec::new(),
            log_bytes: 0,
            intents: vec![BTreeMap::new()],
            current_intent: Some(0),
            super_new_intent: false,
            intent_redeliveries: 0,
            fields: vec![],
            static_values: vec![Value::Unset; 2],
            static_states: BTreeMap::new(),
            arrays: arrays::Heap::default(),
            objects: objects::Heap::default(),
            views: views::Views::default(),
            helper_layouts: BTreeMap::new(),
            cache_helpers: true,
            jint_provider: None,
        };
        let error = h.ensure_static_init(&p, "test/Leaf", false, 0).unwrap_err();
        assert!(error.to_string().contains("ArithmeticException"));
        assert!(matches!(
            h.static_states.get("test/OrdinaryBase"),
            Some(StaticInitState::Failed)
        ));
        assert!(matches!(
            h.static_states.get("test/Leaf"),
            Some(StaticInitState::Failed)
        ));
        assert!(matches!(h.static_values[0], Value::Int(1)));
        assert!(matches!(h.static_values[1], Value::Unset)); // no root copy or body yet
        let steps = h.steps;
        assert!(h
            .ensure_static_init(&p, "test/Leaf", false, 0)
            .unwrap_err()
            .to_string()
            .contains("previously failed"));
        assert_eq!(h.steps, steps);
        assert!(h.require_static_ready("test/OrdinaryBase").is_err());
        assert!(!h.static_states.contains_key(&p.class));
    }

    #[test]
    fn root_initializer_reads_only_accessible_verified_base_statics() {
        use armr_package::{ManagedField, ManagedFieldKind as K, ManagedStaticSlot};
        let mut p = program(Some("test/Middle"), false);
        p.activity_bases[0].class = "other/Base".into();
        p.static_slots = vec![ManagedStaticSlot {
            owner: "other/Base".into(),
            name: "testField".into(),
            descriptor: "J".into(),
            kind: K::Long,
            access: 0x8 | 0x4,
            initial: 7,
        }];
        p.fields = vec![ManagedField::Static { slot: 0 }];
        let mut root = body(2, 0, 0, vec![0x0061, 0, 0x000e]);
        root.is_static = true;
        p.class_initializers.insert(p.class.clone(), root);
        let initializer = p.class_initializers.get(&p.class).unwrap();
        assert!(super::fields::admit(&p, initializer, 0x61, 0).is_ok());
        assert!(super::fields::admit(&p, initializer, 0x68, 0).is_err());
        assert!(super::fields::admit(&p, &p.on_create, 0x61, 0).is_ok());
        p.static_slots[0].access = 0x8 | 0x2;
        assert!(
            super::fields::admit(&p, p.class_initializers.get(&p.class).unwrap(), 0x61, 0).is_err()
        );
        p.static_slots[0].access = 0x8 | 0x1;
        p.static_slots[0].owner = "other/Unrelated".into();
        assert!(
            super::fields::admit(&p, p.class_initializers.get(&p.class).unwrap(), 0x61, 0).is_err()
        );
    }

    #[test]
    fn legacy_provider_default_only_handles_exact_i_i() {
        let mut provider = LegacyJintProvider;
        let result = provider
            .invoke_static_primitive(
                "test/App",
                "plusOne",
                "(I)I",
                &[armr_package::StaticPrimitiveValue::Int(41)],
            )
            .expect("legacy (I)I fallback should work");
        assert!(matches!(
            result,
            Some(armr_package::StaticPrimitiveValue::Int(42))
        ));
        assert!(provider
            .invoke_static_primitive(
                "test/App",
                "plusOne",
                "(J)J",
                &[armr_package::StaticPrimitiveValue::Long(41)],
            )
            .is_err());
        assert!(provider
            .invoke_static_primitive("test/App", "plusOne", "(I)I", &[])
            .is_err());
    }

    #[test]
    fn native_admission_allows_same_owner_private_or_public_cross_owner() {
        let admitted = |caller: &str, owner: &str, public: bool| {
            super::admitted_static_primitive(0x71, caller, owner, "native", "(I)I", 1, public)
                .is_some()
        };
        assert!(admitted("test/App", "test/App", false));
        assert!(!admitted("test/App", "test/Helper", false));
        assert!(admitted("test/App", "test/Helper", true));
        assert!(!admitted("test/App", "", true));
    }

    #[test]
    fn native_admission_keeps_opcode_descriptor_and_count_exact() {
        let admitted = |opcode: u8, descriptor: &str, count: usize, public: bool| {
            super::admitted_static_primitive(
                opcode, "test/App", "test/App", "native", descriptor, count, public,
            )
            .is_some()
        };
        assert!(!admitted(0x70, "(I)I", 1, false));
        assert!(!admitted(0x6e, "(I)I", 1, true));
        assert!(!admitted(0x71, "(I)I", 0, false));
        assert!(!admitted(0x71, "(I)I", 2, false));
        assert!(!admitted(0x71, "(J)J", 1, false));
        assert!(admitted(0x71, "(J)J", 2, false));
        assert!(!admitted(0x71, "(Ljava/lang/String;)I", 1, false));
        assert!(!admitted(0x71, "(IIIIII)I", 6, true));
    }
}
