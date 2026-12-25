use armr_jni::{
    array::Element,
    text::JavaString,
    vm::{Error, Ref, RefKind, ThreadKey, Vm, MAX_RETAINED_TEXT_BYTES},
};
#[test]
fn identity_aliases_across_guest_threads_and_primitive_arrays() {
    let mut vm = Vm::new();
    for c in [
        "java/lang/Object",
        "java/lang/String",
        "java/lang/Class",
        "[B",
        "[I",
    ] {
        vm.register_class(c).unwrap();
    }
    let t = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    let t2 = ThreadKey(2);
    let e2 = vm.attach(t2).unwrap();
    let c = vm.find_class(t, e, "java/lang/String").unwrap();
    let value = vm
        .new_string(t, e, JavaString::from_units(&[51]).unwrap())
        .unwrap();
    let a = vm.new_object_array(t, e, 2, c, value).unwrap();
    let g = vm.new_global(t, e, a).unwrap();
    vm.delete(t, e, value, RefKind::Local).unwrap();
    assert_eq!(vm.get_object_element(t2, e2, a, 0), Err(Error::WrongThread));
    let x = vm.get_object_element(t2, e2, g, 0).unwrap();
    assert_eq!(vm.string(t2, e2, x).unwrap().units(), [51]);
    assert_eq!(
        vm.set_object_element(t, e, g, 1, x),
        Err(Error::WrongThread)
    );
    vm.set_object_element(t2, e2, g, 1, Ref::NULL).unwrap();
    assert_eq!(vm.get_object_element(t, e, g, 1).unwrap(), Ref::NULL);
    let oc = vm.find_class(t, e, "[Ljava/lang/Object;").unwrap();
    assert!(vm.instance_of(t, e, g, oc).unwrap());
    let objects = vm.find_class(t, e, "java/lang/Object").unwrap();
    let b = vm.new_object_array(t, e, 1, objects, Ref::NULL).unwrap();
    assert_eq!(
        vm.set_object_element(t, e, b, 0, b),
        Err(Error::UnsupportedReferenceGraph)
    );
    assert_eq!(
        vm.new_object_array(t, e, 1, oc, Ref::NULL),
        Err(Error::UnsupportedReferenceGraph)
    );
    let ic = vm.find_class(t, e, "[I").unwrap();
    let i = vm.new_array(t, e, Element::Int, 2).unwrap();
    let grid = vm.new_object_array(t, e, 1, ic, i).unwrap();
    assert_eq!(vm.object_type(t, e, grid).unwrap(), "[[I");
    let alias = vm.get_object_element(t, e, grid, 0).unwrap();
    assert!(vm.same(t, e, i, alias).unwrap());
    vm.delete(t, e, g, RefKind::Global).unwrap();
    vm.detach(t, e).unwrap();
    vm.detach(t2, e2).unwrap();
    assert_eq!(
        (
            vm.live_object_slots(),
            vm.reference_count(),
            vm.retained_text_bytes()
        ),
        (0, 0, 0)
    );
}
#[test]
fn aggregate_bounds_and_typed_exceptions() {
    let mut vm = Vm::new();
    vm.register_class("java/lang/String").unwrap();
    let t = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    let c = vm.find_class(t, e, "java/lang/String").unwrap();
    let mut arrays = Vec::new();
    for _ in 0..4 {
        arrays.push(vm.new_object_array(t, e, 65536, c, Ref::NULL).unwrap());
    }
    assert_eq!(vm.live_object_slots(), 262144);
    assert_eq!(
        vm.new_object_array(t, e, 1, c, Ref::NULL).unwrap(),
        Ref::NULL
    );
    assert_eq!(
        vm.exception(t, e).unwrap(),
        Some("java/lang/OutOfMemoryError")
    );
    vm.exception_clear(t, e).unwrap();
    vm.delete(t, e, arrays.pop().unwrap(), RefKind::Local)
        .unwrap();
    let a = vm.new_object_array(t, e, 1, c, Ref::NULL).unwrap();
    vm.set_object_element(t, e, a, 0, c).unwrap();
    assert_eq!(
        vm.exception(t, e).unwrap(),
        Some("java/lang/ArrayStoreException")
    );
    vm.exception_clear(t, e).unwrap();
    assert_eq!(vm.get_object_element(t, e, a, 0).unwrap(), Ref::NULL);
    assert_eq!(vm.get_object_element(t, e, a, -1).unwrap(), Ref::NULL);
    assert_eq!(
        vm.exception(t, e).unwrap(),
        Some("java/lang/ArrayIndexOutOfBoundsException")
    );
    vm.exception_clear(t, e).unwrap();
    assert_eq!(
        vm.new_object_array(t, e, -1, c, Ref::NULL).unwrap(),
        Ref::NULL
    );
    assert_eq!(
        vm.exception(t, e).unwrap(),
        Some("java/lang/NegativeArraySizeException")
    );
    vm.exception_clear(t, e).unwrap();
    vm.detach(t, e).unwrap();
    assert_eq!(vm.live_object_slots(), 0);
}
#[test]
fn actual_retained_utf16_budget_across_strings_and_pending_throwable() {
    let mut vm = Vm::new();
    for c in [
        "java/lang/String",
        "java/lang/Object",
        "java/lang/IllegalStateException",
    ] {
        vm.register_class(c).unwrap();
    }
    let t = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    let c = vm.find_class(t, e, "java/lang/Object").unwrap();
    let array = vm.new_object_array(t, e, 1024, c, Ref::NULL).unwrap();
    let txt = JavaString::from_units(&[0x61; 4096]).unwrap();
    for i in 0..1024 {
        let item = vm.new_string(t, e, txt.clone()).unwrap();
        assert_ne!(item, Ref::NULL);
        vm.set_object_element(t, e, array, i, item).unwrap();
        vm.delete(t, e, item, RefKind::Local).unwrap();
    }
    assert_eq!(vm.retained_text_bytes(), MAX_RETAINED_TEXT_BYTES);
    let r = vm.get_object_element(t, e, array, 0).unwrap();
    assert_eq!(vm.retained_text_bytes(), MAX_RETAINED_TEXT_BYTES);
    assert_eq!(vm.new_string(t, e, txt.clone()).unwrap(), Ref::NULL);
    assert_eq!(
        vm.exception(t, e).unwrap(),
        Some("java/lang/OutOfMemoryError")
    );
    vm.exception_clear(t, e).unwrap();
    let err = vm
        .find_class(t, e, "java/lang/IllegalStateException")
        .unwrap();
    assert_eq!(
        vm.throw_class(t, e, err, Some(txt.clone())),
        Err(Error::Capacity)
    );
    assert_eq!(
        vm.exception(t, e).unwrap(),
        Some("java/lang/OutOfMemoryError")
    );
    vm.exception_clear(t, e).unwrap();
    vm.set_object_element(t, e, array, 0, Ref::NULL).unwrap();
    assert_eq!(vm.retained_text_bytes(), MAX_RETAINED_TEXT_BYTES);
    vm.delete(t, e, r, RefKind::Local).unwrap();
    vm.throw_class(t, e, err, Some(txt)).unwrap();
    assert_eq!(vm.retained_text_bytes(), MAX_RETAINED_TEXT_BYTES);
    vm.exception_clear(t, e).unwrap();
    assert_eq!(vm.retained_text_bytes(), MAX_RETAINED_TEXT_BYTES - 8192);
    vm.detach(t, e).unwrap();
    assert_eq!(vm.retained_text_bytes(), 0);
}
