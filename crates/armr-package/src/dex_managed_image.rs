//! A deliberately small, bounded bytecode view for the opt-in owned Activity run.
use super::*;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ManagedRef {
    pub class: String,
    pub name: String,
    pub signature: String,
}
pub struct ManagedTry {
    pub start: usize,
    pub end: usize,
    pub handlers: Vec<(Option<String>, usize)>,
}
pub struct ManagedBody {
    pub tries: Vec<ManagedTry>,
    pub owner: String,
    pub private: bool,
    pub is_static: bool,
    pub registers: usize,
    pub inputs: usize,
    pub outputs: usize,
    pub insns: Vec<u16>,
}
/// Field IDs are linked DEX references. Verified Activity family and ordinary
/// app-object class layouts own distinct slots; platform fields cannot alias them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagedFieldKind {
    Int,
    Boolean,
    Byte,
    Char,
    Short,
    Long,
    View,
    /// Exact linked ordinary app-object reference class (never a host View).
    ObjectRef(usize),
    /// Exact one-dimensional ordinary app object array; never an ordinary object or primitive array.
    ArrayRef(usize),
    /// Activity-owned reference slot: index into exact descriptor inventory.
    /// This is not a second ordinary object heap or a native JNI handle.
    ActivityReference(usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedStaticSlot {
    pub owner: String,
    pub name: String,
    pub descriptor: String,
    pub kind: ManagedFieldKind,
    pub access: u32,
    pub initial: i64,
}
#[derive(Clone, Copy, Debug)]
pub enum ManagedField {
    Unsupported,
    PackageVersion,
    PackageName,
    PackageVersionName,
    PackageApplicationInfo,
    ApplicationMinSdkVersion,
    ApplicationTargetSdkVersion,
    ApplicationPackageName,
    Static {
        slot: usize,
    },
    Own {
        slot: usize,
        kind: ManagedFieldKind,
        private: bool,
        final_field: bool,
    },
    Inherited {
        slot: usize,
        kind: ManagedFieldKind,
        // Index in the verified family (root=0, immediate base=1).
        declaring: usize,
        access: u32,
    },
    /// Exact ordinary-object declaring class and per-object typed slot.
    Object {
        class: usize,
        slot: usize,
        kind: ManagedFieldKind,
        access: u32,
    },
}
fn static_field_modifiers_valid(access: u32) -> bool {
    access & STATIC != 0
        && access & 0x40 == 0
        && access & !(STATIC | 0x7 | 0x10 | 0x80 | 0x1000) == 0
        && (access & 0x7).count_ones() <= 1
}
fn instance_kind(descriptor: &str) -> Option<ManagedFieldKind> {
    use ManagedFieldKind::*;
    Some(match descriptor {
        "I" => Int,
        "Z" => Boolean,
        "B" => Byte,
        "C" => Char,
        "S" => Short,
        "J" => Long,
        "Landroid/view/View;" => View,
        _ => return None,
    })
}
fn inherited_instance_kind(descriptor: &str) -> Option<ManagedFieldKind> {
    match instance_kind(descriptor)? {
        ManagedFieldKind::View
        | ManagedFieldKind::ObjectRef(_)
        | ManagedFieldKind::ArrayRef(_)
        | ManagedFieldKind::ActivityReference(_) => None,
        kind => Some(kind),
    }
}
// Explicit modeled or known boot reference identities; an opaque identity
// here allows null *storage*, not construction, service access or dispatch.
// Never treat an arbitrary reference spelling as a supplied boot class.
fn known_boot_reference(name: &str) -> bool {
    matches!(
        name,
        "java/lang/String"
            | "java/lang/Class"
            | "java/lang/Runnable"
            | "java/lang/Thread"
            | "android/app/Activity"
            | "android/app/Application"
            | "android/content/Context"
            | "android/content/ClipboardManager"
            | "android/content/BroadcastReceiver"
            | "android/content/SharedPreferences"
            | "android/content/Intent"
            | "android/content/res/Resources"
            | "android/os/Handler"
            | "android/os/Bundle"
            | "android/view/View"
            | "android/view/ViewGroup"
            | "android/widget/TextView"
            | "android/widget/EditText"
            | "android/widget/FrameLayout"
            | "android/widget/ProgressBar"
    )
}
fn source_or_boot_class(meta: &DexMetadata, descriptor: &str) -> bool {
    let Some(name) = class_name(descriptor) else {
        return false;
    };
    if ["java/", "javax/", "android/", "dalvik/"]
        .iter()
        .any(|p| name.starts_with(p))
    {
        // A package definition must never impersonate even a known boot identity.
        known_boot_reference(name) && meta.class(name).is_none()
    } else {
        meta.class(name).is_some()
    }
}
fn exact_class_literal(
    meta: &DexMetadata,
    descriptor: &str,
    memo: &mut BTreeMap<String, bool>,
) -> bool {
    let Some(root) = class_name(descriptor) else {
        return false;
    };
    // Hierarchy was validated globally at index construction. Iterative
    // postorder memoization visits each declaration/parent once across all
    // selected literals; no recursive stack or repeated deep chain scan.
    let mut pending = vec![(root, false)];
    while let Some((name, expanded)) = pending.pop() {
        if memo.contains_key(name) {
            continue;
        }
        if ["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|p| name.starts_with(p))
        {
            let valid = meta.class(name).is_none()
                && (name == "java/lang/Object" || known_boot_reference(name));
            memo.insert(name.to_owned(), valid);
        } else if let Some(class) = meta.class(name) {
            let mut parents = class
                .superclass
                .as_deref()
                .into_iter()
                .chain(class.interfaces.iter().map(String::as_str));
            if expanded {
                // Local hierarchy-kind checks are performed by the source
                // metadata verifier. A known boot identity is not enough
                // to turn a boot class into an interface or extend a final class.
                let boot_interface = |n: &str| {
                    matches!(
                        n,
                        "java/lang/Runnable" | "android/content/SharedPreferences"
                    )
                };
                let valid_super = class.superclass.as_deref().is_some_and(|parent| {
                    if let Some(c) = meta.class(parent) {
                        c.access & 0x10 == 0 && !c.is_interface()
                    } else {
                        !boot_interface(parent)
                            && !matches!(
                                parent,
                                "java/lang/String" | "java/lang/Class" | "android/os/Bundle"
                            )
                    }
                });
                let valid_interfaces = class.interfaces.iter().all(|interface| {
                    meta.class(interface).is_some_and(DexClass::is_interface)
                        || (meta.class(interface).is_none() && boot_interface(interface))
                });
                let valid = valid_super
                    && valid_interfaces
                    && parents.all(|name| memo.get(name) == Some(&true));
                memo.insert(name.to_owned(), valid);
            } else {
                pending.push((name, true));
                pending.extend(
                    parents
                        .filter(|name| !memo.contains_key(*name))
                        .map(|name| (name, false)),
                );
            }
        } else {
            memo.insert(name.to_owned(), false);
        }
    }
    memo.get(root) == Some(&true)
}
fn record_activity_kind(
    descriptor: &str,
    inherited: bool,
    meta: &DexMetadata,
    refs: &mut Vec<String>,
) -> Option<ManagedFieldKind> {
    let primitive = if inherited {
        inherited_instance_kind(descriptor)
    } else {
        instance_kind(descriptor)
    };
    if primitive.is_some() {
        return primitive;
    }
    if !source_or_boot_class(meta, descriptor) {
        return None;
    }
    if let Some(id) = refs.iter().position(|s| s == descriptor) {
        return Some(ManagedFieldKind::ActivityReference(id));
    }
    // Combined Activity instance slots still have the existing 32 count cap.
    if refs.len() >= 32 {
        return None;
    }
    let id = refs.len();
    refs.push(descriptor.to_owned());
    Some(ManagedFieldKind::ActivityReference(id))
}
fn family_instance_kind(
    descriptor: &str,
    inherited: bool,
    refs: &[String],
) -> Option<ManagedFieldKind> {
    let primitive = if inherited {
        inherited_instance_kind(descriptor)
    } else {
        instance_kind(descriptor)
    };
    primitive.or_else(|| {
        refs.iter()
            .position(|r| r == descriptor)
            .map(ManagedFieldKind::ActivityReference)
    })
}
// The initial metadata pass recognizes only candidate package-local references.
fn candidate_static_ref(root: &str, descriptor: &str) -> bool {
    class_name(descriptor).is_some_and(|owner| {
        owner != root
            && in_same_package(root, owner)
            && !["java/", "javax/", "android/", "dalvik/"]
                .iter()
                .any(|p| owner.starts_with(p))
    })
}
fn static_kind(descriptor: &str, owners: &[&str]) -> Option<ManagedFieldKind> {
    inherited_instance_kind(descriptor).or_else(|| {
        let target = class_name(descriptor)?;
        owners
            .iter()
            .position(|&owner| owner == target)
            .map(ManagedFieldKind::ObjectRef)
    })
}
fn platform_field(owner: &str, field_name: &str, ty: &str) -> Option<ManagedField> {
    match (owner, field_name, ty) {
        ("android/content/pm/PackageInfo", "versionCode", "I") => {
            Some(ManagedField::PackageVersion)
        }
        ("android/content/pm/PackageInfo", "packageName", "Ljava/lang/String;") => {
            Some(ManagedField::PackageName)
        }
        ("android/content/pm/PackageInfo", "versionName", "Ljava/lang/String;") => {
            Some(ManagedField::PackageVersionName)
        }
        (
            "android/content/pm/PackageInfo",
            "applicationInfo",
            "Landroid/content/pm/ApplicationInfo;",
        ) => Some(ManagedField::PackageApplicationInfo),
        ("android/content/pm/ApplicationInfo", "minSdkVersion", "I") => {
            Some(ManagedField::ApplicationMinSdkVersion)
        }
        ("android/content/pm/ApplicationInfo", "targetSdkVersion", "I") => {
            Some(ManagedField::ApplicationTargetSdkVersion)
        }
        (
            "android/content/pm/ApplicationInfo" | "android/content/pm/PackageItemInfo",
            "packageName",
            "Ljava/lang/String;",
        ) => Some(ManagedField::ApplicationPackageName),
        _ => None,
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedActivityBase {
    /// Linked DEX identity of one proven accessible app superclass.
    pub class: String,
    /// Linked method-reference ID for that base's `()V` constructor.
    pub constructor: usize,
    /// Exact immediate parent constructor (next app layer, or platform
    /// Activity for the terminal layer), proven as first instruction.
    pub super_constructor: usize,
}
#[path = "dex_family_methods.rs"]
mod family_methods;
pub use family_methods::{
    activity_lifecycle_phase, ManagedFamilyCall, ManagedFamilyDispatch, ManagedFamilyTarget,
};
#[path = "dex_interfaces.rs"]
mod interfaces;
pub use interfaces::ManagedInterfaceTargets;
#[path = "dex_objects.rs"]
mod objects;
pub use objects::{
    exact_owned_instance_native, managed_call_signature, managed_object_constructor_plan,
    ordinary_call_signature, owned_instance_signature, verify_managed_object_constructor,
    ManagedCallSignature, ManagedConstructorChild, ManagedConstructorPlan, ManagedObjectClass,
    ManagedObjectField, ManagedObjectMethod, ManagedObjectNativeMethod, ManagedObjectType,
    ManagedOrdinaryVirtual,
};

pub struct ManagedProgram {
    /// References actually invoked by the selected bounded classes. Library method tables alone do not load resources.
    pub used_calls: BTreeSet<usize>,
    /// Present only on package-bound APK admission, never inferred from a Java class name.
    pub manifest_package: Option<String>,
    pub version_name: Option<String>,
    pub version_name_unresolved: bool,
    pub manifest_min_sdk: Option<i32>,
    pub manifest_target_sdk: Option<i32>,
    pub layouts: BTreeMap<String, Vec<u8>>,
    pub version: u64,
    pub explicit_window_theme: Option<u32>,
    pub fields: Vec<ManagedField>,
    /// Original symbolic DEX field owners, retained for base-body access checks.
    pub field_symbolic_owners: Vec<String>,
    pub instance_slots: usize,
    /// Bounded exact reference descriptors used only by Activity instance slots.
    pub activity_ref_types: Vec<String>,
    /// Actual linked const-class operands -> canonical per-program class identity.
    /// Source declarations/known boot identity only; no reflective loading.
    pub class_literals: BTreeMap<usize, usize>,
    /// Exact source-only interfaces of the verified single Activity family.
    pub activity_interfaces: BTreeSet<String>,
    /// Selected interface method ID -> admitted actual concrete receivers.
    pub interface_dispatch: BTreeMap<usize, ManagedInterfaceTargets>,
    /// Managed-only exact ordinary one-layer virtual calls.
    pub ordinary_virtual_dispatch: BTreeMap<usize, ManagedOrdinaryVirtual>,
    /// Exact parent method ID -> authorized selected ordinary leaf caller classes.
    /// A super call never consults the dynamic virtual receiver map.
    pub ordinary_super_dispatch: BTreeMap<usize, BTreeSet<usize>>,
    /// Source-resolved static symbolic reference to exact declaring helper.
    /// No receiver or runtime hierarchy search is involved.
    pub ordinary_static_dispatch: BTreeMap<usize, usize>,
    /// Ordinary app object type layouts and exact instance methods, admitted
    /// in the direct managed, selective managed family, or explicit direct
    /// instance-native executable route.
    pub app_objects: Vec<ManagedObjectClass>,
    pub object_methods: BTreeMap<usize, ManagedObjectMethod>,
    pub native_objects: BTreeMap<usize, ManagedObjectNativeMethod>,
    /// Separate bounded static storage for the admitted classes.
    pub static_slots: Vec<ManagedStaticSlot>,
    /// Exact bounded initializer bodies, not ordinary call targets.
    pub class_initializers: BTreeMap<String, ManagedBody>,
    /// Exact verified read-only same-class primitive static helper closure.
    pub ordinary_initializer_helpers: BTreeMap<String, BTreeSet<usize>>,
    pub class: String,
    /// Verified app superclass chain, immediate parent to terminal direct
    /// Activity subclass. Direct root Activity subclasses keep this empty.
    pub activity_bases: Vec<ManagedActivityBase>,
    /// Exact executable constructors in the same order as activity_bases.
    pub base_constructors: Vec<ManagedBody>,
    /// Immutable exact source-resolved call sites for the selective family route.
    /// Legacy direct/mixed routes do not use this new source index.
    pub family_dispatch: Option<ManagedFamilyDispatch>,
    /// Selected actual non-entry superclass lifecycle bodies by method identity.
    pub family_lifecycles: BTreeMap<usize, (u8, ManagedBody)>,
    pub strings: Vec<String>,
    pub types: Vec<String>,
    /// Optional bounded resource table read from the same base APK as the DEX.
    pub resources: Option<crate::PackageResources>,
    pub refs: Vec<ManagedRef>,
    pub constructor: ManagedBody,
    pub on_create: ManagedBody,
    pub on_destroy: Option<ManagedBody>,
    pub on_click: Option<ManagedBody>,
    /// Exact managed-only callback for explicitly requested same-top-instance delivery.
    pub on_new_intent: Option<ManagedBody>,
    // In exact lifecycle order: start, resume, pause, stop. The Activity
    // launch only executes callbacks on the phases it actually enters.
    pub foreground: [Option<ManagedBody>; 4],
    /// DEX method-id -> exact helper body and checked one-word call signature.
    /// Managed-only String and admitted ordinary references preserve identity;
    /// the static/native provider route retains the original primitive ABI.
    pub helpers: BTreeMap<usize, (ManagedBody, ManagedCallSignature)>,
    /// Access flags for declared helper identities, never alias indices.
    pub helper_access: BTreeMap<usize, u32>,
    /// Linked DEX method-reference IDs proven in opt-in mode to be exact
    /// app-owned static native declarations in the bounded primitive
    /// signature subset across active root and same-package utility classes.
    /// This is declaration metadata only: no body, call target or library
    /// load is implied.
    pub native_jint: BTreeSet<usize>,
    /// Subset of `native_jint` whose active declaration has exact public
    /// visibility, including the root Activity. Only these linked IDs permit
    /// public cross-owner exact calls; nonpublic cross-owner calls stay
    /// rejected.
    pub native_jint_public: BTreeSet<usize>,
}
impl ManagedProgram {
    pub fn object_type(&self, type_id: usize) -> Option<usize> {
        if self.app_objects.is_empty() {
            return None;
        }
        let owner = class_name(self.types.get(type_id)?)?;
        self.app_objects
            .iter()
            .position(|class| class.owner == owner && class.access & 0x10 != 0)
    }
    /// Exact admitted scalar ordinary reference target: concrete leaf or
    /// its selected abstract base. Never used to authorize allocation or
    /// array components.
    pub fn object_reference_type(&self, type_id: usize) -> Option<usize> {
        let owner = class_name(self.types.get(type_id)?)?;
        self.app_objects.iter().position(|c| c.owner == owner)
    }
    /// Exact one-dimensional array of an actually admitted ordinary object.
    pub fn object_array_type(&self, type_id: usize) -> Option<usize> {
        let owner = class_name(self.types.get(type_id)?.strip_prefix('[')?)?;
        self.app_objects
            .iter()
            .position(|c| c.owner == owner && c.access & 0x10 != 0)
    }
    pub fn family_index(&self, owner: &str) -> Option<usize> {
        if owner == self.class {
            Some(0)
        } else {
            self.activity_bases
                .iter()
                .position(|base| base.class == owner)
                .map(|i| i + 1)
        }
    }
    pub fn family_name(&self, index: usize) -> Option<&str> {
        if index == 0 {
            Some(self.class.as_str())
        } else {
            self.activity_bases
                .get(index - 1)
                .map(|base| base.class.as_str())
        }
    }
    /// The proven immediate in-APK parent, including intermediate layers.
    pub fn verified_root_base(&self, owner: &str) -> Option<&str> {
        self.activity_bases
            .get(self.family_index(owner)?)
            .map(|base| base.class.as_str())
    }
    /// Class initialization uses the existing exact Activity hierarchy or
    /// the admitted single ordinary direct parent, never a symbolic alias.
    pub fn verified_static_base(&self, owner: &str) -> Option<&str> {
        self.verified_root_base(owner).or_else(|| {
            let concrete = self.app_objects.iter().find(|c| c.owner == owner)?;
            self.app_objects
                .get(concrete.parent?)
                .map(|base| base.owner.as_str())
        })
    }
    pub fn is_ordinary_static_ancestor(&self, caller: &str, owner: &str) -> bool {
        self.app_objects
            .iter()
            .find(|c| c.owner == caller)
            .and_then(|c| self.app_objects.get(c.parent?))
            .is_some_and(|base| base.owner == owner)
    }
    pub fn is_static_ancestor(&self, caller: &str, owner: &str) -> bool {
        self.is_ancestor(caller, owner) || self.is_ordinary_static_ancestor(caller, owner)
    }
    pub fn is_ordinary_abstract(&self, owner: &str) -> bool {
        self.app_objects
            .iter()
            .any(|c| c.owner == owner && c.access & 0x400 != 0)
    }
    pub fn is_ancestor(&self, caller: &str, owner: &str) -> bool {
        self.family_index(caller)
            .zip(self.family_index(owner))
            .is_some_and(|(c, d)| c < d)
    }
}
// DEX code_item try_items refer to offsets inside the encoded handler list,
// not to instructions or to offsets within an individual handler.
fn handlers(
    bytes: &[u8],
    count: usize,
    n: usize,
    types: &[String],
) -> Result<(Vec<ManagedTry>, usize)> {
    let mut at = 16 + count * 2;
    if n == 0 {
        return Ok((Vec::new(), at));
    }
    if n > 64 {
        return Err(limit());
    }
    if count % 2 == 1 {
        if half(bytes, at)? != 0 {
            return Err(bad("invalid DEX try padding"));
        }
        at += 2;
    }
    let entries = sub(bytes, at, n * 8)?;
    at += n * 8;
    let base = at;
    let num = uleb(bytes, &mut at)? as usize;
    if num == 0 || num > n {
        return Err(bad("invalid DEX handler list count"));
    }
    let mut decoded = BTreeMap::new();
    for _ in 0..num {
        let offset = at - base;
        // This bounded route allows 0..16 catches, with an optional catch-all.
        let byte = sub(bytes, at, 1)?[0];
        at += 1;
        if byte >= 128 {
            return Err(unsupported("large or noncanonical DEX handler count"));
        }
        let size = ((byte << 1) as i8 >> 1) as i16;
        if size.unsigned_abs() > 16 {
            return Err(limit());
        }
        let mut arms: Vec<(Option<String>, usize)> = Vec::new();
        for _ in 0..size.unsigned_abs() {
            let ty = object_type(types, uleb(bytes, &mut at)?)?.to_owned();
            let pc = uleb(bytes, &mut at)? as usize;
            if pc >= count || arms.iter().any(|(x, _)| x.as_ref() == Some(&ty)) {
                return Err(bad("invalid typed DEX handler"));
            }
            arms.push((Some(ty), pc));
        }
        if size <= 0 {
            let pc = uleb(bytes, &mut at)? as usize;
            if pc >= count {
                return Err(bad("invalid DEX catch-all address"));
            }
            arms.push((None, pc));
        }
        decoded.insert(offset, arms);
    }
    let mut ranges: Vec<ManagedTry> = Vec::new();
    for i in 0..n {
        let j = i * 8;
        let start = word(entries, j)? as usize;
        let len = half(entries, j + 4)? as usize;
        let end = start
            .checked_add(len)
            .ok_or_else(|| bad("DEX try extent overflow"))?;
        if len == 0 || end > count || ranges.last().is_some_and(|r| r.end > start) {
            return Err(bad("invalid or overlapping DEX try range"));
        }
        let handlers = decoded
            .get(&(half(entries, j + 6)? as usize))
            .ok_or_else(|| bad("DEX handler offset is not a record"))?
            .clone();
        ranges.push(ManagedTry {
            start,
            end,
            handlers,
        });
    }
    Ok((ranges, at))
}
fn unsupported(message: &'static str) -> ArmrError {
    ArmrError::new(ErrorKind::Unsupported, message)
}
fn native_jint_id(
    owner: &str,
    method: &DexMethod,
    refs: &[ManagedRef],
    enabled: bool,
) -> Option<usize> {
    if !enabled
        || method.code_offset != 0
        || !method.is_native()
        || !method.is_static()
        || crate::static_primitive_signature(&method.descriptor).is_none()
        || method.name.starts_with('<')
        || method.access & (ABSTRACT | CONSTRUCTOR | 0x20 | 0x20000) != 0
        || (method.access & 7).count_ones() > 1
        || ["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|prefix| owner.starts_with(prefix))
    {
        return None;
    }
    refs.iter()
        .position(|r| r.class == owner && r.name == method.name && r.signature == method.descriptor)
}
fn native_jint_is_public(method: &DexMethod) -> bool {
    method.access & 0x7 == 0x1
}
fn admit_native_jint(
    owner: &str,
    methods: &[DexMethod],
    method: &DexMethod,
    refs: &[ManagedRef],
    enabled: bool,
    native_jint: &mut BTreeSet<usize>,
    native_jint_public: &mut BTreeSet<usize>,
) -> Result<bool> {
    if let Some(id) = native_jint_id(owner, method, refs, enabled) {
        if methods
            .iter()
            .filter(|other| other.name == method.name)
            .count()
            != 1
        {
            return Err(unsupported("overloaded app JNI method name"));
        }
        if !native_jint.insert(id) {
            return Err(bad("duplicate linked native-jint declaration"));
        }
        if native_jint_is_public(method) && !native_jint_public.insert(id) {
            return Err(bad("duplicate linked public native-jint declaration"));
        }
        Ok(true)
    } else {
        Ok(false)
    }
}
fn family_instance_method_shape(method: &DexMethod) -> bool {
    // The pilot has one verified Activity receiver. No lifecycle or
    // framework override is admitted by this helper declaration predicate.
    let reserved = [
        "onCreate",
        "onDestroy",
        "onStart",
        "onResume",
        "onPause",
        "onStop",
        "onClick",
        "finish",
        "setContentView",
        "findViewById",
        "getLayoutInflater",
        "getApplicationContext",
        "getPackageManager",
        "getPackageName",
        "getApplicationInfo",
        "getResources",
        "getString",
        "getIntent",
        "isFinishing",
        "isDestroyed",
        "hashCode",
        "clone",
        "equals",
        "toString",
        "finalize",
        "getClass",
        "notify",
        "notifyAll",
        "wait",
    ];
    !method.is_static()
        && method.code_offset != 0
        && !method.name.starts_with('<')
        && !reserved.contains(&method.name.as_str())
        && method.access & !(0x1 | 0x2 | 0x4 | 0x10 | 0x1000) == 0
        && (method.access & 7).count_ones() == 1
}
fn family_instance_helper(method: &DexMethod, allow_refs: bool) -> bool {
    family_instance_method_shape(method)
        && objects::method_word_shape(&method.descriptor, 4, allow_refs)
}
#[derive(Clone, Copy)]
struct FamilyLayerPolicy {
    allow_interfaces: bool,
    selective: bool,
}
fn validate_activity_layer_class(
    child_name: &str,
    base_name: &str,
    base: &DexClass,
    expected_super: &str,
    meta: &DexMetadata,
    activity_ref_types: &mut Vec<String>,
    policy: FamilyLayerPolicy,
) -> Result<()> {
    let FamilyLayerPolicy {
        allow_interfaces,
        selective: selective_family,
    } = policy;
    let package = child_name.rsplit_once('/').map(|p| p.0);
    let base_package = base_name.rsplit_once('/').map(|p| p.0);
    let same_package = package.is_some() && package == base_package;
    if base.name != base_name
        || base_name == child_name
        || package.is_none()
        || base_package.is_none()
        || (!same_package && base.access & 0x1 == 0)
        || base.superclass.as_deref() != Some(expected_super)
        || ["android/", "java/", "javax/", "dalvik/"]
            .iter()
            .any(|p| base_name.starts_with(p))
        || base.is_interface()
        || base.access & !(0x1 | ABSTRACT | 0x1000) != 0
        || (!allow_interfaces && !base.interfaces.is_empty())
    {
        return Err(unsupported(
            "Activity base must be a linked accessible Activity family class",
        ));
    }
    if !base.interfaces.is_empty() {
        interfaces::validate_list(meta, base)?;
    }
    let mut ctor = None;
    let mut has_clinit = false;
    for method in &base.methods {
        match (method.name.as_str(), method.descriptor.as_str()) {
            ("<init>", "()V") => {
                if ctor.replace(method).is_some() {
                    return Err(unsupported(
                        "Activity base must have exactly one accessible concrete ()V constructor",
                    ));
                }
            }
            ("<clinit>", "()V") => {
                if has_clinit
                    || method.code_offset == 0
                    || !method.is_static()
                    || method.access & !(STATIC | CONSTRUCTOR | 0x1000) != 0
                {
                    return Err(unsupported(
                        "Activity base class initializer must be one concrete static ()V method",
                    ));
                }
                has_clinit = true;
            }
            _ if selective_family
                && family_methods::activity_lifecycle_phase(&method.name, &method.descriptor)
                    .is_some()
                && family_methods::lifecycle_declaration(method) => {}
            _ if selective_family
                && family_methods::activity_lifecycle_phase(&method.name, &method.descriptor)
                    .is_none()
                && !reachability::modeled_virtual_collision(method)
                && !(method.name == "onClick" && method.descriptor == "(Landroid/view/View;)V") => {
            }
            _ if !selective_family
                && family_instance_helper(method, allow_interfaces)
                && base.methods.len() <= 16 => {}
            _ => {
                return Err(ArmrError::new(ErrorKind::Unsupported, format!(
                    "Activity base may contain one accessible ()V constructor, primitive-only <clinit>()V and bounded concrete instance helpers: {}.{}{} access={:#x} has_body={} declared_methods={} selective_family={selective_family}",
                    base.name, method.name, method.descriptor, method.access, method.code_offset != 0, base.methods.len()
                )));
            }
        }
    }
    let ctor = ctor.ok_or_else(|| {
        unsupported("Activity base must have one accessible concrete ()V constructor")
    })?;
    if ctor.code_offset == 0
        || ctor.access & CONSTRUCTOR == 0
        || (ctor.access & 7).count_ones() > 1
        || ctor.access & !(0x1 | 0x4 | CONSTRUCTOR | 0x1000) != 0
        || (!same_package && ctor.access & (0x1 | 0x4) == 0)
    {
        return Err(unsupported(
            "Activity base must have one accessible concrete ()V constructor",
        ));
    }

    let mut instance_fields = 0usize;
    let mut static_fields = 0usize;
    for field in &base.fields {
        if field.access & STATIC != 0 {
            if !static_field_modifiers_valid(field.access) {
                return Err(unsupported(
                    "unsupported Activity base static field modifiers",
                ));
            }
            static_fields += 1;
        } else {
            // Preserve the actual final modifier. The managed-only family
            // route may write it only in its exact declaring constructor.
            let permitted = 0x7 | 0x1000 | if selective_family { 0x10 } else { 0 };
            if field.access & !permitted != 0 || (field.access & 7).count_ones() > 1 {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    format!(
                        "unsupported Activity base field modifiers: {}.{} {} access={:#x}",
                        base.name, field.name, field.descriptor, field.access
                    ),
                ));
            }
            instance_fields += 1;
        }
        if (if field.access & STATIC != 0 {
            inherited_instance_kind(&field.descriptor)
        } else {
            record_activity_kind(&field.descriptor, true, meta, activity_ref_types)
        })
        .is_none()
        {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                format!(
                    "unsupported Activity base field descriptor: {}.{} {}",
                    base.name, field.name, field.descriptor
                ),
            ));
        }
    }
    if instance_fields > 32 {
        return Err(unsupported("Activity base exceeds 32 instance fields"));
    }
    if static_fields > 32 {
        return Err(unsupported("Activity base exceeds 32 static fields"));
    }
    Ok(())
}
#[cfg(test)]
fn validate_activity_base_class(child_name: &str, base_name: &str, base: &DexClass) -> Result<()> {
    validate_activity_layer_class(
        child_name,
        base_name,
        base,
        "android/app/Activity",
        &DexMetadata::default(),
        &mut Vec::new(),
        FamilyLayerPolicy {
            allow_interfaces: false,
            selective: false,
        },
    )
}
fn in_same_package(left: &str, right: &str) -> bool {
    match (left.rsplit_once('/'), right.rsplit_once('/')) {
        (Some((left_package, _)), Some((right_package, _))) => left_package == right_package,
        _ => false,
    }
}
fn inherited_field_accessible(child_name: &str, base_name: &str, field: &DexField) -> bool {
    match field.access & 0x7 {
        0x1 | 0x4 => true,
        0x2 => false,
        0 => in_same_package(child_name, base_name),
        _ => false,
    }
}
fn resolve_family_instance_field(
    family: &StaticFamily<'_>,
    owner: &str,
    field_name: &str,
    ty: &str,
    activity_ref_types: &[String],
) -> Result<ManagedField> {
    let Some(start) = family.index(owner) else {
        return Ok(ManagedField::Unsupported);
    };
    let mut slot_base = 0usize;
    for (layer, (_, fields)) in family.layers.iter().enumerate() {
        let instance_count = fields
            .iter()
            .filter(|field| field.access & STATIC == 0)
            .count();
        if layer >= start {
            if let Some((slot, field)) = fields
                .iter()
                .filter(|field| field.access & STATIC == 0)
                .enumerate()
                .find(|(_, field)| field.name == field_name && field.descriptor == ty)
            {
                if layer == 0 {
                    return Ok(ManagedField::Own {
                        slot: slot_base + slot,
                        kind: family_instance_kind(ty, false, activity_ref_types)
                            .ok_or_else(|| unsupported("unsupported Activity field type"))?,
                        private: field.access & PRIVATE != 0,
                        final_field: field.access & 0x10 != 0,
                    });
                }
                return Ok(ManagedField::Inherited {
                    slot: slot_base + slot,
                    kind: family_instance_kind(ty, true, activity_ref_types)
                        .ok_or_else(|| unsupported("unsupported Activity base field type"))?,
                    declaring: layer,
                    access: field.access,
                });
            }
            // An exact declaration with opposite staticness still shadows
            // ancestors. Never select a different declaration by opcode.
            if fields
                .iter()
                .any(|f| f.name == field_name && f.descriptor == ty)
            {
                return Err(bad(
                    "referenced Activity field has no exact declared instance member",
                ));
            }
        }
        slot_base += instance_count;
    }
    Err(bad(
        "referenced Activity field has no exact declared member",
    ))
}
#[cfg(test)]
fn resolve_instance_field(
    root_name: &str,
    root_fields: &[DexField],
    base: Option<(&str, &[DexField])>,
    owner: &str,
    field_name: &str,
    ty: &str,
) -> Result<ManagedField> {
    let mut layers = vec![(root_name, root_fields)];
    layers.extend(base);
    resolve_family_instance_field(&StaticFamily { layers }, owner, field_name, ty, &[])
}
fn declared_static_slot(
    meta: &DexMetadata,
    static_slot_base: &BTreeMap<String, usize>,
    owner: &str,
    field_name: &str,
    ty: &str,
    object_owners: &[&str],
) -> Result<Option<(usize, ManagedFieldKind)>> {
    let Some(&base) = static_slot_base.get(owner) else {
        return Ok(None);
    };
    let class = meta
        .class(owner)
        .ok_or_else(|| bad("static field owner missing from DEX metadata"))?;
    let found = class
        .fields
        .iter()
        .filter(|field| field.access & STATIC != 0)
        .enumerate()
        .find(|(_, field)| field.name == field_name && field.descriptor == ty);
    let Some((ordinal, _)) = found else {
        return Ok(None);
    };
    let kind = static_kind(ty, object_owners)
        .ok_or_else(|| unsupported("unsupported exact static field descriptor"))?;
    Ok(Some((base + ordinal, kind)))
}
// Proven ordered family only, never an arbitrary Java class loader.
struct StaticFamily<'a> {
    layers: Vec<(&'a str, &'a [DexField])>,
}
impl StaticFamily<'_> {
    fn index(&self, name: &str) -> Option<usize> {
        self.layers.iter().position(|(owner, _)| *owner == name)
    }
    fn is_ancestor(&self, caller: &str, owner: &str) -> bool {
        self.index(caller)
            .zip(self.index(owner))
            .is_some_and(|(c, d)| c < d)
    }
}
// Returns exact declaring owner, static slot and field kind.
fn resolve_static_field(
    meta: &DexMetadata,
    static_slot_base: &BTreeMap<String, usize>,
    family: &StaticFamily<'_>,
    owner: &str,
    field_name: &str,
    ty: &str,
    object_owners: &[&str],
) -> Result<Option<(String, usize, ManagedFieldKind)>> {
    if let Some(start) = family.index(owner) {
        for (layer, fields) in family.layers.iter().skip(start) {
            if let Some((slot, kind)) =
                declared_static_slot(meta, static_slot_base, layer, field_name, ty, object_owners)?
            {
                return Ok(Some(((*layer).to_owned(), slot, kind)));
            }
            if fields
                .iter()
                .any(|f| f.name == field_name && f.descriptor == ty)
            {
                return Ok(None);
            }
        }
        return Ok(None);
    }
    if let Some((slot, kind)) =
        declared_static_slot(meta, static_slot_base, owner, field_name, ty, object_owners)?
    {
        return Ok(Some((owner.to_owned(), slot, kind)));
    }
    // Only a fully admitted ordinary final leaf can name its actual abstract
    // parent's exact primitive static field. An exact opposite-staticness
    // declaration still shadows its ancestor. Utilities remain own-only.
    if !object_owners.contains(&owner) {
        return Ok(None);
    }
    if let Some(c) = meta.class(owner) {
        if c.fields
            .iter()
            .any(|f| f.name == field_name && f.descriptor == ty)
        {
            return Ok(None);
        }
        if let Some(parent) = objects::ordinary_static_parent(c, meta)
            .filter(|p| object_owners.contains(&p.name.as_str()))
        {
            if inherited_instance_kind(ty).is_some() {
                if let Some((slot, kind)) = declared_static_slot(
                    meta,
                    static_slot_base,
                    &parent.name,
                    field_name,
                    ty,
                    object_owners,
                )? {
                    return Ok(Some((parent.name.clone(), slot, kind)));
                }
            }
        }
    }
    Ok(None)
}
fn combined_instance_slots(root: usize, base: usize) -> Result<usize> {
    let total = root
        .checked_add(base)
        .ok_or_else(|| unsupported("managed Activity exceeds 32 instance fields"))?;
    if total > 32 {
        return Err(unsupported("managed Activity exceeds 32 instance fields"));
    }
    Ok(total)
}
fn direct_constructor_receiver(w: u16, third: u16) -> Option<u16> {
    match w as u8 {
        0x70 if (w >> 12) == 1 && ((w >> 8) & 0x0f) == 0 && (third >> 4) == 0 => Some(third & 0x0f),
        0x76 if (w >> 8) == 1 => Some(third),
        _ => None,
    }
}
pub fn verify_managed_activity_layer_constructor(
    base_name: &str,
    expected_super: &str,
    body: &ManagedBody,
    refs: &[ManagedRef],
    allow_objects: bool,
) -> Result<usize> {
    if body.owner != base_name
        || body.is_static
        || body.private
        || body.inputs != 1
        || if allow_objects {
            body.outputs == 0 || body.outputs > 5
        } else {
            body.outputs != 1
        }
        || body.registers == 0
        || !body.tries.is_empty()
        || body.insns.len() < 4
    {
        return Err(unsupported(
            "Activity base constructor must initialize Activity first",
        ));
    }
    let this = body.registers - 1;
    let words = &body.insns;
    if direct_constructor_receiver(words[0], words[2]) != Some(this as u16)
        || words.last() != Some(&0x000e)
    {
        return Err(unsupported(
            "Activity base constructor must invoke Activity.<init> on this first and return-void",
        ));
    }
    let id = usize::from(words[1]);
    let target = refs
        .get(id)
        .ok_or_else(|| bad("Activity base constructor has an invalid method reference"))?;
    if target.class != expected_super || target.name != "<init>" || target.signature != "()V" {
        return Err(unsupported(
            "Activity base constructor must call its exact immediate parent constructor",
        ));
    }
    // Only straight-line primitive operations and managed ready-object
    // allocation / exact constructor calls / typed reference field access
    // are admitted after the real platform init. The selected source and
    // runtime separately prove the actual allocation and constructor targets.
    // No arbitrary calls, host effects, branches or early returns.
    let mut at = 3;
    while at < words.len() {
        let w = words[at];
        let (width, data) = crate::managed_item_span(words, at)?;
        if data
            || !(matches!(w as u8,
            0x01..=0x06 | 0x12..=0x19 | 0x52 | 0x53 | 0x55..=0x5a |
            0x5c..=0x5f | 0x7b..=0x7e | 0x81 | 0x84 | 0x8d..=0x8f |
            0x90..=0xa5 | 0xb0..=0xc5 | 0xd0..=0xe2)
                || (allow_objects
                    && (matches!(w as u8, 0x07..=0x09 | 0x22 | 0x5b)
                        || (matches!(w as u8, 0x70 | 0x76)
                            && refs.get(usize::from(words[at + 1])).is_some_and(|r| {
                                r.name == "<init>" && r.signature.ends_with(")V")
                            }))))
                || (w == 0x000e && at + 1 == words.len()))
        {
            return Err(unsupported(
                "Activity base constructor has unsupported non-primitive side effect",
            ));
        }
        at += width;
    }
    Ok(id)
}
#[cfg(test)]
fn validate_activity_base_constructor(
    base_name: &str,
    body: &ManagedBody,
    refs: &[ManagedRef],
) -> Result<usize> {
    verify_managed_activity_layer_constructor(base_name, "android/app/Activity", body, refs, false)
}
fn validate_activity_child_constructor(
    body: &ManagedBody,
    base: &ManagedActivityBase,
) -> Result<()> {
    if body.is_static || body.inputs != 1 || body.registers == 0 {
        return Err(unsupported(
            "Activity constructor has an incompatible frame",
        ));
    }
    let this = body.registers - 1;
    if body.insns.get(..3).is_none_or(|first| {
        usize::from(first[1]) != base.constructor
            || direct_constructor_receiver(first[0], first[2]) != Some(this as u16)
    }) {
        return Err(unsupported(
            "Activity constructor must invoke its proven base on this first",
        ));
    }
    let mut calls = 0usize;
    let mut at = 0usize;
    while at < body.insns.len() {
        let (width, data) = crate::managed_item_span(&body.insns, at)?;
        if data {
            at += width;
            continue;
        }
        let w = body.insns[at];
        if matches!(w as u8, 0x6e..=0x71 | 0x74..=0x77) {
            let chunk = body
                .insns
                .get(at..at + 3)
                .ok_or_else(|| bad("truncated Activity constructor call"))?;
            let id = usize::from(chunk[1]);
            let third = chunk[2];
            if id == base.constructor {
                let receiver = direct_constructor_receiver(w, third).ok_or_else(|| {
                    unsupported(
                        "Activity constructor must invoke the proven base constructor directly",
                    )
                })?;
                if receiver != this as u16 {
                    return Err(unsupported(
                        "Activity constructor must invoke the proven base constructor on this",
                    ));
                }
                calls += 1;
            } else if id == base.super_constructor {
                return Err(unsupported(
                    "Activity constructor must use the proven Activity base, not Activity.<init> directly",
                ));
            }
        }
        at += width;
    }
    if calls != 1 {
        return Err(unsupported(
            "Activity constructor must invoke the proven base constructor exactly once",
        ));
    }
    Ok(())
}
pub fn managed_class_initializer_opcode(w: u16) -> bool {
    matches!(
        w as u8,
        0x00
            | 0x01..=0x09
            | 0x0e
            | 0x22
            | 0x70
            | 0x76
            | 0x12..=0x19
            | 0x28..=0x2a
            | 0x31..=0x3d
            | 0x60..=0x6d
            | 0x7b..=0x7e
            | 0x81
            | 0x84
            | 0x8d..=0x8f
            | 0x90..=0xa5
            | 0xb0..=0xc5
            | 0xd0..=0xe2
    )
}
#[path = "dex_init_helpers.rs"]
mod init_helpers;
pub use init_helpers::ordinary_initializer_composition_opcode;

