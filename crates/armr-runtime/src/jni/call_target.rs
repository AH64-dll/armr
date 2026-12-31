//! Shared native instance-call reference and class validation.
use super::{
    handles::{Entry, Handles, GLOBAL_CLASS, GLOBAL_OBJECT, LOCAL_CLASS, LOCAL_OBJECT},
    hierarchy,
    locals::Locals,
    payload::{Payload, Store},
    reference,
};
pub(super) fn canonical(value: &str) -> String {
    reference::normalize(value).replace('.', "/")
}
pub(super) fn owned_entry<'a>(
    handles: &'a Handles<Payload>,
    locals: &Locals,
    thread: u64,
    handle: u64,
    class: bool,
) -> Option<&'a Entry<Payload>> {
    if thread == 0 || handle == 0 {
        return None;
    }
    let (local, global) = if class {
        (LOCAL_CLASS, GLOBAL_CLASS)
    } else {
        (LOCAL_OBJECT, GLOBAL_OBJECT)
    };
    handles.get(global, handle).or_else(|| {
        (locals.owner(handle) == thread)
            .then(|| handles.get(local, handle))
            .flatten()
    })
}
pub(super) fn type_of<'a>(
    store: &'a Store,
    locals: &Locals,
    thread: u64,
    handle: u64,
    class: bool,
) -> Option<&'a str> {
    let entry = owned_entry(&store.handles, locals, thread, handle, class)?;
    if entry.backend != 0 {
        return None;
    }
    if class {
        Some("java/lang/Class")
    } else {
        std::str::from_utf8(&entry.payload.name).ok()
    }
}
pub(super) fn assignable(source: &str, target: &str) -> bool {
    reference::matches(source, target)
        || hierarchy::assignable(&canonical(source), &canonical(target)) == Some(true)
}
