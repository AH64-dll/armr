//! Read-only admission for one explicitly requested, locally owned diagnostic.
//! No staging, networking or native library loading on this path.
use crate::{
    archive::{
        managed_read_only_index, managed_read_only_index_auto_libraries,
        managed_read_only_index_with_library, ArchiveEntry, ArchiveKind,
    },
    dex_metadata::{managed_program_parts, managed_program_parts_with_native_jint, ManagedProgram},
    parse_binary_manifest,
    stage::extract,
    static_primitive_signature, InspectionLimits,
};
use armr_jni::native::export_names;
use armr_types::{ArmrError, ErrorKind, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// Typed failure for non-executing static JNI ELF admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnedStaticJintExportError {
    Header,
    Dependency,
    Import,
    Hook,
    InvalidName,
    MissingEntry,
}

const OWNED_STATIC_JINT_BASE: u64 = 0x1000_0000;
const OWNED_STATIC_JINT_DESCRIPTOR: &str = "(I)I";
/// Bounded static JNI bindings per admitted Activity launch.
pub const OWNED_STATIC_JINT_MAX_METHODS: usize = 8;
/// Maximum exact ARM64 images in the opt-in static JNI graph.
pub const OWNED_STATIC_JINT_MAX_LIBRARIES: usize = 8;

/// Validate one hook-free static `(I)I` JNI export without mapping or
/// executing the ELF. Returns the exact exported symbol selected by JNI
/// short-before-long lookup order.
pub fn owned_static_jint_export(
    elf: &[u8],
    owner: &str,
    method: &str,
) -> std::result::Result<Vec<u8>, OwnedStaticJintExportError> {
    owned_static_jint_export_addresses(elf, owner, &[method.to_owned()])?
        .into_iter()
        .next()
        .map(|(name, _)| name)
        .ok_or(OwnedStaticJintExportError::MissingEntry)
}

/// Validate one hook-free static JNI ELF once for 1..=8 same-Activity
/// static `(I)I` methods. Returns each exact JNI export name and its guest
/// virtual address in caller order. Prevalidates the exact executable
/// range; the runtime still checks the actual mapped code identity.
pub fn owned_static_jint_export_addresses(
    elf: &[u8],
    owner: &str,
    methods: &[String],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let methods = methods
        .iter()
        .map(|method| (method.clone(), OWNED_STATIC_JINT_DESCRIPTOR.to_owned()))
        .collect::<Vec<_>>();
    owned_static_primitive_export_addresses_impl(elf, owner, &methods)
}

/// Validate one hook-free static JNI ELF once for 1..=8 same-Activity
/// static primitive methods. Each method pair is the exact Java method name
/// and canonical descriptor. Returns each exact JNI export name and its guest
/// virtual address in caller order. Prevalidates the exact executable range;
/// the runtime still checks the actual mapped code identity.
pub fn owned_static_primitive_export_addresses(
    elf: &[u8],
    owner: &str,
    methods: &[(String, String)],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    owned_static_primitive_export_addresses_impl(elf, owner, methods)
}

/// Validate one hook-free static JNI ELF once for 1..=8 app-owned static
/// primitive methods. Each triple is owner, method name and canonical
/// descriptor. Owner/name pairs must be globally unique; reserved platform
/// namespaces and ambiguous namespaces or export symbols are rejected. Returns
/// each exact JNI export name and guest virtual address in caller order.
/// Prevalidates the exact executable range; the runtime still checks the
/// actual mapped code identity.
pub fn owned_static_primitive_catalog_export_addresses(
    elf: &[u8],
    methods: &[(String, String, String)],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    validate_owned_static_primitive_methods(methods)?;
    let plan = armr_elf::LoadPlan::parse(elf, OWNED_STATIC_JINT_BASE)
        .map_err(|_| OwnedStaticJintExportError::Header)?;
    let dynamic = plan
        .dynamic()
        .map_err(|_| OwnedStaticJintExportError::Header)?;
    if !dynamic.needed().is_empty() {
        return Err(OwnedStaticJintExportError::Dependency);
    }
    let relocated = dynamic
        .relocate(|_| None)
        .map_err(|_| OwnedStaticJintExportError::Import)?;
    if !relocated.initializers().is_empty() || !relocated.finalizers().is_empty() {
        return Err(OwnedStaticJintExportError::Hook);
    }
    if dynamic.export(b"JNI_OnLoad").is_some() || dynamic.export(b"JNI_OnUnload").is_some() {
        return Err(OwnedStaticJintExportError::Hook);
    }
    owned_static_primitive_root_exports(&plan, |name| dynamic.export(name), methods)
}

/// Separate bounded exact instance JNI admission; legacy static APIs remain unchanged.
pub fn owned_instance_catalog_export_addresses(
    elf: &[u8],
    methods: &[(String, String, String)],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    use OwnedStaticJintExportError as E;
    if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
        return Err(E::InvalidName);
    }
    let plan = armr_elf::LoadPlan::parse(elf, OWNED_STATIC_JINT_BASE).map_err(|_| E::Header)?;
    if owned_static_jint_plan_has_wx(&plan) {
        return Err(E::Header);
    }
    let dynamic = plan.dynamic().map_err(|_| E::Header)?;
    if !dynamic.needed().is_empty() {
        return Err(E::Dependency);
    }
    let relocated = dynamic.relocate(|_| None).map_err(|_| E::Import)?;
    if !relocated.initializers().is_empty()
        || !relocated.finalizers().is_empty()
        || dynamic.export(b"JNI_OnLoad").is_some()
        || dynamic.export(b"JNI_OnUnload").is_some()
    {
        return Err(E::Hook);
    }
    let mut names = BTreeSet::new();
    let mut namespaces = BTreeMap::new();
    let mut exports = Vec::new();
    for (owner, method, descriptor) in methods {
        if crate::owned_instance_signature(owner, descriptor).is_none() {
            return Err(E::InvalidName);
        }
        let ns = export_names(owner, "m", "(I)I", false)
            .map_err(|_| E::InvalidName)?
            .short;
        if let Some(previous) = namespaces.insert(ns, owner) {
            if previous != owner {
                return Err(E::InvalidName);
            }
        }
        let n = export_names(owner, method, descriptor, false).map_err(|_| E::InvalidName)?;
        if !names.insert(n.short.clone()) || !names.insert(n.long.clone()) {
            return Err(E::InvalidName);
        }
        let (symbol, address) = [n.short, n.long]
            .into_iter()
            .find_map(|n| dynamic.export(n.as_bytes()).map(|a| (n, a)))
            .ok_or(E::MissingEntry)?;
        if address & 3 != 0 || plan.read(address, &mut [0; 4], armr_elf::EXECUTE).is_err() {
            return Err(E::Header);
        }
        exports.push((symbol.into_bytes(), address));
    }
    Ok(exports)
}

fn owned_static_primitive_export_addresses_impl(
    elf: &[u8],
    owner: &str,
    methods: &[(String, String)],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    let methods = methods
        .iter()
        .map(|(method, descriptor)| (owner.to_owned(), method.clone(), descriptor.clone()))
        .collect::<Vec<_>>();
    owned_static_primitive_catalog_export_addresses(elf, &methods)
}