fn validate_class_initializer(
    owner: &str,
    body: &ManagedBody,
    field_refs: &[(String, String, String)],
    meta: &DexMetadata,
    static_slot_base: &BTreeMap<String, usize>,
    family: &StaticFamily<'_>,
    object_owners: &[&str],
) -> Result<()> {
    if body.owner != owner || !body.is_static || body.inputs != 0 || !body.tries.is_empty() {
        return Err(unsupported(
            "class initializer must be a static ()V method without handlers",
        ));
    }
    let compose = object_owners.contains(&owner)
        && meta.class(owner).is_some_and(|c| {
            c.access & 0x400 != 0 || objects::ordinary_static_parent(c, meta).is_some()
        })
        && init_helpers::contains_static_call(body)?;
    let mut at = 0usize;
    while at < body.insns.len() {
        let (width, data) = crate::managed_item_span(&body.insns, at)?;
        if data {
            return Err(unsupported("class initializer may not contain inline data"));
        }
        let chunk = body
            .insns
            .get(at..at + width)
            .ok_or_else(|| bad("truncated class initializer instruction"))?;
        let w = chunk[0];
        if !(if compose {
            ordinary_initializer_composition_opcode(w, false)
        } else {
            managed_class_initializer_opcode(w)
        }) {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                format!("unsupported class initializer opcode {:#04x}", w as u8),
            ));
        }
        let op = w as u8;
        let ordinary_base = object_owners.contains(&owner)
            && meta.class(owner).is_some_and(|c| c.access & 0x400 != 0);
        if ordinary_base && matches!(op, 0x22 | 0x70 | 0x76) {
            return Err(unsupported(
                "ordinary abstract base initializer cannot allocate or invoke constructors",
            ));
        }
        if matches!(op, 0x60..=0x6d) {
            let id = usize::from(
                *chunk
                    .get(1)
                    .ok_or_else(|| bad("truncated class initializer field reference"))?,
            );
            let (field_owner, field_name, ty) = field_refs
                .get(id)
                .ok_or_else(|| bad("invalid class initializer field reference"))?;
            let Some((actual_owner, _, kind)) = resolve_static_field(
                meta,
                static_slot_base,
                family,
                field_owner,
                field_name,
                ty,
                object_owners,
            )?
            else {
                return Err(unsupported(
                    "class initializer field has no exact static declaration",
                ));
            };
            let (get, put) = match kind {
                ManagedFieldKind::Int => (0x60, 0x67),
                ManagedFieldKind::Boolean => (0x63, 0x6a),
                ManagedFieldKind::Byte => (0x64, 0x6b),
                ManagedFieldKind::Char => (0x65, 0x6c),
                ManagedFieldKind::Short => (0x66, 0x6d),
                ManagedFieldKind::Long => (0x61, 0x68),
                ManagedFieldKind::ObjectRef(_) => (0x62, 0x69),
                ManagedFieldKind::View
                | ManagedFieldKind::ArrayRef(_)
                | ManagedFieldKind::ActivityReference(_) => {
                    return Err(unsupported("class initializer cannot use host View field"))
                }
            };
            if op != get && op != put {
                return Err(unsupported(
                    "class initializer static field opcode does not match its declaration",
                ));
            }
            // A family initializer may name its own class or an ancestor,
            // never a descendant's alias or a foreign class. A utility
            // initializer remains own-declarations only.
            let own_ancestor = |target: &str| {
                family.is_ancestor(owner, target)
                    || (object_owners.contains(&owner)
                        && object_owners.contains(&target)
                        && meta
                            .class(owner)
                            .and_then(|c| objects::ordinary_static_parent(c, meta))
                            .is_some_and(|parent| parent.name == target))
            };
            if field_owner != owner && !own_ancestor(field_owner) {
                return Err(unsupported(
                    "class initializer may access only its own static fields or an ancestor symbol",
                ));
            }
            if actual_owner != owner {
                if !own_ancestor(&actual_owner) {
                    return Err(unsupported(
                        "class initializer may access only its own static fields",
                    ));
                }
                if op != get {
                    return Err(unsupported(
                        "class initializer may only read a verified base static field",
                    ));
                }
                let ancestor = meta
                    .class(&actual_owner)
                    .ok_or_else(|| bad("initializer field owner missing"))?;
                let field = ancestor
                    .fields
                    .iter()
                    .find(|f| {
                        f.access & STATIC != 0 && f.name == *field_name && f.descriptor == *ty
                    })
                    .ok_or_else(|| {
                        bad("class initializer field has no exact static declaration")
                    })?;
                if !inherited_field_accessible(owner, &actual_owner, field) {
                    return Err(unsupported(
                        "class initializer cannot access an inaccessible base static field",
                    ));
                }
            }
        }
        at += width;
    }
    Ok(())
}
#[path = "dex_link.rs"]
mod link;
#[path = "dex_reachability.rs"]
mod reachability;
/// Link only canonical, package-local DEX members. Never uses an external class loader.
pub fn managed_program_parts(parts: &[&[u8]], name: &str) -> Result<ManagedProgram> {
    managed_program_parts_inner(parts, name, false, true)
}
/// Explicit opt-in to declaration-only app-owned bounded static primitive native targets.
/// Targets are recorded as linked method IDs in `ManagedProgram::native_jint`;
/// no body is fabricated and no call or library load is authorized here.
pub fn managed_program_parts_with_native_jint(
    parts: &[&[u8]],
    name: &str,
) -> Result<ManagedProgram> {
    // Keep established eager static-primitive admission first. Only an independently
    // verified instance-only candidate may enter the new bounded route.
    match managed_program_parts_inner(parts, name, true, true) {
        Ok(program) => Ok(program),
        Err(legacy) => managed_program_parts_mode(parts, name, false, true, true).or(Err(legacy)),
    }
}
fn managed_program_parts_inner(
    parts: &[&[u8]],
    name: &str,
    allow_native_jint: bool,
    allow_reachable_selection: bool,
) -> Result<ManagedProgram> {
    managed_program_parts_mode(
        parts,
        name,
        allow_native_jint,
        allow_reachable_selection,
        false,
    )
}
fn managed_program_parts_mode(
    parts: &[&[u8]],
    name: &str,
    allow_native_jint: bool,
    allow_reachable_selection: bool,
    allow_native_objects: bool,
) -> Result<ManagedProgram> {
    managed_program_parts_index_mode(
        parts,
        name,
        allow_native_jint,
        allow_reachable_selection,
        allow_native_objects,
        true,
    )
}
fn selected_body(
    unit: &link::Unit<'_>,
    owner: &str,
    method: &DexMethod,
    args: usize,
    pools: &mut link::Pools,
) -> Result<ManagedBody> {
    let bytes = unit.code(method.code_offset)?;
    let registers = half(bytes, 0)? as usize;
    let inputs = half(bytes, 2)? as usize;
    let outputs = half(bytes, 4)? as usize;
    if registers > 64 || inputs != args || inputs > registers || outputs > 5 {
        return Err(unsupported("unsupported register frame or argument layout"));
    }
    let count = word(bytes, 12)? as usize;
    if !(1..=2048).contains(&count) {
        return Err(unsupported("managed method exceeds instruction budget"));
    }
    let codes = sub(bytes, 16, count * 2)?;
    let (tries, consumed) = handlers(bytes, count, half(bytes, 6)? as usize, &unit.types)?;
    let padding = &bytes[consumed..];
    if padding.len() > 3 || padding.iter().any(|&v| v != 0) {
        return Err(bad("noncanonical code item extent"));
    }
    Ok(ManagedBody {
        tries,
        owner: owner.to_owned(),
        is_static: method.is_static(),
        private: method.access & PRIVATE != 0,
        registers,
        inputs,
        outputs,
        insns: unit.relocate(codes, pools)?,
    })
}

