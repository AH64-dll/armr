use armr_bionic::{DispatchError, Services};
use armr_memory::{heap::GuestHeap, AddressSpace, Permissions};
use armr_platform::SystemClocks;
#[test]
fn assets_require_explicit_manager_and_scoped_data_and_live_readonly_buffers() {
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(65536, 64);
    m.map(0x1000, 256, Permissions::RW, &[]).unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    s.install_heap(GuestHeap::new(0x8000, 4096).unwrap())
        .unwrap();
    s.bind_asset(b"icons/sample", b"sprite".to_vec()).unwrap();
    assert!(s.bind_asset(b"../etc/passwd", vec![]).is_err());
    let manager = s.asset_manager().unwrap();
    m.write(0x1040, b"icons/sample\0").unwrap();
    let call = |n, a, m: &mut AddressSpace| s.invoke_serial(t, n, a, m);
    let args = |a, b, c| [a, b, c, 0, 0, 0];
    assert_eq!(
        call("AAssetManager_open", args(manager + 8, 0x1040, 1), &mut m),
        Err(DispatchError::InvalidAsset)
    );
    let h = call("AAssetManager_open", args(manager, 0x1040, 1), &mut m).unwrap();
    assert_ne!(h, 0);
    let h2 = call("AAssetManager_open", args(manager, 0x1040, 1), &mut m).unwrap();
    assert_ne!(h, h2);
    assert_eq!(call("AAsset_getLength64", args(h, 0, 0), &mut m), Ok(6));
    assert_eq!(call("AAsset_getLength", args(h2, 0, 0), &mut m), Ok(6));
    assert_eq!(call("AAsset_read", args(h, 0x1060, 3), &mut m), Ok(3));
    let mut b = [0; 3];
    m.read(0x1060, &mut b).unwrap();
    assert_eq!(&b, b"spr");
    assert_eq!(
        call("AAsset_getRemainingLength64", args(h, 0, 0), &mut m),
        Ok(3)
    );
    assert_eq!(
        call("AAsset_getRemainingLength64", args(h2, 0, 0), &mut m),
        Ok(6)
    );
    assert_eq!(
        call("AAsset_getRemainingLength", args(h, 0, 0), &mut m),
        Ok(3)
    );
    assert_eq!(
        call("AAsset_getRemainingLength", args(h2, 0, 0), &mut m),
        Ok(6)
    );
    assert_eq!(call("AAsset_read", args(h, 0, 3), &mut m), Ok(u64::MAX));
    assert_eq!(
        call("AAsset_getRemainingLength64", args(h, 0, 0), &mut m),
        Ok(3)
    );
    assert_eq!(call("AAsset_seek64", args(h, u64::MAX, 2), &mut m), Ok(5));
    assert_eq!(call("AAsset_seek", args(h2, 2, 0), &mut m), Ok(2));
    assert_eq!(
        call("AAsset_getRemainingLength", args(h2, 0, 0), &mut m),
        Ok(4)
    );
    assert_eq!(call("AAsset_seek", args(h2, 9, 0), &mut m), Ok(u64::MAX));
    assert_eq!(call("AAsset_seek", args(h2, 0, 3), &mut m), Ok(u64::MAX));
    assert_eq!(
        call("AAsset_getRemainingLength64", args(h2, 0, 0), &mut m),
        Ok(4)
    );
    assert_eq!(call("AAsset_seek64", args(h2, u64::MAX, 1), &mut m), Ok(1));
    assert_eq!(
        call("AAsset_getRemainingLength", args(h2, 0, 0), &mut m),
        Ok(5)
    );
    let p = call("AAsset_getBuffer", args(h, 0, 0), &mut m).unwrap();
    assert_ne!(p, 0);
    assert_eq!(call("AAsset_getBuffer", args(h, 0, 0), &mut m), Ok(p));
    let mut all = [0; 6];
    m.read(p, &mut all).unwrap();
    assert_eq!(&all, b"sprite");
    assert!(m.write(p, b"x").is_err());
    assert_eq!(call("AAsset_close", args(h, 0, 0), &mut m), Ok(0));
    assert!(m.read(p, &mut all).is_err());
    assert_eq!(
        call("AAsset_getLength64", args(h, 0, 0), &mut m),
        Err(DispatchError::InvalidAsset)
    );
    assert_eq!(
        call("AAsset_getLength", args(h, 0, 0), &mut m),
        Err(DispatchError::InvalidAsset)
    );
    assert_eq!(call("AAsset_close", args(h2, 0, 0), &mut m), Ok(0));
    m.write(0x1040, b"../outside\0").unwrap();
    assert_eq!(
        call("AAssetManager_open", args(manager, 0x1040, 1), &mut m),
        Ok(0)
    );
}

#[test]
fn host_java_view_is_the_exact_bound_arc_not_a_path_reader() {
    use std::sync::Arc;
    let s = armr_bionic::Services::new(armr_platform::SystemClocks);
    s.bind_asset(b"scene/test", vec![0, 1, 255]).unwrap();
    let a = s.read_bound_asset(b"scene/test").unwrap().unwrap();
    let b = s.read_bound_asset(b"scene/test").unwrap().unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(a.as_ref(), [0, 1, 255]);
    assert!(s.read_bound_asset(b"missing").unwrap().is_none());
    for p in [
        &b"../outside"[..],
        &b"/app/assets/scene/test"[..],
        &b"scene/test\0x"[..],
        &b"scene\\test"[..],
    ] {
        assert_eq!(s.read_bound_asset(p), Err(armr_bionic::Errno::ACCES))
    }
}