/// Validate one hook-free static JNI graph once for 1..=8 same-Activity
/// static `(I)I` methods. Only the supplied in-memory catalog is visible;
/// every supplied module must be reachable and every module must be free of
/// constructors, destructors, JNI lifecycle hooks and writable-executable
/// mappings. Returns each exact root export name and its guest virtual
/// address in caller order.
pub fn owned_static_jint_graph_export_addresses(
    root: &str,
    catalog: &BTreeMap<&str, &[u8]>,
    owner: &str,
    methods: &[String],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let methods = methods
        .iter()
        .map(|method| (method.clone(), OWNED_STATIC_JINT_DESCRIPTOR.to_owned()))
        .collect::<Vec<_>>();
    owned_static_primitive_graph_export_addresses_impl(root, catalog, owner, &methods)
}

/// Validate one hook-free static JNI graph once for 1..=8 same-Activity
/// static primitive methods using exact Java method name and canonical
/// descriptor pairs. Only the supplied in-memory catalog is visible; every
/// supplied module must be reachable and every module must be free of
/// constructors, destructors, JNI lifecycle hooks and writable-executable
/// mappings. Returns each exact root export name and its guest virtual
/// address in caller order.
pub fn owned_static_primitive_graph_export_addresses(
    root: &str,
    catalog: &BTreeMap<&str, &[u8]>,
    owner: &str,
    methods: &[(String, String)],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    owned_static_primitive_graph_export_addresses_impl(root, catalog, owner, methods)
}