fn managed_program_parts_index_mode(
    parts: &[&[u8]],
    name: &str,
    allow_native_jint: bool,
    allow_reachable_selection: bool,
    allow_native_objects: bool,
    sparse: bool,
) -> Result<ManagedProgram> {
    let linked = link::collect(parts, sparse)?;
    managed_program_from_index(
        linked,
        name,
        allow_native_jint,
        allow_reachable_selection,
        allow_native_objects,
    )
}
fn managed_program_from_index(
    linked: link::Linked<'_>,
    name: &str,
    allow_native_jint: bool,
    allow_reachable_selection: bool,
    allow_native_objects: bool,
) -> Result<ManagedProgram> {
    let link::Linked {
        meta,
        units,
        owners,
        mut pools,
        stats: _,
    } = linked;
    link::validate_executable_names(&meta)?;
    let class = meta
        .class(name)
        .ok_or_else(|| bad("manifest Activity not declared by DEX"))?;
    // Keep the original direct-object and mixed/native behavior separate
    // from the managed-only source-indexed family route.
    let direct_lazy = allow_reachable_selection
        && !allow_native_jint
        && class.superclass.as_deref() == Some("android/app/Activity");
    let allow_interfaces = !allow_native_jint && !allow_native_objects;
    let selective_family = allow_reachable_selection
        && allow_interfaces
        && class.superclass.as_deref() != Some("android/app/Activity");
    let lazy = direct_lazy || selective_family;
    let legacy_root_interfaces = class.interfaces.is_empty()
        || class.interfaces.as_slice() == ["android/view/View$OnClickListener"];
    if !legacy_root_interfaces && allow_interfaces {
        interfaces::validate_list(&meta, class)?;
    }
    if class.access & (ABSTRACT | INTERFACE) != 0
        || !(legacy_root_interfaces || allow_interfaces)
        || class.methods.len() < 2
        || (!lazy && class.methods.len() > 16)
    {
        return Err(unsupported(
            "managed pilot requires a concrete Activity with at most 16 supported methods",
        ));
    }
    if lazy
        && class
            .methods
            .iter()
            .any(reachability::modeled_virtual_collision)
    {
        return Err(unsupported(
            "direct Activity declares an unmodeled framework method override",
        ));
    }
    let root_instance_slots = class
        .fields
        .iter()
        .filter(|field| field.access & STATIC == 0)
        .count();
    if root_instance_slots > 32 {
        return Err(unsupported("managed Activity exceeds 32 instance fields"));
    }
    if class
        .fields
        .iter()
        .filter(|field| field.access & STATIC != 0)
        .count()
        > 32
    {
        return Err(unsupported("managed Activity exceeds 32 static fields"));
    }
    let mut activity_ref_types = Vec::new();
    for field in &class.fields {
        if field.access & 0x40 != 0 {
            return Err(unsupported("volatile Activity fields are not modeled"));
        }
        if field.access & STATIC != 0 {
            if inherited_instance_kind(&field.descriptor).is_none()
                && !(direct_lazy && candidate_static_ref(name, &field.descriptor))
            {
                return Err(unsupported("unsupported exact static field descriptor"));
            }
            if !static_field_modifiers_valid(field.access) {
                return Err(unsupported("unsupported static field modifiers"));
            }
            continue;
        }
        if record_activity_kind(&field.descriptor, false, &meta, &mut activity_ref_types).is_none()
        {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                format!(
                    "unsupported Activity field descriptor: {}.{} {}",
                    class.name, field.name, field.descriptor
                ),
            ));
        }
        if field.access & !(0x7 | 0x10 | 0x80 | 0x1000) != 0 || (field.access & 7).count_ones() > 1
        {
            return Err(unsupported("unsupported Activity field modifiers"));
        }
    }
    let definition = |method, signature| {
        class
            .methods
            .iter()
            .find(|m| {
                m.name == method
                    && m.descriptor == signature
                    && m.code_offset != 0
                    && m.access & (NATIVE | ABSTRACT | STATIC | 0x20 | 0x20000) == 0
            })
            .ok_or_else(|| unsupported("missing supported instance method body"))
    };
    let ctor = definition("<init>", "()V")?;
    let create = definition("onCreate", "(Landroid/os/Bundle;)V")?;
    let callback = |method: &str| -> Result<Option<&DexMethod>> {
        let found = class
            .methods
            .iter()
            .find(|m| m.name == method && m.descriptor == "()V");
        if let Some(m) = found {
            if m.access & (STATIC | NATIVE | ABSTRACT | PRIVATE | CONSTRUCTOR | 0x20 | 0x20000) != 0
                || m.access & (0x1 | 0x4) == 0
                || m.code_offset == 0
            {
                return Err(unsupported(
                    "unsupported Activity callback override or visibility",
                ));
            }
        }
        Ok(found)
    };
    let click = if class.interfaces.as_slice() == ["android/view/View$OnClickListener"] {
        let m = definition("onClick", "(Landroid/view/View;)V")?;
        if m.access & 1 == 0 || m.access & (PRIVATE | CONSTRUCTOR) != 0 {
            return Err(unsupported("onClick must be a public instance method"));
        }
        Some(m)
    } else {
        None
    };
    let mut new_intent = None;
    for m in class.methods.iter().filter(|m| m.name == "onNewIntent") {
        if !(lazy && allow_interfaces)
            || activity_lifecycle_phase(&m.name, &m.descriptor) != Some(6)
            || !family_methods::lifecycle_declaration(m)
            || new_intent.replace(m).is_some()
        {
            return Err(unsupported("unsupported Activity task/component lifecycle callback: onNewIntent requires exact managed-only declaration"));
        }
    }
    let destroy = callback("onDestroy")?;
    let lifecycle = [
        callback("onStart")?,
        callback("onResume")?,
        callback("onPause")?,
        callback("onStop")?,
    ];
    let body =
        |owner: &str, method: &DexMethod, args, pools: &mut link::Pools| -> Result<ManagedBody> {
            let unit = units
                .get(*owners.get(owner).ok_or_else(|| bad("DEX owner missing"))?)
                .ok_or_else(|| bad("DEX unit missing"))?;
            selected_body(unit, owner, method, args, pools)
        };
    let mut activity_bases = Vec::new();
    let mut base_constructors = Vec::new();
    let mut family_classes = vec![class];
    let mut child = name;
    let mut superclass = class
        .superclass
        .as_deref()
        .ok_or_else(|| unsupported("manifest Activity lacks a superclass"))?;
    let mut seen = BTreeSet::from([name]);
    while superclass != "android/app/Activity" {
        if seen.len() >= 8 || !seen.insert(superclass) {
            return Err(unsupported(
                "Activity family exceeds existing class budget or has a cycle",
            ));
        }
        let base = meta.class(superclass).ok_or_else(|| unsupported(
            "managed Activity must end at android.app.Activity through linked accessible Activity bases"))?;
        let next = base
            .superclass
            .as_deref()
            .ok_or_else(|| unsupported("Activity base lacks its parent"))?;
        validate_activity_layer_class(
            child,
            superclass,
            base,
            next,
            &meta,
            &mut activity_ref_types,
            FamilyLayerPolicy {
                allow_interfaces,
                selective: selective_family,
            },
        )?;
        let ctor = base
            .methods
            .iter()
            .find(|m| m.name == "<init>" && m.descriptor == "()V")
            .ok_or_else(|| {
                unsupported("Activity base must have one accessible concrete ()V constructor")
            })?;
        pools.declaration(superclass, ctor)?;
        let base_body = body(superclass, ctor, 1, &mut pools)?;
        let super_constructor = verify_managed_activity_layer_constructor(
            superclass,
            next,
            &base_body,
            &pools.refs,
            selective_family,
        )?;
        let constructor = pools
            .refs
            .iter()
            .position(|r| r.class == superclass && r.name == "<init>" && r.signature == "()V")
            .ok_or_else(|| bad("Activity base constructor missing from linked method table"))?;
        activity_bases.push(ManagedActivityBase {
            class: superclass.to_owned(),
            constructor,
            super_constructor,
        });
        base_constructors.push(base_body);
        family_classes.push(base);
        child = superclass;
        superclass = next;
    }
    if let Some(base) = activity_bases.first() {
        validate_activity_child_constructor(&body(name, ctor, 1, &mut pools)?, base)?;
    }
    // Every descendant declaration must be a valid override of any visible
    // admitted virtual ancestor. Private ancestor helpers are not inherited.
    for (i, child) in family_classes.iter().enumerate() {
        for parent in family_classes.iter().skip(i + 1) {
            for ancestor in parent
                .methods
                .iter()
                .filter(|m| family_instance_helper(m, allow_interfaces) && m.access & PRIVATE == 0)
            {
                if let Some(m) = child
                    .methods
                    .iter()
                    .find(|m| m.name == ancestor.name && m.descriptor == ancestor.descriptor)
                {
                    if !family_instance_helper(m, allow_interfaces)
                        || m.access & PRIVATE != 0
                        || ancestor.access & 0x10 != 0
                        || (ancestor.access & 1 != 0 && m.access & 1 == 0)
                    {
                        return Err(unsupported(
                            "invalid Activity helper override or visibility",
                        ));
                    }
                }
            }
        }
    }
    let source_family = if selective_family {
        let index = family_methods::FamilyIndex::new(&family_classes)?;
        for &c in &family_classes {
            if let Some(m) = c
                .methods
                .iter()
                .find(|m| family_methods::unmodeled_lifecycle(m))
            {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    format!(
                        "unsupported Activity task/component lifecycle callback: {}.{}{}",
                        c.name, m.name, m.descriptor
                    ),
                ));
            }
        }
        Some(index)
    } else {
        None
    };
    // Each host lifecycle is a genuine root executable declaration. In a
    // verified family, inherited no-arg callbacks also run at host entry.
    let mut family_entries = [
        Some((class, create)),
        lifecycle[0].map(|m| (class, m)),
        lifecycle[1].map(|m| (class, m)),
        lifecycle[2].map(|m| (class, m)),
        lifecycle[3].map(|m| (class, m)),
        destroy.map(|m| (class, m)),
        new_intent.map(|m| (class, m)),
    ];
    if let Some(index) = &source_family {
        for (phase, entry) in family_entries.iter_mut().enumerate() {
            *entry = index.entry(phase as u8)?;
        }
    }
    let (activity_interfaces, activity_bindings) = if allow_interfaces {
        interfaces::activity_bindings(&meta, &family_classes)?
    } else {
        (BTreeSet::new(), BTreeMap::new())
    };
    let activity_interface_implementations = activity_bindings
        .values()
        .map(|(c, m)| reachability::key(&c.name, m))
        .collect::<BTreeSet<_>>();
    let family = StaticFamily {
        layers: family_classes
            .iter()
            .map(|c| (c.name.as_str(), c.fields.as_slice()))
            .collect(),
    };
    let combined_slots =
        family
            .layers
            .iter()
            .skip(1)
            .try_fold(root_instance_slots, |total, (_, fields)| {
                combined_instance_slots(
                    total,
                    fields.iter().filter(|f| f.access & STATIC == 0).count(),
                )
            })?;

    // Scan every actual selected body to closure, without branch pruning.
    // Class metadata remains fully decoded/unique; only executable bodies
    // may be omitted. Explicit mixed and legacy comparison routes stay eager.
    let mut selection = reachability::Selection::new(name, lazy);
    let (mut calls, mut used_fields) = (BTreeSet::new(), BTreeSet::new());
    let mut native_jint = BTreeSet::new();
    let mut native_jint_public = BTreeSet::new();
    let mut selected_native_objects = BTreeMap::new();
    let mut selected_bodies = BTreeMap::new();
    let mut object_owners = BTreeSet::new();
    let mut interface_calls = BTreeSet::new();
    let mut ordinary_virtual_calls = BTreeSet::new();
    let mut ordinary_super_calls = BTreeSet::new();
    let mut ordinary_static_calls = BTreeSet::new();
    let mut source_calls = BTreeMap::new();
    selection.activate(class)?;
    for base in &activity_bases {
        let c = meta
            .class(&base.class)
            .ok_or_else(|| bad("base DEX definition missing"))?;
        selection.activate(c)?;
        if selective_family {
            let ctor = c
                .methods
                .iter()
                .find(|m| m.name == "<init>" && m.descriptor == "()V")
                .ok_or_else(|| bad("missing verified base constructor"))?;
            selection.exact(c, ctor)?;
        }
    }
    if selective_family {
        for &(c, m) in family_entries.iter().flatten() {
            selection.exact(c, m)?;
        }
    }
    while let Some((owner, m)) = selection.pop() {
        // Definitions may be selected as lifecycle roots or initialization
        // without being named by an instruction. Use their exact validated
        // method identity before any native or helper binding lookup.
        pools.declaration(owner, m)?;
        if m.code_offset == 0 {
            let c = meta
                .class(owner)
                .ok_or_else(|| bad("active DEX definition missing"))?;
            if allow_native_objects
                && objects::exact_owned_instance_native(c, &m.name, &m.descriptor)
            {
                // Allocation discovery is order independent; require a selected
                // actual new-instance owner after closure completes.
                let id = pools
                    .refs
                    .iter()
                    .position(|r| {
                        r.class == owner && r.name == m.name && r.signature == m.descriptor
                    })
                    .ok_or_else(|| bad("ordinary native declaration missing linked identity"))?;
                if selected_native_objects
                    .insert(id, (owner.to_owned(), m.access))
                    .is_some()
                    || selected_native_objects.len() > crate::OWNED_STATIC_JINT_MAX_METHODS
                {
                    return Err(unsupported("ordinary native binding count or duplicate"));
                }
                continue;
            }
            if admit_native_jint(
                owner,
                &c.methods,
                m,
                &pools.refs,
                allow_native_jint,
                &mut native_jint,
                &mut native_jint_public,
            )? {
                continue;
            }
            if allow_native_jint
                && m.is_native()
                && m.is_static()
                && crate::static_primitive_signature(&m.descriptor).is_none()
            {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    format!("unsupported static JNI signature: {}", m.descriptor),
                ));
            }
            return Err(unsupported("active class has an abstract or native method"));
        }
        let unit = &units[owners[owner]];
        let inputs = usize::from(half(unit.code(m.code_offset)?, 2)?);
        let code = body(owner, m, inputs, &mut pools)?;
        let mut at = 0usize;
        while at < code.insns.len() {
            let w = code.insns[at];
            let (width, data) = crate::managed_item_span(&code.insns, at)?;
            if data {
                at += width;
                continue;
            }
            let chunk = code
                .insns
                .get(at..at + width)
                .ok_or_else(|| bad("truncated selected DEX instruction"))?;
            if m.name == "<clinit>" && matches!(w as u8, 0x22 | 0x70 | 0x76) {
                let target = if w as u8 == 0x22 {
                    pools
                        .types
                        .get(usize::from(chunk[1]))
                        .and_then(|v| class_name(v))
                } else {
                    let r = pools
                        .refs
                        .get(usize::from(chunk[1]))
                        .ok_or_else(|| bad("invalid initializer constructor reference"))?;
                    if r.name != "<init>" {
                        return Err(unsupported(
                            "class initializer may invoke only admitted ordinary constructors",
                        ));
                    }
                    Some(r.class.as_str())
                };
                let c = target.and_then(|owner| meta.class(owner)).ok_or_else(|| {
                    unsupported("class initializer cannot allocate or invoke platform object")
                })?;
                if !direct_lazy {
                    return Err(unsupported(
                        "ordinary allocation in class initializer requires direct managed route",
                    ));
                }
                objects::validate_object_class(name, c, &meta, allow_interfaces, false)?;
            }
            if lazy && w as u8 == 0x22 {
                let type_id = usize::from(chunk[1]);
                let descriptor = pools
                    .types
                    .get(type_id)
                    .ok_or_else(|| bad("ordinary object type index out of bounds"))?;
                if let Some(target) = class_name(descriptor).and_then(|name| meta.class(name)) {
                    if target.access & 1 == 0 && !in_same_package(owner, &target.name) {
                        return Err(unsupported("inaccessible ordinary object allocation class"));
                    }
                    // Prove the exact code-owned allocation target before class
                    // activation. No app Activity instances or platform stand-ins.
                    // A previously selected abstract base can never become
                    // an allocation target merely because it is in the set.
                    objects::validate_object_class(
                        name,
                        target,
                        &meta,
                        allow_interfaces,
                        selective_family,
                    )?;
                    if object_owners.insert(target.name.as_str()) {
                        if let Some(parent) = objects::object_parent(target, &meta) {
                            object_owners.insert(parent.name.as_str());
                            selection.activate(parent)?;
                        }
                        selection.activate(target)?;
                        for &id in &ordinary_virtual_calls {
                            let r = pools.refs.get(id).ok_or_else(|| {
                                bad("missing selected ordinary virtual reference")
                            })?;
                            if let Some((declaring, method)) =
                                objects::ordinary_virtual_target(&meta, r, target)?
                            {
                                selection.exact(declaring, method)?;
                            }
                        }
                        // A later allocation can satisfy an earlier selected
                        // interface call. Only actual allocated classes enter
                        // this fixed point, never all source declarations.
                        for &id in &interface_calls {
                            let r = pools
                                .refs
                                .get(id)
                                .ok_or_else(|| bad("missing selected interface reference"))?;
                            let (_, decl) = interfaces::exact_method(&meta, r)?;
                            if let Some(m) =
                                interfaces::object_implementation(&meta, target, &r.class, decl)?
                            {
                                selection.call(
                                    target,
                                    &ManagedRef {
                                        class: target.name.clone(),
                                        name: m.name.clone(),
                                        signature: m.descriptor.clone(),
                                    },
                                )?;
                            }
                        }
                    } else {
                        selection.activate(target)?;
                    }
                } else if descriptor == "Ljava/lang/Object;" {
                    return Err(unsupported("unsupported managed opcode 0x22 for unmodeled ordinary platform Object allocation"));
                }
            }
            if matches!(w as u8, 0x72 | 0x78) {
                if !allow_interfaces || m.name == "<clinit>" {
                    return Err(unsupported(
                        "invoke-interface requires explicit managed-only non-initializer route",
                    ));
                }
                let id = usize::from(chunk[1]);
                let r = pools
                    .refs
                    .get(id)
                    .ok_or_else(|| bad("invalid selected interface method reference"))?;
                calls.insert(id);
                if interface_calls.insert(id) {
                    let (declaring, decl) = interfaces::exact_method(&meta, r)?;
                    if selective_family && activity_interfaces.contains(&r.class) {
                        if let Some(&(c, m)) =
                            activity_bindings.get(&reachability::key(&declaring.name, decl))
                        {
                            selection.exact(c, m)?;
                        }
                    }
                    if !objects::method_word_shape(&r.signature, 4, true) {
                        return Err(unsupported(
                            "interface selected call exceeds bounded exact int/reference/void ABI",
                        ));
                    }
                    for &owner in &object_owners {
                        let target = meta
                            .class(owner)
                            .ok_or_else(|| bad("allocated object declaration missing"))?;
                        if target.access & 0x10 == 0 {
                            continue;
                        }
                        if let Some(m) =
                            interfaces::object_implementation(&meta, target, &r.class, decl)?
                        {
                            selection.call(
                                target,
                                &ManagedRef {
                                    class: target.name.clone(),
                                    name: m.name.clone(),
                                    signature: m.descriptor.clone(),
                                },
                            )?;
                        }
                    }
                }
            } else if matches!(w as u8, 0x6e..=0x71 | 0x74..=0x77) {
                let id = usize::from(chunk[1]);
                let r = pools
                    .refs
                    .get(id)
                    .ok_or_else(|| bad("invalid selected method reference"))?;
                if r.name == "<clinit>" {
                    return Err(unsupported(
                        "direct class initializer invocation is unsupported",
                    ));
                }
                if let Some(index) = activity_bases
                    .iter()
                    .position(|base| base.constructor == id)
                {
                    if family.index(owner) != Some(index)
                        || m.name != "<init>"
                        || m.descriptor != "()V"
                    {
                        return Err(unsupported("only the exact child Activity constructor may invoke its proven immediate base constructor"));
                    }
                }
                calls.insert(id);
                let op = if w as u8 >= 0x74 {
                    w as u8 - 6
                } else {
                    w as u8
                };
                let resolved = if let Some(index) = &source_family {
                    index.resolve(owner, m, op, r)?
                } else {
                    None
                };
                if let Some(call) = resolved {
                    use family_methods::SourceTarget;
                    match call.target {
                        SourceTarget::Body((c, m)) | SourceTarget::Lifecycle((c, m), _) => {
                            selection.exact(c, m)?
                        }
                        SourceTarget::Host => {}
                    }
                    source_calls.insert((owner.to_owned(), op, id), call);
                } else if allow_interfaces
                    && op == 0x6f
                    && (object_owners.contains(owner) || object_owners.contains(r.class.as_str()))
                {
                    if !object_owners.contains(owner) || !object_owners.contains(r.class.as_str()) {
                        return Err(unsupported(
                            "ordinary super requires exact selected leaf and direct parent",
                        ));
                    }
                    let (parent, method) = objects::ordinary_super_declaration(&meta, owner, m, r)?;
                    selection.exact(parent, method)?;
                    ordinary_super_calls.insert((owner.to_owned(), id));
                } else if allow_interfaces
                    && op == 0x6e
                    && objects::ordinary_virtual_declaration(&meta, r)?.is_some()
                {
                    if ordinary_virtual_calls.insert(id) {
                        for &owner in &object_owners {
                            let leaf = meta
                                .class(owner)
                                .ok_or_else(|| bad("missing exact allocated ordinary class"))?;
                            if let Some((declaring, method)) =
                                objects::ordinary_virtual_target(&meta, r, leaf)?
                            {
                                selection.exact(declaring, method)?;
                            }
                        }
                    }
                } else if allow_interfaces && op == 0x71 {
                    if let Some((declaring, method)) =
                        objects::ordinary_static_declaration(&meta, r)?
                    {
                        // Activate the real declaring class only. Actual ordinary
                        // layout admission for both classes is required at link.
                        selection.exact(declaring, method)?;
                        ordinary_static_calls.insert(id);
                    } else if let Some(target) = meta.class(&r.class) {
                        if target.is_interface() {
                            return Err(unsupported(
                                "interface declaration requires exact invoke-interface opcode",
                            ));
                        }
                        selection.call(target, r)?;
                    }
                } else if let Some(target) = meta.class(&r.class) {
                    if target.is_interface() {
                        return Err(unsupported(
                            "interface declaration requires exact invoke-interface opcode",
                        ));
                    }
                    selection.call(target, r)?;
                }
            }
            if matches!(w as u8, 0x52..=0x6d) {
                let id = usize::from(chunk[1]);
                let (field_owner, field_name, field_type) = pools
                    .field_refs
                    .get(id)
                    .ok_or_else(|| bad("invalid selected field reference"))?;
                used_fields.insert(id);
                if matches!(w as u8, 0x60..=0x6d) {
                    if let Some(target) = meta.class(field_owner) {
                        // Exact declaration or verified source candidate for
                        // an ordinary directly inherited primitive static field.
                        // A symbolic leaf alias does not activate the leaf.
                        // Final linking additionally requires both actual
                        // admitted ordinary owners, not descriptor activation.
                        let own = target
                            .fields
                            .iter()
                            .find(|f| f.name == *field_name && f.descriptor == *field_type);
                        let declaring = if lazy
                            && !(selective_family && family.index(field_owner).is_some())
                            && own.is_none_or(|f| f.access & STATIC == 0)
                        {
                            if allow_interfaces
                                && own.is_none()
                                && inherited_instance_kind(field_type).is_some()
                            {
                                objects::ordinary_static_parent(target, &meta).filter(|parent| {
                                    parent.fields.iter().any(|f| {
                                        f.name == *field_name
                                            && f.descriptor == *field_type
                                            && f.access & STATIC != 0
                                    })
                                })
                            } else {
                                None
                            }
                            .ok_or_else(|| {
                                unsupported(
                                    "selected static field lacks an exact static declaration",
                                )
                            })?
                        } else {
                            target
                        };
                        selection.activate(declaring)?;
                    }
                }
            }
            at += width;
        }

        if selected_bodies
            .insert(
                (owner.to_owned(), m.name.clone(), m.descriptor.clone()),
                code,
            )
            .is_some()
        {
            return Err(bad("duplicate selected executable body"));
        }
    }
    let link::Pools {
        refs,
        strings,
        types,
        field_refs,
        class_literals: selected_class_literals,
        ..
    } = pools;
    let mut canonical_classes = BTreeMap::new();
    let mut class_literals = BTreeMap::new();
    let mut literal_memo = BTreeMap::new();
    for id in selected_class_literals {
        let descriptor = types
            .get(id)
            .ok_or_else(|| bad("invalid const-class type index"))?;
        if !exact_class_literal(&meta, descriptor, &mut literal_memo) {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                format!("const-class has no exact APK or modeled boot declaration: {descriptor}"),
            ));
        }
        let canonical = *canonical_classes.entry(descriptor.as_str()).or_insert(id);
        class_literals.insert(id, canonical);
    }
    let active = selection.active;
    let selected = selection.methods;
    let mut app_objects = Vec::new();
    let mut declared_instance_slots = combined_slots;
    let object_owners = object_owners.into_iter().collect::<Vec<_>>();
    for &owner in &object_owners {
        let c = meta
            .class(owner)
            .ok_or_else(|| bad("ordinary object declaration missing"))?;
        let layout = objects::object_class(
            name,
            c,
            &object_owners,
            &meta,
            allow_interfaces,
            selective_family,
        )?;
        declared_instance_slots =
            combined_instance_slots(declared_instance_slots, layout.instance_fields.len())?;
        app_objects.push(layout);
    }
    let mut native_objects = BTreeMap::new();
    if allow_native_objects {
        if !direct_lazy || selected_native_objects.is_empty() || !activity_bases.is_empty() {
            return Err(unsupported(
                "instance JNI requires an actual selected direct Activity object binding",
            ));
        }
        for (id, (owner, access)) in selected_native_objects {
            let class = app_objects
                .iter()
                .position(|o| o.owner == owner)
                .ok_or_else(|| {
                    unsupported("instance JNI receiver class was not actually allocated")
                })?;
            let returns_ref = owned_instance_signature(&owner, &refs[id].signature)
                .ok_or_else(|| unsupported("unsupported exact ordinary instance JNI descriptor"))?;
            native_objects.insert(
                id,
                ManagedObjectNativeMethod {
                    class,
                    access,
                    returns_ref,
                },
            );
        }
    }
    let package = name.rsplit_once('/').map(|p| p.0);
    for owner in meta
        .classes()
        .filter(|owner| owner.name != name && active.contains(owner.name.as_str()))
    {
        if activity_bases.iter().any(|base| base.class == owner.name)
            || app_objects.iter().any(|object| object.owner == owner.name)
        {
            continue;
        }
        if package.is_none()
            || owner.name.rsplit_once('/').map(|p| p.0) != package
            || ["java/", "javax/", "android/", "dalvik/"]
                .iter()
                .any(|p| owner.name.starts_with(p))
            || owner.superclass.as_deref() != Some("java/lang/Object")
            || owner.access & (ABSTRACT | INTERFACE) != 0
            || !owner.interfaces.is_empty()
            || owner.methods.is_empty()
            || (!lazy && owner.methods.len() > 16)
        {
            return Err(unsupported(
                "utility must be a small Object class in the Activity package",
            ));
        }
        for field in &owner.fields {
            if static_kind(&field.descriptor, &object_owners).is_none()
                || !static_field_modifiers_valid(field.access)
            {
                return Err(unsupported(
                    "utility fields must be nonvolatile static primitives (I, Z, B, C, S, J)",
                ));
            }
        }
    }
    let mut static_owners = vec![name];
    static_owners.extend(activity_bases.iter().map(|base| base.class.as_str()));
    static_owners.extend(
        meta.classes()
            .filter(|owner| {
                owner.name.as_str() != name
                    && active.contains(owner.name.as_str())
                    && !activity_bases.iter().any(|base| base.class == owner.name)
            })
            .map(|owner| owner.name.as_str()),
    );
    let mut static_slots = Vec::new();
    let mut static_slot_base = BTreeMap::new();
    for owner in static_owners {
        let c = meta
            .class(owner)
            .ok_or_else(|| bad("static field owner missing from DEX metadata"))?;
        let unit = &units[owners[owner]];
        let initials = unit.exact_static_values(c, &object_owners)?;
        let declared = c
            .fields
            .iter()
            .filter(|field| field.access & STATIC != 0)
            .collect::<Vec<_>>();
        if initials.len() != declared.len() {
            return Err(bad("static values disagree with declared static fields"));
        }
        static_slot_base.insert(owner.to_owned(), static_slots.len());
        for (field, initial) in declared.into_iter().zip(initials) {
            if static_slots.len() >= 32 {
                return Err(unsupported("managed classes exceed 32 static fields"));
            }
            let kind = static_kind(&field.descriptor, &object_owners)
                .ok_or_else(|| unsupported("unsupported exact static field descriptor"))?;
            if matches!(kind, ManagedFieldKind::ObjectRef(i) if app_objects[i].access & 0x10 == 0) {
                return Err(unsupported(
                    "ordinary abstract base reference storage is not modeled",
                ));
            }
            if !static_field_modifiers_valid(field.access) {
                return Err(unsupported("unsupported static field modifiers"));
            }
            static_slots.push(ManagedStaticSlot {
                owner: owner.to_owned(),
                name: field.name.clone(),
                descriptor: field.descriptor.clone(),
                kind,
                access: field.access,
                initial,
            });
        }
    }
    let fields = field_refs
        .iter()
        .enumerate()
        .map(|(id, (owner, field_name, ty))| {
            if lazy && !used_fields.contains(&id) {
                return Ok(ManagedField::Unsupported);
            }
            if let Some(field) = platform_field(owner, field_name, ty) {
                return Ok(field);
            }
            if let Some((_, slot, _)) = resolve_static_field(
                &meta,
                &static_slot_base,
                &family,
                owner,
                field_name,
                ty,
                &object_owners,
            )? {
                return Ok(ManagedField::Static { slot });
            }
            if let Some(field) =
                objects::exact_instance_field(&meta, &app_objects, owner, field_name, ty)?
            {
                return Ok(field);
            }
            resolve_family_instance_field(&family, owner, field_name, ty, &activity_ref_types)
        })
        .collect::<Result<Vec<_>>>()?;

    let mut helpers = BTreeMap::new();
    let mut family_lifecycles = BTreeMap::new();
    let mut object_methods = BTreeMap::new();
    let mut helper_access = BTreeMap::new();
    let mut class_initializers = BTreeMap::new();
    let mut take_body = |owner: &str, m: &DexMethod, args: usize| -> Result<ManagedBody> {
        let b = selected_bodies
            .remove(&(owner.to_owned(), m.name.clone(), m.descriptor.clone()))
            .ok_or_else(|| bad("selected method body missing"))?;
        if b.inputs != args {
            return Err(unsupported("unsupported register frame or argument layout"));
        }
        Ok(b)
    };
    for (owner, m) in meta
        .classes()
        .filter(|c| active.contains(c.name.as_str()))
        .flat_map(|c| c.methods.iter().map(move |m| (c.name.as_str(), m)))
        .filter(|(owner, m)| selected.contains(&reachability::key(owner, m)))
    {
        if !native_objects.is_empty()
            && m.code_offset == 0
            && refs
                .iter()
                .position(|r| r.class == owner && r.name == m.name && r.signature == m.descriptor)
                .is_some_and(|id| native_objects.contains_key(&id))
        {
            continue;
        }
        if m.code_offset == 0
            && native_jint_id(owner, m, &refs, allow_native_jint)
                .is_some_and(|id| native_jint.contains(&id))
        {
            continue;
        }
        if activity_bases
            .iter()
            .any(|base| owner == base.class && m.name == "<init>" && m.descriptor == "()V")
        {
            continue;
        }
        if m.name == "<clinit>" {
            if m.descriptor != "()V"
                || !m.is_static()
                || m.code_offset == 0
                || m.access & !(STATIC | CONSTRUCTOR | 0x1000) != 0
            {
                return Err(unsupported(
                    "class initializer must be a concrete static ()V method",
                ));
            }
            let b = take_body(owner, m, 0)?;
            validate_class_initializer(
                owner,
                &b,
                &field_refs,
                &meta,
                &static_slot_base,
                &family,
                &object_owners,
            )?;
            if class_initializers.insert(owner.to_owned(), b).is_some() {
                return Err(bad("duplicate class initializer declaration"));
            }
            continue;
        }
        if let Some(class) = app_objects.iter().position(|o| o.owner == owner) {
            if !m.is_static() {
                let id = refs
                    .iter()
                    .position(|r| {
                        r.class == owner && r.name == m.name && r.signature == m.descriptor
                    })
                    .ok_or_else(|| {
                        bad("ordinary object method missing from linked method table")
                    })?;
                let sig = objects::object_signature(m, &app_objects, allow_interfaces)?;
                let body = take_body(owner, m, 1 + sig.params.len())?;
                if object_methods
                    .insert(
                        id,
                        objects::object_method(
                            m,
                            class,
                            body,
                            &app_objects,
                            &refs,
                            &types,
                            allow_interfaces,
                        )?,
                    )
                    .is_some()
                {
                    return Err(bad("duplicate ordinary object method identity"));
                }
                continue;
            }
        }
        if owner != name && m.name == "<init>" {
            if m.descriptor != "()V"
                || m.is_static()
                || m.access & (NATIVE | ABSTRACT | 0x20 | 0x20000) != 0
            {
                return Err(unsupported(
                    "only a trivial utility constructor is admitted",
                ));
            }
            let b = take_body(owner, m, 1)?;
            let conventional = match b.insns.as_slice() {
                [0x1070, id, receiver, 0x000e]
                    if b.outputs == 1
                        && usize::from(*receiver) == b.registers - 1
                        && *receiver < 16 =>
                {
                    refs.get(usize::from(*id)).is_some_and(|r| {
                        r.class == "java/lang/Object" && r.name == "<init>" && r.signature == "()V"
                    })
                }
                _ => false,
            };
            if !conventional {
                return Err(unsupported(
                    "utility constructor must only delegate to Object",
                ));
            }
            continue;
        }
        if (owner == name
            && [Some(ctor), click]
                .into_iter()
                .flatten()
                .any(|root| std::ptr::eq(m, root)))
            || family_entries
                .iter()
                .flatten()
                .any(|(c, root)| c.name == owner && std::ptr::eq(m, *root))
        {
            continue;
        }
        if selective_family && family.index(owner).is_some() {
            if let Some(phase) = activity_lifecycle_phase(&m.name, &m.descriptor) {
                if !family_methods::lifecycle_declaration(m) {
                    return Err(unsupported(
                        "unsupported exact selected family lifecycle body",
                    ));
                }
                let id = refs
                    .iter()
                    .position(|r| {
                        r.class == owner && r.name == m.name && r.signature == m.descriptor
                    })
                    .ok_or_else(|| {
                        bad("selected family lifecycle method missing linked identity")
                    })?;
                family_lifecycles.insert(
                    id,
                    (
                        phase,
                        take_body(owner, m, if matches!(phase, 0 | 6) { 2 } else { 1 })?,
                    ),
                );
                continue;
            }
            if m.is_static() && !family_methods::family_static_helper(m) {
                return Err(unsupported(
                    "selected family static helper requires exact bounded declaration",
                ));
            }
        }
        let instance = !m.is_static();
        let in_activity_family = family.index(owner).is_some();
        let family_helper = !activity_bases.is_empty()
            && in_activity_family
            && family_instance_helper(m, allow_interfaces);
        let exact_interface_helper = in_activity_family
            && activity_interface_implementations.contains(&reachability::key(owner, m));
        if (instance
            && !(family_helper
                || exact_interface_helper
                || (owner == name && m.access & PRIVATE != 0)))
            || m.name.starts_with('<')
            || m.access & (NATIVE | ABSTRACT | CONSTRUCTOR | 0x20 | 0x20000) != 0
        {
            return Err(unsupported(
                "only concrete static or private Activity helpers supported",
            ));
        }
        let signature = managed_call_signature(&m.descriptor, &app_objects, 5 - usize::from(instance), allow_interfaces)
            .filter(|sig| allow_interfaces || sig.is_primitive())
            .ok_or_else(|| unsupported("helper must accept at most five input words and exact admitted argument/result types"))?;
        let id = refs
            .iter()
            .position(|r| r.class == owner && r.name == m.name && r.signature == m.descriptor)
            .ok_or_else(|| bad("defined method missing from DEX method table"))?;
        if helper_access.insert(id, m.access).is_some() {
            return Err(bad("duplicate helper access metadata"));
        }
        if helpers
            .insert(
                id,
                (
                    take_body(owner, m, signature.params.len() + usize::from(instance))?,
                    signature,
                ),
            )
            .is_some()
        {
            return Err(bad("duplicate static helper definition"));
        }
    }
    if app_objects.iter().enumerate().any(|(class, _)| {
        !object_methods
            .values()
            .any(|m| m.class == class && m.constructor)
    }) {
        return Err(unsupported(
            "ordinary object allocation has no selected exact constructor",
        ));
    }
    let ref_ids = refs
        .iter()
        .enumerate()
        .map(|(id, r)| {
            (
                (r.class.as_str(), r.name.as_str(), r.signature.as_str()),
                id,
            )
        })
        .collect::<BTreeMap<_, _>>();
    let family_dispatch = if selective_family {
        let mut out = ManagedFamilyDispatch::new();
        for ((caller, op, id), call) in source_calls {
            use family_methods::SourceTarget;
            let target_id = |(c, m): (&DexClass, &DexMethod)| {
                ref_ids
                    .get(&reachability::key(&c.name, m))
                    .copied()
                    .ok_or_else(|| bad("selected family target missing linked identity"))
            };
            let target = match call.target {
                SourceTarget::Host => ManagedFamilyTarget::Host,
                SourceTarget::Body(d) => {
                    let id = target_id(d)?;
                    if !helpers.contains_key(&id) {
                        return Err(bad("source-resolved family helper body not selected"));
                    }
                    ManagedFamilyTarget::Helper(id)
                }
                SourceTarget::Lifecycle(d, phase) => {
                    let id = target_id(d)?;
                    if !family_lifecycles.contains_key(&id) {
                        return Err(bad("source-resolved family lifecycle body not selected"));
                    }
                    ManagedFamilyTarget::Lifecycle { method: id, phase }
                }
            };
            let (declaring, access) = call
                .declaring
                .map_or((None, 0), |(c, m)| (Some(c.name.clone()), m.access));
            out.entry(caller).or_default().insert(
                (op, id),
                ManagedFamilyCall {
                    declaring,
                    access,
                    target,
                },
            );
        }
        Some(out)
    } else {
        None
    };
    let mut interface_dispatch = BTreeMap::new();
    for id in interface_calls {
        let r = refs
            .get(id)
            .ok_or_else(|| bad("interface call missing linked method ID"))?;
        let (declaring, decl) = interfaces::exact_method(&meta, r)?;
        // Resolve reference operands only against actual allocated ordinary
        // types or known String, never an interface/boot/native placeholder.
        let signature =
            managed_call_signature(&r.signature, &app_objects, 4, true).ok_or_else(|| {
                unsupported(
                    "interface selected call has an unadmitted exact argument or result type",
                )
            })?;
        let mut targets = ManagedInterfaceTargets {
            signature,
            activity: None,
            objects: BTreeMap::new(),
        };
        if let Some((c, m)) = activity_bindings
            .get(&reachability::key(&declaring.name, decl))
            .filter(|_| activity_interfaces.contains(&r.class))
        {
            let method = *ref_ids
                .get(&reachability::key(&c.name, m))
                .ok_or_else(|| bad("Activity interface implementation missing linked helper"))?;
            if !helpers.contains_key(&method) {
                return Err(bad("Activity interface body not selected"));
            }
            targets.activity = Some(method);
        }
        for (class, owner) in object_owners.iter().enumerate() {
            let c = meta
                .class(owner)
                .ok_or_else(|| bad("allocated receiver missing declaration"))?;
            if c.access & 0x10 == 0 {
                continue;
            }
            if let Some(m) = interfaces::object_implementation(&meta, c, &r.class, decl)? {
                let method = *ref_ids.get(&reachability::key(&c.name, m)).ok_or_else(|| {
                    bad("ordinary interface implementation missing linked method")
                })?;
                if object_methods.get(&method).is_none_or(|m| m.class != class) {
                    return Err(bad("ordinary interface implementation body not selected"));
                }
                targets.objects.insert(class, method);
            }
        }
        if targets.objects.is_empty() && targets.activity.is_none() {
            return Err(unsupported(
                "invoke-interface has no admitted exact concrete receiver",
            ));
        }
        interface_dispatch.insert(id, targets);
    }
    let mut ordinary_virtual_dispatch = BTreeMap::new();
    for id in ordinary_virtual_calls {
        let r = refs
            .get(id)
            .ok_or_else(|| bad("ordinary virtual missing linked reference"))?;
        let (declaring, declaration, _, _) = objects::ordinary_virtual_declaration(&meta, r)?
            .ok_or_else(|| bad("ordinary virtual missing exact declaration"))?;
        let symbolic = app_objects
            .iter()
            .position(|c| c.owner == r.class)
            .ok_or_else(|| unsupported("ordinary virtual symbolic class is not admitted"))?;
        let declaring_index = app_objects
            .iter()
            .position(|c| c.owner == declaring.name)
            .ok_or_else(|| unsupported("ordinary virtual declaring class is not admitted"))?;
        let signature = objects::ordinary_call_signature(&r.signature, &app_objects, 4, true)
            .ok_or_else(|| {
                unsupported("ordinary virtual requires bounded exact admitted ordinary signature")
            })?;
        let mut targets = BTreeMap::new();
        for (class, owner) in object_owners.iter().enumerate() {
            let leaf = meta
                .class(owner)
                .ok_or_else(|| bad("missing ordinary virtual leaf declaration"))?;
            if let Some((target, method)) = objects::ordinary_virtual_target(&meta, r, leaf)? {
                let method_id = *ref_ids
                    .get(&reachability::key(&target.name, method))
                    .ok_or_else(|| bad("ordinary virtual exact body reference not selected"))?;
                if object_methods
                    .get(&method_id)
                    .is_none_or(|m| m.body.owner != target.name || m.constructor)
                {
                    return Err(bad("ordinary virtual exact implementation not selected"));
                }
                targets.insert(class, method_id);
            }
        }
        if targets.is_empty() {
            return Err(unsupported(
                "ordinary virtual has no actual admitted concrete leaf target",
            ));
        }
        ordinary_virtual_dispatch.insert(
            id,
            ManagedOrdinaryVirtual {
                symbolic,
                declaring: declaring_index,
                access: declaration.access,
                signature,
                targets,
            },
        );
    }
    let mut ordinary_super_dispatch: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (caller, id) in ordinary_super_calls {
        let leaf = app_objects
            .iter()
            .position(|c| c.owner == caller)
            .ok_or_else(|| bad("ordinary super missing exact selected caller"))?;
        let parent = app_objects[leaf]
            .parent
            .ok_or_else(|| bad("ordinary super missing exact selected direct parent"))?;
        let target = object_methods
            .get(&id)
            .ok_or_else(|| bad("ordinary super missing exact selected parent body"))?;
        if target.class != parent
            || target.constructor
            || refs
                .get(id)
                .is_none_or(|r| r.class != app_objects[parent].owner)
        {
            return Err(bad(
                "ordinary super selected parent body does not match witness",
            ));
        }
        ordinary_super_dispatch.entry(id).or_default().insert(leaf);
    }
    let mut ordinary_static_dispatch = BTreeMap::new();
    for id in ordinary_static_calls {
        let r = refs
            .get(id)
            .ok_or_else(|| bad("ordinary static missing exact reference"))?;
        let (declaring, method) = objects::ordinary_static_declaration(&meta, r)?
            .ok_or_else(|| bad("ordinary static missing exact source declaration"))?;
        let symbolic = app_objects
            .iter()
            .position(|c| c.owner == r.class)
            .ok_or_else(|| {
                unsupported("ordinary static symbolic class is not actually admitted")
            })?;
        let declared = app_objects
            .iter()
            .position(|c| c.owner == declaring.name)
            .ok_or_else(|| {
                unsupported("ordinary static declaring class is not actually admitted")
            })?;
        if symbolic != declared && app_objects[symbolic].parent != Some(declared) {
            return Err(bad(
                "ordinary static declaring class is not exact symbolic owner or direct parent",
            ));
        }
        let target = *ref_ids
            .get(&reachability::key(&declaring.name, method))
            .ok_or_else(|| bad("ordinary static exact helper reference not selected"))?;
        if helpers
            .get(&target)
            .is_none_or(|(b, sig)| b.owner != declaring.name || !b.is_static || !sig.is_primitive())
            || helper_access.get(&target) != Some(&method.access)
        {
            return Err(bad(
                "ordinary static exact primitive helper body not selected",
            ));
        }
        ordinary_static_dispatch.insert(id, target);
    }
    let mut program = ManagedProgram {
        used_calls: calls,
        manifest_package: None,
        version_name: None,
        version_name_unresolved: false,
        manifest_min_sdk: None,
        manifest_target_sdk: None,
        layouts: BTreeMap::new(),
        version: 0,
        explicit_window_theme: None,
        instance_slots: combined_slots,
        activity_ref_types,
        class_literals,
        activity_interfaces,
        interface_dispatch,
        ordinary_virtual_dispatch,
        ordinary_super_dispatch,
        ordinary_static_dispatch,
        app_objects,
        object_methods,
        native_objects,
        static_slots,
        class_initializers,
        ordinary_initializer_helpers: BTreeMap::new(),
        fields,
        field_symbolic_owners: field_refs
            .iter()
            .map(|(owner, _, _)| owner.clone())
            .collect(),
        class: name.to_owned(),
        activity_bases,
        base_constructors,
        family_dispatch,
        family_lifecycles,
        helpers,
        helper_access,
        native_jint,
        native_jint_public,
        types,
        resources: None,
        strings,
        refs,
        constructor: take_body(name, ctor, 1)?,
        on_create: family_entries[0]
            .map(|(c, m)| take_body(&c.name, m, 2))
            .transpose()?
            .ok_or_else(|| bad("missing exact Activity create entry"))?,
        on_destroy: family_entries[5]
            .map(|(c, m)| take_body(&c.name, m, 1))
            .transpose()?,
        on_click: click.map(|m| take_body(name, m, 2)).transpose()?,
        on_new_intent: family_entries[6]
            .map(|(c, m)| take_body(&c.name, m, 2))
            .transpose()?,
        foreground: {
            let mut out = [None, None, None, None];
            for (i, method) in family_entries[1..5].iter().copied().enumerate() {
                out[i] = method.map(|(c, m)| take_body(&c.name, m, 1)).transpose()?;
            }
            out
        },
    };
    program.ordinary_initializer_helpers = program.verify_ordinary_initializer_helpers()?;
    Ok(program)
}

