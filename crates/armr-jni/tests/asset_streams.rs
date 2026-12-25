use armr_jni::{
    array::Element,
    vm::{AssetError, AssetOp, AssetSession, Ref, RefKind, ThreadKey, Vm, MAX_ASSET_STREAMS},
};
use std::sync::Arc;
#[test]
fn shared_cursor_and_generation_close() {
    let mut vm = Vm::new();
    for cls in ["java/io/InputStream", "java/lang/Object", "[B"] {
        vm.register_class(cls).unwrap()
    }
    let t = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    let c = (t, e);
    let owner = AssetSession::default();
    let other = AssetSession::default();
    let data: Arc<[u8]> = [0, 255, 42, 7].into();
    let s = vm.new_asset_stream(c, &owner, data.clone()).unwrap();
    assert_eq!(Arc::strong_count(&data), 2);
    let g = vm.new_global(t, e, s).unwrap();
    vm.delete(t, e, s, RefKind::Local).unwrap();
    let cls = vm.find_class(t, e, "java/io/InputStream").unwrap();
    let a = vm.new_object_array(t, e, 1, cls, g).unwrap();
    let r = vm.get_object_element(t, e, a, 0).unwrap();
    assert!(vm.same(t, e, r, g).unwrap());
    assert_eq!(
        vm.asset_stream(c, &other, r, AssetOp::Read),
        Err(AssetError::Ownership)
    );
    assert_eq!(vm.asset_stream(c, &owner, g, AssetOp::Read), Ok(0));
    assert_eq!(vm.asset_stream(c, &owner, r, AssetOp::Read), Ok(255));
    let b = vm.new_array(t, e, Element::Byte, 3).unwrap();
    let op = |offset, count| AssetOp::ReadArray {
        target: b,
        region: Some((offset, count)),
    };
    assert_eq!(
        vm.asset_stream(c, &owner, g, op(2, 2)),
        Err(AssetError::Bounds)
    );
    assert_eq!(
        vm.array_copy(t, e, b, Element::Byte, 3).unwrap().1,
        [0, 0, 0]
    );
    assert_eq!(vm.asset_stream(c, &owner, g, AssetOp::Available), Ok(2));
    assert_eq!(vm.asset_stream(c, &owner, g, AssetOp::Skip(-1)), Ok(0));
    assert_eq!(vm.asset_stream(c, &owner, g, op(1, 2)), Ok(2));
    assert_eq!(
        vm.array_copy(t, e, b, Element::Byte, 3).unwrap().1,
        [0, 42, 7]
    );
    assert_eq!(vm.asset_stream(c, &owner, r, op(0, 0)), Ok(0));
    assert_eq!(vm.asset_stream(c, &owner, r, op(0, 3)), Ok(-1));
    assert_eq!(vm.asset_stream(c, &owner, r, AssetOp::Close), Ok(0));
    assert_eq!(vm.asset_stream(c, &owner, g, AssetOp::Close), Ok(0));
    assert_eq!(Arc::strong_count(&data), 1);
    assert_eq!(
        vm.asset_stream(c, &owner, r, AssetOp::Read),
        Err(AssetError::Closed)
    );
    drop(owner);
    let next = AssetSession::default();
    assert_eq!(
        vm.asset_stream(c, &next, r, AssetOp::Read),
        Err(AssetError::Ownership)
    );
    vm.delete(t, e, g, RefKind::Global).unwrap();
    vm.detach(t, e).unwrap();
    assert_eq!((vm.live_asset_streams(), vm.reference_count()), (0, 0));
}
#[test]
fn retained_stream_slots_bound_even_retired_generation() {
    let mut vm = Vm::new();
    vm.register_class("java/io/InputStream").unwrap();
    let t = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    let c = (t, e);
    let owner = AssetSession::default();
    let data: Arc<[u8]> = [1].into();
    let cls = vm.find_class(t, e, "java/io/InputStream").unwrap();
    let a = vm
        .new_object_array(t, e, MAX_ASSET_STREAMS as i32, cls, Ref::NULL)
        .unwrap();
    for i in 0..MAX_ASSET_STREAMS {
        let r = vm.new_asset_stream(c, &owner, data.clone()).unwrap();
        vm.asset_stream(c, &owner, r, AssetOp::Close).unwrap();
        vm.set_object_element(t, e, a, i as i32, r).unwrap();
        vm.delete(t, e, r, RefKind::Local).unwrap()
    }
    assert_eq!(Arc::strong_count(&data), 1);
    drop(owner);
    let owner = AssetSession::default();
    assert_eq!(vm.live_asset_streams(), MAX_ASSET_STREAMS);
    assert_eq!(
        vm.new_asset_stream(c, &owner, data.clone()).unwrap(),
        Ref::NULL
    );
    assert_eq!(
        vm.exception(t, e).unwrap(),
        Some("java/lang/OutOfMemoryError")
    );
    vm.exception_clear(t, e).unwrap();
    vm.set_object_element(t, e, a, 0, Ref::NULL).unwrap();
    assert_eq!(vm.live_asset_streams(), MAX_ASSET_STREAMS - 1);
    assert_ne!(vm.new_asset_stream(c, &owner, data).unwrap(), Ref::NULL);
    vm.detach(t, e).unwrap();
    assert_eq!(vm.live_asset_streams(), 0)
}