/// Validate one hook-free static JNI graph once for 1..=8 app-owned static
/// primitive methods. Each triple is owner, method name and canonical
/// descriptor. Owner/name pairs must be globally unique; reserved platform
/// namespaces and ambiguous namespaces or export symbols are rejected. Only
/// the supplied in-memory catalog is visible; every supplied module must be
/// reachable and every module must be free of constructors, destructors, JNI
/// lifecycle hooks and writable-executable mappings. Returns each exact root
/// export name and its guest virtual address in caller order.
pub fn owned_static_primitive_catalog_graph_export_addresses(
    root: &str,
    catalog: &BTreeMap<&str, &[u8]>,
    methods: &[(String, String, String)],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    validate_owned_static_primitive_methods(methods)?;
    if catalog.is_empty() || catalog.len() > OWNED_STATIC_JINT_MAX_LIBRARIES {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let mut casefold = BTreeSet::new();
    if catalog
        .keys()
        .any(|name| !casefold.insert(name.to_ascii_lowercase()))
    {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let total = catalog
        .values()
        .try_fold(0usize, |sum, bytes| sum.checked_add(bytes.len()))
        .ok_or(OwnedStaticJintExportError::InvalidName)?;
    if total > 8 * 1024 * 1024 {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let prepared = armr_elf::modules::PreparedModules::prepare(
        root,
        catalog,
        OWNED_STATIC_JINT_BASE,
        &BTreeSet::new(),
    )
    .map_err(owned_static_jint_prepare_error)?;
    if !prepared.host_dependencies().is_empty() {
        return Err(OwnedStaticJintExportError::Dependency);
    }
    let (modules, _static_tls) = prepared
        .link_static_tls(|_| None)
        .map_err(owned_static_jint_link_error)?;
    if modules.modules().len() != catalog.len() {
        return Err(OwnedStaticJintExportError::Dependency);
    }
    if modules.initializers().next().is_some() || modules.finalizers().next().is_some() {
        return Err(OwnedStaticJintExportError::Hook);
    }
    for module in modules.modules() {
        if module.metadata.export(b"JNI_OnLoad").is_some()
            || module.metadata.export(b"JNI_OnUnload").is_some()
        {
            return Err(OwnedStaticJintExportError::Hook);
        }
        if owned_static_jint_plan_has_wx(module.metadata.load_plan()) {
            return Err(OwnedStaticJintExportError::Header);
        }
    }
    let root_module = modules.root();
    owned_static_primitive_root_exports(
        root_module.metadata.load_plan(),
        |name| root_module.metadata.export(name),
        methods,
    )
}

/// Validate the existing bounded exact canonical native APK catalog without
/// admitting any system/host library lookup or changing size/count limits.
fn validate_multi_catalog(
    catalog: &BTreeMap<&str, &[u8]>,
) -> std::result::Result<(), OwnedStaticJintExportError> {
    if !(2..=OWNED_STATIC_JINT_MAX_LIBRARIES).contains(&catalog.len()) {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let mut folded = BTreeSet::new();
    for name in catalog.keys() {
        if managed_library_parts(&format!("lib/arm64-v8a/{name}")).is_none()
            || !folded.insert(name.to_ascii_lowercase())
        {
            return Err(OwnedStaticJintExportError::InvalidName);
        }
    }
    let total = catalog
        .values()
        .try_fold(0usize, |sum, bytes| sum.checked_add(bytes.len()))
        .ok_or(OwnedStaticJintExportError::InvalidName)?;
    if total > 8 * 1024 * 1024 {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    Ok(())
}

/// Partition actual exact JNI declarations over exactly two independent root
/// candidates. Call only after the old complete single-root path finds none.
/// Every method belongs to one physical catalog image; dependency-only and
/// cross-image ambiguous bindings are refused during graph admission.
pub(crate) fn discover_owned_static_primitive_roots(
    catalog: &BTreeMap<&str, &[u8]>,
    methods: &[(String, String, String)],
) -> std::result::Result<(Vec<String>, Vec<String>), OwnedStaticJintExportError> {
    validate_multi_catalog(catalog)?;
    let candidates = owned_static_primitive_export_candidates(methods)?;
    let mut bindings = vec![None::<String>; methods.len()];
    for (&module_name, &bytes) in catalog {
        let plan = armr_elf::LoadPlan::parse(bytes, OWNED_STATIC_JINT_BASE)
            .map_err(|_| OwnedStaticJintExportError::Header)?;
        let dynamic = plan
            .dynamic()
            .map_err(|_| OwnedStaticJintExportError::Header)?;
        for (index, (short, long)) in candidates.iter().enumerate() {
            // Preserve JNI's established short-before-long lookup in one
            // image. Either spelling in another image is ambiguous.
            if let Some(pc) = dynamic
                .export(short.as_bytes())
                .or_else(|| dynamic.export(long.as_bytes()))
            {
                if pc & 3 != 0 || plan.read(pc, &mut [0; 4], armr_elf::EXECUTE).is_err() {
                    return Err(OwnedStaticJintExportError::Header);
                }
                if bindings[index].replace(module_name.to_owned()).is_some() {
                    return Err(OwnedStaticJintExportError::InvalidName);
                }
            }
        }
    }
    let method_roots = bindings
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or(OwnedStaticJintExportError::MissingEntry)?;
    let roots = method_roots
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if roots.len() != 2 {
        return Err(OwnedStaticJintExportError::MissingEntry);
    }
    Ok((roots, method_roots))
}

/// Admit exactly two independent hook-free roots with one scoped dependency
/// graph. Return each exact native entry in declaration order, tied to its
/// explicitly bound root, not to any similarly named DLL or ELF symbol.
pub fn owned_static_primitive_multi_graph_export_addresses(
    roots: &[&str],
    catalog: &BTreeMap<&str, &[u8]>,
    methods: &[(String, String, String)],
    method_roots: &[String],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    validate_multi_catalog(catalog)?;
    let candidates = owned_static_primitive_export_candidates(methods)?;
    if roots.len() != 2
        || roots[0] >= roots[1]
        || method_roots.len() != methods.len()
        || method_roots.iter().any(|r| !roots.contains(&r.as_str()))
        || roots
            .iter()
            .any(|root| !method_roots.iter().any(|r| r == root))
    {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let prepared = armr_elf::modules::PreparedModules::prepare_roots(
        roots,
        catalog,
        OWNED_STATIC_JINT_BASE,
        &BTreeSet::new(),
    )
    .map_err(owned_static_jint_prepare_error)?;
    if !prepared.host_dependencies().is_empty() {
        return Err(OwnedStaticJintExportError::Dependency);
    }
    let (modules, _tls) = prepared
        .link_static_tls(|_| None)
        .map_err(owned_static_jint_link_error)?;
    if modules.modules().len() != catalog.len() {
        return Err(OwnedStaticJintExportError::Dependency);
    }
    if modules.initializers().next().is_some() || modules.finalizers().next().is_some() {
        return Err(OwnedStaticJintExportError::Hook);
    }
    for module in modules.modules() {
        if module.metadata.export(b"JNI_OnLoad").is_some()
            || module.metadata.export(b"JNI_OnUnload").is_some()
        {
            return Err(OwnedStaticJintExportError::Hook);
        }
        if owned_static_jint_plan_has_wx(module.metadata.load_plan()) {
            return Err(OwnedStaticJintExportError::Header);
        }
    }
    let mut exports = Vec::with_capacity(methods.len());
    for ((short, long), bound_root) in candidates.iter().zip(method_roots) {
        let mut found = None;
        for module in modules.modules() {
            let selected = [short, long].into_iter().find_map(|symbol| {
                module
                    .metadata
                    .export(symbol.as_bytes())
                    .map(|pc| (symbol, pc))
            });
            if let Some((symbol, pc)) = selected {
                if pc & 3 != 0
                    || module
                        .metadata
                        .load_plan()
                        .read(pc, &mut [0; 4], armr_elf::EXECUTE)
                        .is_err()
                {
                    return Err(OwnedStaticJintExportError::Header);
                }
                if found
                    .replace((module.name, symbol.as_bytes().to_vec(), pc))
                    .is_some()
                {
                    return Err(OwnedStaticJintExportError::InvalidName);
                }
            }
        }
        let (actual_root, symbol, pc) = found.ok_or(OwnedStaticJintExportError::MissingEntry)?;
        if actual_root != bound_root.as_str() {
            return Err(OwnedStaticJintExportError::MissingEntry);
        }
        exports.push((symbol, pc));
    }
    Ok(exports)
}

fn owned_static_primitive_export_candidates(
    methods: &[(String, String, String)],
) -> std::result::Result<Vec<(String, String)>, OwnedStaticJintExportError> {
    validate_owned_static_primitive_methods(methods)?;
    let mut candidates = Vec::with_capacity(methods.len());
    let mut candidate_names = BTreeSet::new();
    let mut namespace_owners = BTreeMap::<String, String>::new();
    for (owner, method, descriptor) in methods {
        let names = export_names(owner, method.as_str(), descriptor, true)
            .map_err(|_| OwnedStaticJintExportError::InvalidName)?;
        let namespace = export_names(owner, "m", OWNED_STATIC_JINT_DESCRIPTOR, true)
            .map_err(|_| OwnedStaticJintExportError::InvalidName)?
            .short;
        if let Some(existing) = namespace_owners.get(&namespace) {
            if existing.as_str() != owner.as_str() {
                return Err(OwnedStaticJintExportError::InvalidName);
            }
        } else {
            namespace_owners.insert(namespace, owner.to_owned());
        }
        if !candidate_names.insert(names.short.clone())
            || !candidate_names.insert(names.long.clone())
        {
            return Err(OwnedStaticJintExportError::InvalidName);
        }
        candidates.push((names.short, names.long));
    }
    Ok(candidates)
}

fn owned_static_primitive_graph_export_addresses_impl(
    root: &str,
    catalog: &BTreeMap<&str, &[u8]>,
    owner: &str,
    methods: &[(String, String)],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    let methods = methods
        .iter()
        .map(|(method, descriptor)| (owner.to_owned(), method.clone(), descriptor.clone()))
        .collect::<Vec<_>>();
    owned_static_primitive_catalog_graph_export_addresses(root, catalog, &methods)
}

fn validate_owned_static_primitive_methods(
    methods: &[(String, String, String)],
) -> std::result::Result<(), OwnedStaticJintExportError> {
    if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let mut unique_methods = BTreeSet::new();
    for (owner, method, descriptor) in methods {
        if static_primitive_signature(descriptor).is_none()
            || owned_static_primitive_reserved_owner(owner)
            || !unique_methods.insert((owner.as_str(), method.as_str()))
        {
            return Err(OwnedStaticJintExportError::InvalidName);
        }
    }
    Ok(())
}

fn owned_static_primitive_reserved_owner(owner: &str) -> bool {
    ["java/", "javax/", "android/", "dalvik/"]
        .iter()
        .any(|prefix| owner.starts_with(prefix))
}

fn owned_static_primitive_same_package(program_class: &str, owner: &str) -> bool {
    program_class == owner
        || program_class.rsplit_once('/').is_some_and(|(package, _)| {
            owner
                .rsplit_once('/')
                .is_some_and(|(other, _)| package == other)
        })
}

fn owned_static_primitive_root_exports(
    plan: &armr_elf::LoadPlan<'_>,
    mut export: impl FnMut(&[u8]) -> Option<u64>,
    methods: &[(String, String, String)],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    let candidates = owned_static_primitive_export_candidates(methods)?;
    let mut exports = Vec::with_capacity(methods.len());
    for (short, long) in candidates {
        let (candidate, address) = [short, long]
            .into_iter()
            .find_map(|name| export(name.as_bytes()).map(|address| (name, address)))
            .ok_or(OwnedStaticJintExportError::MissingEntry)?;
        if address & 3 != 0 || plan.read(address, &mut [0; 4], armr_elf::EXECUTE).is_err() {
            return Err(OwnedStaticJintExportError::Header);
        }
        exports.push((candidate.into_bytes(), address));
    }
    Ok(exports)
}

fn owned_static_jint_plan_has_wx(plan: &armr_elf::LoadPlan<'_>) -> bool {
    const PF_X: u32 = 1;
    const PF_W: u32 = 2;
    let mut writable = Vec::new();
    let mut executable = Vec::new();
    for segment in plan.segments() {
        if segment.memory_size == 0 {
            continue;
        }
        if segment.flags & (PF_W | PF_X) == (PF_W | PF_X) {
            return true;
        }
        let end = segment.guest_start.saturating_add(segment.memory_size);
        if segment.flags & PF_W != 0 {
            writable.push((segment.guest_start, end));
        }
        if segment.flags & PF_X != 0 {
            executable.push((segment.guest_start, end));
        }
    }
    writable.iter().any(|&(write_start, write_end)| {
        executable.iter().any(|&(execute_start, execute_end)| {
            write_start < execute_end && execute_start < write_end
        })
    })
}

fn owned_static_jint_prepare_error(
    error: armr_elf::modules::ModuleError,
) -> OwnedStaticJintExportError {
    use armr_elf::modules::ModuleError;
    match error {
        ModuleError::BadName => OwnedStaticJintExportError::InvalidName,
        ModuleError::Missing(_) | ModuleError::Cycle(_) => OwnedStaticJintExportError::Dependency,
        ModuleError::Limit | ModuleError::Elf(_) => OwnedStaticJintExportError::Header,
    }
}

fn owned_static_jint_link_error(
    error: armr_elf::modules::ModuleError,
) -> OwnedStaticJintExportError {
    use armr_elf::modules::ModuleError;
    match error {
        ModuleError::BadName => OwnedStaticJintExportError::InvalidName,
        ModuleError::Missing(_) | ModuleError::Cycle(_) => OwnedStaticJintExportError::Dependency,
        ModuleError::Limit => OwnedStaticJintExportError::Header,
        ModuleError::Elf(_) => OwnedStaticJintExportError::Import,
    }
}

/// Per-selected-library / mixed payload ceiling, not a whole-archive limit.
pub const MANAGED_APK_BYTES: u64 = 8 * 1024 * 1024;
/// Previous compact-container bound, retained for existing API consumers.
pub const MANAGED_APK_ENTRIES: usize = 128;

/// Bounded archive envelope for large ordinary APK containers. Unused assets
/// remain indexed metadata only and are never decompressed or retained.
pub const MANAGED_APK_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
pub const MANAGED_APK_ARCHIVE_ENTRIES: usize = 16_384;
pub const MANAGED_APK_CENTRAL_BYTES: usize = 8 * 1024 * 1024;
pub const MANAGED_APK_ADVERTISED_BYTES: u64 = 1024 * 1024 * 1024;

fn managed_apk_archive_limits() -> InspectionLimits {
    InspectionLimits {
        max_entries: MANAGED_APK_ARCHIVE_ENTRIES,
        max_central_bytes: MANAGED_APK_CENTRAL_BYTES,
        max_advertised_unpacked_bytes: MANAGED_APK_ADVERTISED_BYTES,
    }
}

/// Actual managed program plus original DEX and selected ARM64 ELF bytes from
/// one opened APK handle for the opt-in mixed route.
pub struct OwnedMixedActivity {
    pub program: ManagedProgram,
    /// Exact original classes.dex bytes.
    pub dex: Vec<u8>,
    /// Exact classes2.dex through classes4.dex bytes, in canonical order.
    pub extra_dex: Vec<Vec<u8>>,
    pub elf: Vec<u8>,
    pub logical_name: String,
    pub dependencies: BTreeMap<String, Vec<u8>>,
    /// Exact logical root for each program.native_jint declaration in its
    /// deterministic linked-ID order. Single-root routes repeat their root.
    pub binding_roots: Vec<String>,
}

struct OwnedNativePayload {
    dex: Vec<u8>,
    extra_dex: Vec<Vec<u8>>,
    elf: Vec<u8>,
    logical_name: String,
    dependencies: BTreeMap<String, Vec<u8>>,
    binding_roots: Vec<String>,
}

#[derive(Clone, Copy)]
enum ManagedLibraryRequest<'a> {
    None,
    Named(&'a str),
    Auto,
}

pub(crate) fn managed_library_member(logical_name: &str) -> Option<String> {
    if logical_name.is_empty()
        || matches!(logical_name, "." | "..")
        || logical_name.len() > 240
        || !logical_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'.'))
    {
        return None;
    }
    Some(format!("lib/arm64-v8a/lib{logical_name}.so"))
}

fn managed_library_parts(member: &str) -> Option<(&str, &str)> {
    let logical = member
        .strip_prefix("lib/arm64-v8a/lib")?
        .strip_suffix(".so")?;
    if managed_library_member(logical).as_deref() != Some(member) {
        return None;
    }
    Some((logical, member.strip_prefix("lib/arm64-v8a/")?))
}

fn select_managed_library<'a>(items: &'a [ArchiveEntry], target: &str) -> Result<&'a ArchiveEntry> {
    let mut found = None;
    for entry in items {
        if entry.name.eq_ignore_ascii_case(target) {
            if entry.name != target {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    "managed APK ARM64 library name does not match exact case",
                ));
            }
            if found.is_some() {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    "managed APK has duplicate ARM64 library entries",
                ));
            }
            found = Some(entry);
        }
    }
    found.ok_or_else(|| {
        ArmrError::new(
            ErrorKind::Unsupported,
            "managed APK has no requested ARM64 library",
        )
    })
}