/// Read-only, exact source-index diagnosis; does not authorize execution.
pub(crate) fn sparse_dex_report(parts: &[&[u8]], roots: &[String]) -> Result<Vec<String>> {
    let linked = link::collect(parts, true)?;
    let stats = linked.stats;
    let mut report=vec![format!("dex_source_index=validated files={} bytes={} classes={} methods={} fields={} strings={} types={} code_items={} global_linked_operands_at_index={} execution=not_attempted",
        parts.len(),stats.bytes,stats.classes,stats.methods,stats.fields,stats.strings,stats.types,stats.code_items,linked.pools.refs.len()+linked.pools.strings.len()+linked.pools.types.len()+linked.pools.field_refs.len())];
    let reserved = linked
        .meta
        .classes()
        .filter(|c| {
            ["java/", "javax/", "android/", "dalvik/"]
                .iter()
                .any(|p| c.name.starts_with(p))
        })
        .count();
    report.push(format!(
        "reserved_platform_declarations={reserved} executable_namespace_policy={}",
        if reserved == 0 {
            "no_reserved_declarations"
        } else {
            "refused"
        }
    ));
    for c in linked
        .meta
        .classes()
        .filter(|c| {
            ["java/", "javax/", "android/", "dalvik/"]
                .iter()
                .any(|p| c.name.starts_with(p))
        })
        .take(32)
    {
        report.push(format!(
            "dex_reserved_class name={:?} classification={} executable_policy=refused",
            c.name,
            if c.name.starts_with("android/support/") {
                "legacy_support_candidate_not_boot_proven"
            } else {
                "reserved_namespace"
            }
        ));
    }
    if reserved > 32 {
        report.push(format!(
            "dex_reserved_inventory_truncated={}",
            reserved - 32
        ));
    }
    // Inspect at most the existing eight-layer executable Activity bound.
    // Each sample has its own pools, so partial read-only probes never
    // contaminate the actual managed admission attempt.
    let mut literal_memo = BTreeMap::new();
    for root in roots {
        report.push(format!(
            "literal_manifest_launcher_target={root:?} policy=unverified"
        ));
        let mut next = root.as_str();
        let mut seen = BTreeSet::new();
        for depth in 0..8 {
            if !seen.insert(next) {
                return Err(bad("unexpected hierarchy cycle after validation"));
            }
            let Some(c) = linked.meta.class(next) else {
                report.push(format!(
                    "dex_hierarchy layer={depth} class={next:?} declaration=external_or_platform"
                ));
                break;
            };
            report.push(format!("dex_hierarchy layer={depth} class={:?} superclass={:?} declared_methods={} declared_fields={} interfaces={}",c.name,c.superclass,c.methods.len(),c.fields.len(),c.interfaces.len()));
            report.push(format!("dex_family_source_declarations class={:?} methods={} static_methods={} instance_methods={} constructors={} initializers={} supported_callback_declarations={} source_only=true executable_selection=unverified",c.name,c.methods.len(),c.methods.iter().filter(|m|m.is_static()).count(),c.methods.iter().filter(|m|!m.is_static()).count(),c.methods.iter().filter(|m|m.name=="<init>").count(),c.methods.iter().filter(|m|m.name=="<clinit>").count(),c.methods.iter().filter(|m|activity_lifecycle_phase(&m.name,&m.descriptor).is_some()).count()));
            for m in c
                .methods
                .iter()
                .filter(|m| m.is_static() && m.access & 0x1000 != 0)
                .take(8)
            {
                report.push(format!("dex_family_source_synthetic_static owner={:?} name={:?} descriptor={:?} access={:#x} has_body={} executable_selection=unverified",c.name,m.name,m.descriptor,m.access,m.code_offset!=0));
            }
            for m in c
                .methods
                .iter()
                .filter(|m| family_methods::unmodeled_lifecycle(m))
                .take(16)
            {
                report.push(format!("dex_family_unmodeled_lifecycle owner={:?} name={:?} descriptor={:?} access={:#x} execution=not_attempted",c.name,m.name,m.descriptor,m.access));
            }
            for f in c.fields.iter().take(32) {
                let storage = if f.access & STATIC != 0 {
                    if inherited_instance_kind(&f.descriptor).is_some() {
                        "primitive_static"
                    } else {
                        "unverified_static"
                    }
                } else if instance_kind(&f.descriptor).is_some() {
                    "modeled_instance"
                } else if source_or_boot_class(&linked.meta, &f.descriptor) {
                    "exact_reference_storage_candidate"
                } else {
                    "unmodeled"
                };
                report.push(format!("dex_declared_field owner={:?} name={:?} descriptor={:?} access={:#x} storage={storage}",c.name,f.name,f.descriptor,f.access));
            }
            for interface in c.interfaces.iter().take(32) {
                if let Some(decl) = linked.meta.class(interface).filter(|c| c.is_interface()) {
                    report.push(format!("dex_declared_interface owner={:?} interface={interface:?} declaration=exact_source_interface access={:#x} methods={} fields={} parents={} coded_methods={} static_methods={} execution=not_attempted",c.name,decl.access,decl.methods.len(),decl.fields.len(),decl.interfaces.len(),decl.methods.iter().filter(|m| m.code_offset != 0).count(),decl.methods.iter().filter(|m| m.is_static()).count()));
                } else {
                    report.push(format!("dex_declared_interface owner={:?} interface={interface:?} declaration=external_or_unresolved execution=not_attempted",c.name));
                }
            }
            let unit = &linked.units[linked.owners[&c.name]];
            for (name, descriptor, args) in [
                ("<init>", "()V", 1),
                ("onCreate", "(Landroid/os/Bundle;)V", 2),
            ] {
                let Some(m) = c
                    .methods
                    .iter()
                    .find(|m| m.name == name && m.descriptor == descriptor && m.code_offset != 0)
                else {
                    report.push(format!(
                        "dex_body_probe class={:?} method={name:?} result=no_exact_body",
                        c.name
                    ));
                    continue;
                };
                let mut pools = link::Pools::default();
                pools.declaration(&c.name, m)?;
                let result = selected_body(unit, &c.name, m, args, &mut pools);
                for &id in &pools.class_literals {
                    let descriptor = &pools.types[id];
                    report.push(format!("dex_class_literal owner={:?} method={name:?} descriptor={descriptor:?} declaration={} execution=not_attempted",
                        c.name, if exact_class_literal(&linked.meta, descriptor, &mut literal_memo) { "exact_source_or_known_boot" } else { "unresolved_or_reserved" }));
                }
                for &id in &pools.interface_refs {
                    let r = &pools.refs[id];
                    let resolved = interfaces::exact_method(&linked.meta, r);
                    let (status, declared_owner, receipt) = match &resolved {
                        Ok((owner, _)) => (
                            if objects::method_word_shape(&r.signature, 4, false) {
                                "bounded_source_interface_declaration"
                            } else if objects::method_word_shape(&r.signature, 4, true) {
                                "exact_source_interface_reference_shape"
                            } else {
                                "exact_source_interface_outside_call_abi"
                            },
                            owner.name.as_str(),
                            "source_graph_validated_runtime_types_unverified",
                        ),
                        Err(e) => (
                            if linked
                                .meta
                                .class(&r.class)
                                .is_some_and(DexClass::is_interface)
                            {
                                "source_interface_outside_runtime_subset"
                            } else {
                                "external_or_unresolved_interface"
                            },
                            "",
                            e.message.as_str(),
                        ),
                    };
                    report.push(format!("dex_interface_invoke owner={:?} method={name:?} target_owner={:?} target_name={:?} target_descriptor={:?} declaration={status} declared_owner={declared_owner:?} detail={receipt:?} execution=not_attempted",c.name,r.class,r.name,r.signature));
                }
                match result {
                    Ok(b)=>report.push(format!("dex_body_probe class={:?} method={name:?} result=linked_only instruction_words={} linked_methods={} linked_fields={} linked_types={} linked_strings={} linked_payload_bytes={} runtime_types=unverified",
                       c.name,b.insns.len(),pools.refs.len(),pools.field_refs.len(),pools.types.len(),pools.strings.len(),pools.payload_bytes())),
                    Err(e)=>report.push(format!("dex_body_probe class={:?} method={name:?} result=refused reason={:?} partial_linked_methods={} partial_linked_fields={} partial_linked_types={} partial_linked_strings={} partial_linked_payload_bytes={}",
                        c.name,e.message,pools.refs.len(),pools.field_refs.len(),pools.types.len(),pools.strings.len(),pools.payload_bytes())),
                }
            }
            let Some(parent) = c.superclass.as_deref() else {
                break;
            };
            next = parent;
            if depth == 7 {
                report.push("dex_hierarchy=stopped_at_existing_eight_layer_bound".into());
            }
        }
    }
    if let [name] = roots {
        match managed_program_from_index(linked,name,false,true,false) {
            Ok(p)=>report.push(format!("dex_sparse_admission=layout_candidate class={:?} linked_methods={} linked_fields={} linked_types={} linked_strings={} runtime_types=unverified native_libraries_loaded=0 execution=not_attempted",
                p.class,p.refs.len(),p.fields.len(),p.types.len(),p.strings.len())),
            Err(e)=>report.push(format!("dex_sparse_admission=refused reason={:?} execution=not_attempted",e.message)),
        }
    } else {
        report.push("dex_sparse_admission=not_attempted reason=missing_or_ambiguous_literal_launcher_target".into());
    }
    Ok(report)
}

