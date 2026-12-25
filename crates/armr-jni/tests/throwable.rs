use armr_jni::{
    text::JavaString,
    vm::{Error, Ref, ThreadKey, Vm},
};
#[test]
fn typed_exception_identity_is_thread_local_and_retains_modified_utf8() {
    let mut vm = Vm::new();
    let a = ThreadKey(1);
    let b = ThreadKey(2);
    let e = vm.attach(a).unwrap();
    let eb = vm.attach(b).unwrap();
    for name in [
        "java/lang/String",
        "java/lang/Throwable",
        "java/lang/Error",
        "java/lang/IllegalStateException",
    ] {
        vm.register_class(name).unwrap();
    }
    let class = vm
        .find_class(a, e, "java/lang/IllegalStateException")
        .unwrap();
    let th = vm.find_class(a, e, "java/lang/Throwable").unwrap();
    let err = vm.find_class(a, e, "java/lang/Error").unwrap();
    let not = vm.find_class(a, e, "java/lang/String").unwrap();
    assert_eq!(vm.throw_class(a, e, not, None), Err(Error::WrongKind));
    let msg = JavaString::from_modified_utf8(b"a\xc0\x80z").unwrap();
    vm.throw_class(a, e, class, Some(msg)).unwrap();
    assert_eq!(vm.exception(b, eb).unwrap(), None);
    let first = vm.exception_occurred(a, e).unwrap();
    vm.exception_clear(a, e).unwrap();
    assert_eq!(
        vm.throwable_message(a, e, first).unwrap().unwrap().units(),
        &[97, 0, 122]
    );
    assert!(vm.instance_of(a, e, first, th).unwrap());
    assert!(!vm.instance_of(a, e, first, err).unwrap());
    assert!(vm.instance_of(a, e, Ref::NULL, err).unwrap());
    assert_eq!(vm.throw_object(a, e, not), Err(Error::WrongKind));
    vm.throw_object(a, e, first).unwrap();
    let again = vm.exception_occurred(a, e).unwrap();
    vm.exception_clear(a, e).unwrap();
    assert!(vm.same(a, e, first, again).unwrap());
    assert_eq!(vm.throw_object(b, eb, first), Err(Error::WrongThread));
    vm.throw_class(a, e, class, None).unwrap();
    let f = vm.exception_occurred(a, e).unwrap();
    vm.exception_clear(a, e).unwrap();
    assert!(vm.throwable_message(a, e, f).unwrap().is_none());
}