fn widget_resource_id_setter(class: &str, name: &str, signature: &str) -> bool {
    matches!(class, "android/widget/TextView" | "android/widget/EditText")
        && name == "setText"
        && signature == "(I)V"
}
pub fn owned_managed_activity(path: &Path) -> Result<ManagedProgram> {
    owned_managed_activity_for_package(path, None)
}
/// Check the manifest and code on the same opened APK. Import and launch can
/// pin a profile's package without a second file read or path race.
pub fn owned_managed_activity_for_package(
    path: &Path,
    expected: Option<&str>,
) -> Result<ManagedProgram> {
    owned_managed_activity_common(path, expected, ManagedLibraryRequest::None)
        .map(|(program, _)| program)
}

fn finish_mixed_activity(
    program: ManagedProgram,
    payload: Option<OwnedNativePayload>,
) -> Result<OwnedMixedActivity> {
    let payload = payload.ok_or_else(|| {
        ArmrError::new(
            ErrorKind::Unsupported,
            "managed mixed APK did not yield native payload bytes",
        )
    })?;
    Ok(OwnedMixedActivity {
        program,
        dex: payload.dex,
        extra_dex: payload.extra_dex,
        elf: payload.elf,
        logical_name: payload.logical_name,
        dependencies: payload.dependencies,
        binding_roots: payload.binding_roots,
    })
}

pub fn owned_mixed_activity_for_package(
    path: &Path,
    expected: Option<&str>,
    logical_library: &str,
) -> Result<OwnedMixedActivity> {
    let (program, payload) = owned_managed_activity_common(
        path,
        expected,
        ManagedLibraryRequest::Named(logical_library),
    )?;
    finish_mixed_activity(program, payload)
}

/// Discover one complete exact JNI root or a narrow unique two-root partition
/// and its bounded canonical ARM64 graph from
/// the same opened APK handle. Ambiguous roots or anomalous paths are rejected.
pub fn owned_mixed_activity_auto_for_package(
    path: &Path,
    expected: Option<&str>,
) -> Result<OwnedMixedActivity> {
    let (program, payload) =
        owned_managed_activity_common(path, expected, ManagedLibraryRequest::Auto)?;
    finish_mixed_activity(program, payload)
}