#[cfg(test)]
mod native_jint_tests {
    use super::*;

    fn method(name: &str, descriptor: &str, access: u32) -> DexMethod {
        DexMethod {
            code_offset: 0,
            name: name.to_owned(),
            descriptor: descriptor.to_owned(),
            access,
        }
    }

    #[test]
    fn only_bounded_opt_in_static_native_primitive_declarations_are_linked() {
        let accepted = [
            "(I)I", "()V", "()I", "()J", "(I)V", "(J)I", "(J)J", "(J)V", "(II)I", "(JIII)J",
        ];
        let refused = [
            "(JJJ)I",
            "(F)I",
            "(Ljava/lang/String;)I",
            "(I)Z",
            "(I)",
            "(V)V",
        ];
        let mut refs: Vec<_> = accepted
            .iter()
            .chain(refused.iter())
            .map(|&signature| ManagedRef {
                class: "demo/Main".to_owned(),
                name: "jit".to_owned(),
                signature: signature.to_owned(),
            })
            .collect();
        refs.push(ManagedRef {
            class: "java/lang/System".to_owned(),
            name: "jit".to_owned(),
            signature: "(I)I".to_owned(),
        });
        let valid = method("jit", "(I)I", NATIVE | STATIC);
        assert_eq!(native_jint_id("demo/Main", &valid, &refs, true), Some(0));
        assert_eq!(native_jint_id("demo/Main", &valid, &refs, false), None);
        assert_eq!(native_jint_id("demo/Other", &valid, &refs, true), None);
        assert_eq!(
            native_jint_id("java/lang/System", &valid, &refs, true),
            None
        );

        for access in [
            NATIVE,
            NATIVE | STATIC | ABSTRACT,
            NATIVE | STATIC | CONSTRUCTOR,
            NATIVE | STATIC | 0x20,
            NATIVE | STATIC | 0x20000,
            STATIC,
        ] {
            let candidate = method("jit", "(I)I", access);
            assert_eq!(native_jint_id("demo/Main", &candidate, &refs, true), None);
        }
        for (index, &descriptor) in accepted.iter().enumerate() {
            let candidate = method("jit", descriptor, NATIVE | STATIC);
            let id = native_jint_id("demo/Main", &candidate, &refs, true);
            assert_eq!(id, Some(index), "{descriptor}");
        }
        for descriptor in refused {
            let candidate = method("jit", descriptor, NATIVE | STATIC);
            let id = native_jint_id("demo/Main", &candidate, &refs, true);
            assert_eq!(id, None, "{descriptor}");
        }
        let missing = method("jit", "(II)J", NATIVE | STATIC);
        assert_eq!(native_jint_id("demo/Main", &missing, &refs, true), None);
        let ctor = method("<init>", "(I)I", NATIVE | STATIC | CONSTRUCTOR);
        assert_eq!(native_jint_id("demo/Main", &ctor, &refs, true), None);
        let clinit = method("<clinit>", "(I)I", NATIVE | STATIC);
        assert_eq!(native_jint_id("demo/Main", &clinit, &refs, true), None);

        let mut with_code = method("jit", "(I)I", NATIVE | STATIC);
        with_code.code_offset = 8;
        assert_eq!(native_jint_id("demo/Main", &with_code, &refs, true), None);
    }

