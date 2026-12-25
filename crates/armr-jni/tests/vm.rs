use armr_jni::text::JavaString;
use armr_jni::vm::*;
#[test]
fn global_alias_survives_local_deletion_and_detach() {
    let mut vm = Vm::new();
    let t = ThreadKey(12);
    let u = ThreadKey(53);
    let e = vm.attach(t).unwrap();
    let f = vm.attach(u).unwrap();
    assert_eq!(vm.attach(t).unwrap(), e);
    assert_eq!(vm.get_env(t, JNI_VERSION), Ok(e));
    assert_eq!(vm.get_env(t, 0x10008), Err(Error::UnsupportedVersion));
    let a = vm
        .new_string(t, e, JavaString::from_units(&[0xd800, 0]).unwrap())
        .unwrap();
    let g = vm.new_global(t, e, a).unwrap();
    assert!(vm.same(t, e, a, g).unwrap());
    assert_eq!(vm.new_local(u, e, a), Err(Error::WrongEnvironment));
    assert_eq!(vm.new_local(u, f, a), Err(Error::WrongThread));
    assert_eq!(vm.delete(t, e, g, RefKind::Local), Err(Error::WrongKind));
    vm.detach(t, e).unwrap();
    assert_eq!(vm.get_env(t, JNI_VERSION), Err(Error::Detached));
    assert_eq!(vm.string(u, f, a), Err(Error::InvalidRef));
    assert_eq!(vm.string(u, f, g).unwrap().units(), &[0xd800, 0]);
    let new = vm.attach(t).unwrap();
    assert_ne!(new, e);
    assert_eq!(vm.exception(t, e), Err(Error::WrongEnvironment));
    vm.delete(u, f, g, RefKind::Global).unwrap();
    assert_eq!(vm.reference_count(), 0);
}
#[test]
fn frame_transfer_does_not_invalidate_identity() {
    let mut vm = Vm::new();
    let t = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    vm.register_class("example/Ok").unwrap();
    let a = vm.find_class(t, e, "example/Ok").unwrap();
    assert_eq!(vm.push_frame(t, e, -1), Err(Error::Capacity));
    vm.push_frame(t, e, 2).unwrap();
    let b = vm.find_class(t, e, "example/Ok").unwrap();
    let c = vm.new_local(t, e, b).unwrap();
    assert!(vm.same(t, e, a, c).unwrap());
    assert_eq!(
        vm.pop_frame(t, e, Ref::from_raw(u64::MAX)),
        Err(Error::InvalidRef)
    );
    let moved = vm.pop_frame(t, e, c).unwrap();
    assert_ne!(moved, c);
    assert_eq!(vm.same(t, e, b, moved), Err(Error::InvalidRef));
    assert!(vm.same(t, e, moved, a).unwrap());
    assert_eq!(vm.pop_frame(t, e, Ref::NULL), Err(Error::NoFrame));
}
#[test]
fn exceptions_are_pending_until_cleared_and_thread_scoped() {
    let mut vm = Vm::new();
    let t = ThreadKey(0);
    let u = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    let f = vm.attach(u).unwrap();
    assert_eq!(vm.find_class(t, e, "missing/Class").unwrap(), Ref::NULL);
    assert_eq!(
        vm.exception(t, e).unwrap(),
        Some("java/lang/NoClassDefFoundError")
    );
    assert_eq!(vm.exception(u, f).unwrap(), None);
    assert_eq!(vm.new_global(t, e, Ref::NULL), Err(Error::PendingException));
    let a = vm.exception_occurred(t, e).unwrap();
    let b = vm.exception_occurred(t, e).unwrap();
    assert_ne!(a, Ref::NULL);
    vm.exception_clear(t, e).unwrap();
    assert!(vm.same(t, e, a, b).unwrap());
    assert_eq!(vm.exception_occurred(t, e).unwrap(), Ref::NULL);
}
#[test]
fn cross_vm_handles_and_stale_refs_fail() {
    let mut first = Vm::new();
    let mut second = Vm::new();
    let t = ThreadKey(1);
    let a = first.attach(t).unwrap();
    let b = second.attach(t).unwrap();
    assert_ne!(a, b);
    let r = first.new_string(t, a, JavaString::default()).unwrap();
    assert_eq!(second.new_local(t, b, r), Err(Error::InvalidRef));
    assert!(first.same(t, a, Ref::NULL, Ref::NULL).unwrap());
    first.delete(t, a, r, RefKind::Local).unwrap();
    assert_eq!(
        first.delete(t, a, r, RefKind::Local),
        Err(Error::InvalidRef)
    );
}

#[test]
fn another_thread_cannot_consume_reserved_frame_capacity() {
    let mut vm = Vm::new();
    let t = ThreadKey(1);
    let u = ThreadKey(2);
    let e = vm.attach(t).unwrap();
    let f = vm.attach(u).unwrap();
    let src = vm.new_string(t, e, JavaString::default()).unwrap();
    let global = vm.new_global(t, e, src).unwrap();
    vm.push_frame(t, e, 65536 - 33).unwrap(); // two root frame guarantees and one global already accounted.
    assert_eq!(vm.new_global(u, f, global), Err(Error::Capacity));
    let alias = vm.new_local(t, e, src).unwrap();
    vm.delete(t, e, alias, RefKind::Local).unwrap();
    assert_eq!(vm.new_global(u, f, global), Err(Error::Capacity));
    assert!(vm.new_local(t, e, src).is_ok());
    vm.pop_frame(t, e, Ref::NULL).unwrap();
    assert!(vm.new_global(u, f, global).is_ok());
}
