use armr_jni::vm::{Error, Ref, ThreadKey, Vm};
#[test]
fn nested_guest_frames_do_not_escape_native_callback() {
    let mut vm = Vm::new();
    let t = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    vm.register_class("X").unwrap();
    vm.begin_native(t, e).unwrap();
    assert_eq!(vm.pop_frame(t, e, Ref::NULL), Err(Error::NoFrame));
    assert_eq!(vm.begin_native(t, e), Err(Error::NoFrame));
    let l = vm.find_class(t, e, "X").unwrap();
    let g = vm.new_global(t, e, l).unwrap();
    vm.push_frame(t, e, 4).unwrap();
    vm.new_local(t, e, g).unwrap();
    vm.throw_new(t, e, "TestException").unwrap();
    vm.end_native(t, e).unwrap();
    assert_eq!(vm.reference_count(), 1);
    assert!(vm.exception(t, e).unwrap().is_some());
    vm.exception_clear(t, e).unwrap();
    assert_eq!(vm.class_name(t, e, g), Ok("X"));
    assert_eq!(vm.class_name(t, e, l), Err(Error::InvalidRef));
}