    #[test]
    fn active_native_admission_records_only_exact_public_ids_for_root_and_utility() {
        let refs = vec![
            ManagedRef {
                class: "demo/Main".to_owned(),
                name: "rootPublic".to_owned(),
                signature: "(I)I".to_owned(),
            },
            ManagedRef {
                class: "demo/Main".to_owned(),
                name: "rootPrivate".to_owned(),
                signature: "()V".to_owned(),
            },
            ManagedRef {
                class: "demo/Util".to_owned(),
                name: "utilPublic".to_owned(),
                signature: "()I".to_owned(),
            },
            ManagedRef {
                class: "demo/Util".to_owned(),
                name: "utilPackage".to_owned(),
                signature: "()V".to_owned(),
            },
        ];
        let root = [
            method("rootPublic", "(I)I", NATIVE | STATIC | 0x1),
            method("rootPrivate", "()V", NATIVE | STATIC | 0x2),
        ];
        let util = [
            method("utilPublic", "()I", NATIVE | STATIC | 0x1),
            method("utilPackage", "()V", NATIVE | STATIC),
        ];
        let mut native_jint = BTreeSet::new();
        let mut native_jint_public = BTreeSet::new();
        for (owner, methods, index) in [
            ("demo/Main", root.as_slice(), 0usize),
            ("demo/Main", root.as_slice(), 1usize),
            ("demo/Util", util.as_slice(), 0usize),
            ("demo/Util", util.as_slice(), 1usize),
        ] {
            assert!(admit_native_jint(
                owner,
                methods,
                &methods[index],
                &refs,
                true,
                &mut native_jint,
                &mut native_jint_public,
            )
            .unwrap());
        }
        assert_eq!(native_jint, BTreeSet::from([0usize, 1, 2, 3]));
        assert_eq!(native_jint_public, BTreeSet::from([0usize, 2]));
    }

