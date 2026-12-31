//! Per-package DEX declaration proof for class tokens only. A class token is
//! not a live managed object, a running method, or permission/service proof.
use super::{call_target::canonical, hierarchy, payload::Store};
use crate::files::Files;
use armr_package::DexMetadata;
use std::collections::BTreeSet;

pub(crate) type DexCache = std::sync::OnceLock<std::result::Result<DexMetadata, &'static str>>;
fn metadata<'a>(store: &'a Store, files: Option<&Files>) -> Option<&'a DexMetadata> {
    if let Some(cached) = store.dex_metadata.get() {
        return cached.as_ref().ok();
    }
    let files = files?;
    let package = store.package.name()?;
    store
        .dex_metadata
        .get_or_init(|| {
            let parsed = files.package_dex_metadata(package)?;
            // Package bytes cannot redefine the framework's own proven metadata.
            // A declaration in a bootstrap namespace is not a valid native class
            // authority for this app. Refuse ambiguous tables rather than merge.
            if parsed.classes().any(|class| {
                class.name.starts_with("java/")
                    || class.name.starts_with("javax/")
                    || class.name.starts_with("dalvik/")
                    || hierarchy::parent(&class.name).is_some()
            }) {
                return Err("DEX declarations shadow bootstrap/framework types");
            }
            Ok(parsed)
        })
        .as_ref()
        .ok()
}
pub(crate) fn declaration<'a>(
    store: &'a Store,
    files: Option<&Files>,
    name: &str,
) -> Option<&'a armr_package::DexClass> {
    metadata(store, files)?.class(&canonical(name))
}
/// Verified class metadata and its actual configured package; registration
/// checks use this only for a declared native method, not managed execution.
pub(crate) fn registration_class<'a>(
    store: &'a Store,
    files: Option<&Files>,
    name: &str,
) -> Option<(&'a str, &'a armr_package::DexClass)> {
    Some((store.package.name()?, declaration(store, files, name)?))
}
pub(super) fn declared(store: &Store, files: Option<&Files>, name: &str) -> bool {
    declaration(store, files, name).is_some()
}
/// `Some(None)` is a proved interface/root, `None` means no parent proof.
pub(crate) fn parent<'a>(
    store: &'a Store,
    files: Option<&Files>,
    name: &str,
) -> Option<Option<&'a str>> {
    let ty = canonical(name);
    if let Some(parent) = hierarchy::parent(&ty) {
        return Some(parent);
    }
    let class = metadata(store, files)?.class(&ty)?;
    Some(if class.is_interface() {
        None
    } else {
        class.superclass.as_deref()
    })
}
/// Keep existing framework relations, and add positive paths from verified
/// class/interface declarations. Unresolved external paths are unknown; not
/// false, and not proof that a managed class is initialized or executable.
pub(crate) fn assignability(
    store: &Store,
    files: Option<&Files>,
    source: &str,
    target: &str,
) -> Option<bool> {
    let s = canonical(source);
    let t = canonical(target);
    let (mut source, mut target) = (s.as_str(), t.as_str());
    if let Some(result) = hierarchy::assignable(source, target) {
        return Some(result);
    }
    // Array covariance can recurse through a declared object element;
    // primitive-array equality/invariance remains with the framework helper.
    while source.starts_with('[') && target.starts_with('[') {
        source = super::reference::normalize(&source[1..]);
        target = super::reference::normalize(&target[1..]);
        if let Some(result) = hierarchy::assignable(source, target) {
            return Some(result);
        }
    }
    if source.starts_with('[') || target.starts_with('[') {
        return None;
    }
    let table = metadata(store, files)?;
    table.class(source)?;
    let mut pending = vec![source];
    let mut visited = BTreeSet::new();
    while let Some(ty) = pending.pop() {
        if !visited.insert(ty) {
            continue;
        }
        if hierarchy::assignable(ty, target) == Some(true) {
            return Some(true);
        }
        if let Some(class) = table.class(ty) {
            pending.extend(class.superclass.as_deref());
            pending.extend(class.interfaces.iter().map(String::as_str));
        }
    }
    None
}