fn owned_managed_activity_common(
    path: &Path,
    expected: Option<&str>,
    selection: ManagedLibraryRequest<'_>,
) -> Result<(ManagedProgram, Option<OwnedNativePayload>)> {
    let fail = |why| ArmrError::new(ErrorKind::Unsupported, why);
    let named_member = match selection {
        ManagedLibraryRequest::Named(name) => Some(
            managed_library_member(name)
                .ok_or_else(|| fail("managed APK logical ARM64 library name is invalid"))?,
        ),
        ManagedLibraryRequest::None | ManagedLibraryRequest::Auto => None,
    };
    // Inspect size on the already-open handle; the bounded index seeks within
    // this container, and only selected members are ever decompressed.
    let (mut f, size) = armr_platform::host_files::open_regular(path, u64::MAX)?;
    if size as u64 > MANAGED_APK_ARCHIVE_BYTES {
        return Err(fail(
            "managed APK archive exceeds the 512 MiB file envelope",
        ));
    }
    let limits = managed_apk_archive_limits();
    let (info, items, mut library_member, mut auto_libraries) = match selection {
        ManagedLibraryRequest::None => {
            let (info, items) = managed_read_only_index(&mut f, limits)?;
            (info, items, None, None)
        }
        ManagedLibraryRequest::Named(_) => {
            let target = named_member
                .ok_or_else(|| fail("managed APK logical ARM64 library name is invalid"))?;
            let (info, items) = managed_read_only_index_with_library(&mut f, limits, &target)?;
            (info, items, Some(target), None)
        }
        ManagedLibraryRequest::Auto => {
            let (info, items, libraries) = managed_read_only_index_auto_libraries(&mut f, limits)?;
            if libraries.is_empty() {
                return Err(fail("managed APK has no canonical ARM64 library candidate"));
            }
            (info, items, None, Some(libraries))
        }
    };
    if auto_libraries
        .as_ref()
        .is_some_and(|libraries| libraries.len() == 1)
    {
        library_member = auto_libraries
            .as_ref()
            .and_then(|libraries| libraries.first())
            .cloned();
        auto_libraries = None;
    }
    let has_library = library_member.is_some() || auto_libraries.is_some();
    // Default admission leaves lib/ members inert. The opt-in mixed route
    // extracts an explicitly named library or a bounded exact auto catalog.
    // The real driver validates and consumes the same bytes.
    if info.kind != ArchiveKind::Apk || !info.nested_apks.is_empty() {
        return Err(fail(
            "managed route needs a direct Android APK without nested APKs",
        ));
    }
    const DEX_NAMES: [&str; 4] = [
        "classes.dex",
        "classes2.dex",
        "classes3.dex",
        "classes4.dex",
    ];
    let count = items
        .iter()
        .filter(|e| crate::archive::ascii_case_insensitive_ends_with(e.name.as_str(), ".dex"))
        .count();
    if !(1..=DEX_NAMES.len()).contains(&count)
        || !DEX_NAMES[..count]
            .iter()
            .all(|&n| items.iter().filter(|e| e.name == n).count() == 1)
    {
        return Err(fail(
            "managed APK needs 1–4 contiguous, canonical root DEX entries",
        ));
    }
    if has_library && count != 1 && !matches!(selection, ManagedLibraryRequest::Auto) {
        return Err(fail("mixed managed APK needs exactly one root DEX"));
    }
    let library_plain = match library_member.as_deref() {
        Some(target) => {
            let entry = select_managed_library(&items, target)?;
            if entry.plain > MANAGED_APK_BYTES || entry.packed > MANAGED_APK_BYTES {
                return Err(fail("managed ARM64 library exceeds the 8 MiB budget"));
            }
            Some(entry.plain)
        }
        None => None,
    };
    let mut auto_library_entries = Vec::new();
    if let Some(libraries) = auto_libraries.as_deref() {
        let mut seen = BTreeMap::new();
        for target in libraries {
            if managed_library_parts(target).is_none() {
                return Err(fail(
                    "managed mixed APK ARM64 library member is not canonical",
                ));
            }
            let entry = select_managed_library(&items, target)?;
            if seen.insert(target.as_str(), ()).is_some() {
                return Err(fail(
                    "managed mixed APK has duplicate ARM64 library members",
                ));
            }
            auto_library_entries.push((target.as_str(), entry));
        }
    }
    if matches!(selection, ManagedLibraryRequest::Auto) && auto_libraries.is_none() && count > 1 {
        let target = library_member
            .as_deref()
            .ok_or_else(|| fail("managed mixed APK has no canonical ARM64 library candidate"))?;
        let entry = select_managed_library(&items, target)?;
        auto_library_entries.push((target, entry));
    }
    let mut read = |name: &str| -> Result<Vec<u8>> {
        let e = items
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| fail("managed APK has no manifest or classes.dex"))?;
        let auto_member = auto_libraries
            .as_ref()
            .is_some_and(|libraries| libraries.iter().any(|target| target.as_str() == name));
        let limit = if DEX_NAMES.contains(&name) {
            4 * 1024 * 1024
        } else if library_member.as_deref() == Some(name) || auto_member {
            MANAGED_APK_BYTES
        } else {
            1024 * 1024
        };
        if e.plain > limit || e.packed > limit {
            return Err(fail("managed APK member exceeds diagnostic size limit"));
        }
        let mut out = Vec::with_capacity(e.plain as usize);
        extract(&mut f, e, &mut out)?;
        Ok(out)
    };
    let mut m = parse_binary_manifest(&read("AndroidManifest.xml")?)?;
    if expected.is_some_and(|p| p != m.package) {
        return Err(fail(
            "managed APK package name does not match the selected profile",
        ));
    }
    let total: u64 = items
        .iter()
        .filter(|e| DEX_NAMES.contains(&e.name.as_str()))
        .map(|e| e.plain)
        .sum();
    if total > 6 * 1024 * 1024 {
        return Err(fail("managed DEX pool exceeds total uncompressed budget"));
    }
    if let Some(library_plain) = library_plain {
        let manifest_plain = items
            .iter()
            .find(|e| e.name == "AndroidManifest.xml")
            .map_or(0, |e| e.plain);
        let selected = manifest_plain
            .checked_add(total)
            .and_then(|size| size.checked_add(library_plain));
        if selected.is_none_or(|size| size > MANAGED_APK_BYTES) {
            return Err(fail(
                "managed mixed APK selected manifest, DEX and library exceed 8 MiB",
            ));
        }
    }
    if auto_libraries.is_some() || (matches!(selection, ManagedLibraryRequest::Auto) && count > 1) {
        let manifest_plain = items
            .iter()
            .find(|e| e.name == "AndroidManifest.xml")
            .map_or(0, |e| e.plain);
        let manifest_packed = items
            .iter()
            .find(|e| e.name == "AndroidManifest.xml")
            .map_or(0, |e| e.packed);
        let dex_packed = items
            .iter()
            .filter(|e| DEX_NAMES.contains(&e.name.as_str()))
            .try_fold(0u64, |sum, e| sum.checked_add(e.packed));
        let libraries_plain = auto_library_entries
            .iter()
            .try_fold(0u64, |sum, (_, entry)| sum.checked_add(entry.plain));
        let libraries_packed = auto_library_entries
            .iter()
            .try_fold(0u64, |sum, (_, entry)| sum.checked_add(entry.packed));
        let selected_plain = libraries_plain.and_then(|libraries| {
            manifest_plain
                .checked_add(total)
                .and_then(|size| size.checked_add(libraries))
        });
        let selected_packed = match (dex_packed, libraries_packed) {
            (Some(dex_packed), Some(libraries)) => manifest_packed
                .checked_add(dex_packed)
                .and_then(|size| size.checked_add(libraries)),
            _ => None,
        };
        if selected_plain.is_none_or(|size| size > MANAGED_APK_BYTES)
            || selected_packed.is_none_or(|size| size > MANAGED_APK_BYTES)
        {
            return Err(fail(
                "managed mixed APK selected manifest, DEX and library exceed 8 MiB",
            ));
        }
    }
    let parts = DEX_NAMES[..count]
        .iter()
        .map(|n| read(n))
        .collect::<Result<Vec<_>>>()?;
    let mut program = {
        let refs = parts.iter().map(Vec::as_slice).collect::<Vec<_>>();
        if has_library {
            managed_program_parts_with_native_jint(&refs, m.managed_probe_class()?)?
        } else {
            managed_program_parts(&refs, m.managed_probe_class()?)?
        }
    };
    // Do not reject an unrelated Activity merely because its base contains a
    // table with configurations not used by this narrow managed interpreter.
    let uses_table = program
        .used_calls
        .iter()
        .map(|&id| &program.refs[id])
        .any(|r| {
            matches!(
                r.name.as_str(),
                "getResources" | "getString" | "getInteger" | "getBoolean"
            ) && (matches!(
                r.class.as_str(),
                "android/content/Context"
                    | "android/app/Activity"
                    | "android/content/res/Resources"
            ) || r.class == program.class)
        });
    let uses_widget_resource = program
        .used_calls
        .iter()
        .map(|&id| &program.refs[id])
        .any(|r| widget_resource_id_setter(&r.class, &r.name, &r.signature));
    let needs_layout = program
        .used_calls
        .iter()
        .map(|&id| &program.refs[id])
        .any(|r| {
            r.name == "getLayoutInflater" || (r.name == "setContentView" && r.signature == "(I)V")
        });
    let needs_version_name = program
        .fields
        .iter()
        .any(|f| matches!(f, crate::ManagedField::PackageVersionName));
    let version_name_reference = needs_version_name && m.version_name_resource.is_some();
    if (uses_table || needs_layout || uses_widget_resource || version_name_reference)
        && items.iter().any(|e| e.name == "resources.arsc")
    {
        let resources = crate::resources::parse_resources_with_layouts(
            &read("resources.arsc")?,
            &m.package,
            needs_layout,
        )?;
        if needs_layout {
            let mut total = 0u64;
            for name in resources.layout_files() {
                let Some(entry) = items.iter().find(|entry| entry.name == name) else {
                    // The actual selected resource still fails explicitly if
                    // its exact entry is missing; never fall back by case.
                    continue;
                };
                total += entry.plain;
                if program.layouts.len() >= 32
                    || entry.plain > 64 * 1024
                    || entry.packed > 64 * 1024
                    || total > 512 * 1024
                {
                    return Err(fail("managed layout pool exceeds budget"));
                }
                program.layouts.insert(name.to_owned(), read(name)?);
            }
        }
        if version_name_reference {
            m.resolve_resource_metadata(&resources);
        }
        program.resources = Some(resources);
    }
    program.version_name = m.version_name.clone();
    program.version_name_unresolved =
        m.version_name_resource.is_some() && program.version_name.is_none();
    program.manifest_min_sdk = m.effective_min_sdk().map(|value| value as i32);
    program.manifest_target_sdk = m.effective_target_sdk().map(|value| value as i32);
    program.version = (u64::from(m.version_code_major.unwrap_or(0)) << 32)
        | u64::from(m.version_code.unwrap_or(0));
    program.explicit_window_theme = m.explicit_theme;
    program.manifest_package = Some(m.package);
    let native = if has_library {
        let instance_route = !program.native_objects.is_empty();
        if instance_route
            && (library_member.is_none()
                || auto_libraries.is_some()
                || !program.native_jint.is_empty())
        {
            return Err(fail(
                "instance JNI currently requires one exact standalone ARM64 library",
            ));
        }
        let ids = if instance_route {
            program.native_objects.keys().copied().collect::<Vec<_>>()
        } else {
            program.native_jint.iter().copied().collect::<Vec<_>>()
        };
        if !(1..=OWNED_STATIC_JINT_MAX_METHODS).contains(&ids.len()) {
            return Err(fail(
                "mixed managed APK needs one to eight declared static primitive native methods",
            ));
        }
        let mut methods = Vec::with_capacity(ids.len());
        for native_id in ids {
            let declaration = program.refs.get(native_id).ok_or_else(|| {
                fail("mixed managed APK has an invalid native declaration reference")
            })?;
            if !owned_static_primitive_same_package(&program.class, &declaration.class)
                || if instance_route {
                    crate::owned_instance_signature(&declaration.class, &declaration.signature)
                        .is_none()
                } else {
                    static_primitive_signature(&declaration.signature).is_none()
                }
            {
                return Err(fail(
                    "mixed managed APK native declaration is not an app-owned static primitive",
                ));
            }
            methods.push((
                declaration.class.clone(),
                declaration.name.clone(),
                declaration.signature.clone(),
            ));
        }
        let mut parts = parts.into_iter();
        let dex = parts
            .next()
            .ok_or_else(|| fail("mixed managed APK needs at least one root DEX"))?;
        let extra_dex: Vec<Vec<u8>> = parts.collect();
        let (elf, logical_name, binding_roots, dependencies) = if let Some(target) =
            library_member.as_deref()
        {
            let elf = read(target)?;
            let _exports = (if instance_route {
                owned_instance_catalog_export_addresses(&elf, &methods)
            } else {
                owned_static_primitive_catalog_export_addresses(&elf, &methods)
            })
            .map_err(|error| {
                fail(match error {
                    OwnedStaticJintExportError::Header => {
                        "managed ARM64 ELF header, dynamic table, or export address is invalid"
                    }
                    OwnedStaticJintExportError::Dependency => {
                        "managed ARM64 ELF declares external dependencies"
                    }
                    OwnedStaticJintExportError::Import => {
                        "managed ARM64 ELF has unresolved imports or relocations"
                    }
                    OwnedStaticJintExportError::Hook => {
                        "managed ARM64 ELF has unsupported hooks or initializers"
                    }
                    OwnedStaticJintExportError::InvalidName => {
                        "managed ARM64 ELF JNI method list or export name is invalid"
                    }
                    OwnedStaticJintExportError::MissingEntry => {
                        if instance_route {
                            "managed ARM64 ELF has no exact instance JNI export"
                        } else {
                            "managed ARM64 ELF has no exact static JNI export"
                        }
                    }
                })
            })?;
            let logical_name = target
                .strip_prefix("lib/arm64-v8a/lib")
                .and_then(|name| name.strip_suffix(".so"))
                .ok_or_else(|| fail("managed mixed APK library member is not canonical"))?
                .to_owned();
            let binding_roots = vec![logical_name.clone(); methods.len()];
            (elf, logical_name, binding_roots, BTreeMap::new())
        } else {
            let libraries = auto_libraries
                .as_deref()
                .ok_or_else(|| fail("managed mixed APK has no ARM64 library candidates"))?;
            let mut bytes_by_basename = BTreeMap::new();
            for target in libraries {
                let target = target.as_str();
                let (_logical, basename) = managed_library_parts(target).ok_or_else(|| {
                    fail("managed mixed APK ARM64 library member is not canonical")
                })?;
                let bytes = read(target)?;
                if bytes_by_basename
                    .insert(basename.to_owned(), bytes)
                    .is_some()
                {
                    return Err(fail(
                        "managed mixed APK has duplicate ARM64 library members",
                    ));
                }
            }
            // Find one unambiguous root by its complete exact JNI export list.
            // Only that candidate receives the full dependency/relocation pass.
            let (root, method_roots) = {
                let catalog = bytes_by_basename
                    .iter()
                    .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
                    .collect::<BTreeMap<&str, &[u8]>>();
                let mut selected = None;
                for (&name, &bytes) in &catalog {
                    let plan = armr_elf::LoadPlan::parse(bytes, OWNED_STATIC_JINT_BASE)
                        .map_err(|_| fail("managed ARM64 ELF header is invalid"))?;
                    let dynamic = plan
                        .dynamic()
                        .map_err(|_| fail("managed ARM64 ELF dynamic table is invalid"))?;
                    match owned_static_primitive_root_exports(
                        &plan,
                        |symbol| dynamic.export(symbol),
                        &methods,
                    ) {
                        Ok(_) => {
                            if selected.replace(name).is_some() {
                                return Err(fail("managed mixed APK requires exactly one ARM64 library root; multiple exact JNI roots"));
                            }
                        }
                        Err(OwnedStaticJintExportError::MissingEntry) => {}
                        Err(_) => {
                            return Err(fail(
                                "managed ARM64 ELF JNI export address or name is invalid",
                            ))
                        }
                    }
                }
                if let Some(root) = selected {
                    owned_static_primitive_catalog_graph_export_addresses(
                    root,
                    &catalog,
                    &methods,
                )
                    .map_err(|error| fail(match error {
                        OwnedStaticJintExportError::Header => "managed ARM64 ELF dependency graph header, dynamic table or export address is invalid",
                        OwnedStaticJintExportError::Dependency => "managed ARM64 ELF dependency graph has missing, cyclic, unreachable or external libraries",
                        OwnedStaticJintExportError::Import => "managed ARM64 ELF dependency graph has unresolved imports or relocations",
                        OwnedStaticJintExportError::Hook => "managed ARM64 ELF dependency graph has unsupported hooks or initializers",
                        OwnedStaticJintExportError::InvalidName => "managed ARM64 ELF dependency graph or JNI export name is invalid",
                        OwnedStaticJintExportError::MissingEntry => "managed ARM64 ELF root has no exact static JNI export",
                    }))?;
                    let root = root.to_owned();
                    let method_roots = vec![root.clone(); methods.len()];
                    (root, method_roots)
                } else {
                    let (roots,method_roots)=discover_owned_static_primitive_roots(&catalog,&methods)
                        .map_err(|error| fail(match error {
                            OwnedStaticJintExportError::Header => "managed ARM64 ELF multi-root discovery header, dynamic table or export address is invalid",
                            OwnedStaticJintExportError::Dependency => "managed ARM64 ELF multi-root discovery has missing, cyclic, unreachable or external libraries",
                            OwnedStaticJintExportError::Import => "managed ARM64 ELF multi-root discovery has unresolved imports or relocations",
                            OwnedStaticJintExportError::Hook => "managed ARM64 ELF multi-root discovery has unsupported hooks or initializers",
                            OwnedStaticJintExportError::InvalidName => "managed ARM64 ELF multi-root discovery JNI export name is invalid or ambiguous",
                            OwnedStaticJintExportError::MissingEntry => "managed mixed APK has no root library with all exact static JNI exports and no exact two-root JNI partition",
                        }))?;
                    let root_refs = roots.iter().map(String::as_str).collect::<Vec<_>>();
                    owned_static_primitive_multi_graph_export_addresses(
                        &root_refs,&catalog,&methods,&method_roots
                    ).map_err(|error| fail(match error {
                        OwnedStaticJintExportError::Header => "managed ARM64 ELF multi-root graph header, dynamic table or export address is invalid",
                        OwnedStaticJintExportError::Dependency => "managed ARM64 ELF multi-root graph has missing, cyclic, unreachable, dependent roots or external libraries",
                        OwnedStaticJintExportError::Import => "managed ARM64 ELF multi-root graph has unresolved imports or relocations",
                        OwnedStaticJintExportError::Hook => "managed ARM64 ELF multi-root graph has unsupported hooks or initializers",
                        OwnedStaticJintExportError::InvalidName => "managed ARM64 ELF multi-root graph or JNI export name is invalid or ambiguous",
                        OwnedStaticJintExportError::MissingEntry => "managed ARM64 ELF multi-root graph is missing an exact static JNI export",
                    }))?;
                    // Select the primary logical name, not caller load order.
                    let mut logical_roots = roots
                        .iter()
                        .map(|root| {
                            let logical = root
                                .strip_prefix("lib")
                                .and_then(|name| name.strip_suffix(".so"))
                                .ok_or_else(|| {
                                    fail("managed mixed APK root library is not canonical")
                                })?;
                            Ok((logical, root))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    logical_roots.sort_by_key(|(logical, _)| *logical);
                    let primary = logical_roots
                        .first()
                        .ok_or_else(|| fail("managed mixed APK has no ARM64 root library"))?
                        .1
                        .clone();
                    (primary, method_roots)
                }
            };
            let logical_name = root
                .strip_prefix("lib")
                .and_then(|name| name.strip_suffix(".so"))
                .ok_or_else(|| fail("managed mixed APK root library is not canonical"))?
                .to_owned();
            let binding_roots = method_roots
                .iter()
                .map(|root| {
                    root.strip_prefix("lib")
                        .and_then(|name| name.strip_suffix(".so"))
                        .map(str::to_owned)
                        .ok_or_else(|| fail("managed mixed APK root library is not canonical"))
                })
                .collect::<Result<Vec<_>>>()?;
            let elf = bytes_by_basename
                .remove(&root)
                .ok_or_else(|| fail("managed mixed APK root library is missing"))?;
            (elf, logical_name, binding_roots, bytes_by_basename)
        };
        Some(OwnedNativePayload {
            dex,
            extra_dex,
            elf,
            logical_name,
            dependencies,
            binding_roots,
        })
    } else {
        None
    };
    Ok((program, native))
}

#[cfg(test)]
mod tests {
    use super::{
        managed_apk_archive_limits, managed_library_member, select_managed_library,
        widget_resource_id_setter, MANAGED_APK_ADVERTISED_BYTES, MANAGED_APK_ARCHIVE_BYTES,
        MANAGED_APK_ARCHIVE_ENTRIES, MANAGED_APK_BYTES, MANAGED_APK_CENTRAL_BYTES,
        MANAGED_APK_ENTRIES, OWNED_STATIC_JINT_MAX_LIBRARIES,
    };
    use crate::archive::{discover_managed_libraries, ArchiveEntry};

    #[test]
    fn primitive_catalog_identity_is_owner_and_method_not_name_alone() {
        let triple = |owner: &str, name: &str, descriptor: &str| {
            (owner.to_owned(), name.to_owned(), descriptor.to_owned())
        };
        let a = triple("demo/Alpha", "same", "(I)I");
        let b = triple("demo/Beta", "same", "(I)I");
        assert!(super::validate_owned_static_primitive_methods(&[a.clone(), b]).is_ok());
        assert!(super::validate_owned_static_primitive_methods(&[a.clone(), a.clone()]).is_err());
        assert!(super::validate_owned_static_primitive_methods(&[
            a.clone(),
            triple("demo/Alpha", "same", "()I")
        ])
        .is_err());
        assert!(super::validate_owned_static_primitive_methods(&[triple(
            "android/Alpha",
            "same",
            "(I)I"
        )])
        .is_err());
        assert!(super::validate_owned_static_primitive_methods(&[triple(
            "demo/Alpha",
            "same",
            "(F)I"
        )])
        .is_err());
        assert!(super::owned_static_primitive_same_package(
            "demo/Launch",
            "demo/Alpha"
        ));
        assert!(!super::owned_static_primitive_same_package(
            "demo/Launch",
            "other/Alpha"
        ));
    }

    #[test]
    fn managed_archive_envelope_is_separate_from_payload_budgets() {
        let limits = managed_apk_archive_limits();
        assert_eq!(MANAGED_APK_BYTES, 8 * 1024 * 1024);
        assert_eq!(MANAGED_APK_ENTRIES, 128);
        assert_eq!(MANAGED_APK_ARCHIVE_BYTES, 512 * 1024 * 1024);
        assert_eq!(limits.max_entries, MANAGED_APK_ARCHIVE_ENTRIES);
        assert_eq!(limits.max_entries, 16_384);
        assert!(limits.max_entries > MANAGED_APK_ENTRIES);
        assert_eq!(limits.max_central_bytes, MANAGED_APK_CENTRAL_BYTES);
        assert_eq!(limits.max_central_bytes, 8 * 1024 * 1024);
        assert_eq!(
            limits.max_advertised_unpacked_bytes,
            MANAGED_APK_ADVERTISED_BYTES
        );
        assert_eq!(limits.max_advertised_unpacked_bytes, 1024 * 1024 * 1024);
    }

    #[test]
    fn widget_resource_id_setter_accepts_only_exact_id_overloads() {
        assert!(widget_resource_id_setter(
            "android/widget/TextView",
            "setText",
            "(I)V"
        ));
        assert!(widget_resource_id_setter(
            "android/widget/EditText",
            "setText",
            "(I)V"
        ));
        for (class, name, signature) in [
            (
                "android/widget/TextView",
                "setText",
                "(Ljava/lang/CharSequence;)V",
            ),
            ("android/widget/EditText", "setText", "(I)Z"),
            ("android/widget/Button", "setText", "(I)V"),
            ("android/widget/EditText", "append", "(I)V"),
        ] {
            assert!(
                !widget_resource_id_setter(class, name, signature),
                "{class} {name}{signature}"
            );
        }
    }

    fn archive_entry(name: &str) -> ArchiveEntry {
        ArchiveEntry {
            name: name.to_owned(),
            method: 0,
            offset: 0,
            packed: 0,
            plain: 0,
            crc: 0,
        }
    }

    #[test]
    fn managed_auto_discovery_requires_bounded_canonical_arm64_libraries() {
        let none = [
            archive_entry("lib/armeabi-v7a/libfoo.so"),
            archive_entry("lib/x86_64/libbar.so"),
            archive_entry("classes.dex"),
        ];
        assert!(discover_managed_libraries(&none).is_err());
        let one = [
            archive_entry("lib/armeabi-v7a/libother.so"),
            archive_entry("lib/arm64-v8a/libchosen.so"),
        ];
        assert_eq!(
            discover_managed_libraries(&one).unwrap(),
            vec!["lib/arm64-v8a/libchosen.so".to_owned()]
        );
        let two = [
            archive_entry("lib/arm64-v8a/libtwo.so"),
            archive_entry("lib/arm64-v8a/libone.so"),
        ];
        assert_eq!(
            discover_managed_libraries(&two).unwrap(),
            vec![
                "lib/arm64-v8a/libtwo.so".to_owned(),
                "lib/arm64-v8a/libone.so".to_owned()
            ]
        );
        let mut many = (0..OWNED_STATIC_JINT_MAX_LIBRARIES)
            .map(|i| archive_entry(&format!("lib/arm64-v8a/libtest{i}.so")))
            .collect::<Vec<_>>();
        assert_eq!(
            discover_managed_libraries(&many).unwrap().len(),
            OWNED_STATIC_JINT_MAX_LIBRARIES
        );
        many.push(archive_entry("lib/arm64-v8a/libextra.so"));
        assert!(discover_managed_libraries(&many).is_err());
        let case_alias = [
            archive_entry("lib/arm64-v8a/libone.so"),
            archive_entry("lib/arm64-v8a/libOne.so"),
        ];
        assert!(discover_managed_libraries(&case_alias).is_err());
        let nested = [archive_entry("lib/arm64-v8a/nested/libone.so")];
        assert!(discover_managed_libraries(&nested).is_err());
        let wrong_case = [archive_entry("lib/ARM64-v8a/libone.so")];
        assert!(discover_managed_libraries(&wrong_case).is_err());
        let noncanonical = [archive_entry("lib/arm64-v8a/libone.SO")];
        assert!(discover_managed_libraries(&noncanonical).is_err());
    }

    #[test]
    fn mixed_library_request_is_exact_case_rooted_and_single() {
        for bad in ["", ".", "..", "a/b", "a\\b", "a:b"] {
            assert!(managed_library_member(bad).is_none(), "{bad}");
        }
        let target = managed_library_member("arithmetic").unwrap();
        assert_eq!(target, "lib/arm64-v8a/libarithmetic.so");
        let exact = [archive_entry(&target)];
        assert!(select_managed_library(&exact, &target).is_ok());
        let wrong = [archive_entry("lib/arm64-v8a/libother.so")];
        assert!(select_managed_library(&wrong, &target).is_err());
        let wrong_case = [archive_entry("lib/arm64-v8a/libArithmetic.so")];
        assert!(select_managed_library(&wrong_case, &target).is_err());
        let alias = [
            archive_entry(&target),
            archive_entry("lib/arm64-v8a/libArithmetic.so"),
        ];
        assert!(select_managed_library(&alias, &target).is_err());
        let duplicate = [archive_entry(&target), archive_entry(&target)];
        assert!(select_managed_library(&duplicate, &target).is_err());
        let wrong_root = [archive_entry("assets/lib/arm64-v8a/libarithmetic.so")];
        assert!(select_managed_library(&wrong_root, &target).is_err());
    }
}