    #[test]
    fn native_admission_keeps_visibility_overload_and_namespace_guards() {
        let refs = vec![
            ManagedRef {
                class: "demo/Util".to_owned(),
                name: "jit".to_owned(),
                signature: "(I)I".to_owned(),
            },
            ManagedRef {
                class: "demo/Util".to_owned(),
                name: "other".to_owned(),
                signature: "()V".to_owned(),
            },
        ];
        let mut native_jint = BTreeSet::new();
        let mut native_jint_public = BTreeSet::new();

        let valid = [method("jit", "(I)I", NATIVE | STATIC | 0x1)];
        assert!(!admit_native_jint(
            "demo/Util",
            &valid,
            &valid[0],
            &refs,
            false,
            &mut native_jint,
            &mut native_jint_public,
        )
        .unwrap());
        assert!(native_jint.is_empty() && native_jint_public.is_empty());

        let reserved = [method("jit", "(I)I", NATIVE | STATIC | 0x1)];
        assert!(!admit_native_jint(
            "android/demo/Util",
            &reserved,
            &reserved[0],
            &refs,
            true,
            &mut native_jint,
            &mut native_jint_public,
        )
        .unwrap());
        assert!(native_jint.is_empty() && native_jint_public.is_empty());

        let overloaded = [
            method("jit", "(I)I", NATIVE | STATIC | 0x1),
            method("jit", "()V", NATIVE | STATIC | 0x1),
        ];
        assert!(admit_native_jint(
            "demo/Util",
            &overloaded,
            &overloaded[0],
            &refs,
            true,
            &mut native_jint,
            &mut native_jint_public,
        )
        .is_err());
        assert!(native_jint.is_empty() && native_jint_public.is_empty());

        let ambiguous = [method("other", "()V", NATIVE | STATIC | 0x1 | 0x2)];
        assert!(!admit_native_jint(
            "demo/Util",
            &ambiguous,
            &ambiguous[0],
            &refs,
            true,
            &mut native_jint,
            &mut native_jint_public,
        )
        .unwrap());
        assert!(native_jint.is_empty() && native_jint_public.is_empty());
    }
}

#[cfg(test)]
mod activity_base_tests {
    use super::*;

    fn dex_method(name: &str, descriptor: &str, access: u32, code_offset: usize) -> DexMethod {
        DexMethod {
            code_offset,
            name: name.to_owned(),
            descriptor: descriptor.to_owned(),
            access,
        }
    }
    fn base_class(methods: Vec<DexMethod>) -> DexClass {
        DexClass {
            name: "demo/Base".to_owned(),
            superclass: Some("android/app/Activity".to_owned()),
            interfaces: Vec::new(),
            access: 0x1 | ABSTRACT,
            fields: Vec::new(),
            methods,
            static_values_offset: 0,
        }
    }
    fn ctor_body(owner: &str, registers: usize, insns: Vec<u16>) -> ManagedBody {
        ManagedBody {
            tries: Vec::new(),
            owner: owner.to_owned(),
            private: false,
            is_static: false,
            registers,
            inputs: 1,
            outputs: 1,
            insns,
        }
    }
    fn activity_refs() -> Vec<ManagedRef> {
        vec![ManagedRef {
            class: "android/app/Activity".to_owned(),
            name: "<init>".to_owned(),
            signature: "()V".to_owned(),
        }]
    }

    #[test]
    fn activity_base_metadata_requires_one_accessible_trivial_ctor_class() {
        let valid = base_class(vec![dex_method("<init>", "()V", 0x1 | CONSTRUCTOR, 1)]);
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &valid).is_ok());
        let concrete = DexClass {
            access: 0x1,
            ..valid.clone()
        };
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &concrete).is_ok());
        assert!(validate_activity_base_class("other/Main", "demo/Base", &valid).is_ok());
        let mut protected = valid.clone();
        protected.methods[0].access = 0x4 | CONSTRUCTOR;
        assert!(validate_activity_base_class("other/Main", "demo/Base", &protected).is_ok());
        let mut local_ctor = valid.clone();
        local_ctor.methods[0].access = CONSTRUCTOR;
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &local_ctor).is_ok());
        assert!(validate_activity_base_class("other/Main", "demo/Base", &local_ctor).is_err());
        let mut local_class = valid.clone();
        local_class.access = ABSTRACT;
        assert!(validate_activity_base_class("other/Main", "demo/Base", &local_class).is_err());

        let mut wrong_super = valid.clone();
        wrong_super.superclass = Some("android/app/ListActivity".to_owned());
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &wrong_super).is_err());

        let mut private_ctor = valid.clone();
        private_ctor.methods[0].access = PRIVATE | CONSTRUCTOR;
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &private_ctor).is_err());

        for flag in [STATIC, NATIVE, ABSTRACT, 0x20, 0x20000] {
            let mut bad = valid.clone();
            bad.methods[0].access = 0x1 | CONSTRUCTOR | flag;
            assert!(validate_activity_base_class("demo/Main", "demo/Base", &bad).is_err());
        }

        let mut final_base = valid.clone();
        final_base.access |= 0x10;
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &final_base).is_err());

        let mut primitive_fields = valid.clone();
        for (name, descriptor, access) in [
            ("a", "I", 0x1),
            ("b", "Z", 0x4),
            ("c", "B", 0),
            ("d", "C", PRIVATE),
            ("e", "S", 0x1001),
            ("f", "J", 0x4),
        ] {
            primitive_fields.fields.push(DexField {
                name: name.to_owned(),
                descriptor: descriptor.to_owned(),
                access,
            });
        }
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &primitive_fields).is_ok());

        for descriptor in [
            "Landroid/view/View;",
            "Ljava/lang/String;",
            "Ljava/lang/Class;",
        ] {
            let mut reference_field = valid.clone();
            reference_field.fields.push(DexField {
                name: "ref".into(),
                descriptor: descriptor.into(),
                access: 1,
            });
            assert!(
                validate_activity_base_class("demo/Main", "demo/Base", &reference_field).is_ok()
            );
        }
        for (descriptor, access) in [
            ("Landroid/unmodeled/Provider;", 0x1),
            ("Ljava/lang/Object;", 0x1),
            ("Ldemo/Missing;", 0x1),
            ("I", STATIC | 0x40),
            ("I", 0x40),
            ("I", 0x10),
            ("I", 0x80),
            ("I", 0x3),
        ] {
            let mut bad_field = valid.clone();
            bad_field.fields.push(DexField {
                name: "bad".to_owned(),
                descriptor: descriptor.to_owned(),
                access,
            });
            assert!(validate_activity_base_class("demo/Main", "demo/Base", &bad_field).is_err());
        }

        let mut static_base = valid.clone();
        static_base.fields.push(DexField {
            name: "shared".to_owned(),
            descriptor: "J".to_owned(),
            access: STATIC | 0x4,
        });
        static_base
            .methods
            .insert(0, dex_method("<clinit>", "()V", STATIC | CONSTRUCTOR, 2));
        assert!(validate_activity_base_class("other/Main", "demo/Base", &static_base).is_ok());
        let mut duplicate = static_base.clone();
        duplicate
            .methods
            .push(dex_method("<clinit>", "()V", STATIC | CONSTRUCTOR, 3));
        assert!(validate_activity_base_class("other/Main", "demo/Base", &duplicate).is_err());
        let mut wrong_init = static_base.clone();
        wrong_init.methods[0].access |= NATIVE;
        assert!(validate_activity_base_class("other/Main", "demo/Base", &wrong_init).is_err());

        let mut interface = valid.clone();
        interface.interfaces.push("demo/Marker".to_owned());
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &interface).is_err());

        let mut extra = valid.clone();
        extra.methods.push(dex_method("f", "()V", 0x1, 2));
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &extra).is_ok());
        extra.methods.push(dex_method("onStart", "()V", 0x4, 3));
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &extra).is_err());

        let mut wrong_ctor = valid.clone();
        wrong_ctor.methods[0].descriptor = "(I)V".to_owned();
        assert!(validate_activity_base_class("demo/Main", "demo/Base", &wrong_ctor).is_err());
    }

    #[test]
    fn combined_instance_slots_include_root_and_base_with_32_cap() {
        assert_eq!(combined_instance_slots(32, 0).unwrap(), 32);
        assert_eq!(combined_instance_slots(0, 32).unwrap(), 32);
        assert_eq!(combined_instance_slots(20, 12).unwrap(), 32);
        assert!(combined_instance_slots(32, 1).is_err());
        assert!(combined_instance_slots(0, 33).is_err());
    }

    #[test]
    fn inherited_static_lookup_respects_exact_instance_shadow_and_slot_kinds() {
        fn field(name: &str, descriptor: &str, access: u32) -> DexField {
            DexField {
                name: name.into(),
                descriptor: descriptor.into(),
                access,
            }
        }
        let mut base = base_class(vec![dex_method("<init>", "()V", 0x4 | CONSTRUCTOR, 1)]);
        base.fields = vec![
            field("x", "I", STATIC | 0x4),
            field("x", "J", STATIC | 0x4),
            field("w", "I", 0x4),
        ];
        let root_name = "other/Main";
        let root_fields = vec![field("w", "I", STATIC), field("x", "I", 0)];
        let root = DexClass {
            name: root_name.into(),
            superclass: Some(base.name.clone()),
            interfaces: vec![],
            access: 0x1,
            fields: root_fields.clone(),
            methods: vec![],
            static_values_offset: 0,
        };
        let mut meta = DexMetadata::default();
        meta.classes.insert(root.name.clone(), root);
        meta.classes.insert(base.name.clone(), base.clone());
        let map = BTreeMap::from([(root_name.to_owned(), 0), (base.name.clone(), 1)]);
        let family = StaticFamily {
            layers: vec![(root_name, &root_fields), (&base.name, &base.fields)],
        };
        let legacy_base = Some((base.name.as_str(), base.fields.as_slice()));
        let slot = |owner, field, ty| {
            resolve_static_field(&meta, &map, &family, owner, field, ty, &[]).unwrap()
        };
        assert_eq!(slot(root_name, "x", "I"), None); // exact root instance shadows base static
        assert!(matches!(
            resolve_instance_field(root_name, &root_fields, legacy_base, root_name, "x", "I")
                .unwrap(),
            ManagedField::Own { slot: 0, .. }
        ));
        assert_eq!(
            slot(root_name, "x", "J"),
            Some((base.name.clone(), 2, ManagedFieldKind::Long))
        );
        assert_eq!(
            slot(root_name, "w", "I"),
            Some((root_name.into(), 0, ManagedFieldKind::Int))
        );
        assert!(
            resolve_instance_field(root_name, &root_fields, legacy_base, root_name, "w", "I")
                .is_err()
        );
        assert!(matches!(
            resolve_instance_field(root_name, &root_fields, legacy_base, &base.name, "w", "I")
                .unwrap(),
            ManagedField::Inherited {
                slot: 1,
                declaring: 1,
                access: 0x4,
                ..
            }
        ));
        assert!(
            resolve_instance_field(root_name, &root_fields, legacy_base, &base.name, "x", "I")
                .is_err()
        );
    }

    #[test]
    fn inherited_field_resolution_preserves_root_exact_and_base_owner_shadowing() {
        fn assert_inherited(
            field: ManagedField,
            expected_slot: usize,
            expected_kind: ManagedFieldKind,
            expected_access: u32,
        ) {
            match field {
                ManagedField::Inherited {
                    slot,
                    kind,
                    declaring,
                    access,
                } => {
                    assert_eq!(slot, expected_slot);
                    assert_eq!(kind, expected_kind);
                    assert_eq!(declaring, 1);
                    assert_eq!(access, expected_access);
                }
                other => panic!("expected inherited field, got {other:?}"),
            }
        }

        let root_fields = vec![
            DexField {
                name: "value".to_owned(),
                descriptor: "I".to_owned(),
                access: 0x1,
            },
            DexField {
                name: "secret".to_owned(),
                descriptor: "I".to_owned(),
                access: PRIVATE | 0x10,
            },
        ];
        let base_fields = vec![
            DexField {
                name: "value".to_owned(),
                descriptor: "I".to_owned(),
                access: 0x1,
            },
            DexField {
                name: "value".to_owned(),
                descriptor: "J".to_owned(),
                access: 0x1,
            },
            DexField {
                name: "count".to_owned(),
                descriptor: "J".to_owned(),
                access: 0x4,
            },
            DexField {
                name: "hidden".to_owned(),
                descriptor: "I".to_owned(),
                access: PRIVATE,
            },
            DexField {
                name: "local".to_owned(),
                descriptor: "S".to_owned(),
                access: 0,
            },
        ];
        let base = Some(("demo/Base", base_fields.as_slice()));

        match resolve_instance_field("demo/Main", &root_fields, base, "demo/Main", "value", "I")
            .unwrap()
        {
            ManagedField::Own {
                slot,
                kind,
                private,
                final_field,
            } => {
                assert_eq!(slot, 0);
                assert_eq!(kind, ManagedFieldKind::Int);
                assert!(!private);
                assert!(!final_field);
            }
            other => panic!("expected own field, got {other:?}"),
        }
        match resolve_instance_field("demo/Main", &root_fields, base, "demo/Main", "secret", "I")
            .unwrap()
        {
            ManagedField::Own {
                slot,
                private,
                final_field,
                ..
            } => {
                assert_eq!(slot, 1);
                assert!(private);
                assert!(final_field);
            }
            other => panic!("expected own field, got {other:?}"),
        }

        // Exact descriptor resolves in the root first; a different descriptor falls back to base.
        assert_inherited(
            resolve_instance_field("demo/Main", &root_fields, base, "demo/Main", "value", "J")
                .unwrap(),
            root_fields.len() + 1,
            ManagedFieldKind::Long,
            0x1,
        );
        // An explicit base owner always resolves the base member, even when root shadows it.
        assert_inherited(
            resolve_instance_field("demo/Main", &root_fields, base, "demo/Base", "value", "I")
                .unwrap(),
            root_fields.len(),
            ManagedFieldKind::Int,
            0x1,
        );
        assert_inherited(
            resolve_instance_field("demo/Main", &root_fields, base, "demo/Main", "count", "J")
                .unwrap(),
            root_fields.len() + 2,
            ManagedFieldKind::Long,
            0x4,
        );
        assert_inherited(
            resolve_instance_field("demo/Main", &root_fields, base, "demo/Main", "hidden", "I")
                .unwrap(),
            root_fields.len() + 3,
            ManagedFieldKind::Int,
            PRIVATE,
        );
        assert_inherited(
            resolve_instance_field("demo/Main", &root_fields, base, "demo/Main", "local", "S")
                .unwrap(),
            root_fields.len() + 4,
            ManagedFieldKind::Short,
            0,
        );
        assert_inherited(
            resolve_instance_field("other/Main", &root_fields, base, "other/Main", "local", "S")
                .unwrap(),
            root_fields.len() + 4,
            ManagedFieldKind::Short,
            0,
        );

        assert!(resolve_instance_field(
            "demo/Main",
            &root_fields,
            base,
            "demo/Main",
            "missing",
            "I"
        )
        .is_err());
        // Explicit base owner does not fall back to a root-only member.
        assert!(resolve_instance_field(
            "demo/Main",
            &root_fields,
            base,
            "demo/Base",
            "secret",
            "I"
        )
        .is_err());
        assert!(matches!(
            resolve_instance_field("demo/Main", &root_fields, base, "demo/Util", "value", "I")
                .unwrap(),
            ManagedField::Unsupported
        ));
    }

    #[test]
    fn activity_base_constructor_must_only_initialize_activity_on_this() {
        let refs = activity_refs();
        let valid = ctor_body("demo/Base", 1, vec![0x1070, 0, 0, 0x000e]);
        assert_eq!(
            validate_activity_base_constructor("demo/Base", &valid, &refs).unwrap(),
            0
        );
        let shifted = ctor_body("demo/Base", 2, vec![0x1070, 0, 1, 0x000e]);
        assert!(validate_activity_base_constructor("demo/Base", &shifted, &refs).is_ok());
        let ranged = ctor_body("demo/Base", 18, vec![0x0176, 0, 17, 0x000e]);
        assert!(validate_activity_base_constructor("demo/Base", &ranged, &refs).is_ok());

        let wrong_this = ctor_body("demo/Base", 1, vec![0x1070, 0, 1, 0x000e]);
        assert!(validate_activity_base_constructor("demo/Base", &wrong_this, &refs).is_err());
        let extra = ctor_body("demo/Base", 1, vec![0x1070, 0, 0, 0x0000, 0x000e]);
        assert!(validate_activity_base_constructor("demo/Base", &extra, &refs).is_err());
        let wrong_owner = ctor_body("demo/Other", 1, vec![0x1070, 0, 0, 0x000e]);
        assert!(validate_activity_base_constructor("demo/Base", &wrong_owner, &refs).is_err());
        let wrong_target = vec![ManagedRef {
            class: "demo/Other".to_owned(),
            name: "<init>".to_owned(),
            signature: "()V".to_owned(),
        }];
        assert!(validate_activity_base_constructor("demo/Base", &valid, &wrong_target).is_err());
        let missing = ctor_body("demo/Base", 1, vec![0x1070, 1, 0, 0x000e]);
        assert!(validate_activity_base_constructor("demo/Base", &missing, &refs).is_err());
        let outputs = ManagedBody {
            outputs: 2,
            ..ctor_body("demo/Base", 1, vec![0x1070, 0, 0, 0x000e])
        };
        assert!(validate_activity_base_constructor("demo/Base", &outputs, &refs).is_err());
        let tries = ManagedBody {
            tries: vec![ManagedTry {
                start: 0,
                end: 1,
                handlers: Vec::new(),
            }],
            ..ctor_body("demo/Base", 1, vec![0x1070, 0, 0, 0x000e])
        };
        assert!(validate_activity_base_constructor("demo/Base", &tries, &refs).is_err());
    }

    #[test]
    fn activity_child_constructor_must_call_proven_base_once_on_this() {
        let base = ManagedActivityBase {
            class: "demo/Base".to_owned(),
            constructor: 1,
            super_constructor: 0,
        };
        let valid = ctor_body("demo/Main", 2, vec![0x1070, 1, 1, 0x000e]);
        assert!(validate_activity_child_constructor(&valid, &base).is_ok());
        let range = ctor_body("demo/Main", 18, vec![0x0176, 1, 17, 0x000e]);
        assert!(validate_activity_child_constructor(&range, &base).is_ok());

        let no_call = ctor_body("demo/Main", 2, vec![0x000e]);
        assert!(validate_activity_child_constructor(&no_call, &base).is_err());
        let wrong_receiver = ctor_body("demo/Main", 2, vec![0x1070, 1, 0, 0x000e]);
        assert!(validate_activity_child_constructor(&wrong_receiver, &base).is_err());
        let direct_activity = ctor_body("demo/Main", 2, vec![0x1070, 0, 1, 0x000e]);
        assert!(validate_activity_child_constructor(&direct_activity, &base).is_err());
        let twice = ctor_body("demo/Main", 2, vec![0x1070, 1, 1, 0x1070, 1, 1, 0x000e]);
        assert!(validate_activity_child_constructor(&twice, &base).is_err());
    }
}

#[cfg(test)]
mod platform_package_name_tests {
    use super::*;

    #[test]
    fn package_info_package_name_is_exact_platform_field() {
        assert!(matches!(
            platform_field(
                "android/content/pm/PackageInfo",
                "packageName",
                "Ljava/lang/String;"
            ),
            Some(ManagedField::PackageName)
        ));
        assert!(matches!(
            platform_field("android/content/pm/PackageInfo", "versionCode", "I"),
            Some(ManagedField::PackageVersion)
        ));
        assert!(matches!(
            platform_field(
                "android/content/pm/PackageInfo",
                "versionName",
                "Ljava/lang/String;"
            ),
            Some(ManagedField::PackageVersionName)
        ));
        assert!(matches!(
            platform_field(
                "android/content/pm/PackageInfo",
                "applicationInfo",
                "Landroid/content/pm/ApplicationInfo;"
            ),
            Some(ManagedField::PackageApplicationInfo)
        ));
        assert!(matches!(
            platform_field("android/content/pm/ApplicationInfo", "minSdkVersion", "I"),
            Some(ManagedField::ApplicationMinSdkVersion)
        ));
        assert!(matches!(
            platform_field(
                "android/content/pm/ApplicationInfo",
                "targetSdkVersion",
                "I"
            ),
            Some(ManagedField::ApplicationTargetSdkVersion)
        ));
        assert!(matches!(
            platform_field(
                "android/content/pm/ApplicationInfo",
                "packageName",
                "Ljava/lang/String;"
            ),
            Some(ManagedField::ApplicationPackageName)
        ));
        assert!(matches!(
            platform_field(
                "android/content/pm/PackageItemInfo",
                "packageName",
                "Ljava/lang/String;"
            ),
            Some(ManagedField::ApplicationPackageName)
        ));
        for (owner, name, ty) in [
            ("android/content/pm/PackageInfo", "packageName", "I"),
            ("android/content/pm/PackageInfo", "versionName", "I"),
            (
                "android/content/pm/PackageInfo",
                "applicationInfo",
                "Ljava/lang/Object;",
            ),
            ("android/content/pm/ApplicationInfo", "minSdkVersion", "J"),
            (
                "android/content/pm/ApplicationInfo",
                "targetSdkVersion",
                "Ljava/lang/String;",
            ),
            ("android/content/pm/ApplicationInfo", "packageName", "I"),
            ("android/content/pm/PackageInfo", "minSdkVersion", "I"),
            (
                "android/content/pm/PackageInfo",
                "versionName",
                "Ljava/lang/Object;",
            ),
            (
                "android/content/pm/PackageInfo",
                "packageName",
                "Ljava/lang/Object;",
            ),
            (
                "android/content/pm/PackageInfo",
                "other",
                "Ljava/lang/String;",
            ),
            (
                "android/content/pm/PackageManager",
                "packageName",
                "Ljava/lang/String;",
            ),
            ("demo/PackageInfo", "packageName", "Ljava/lang/String;"),
        ] {
            assert!(platform_field(owner, name, ty).is_none());
        }
    }
}

#[cfg(test)]
#[path = "dex_reachability_bench.rs"]
mod reachability_bench;
