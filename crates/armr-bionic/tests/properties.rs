use armr_bionic::{DispatchError, Errno, Services};
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;

#[test]
fn property_values_are_actual_runtime_identity_not_device_or_security_claims() {
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(512, 5);
    m.map(0x1000, 64, Permissions::RW, &[]).unwrap();
    m.map(0x2000, 128, Permissions::RW, &[]).unwrap();
    m.map(0x3000, 92, Permissions::RW, &[0x77; 92]).unwrap();
    m.map(0x4000, 4, Permissions::RW, &[0x66; 4]).unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    for (name, value) in [
        (b"ro.product.cpu.abi\0".as_slice(), b"arm64-v8a".as_slice()),
        (b"ro.product.cpu.abilist\0", b"arm64-v8a"),
        (b"ro.product.cpu.abilist64\0", b"arm64-v8a"),
        (b"ro.product.brand\0", b"ARMR"),
        (b"ro.product.device\0", b"ARMR"),
        (b"ro.product.manufacturer\0", b"ARMR"),
        (b"ro.product.model\0", b"ARMR"),
        (b"ro.build.version.sdk\0", b""),
        (b"ro.build.version.release\0", b""),
        (b"ro.build.version.codename\0", b""),
        (b"ro.debuggable\0", b""),
        (b"ro.secure\0", b""),
        (b"ro.build.fingerprint\0", b""),
        (b"ro.boot.verifiedbootstate\0", b""),
        (b"ro.com.google.gmsversion\0", b""),
        (b"PATH\0", b""),
    ] {
        m.write(0x2000, name).unwrap();
        m.write(0x3000, &[0x77; 92]).unwrap();
        assert_eq!(
            s.invoke_serial(
                t,
                "__system_property_get",
                [0x2000, 0x3000, 0, 0, 0, 0],
                &mut m
            ),
            Ok(value.len() as u64)
        );
        let mut output = [0; 92];
        m.read(0x3000, &mut output).unwrap();
        assert_eq!(&output[..value.len()], value);
        assert_eq!(output[value.len()], 0);
        assert_eq!(output[value.len() + 1], 0x77);
    }
    m.write(0x2000, b"ro.product.brand\0").unwrap();
    assert_eq!(
        s.invoke_serial(
            t,
            "__system_property_get",
            [0x2000, 0x4000, 0, 0, 0, 0],
            &mut m
        ),
        Err(DispatchError::GuestMemory(Errno::FAULT))
    );
    let mut preserved = [0; 4];
    m.read(0x4000, &mut preserved).unwrap();
    assert_eq!(preserved, [0x66; 4]);
    m.write(0x2000, &[b'x'; 128]).unwrap();
    assert_eq!(
        s.invoke_serial(
            t,
            "__system_property_get",
            [0x2000, 0x3000, 0, 0, 0, 0],
            &mut m
        ),
        Err(DispatchError::StringScanLimit)
    );
    assert_eq!(
        s.invoke_serial(
            t,
            "__system_property_get",
            [u64::MAX, 0x3000, 0, 0, 0, 0],
            &mut m
        ),
        Err(DispatchError::GuestMemory(Errno::FAULT))
    );
    assert_eq!(
        s.invoke_serial(t, "__system_property_get", [0, 0x3000, 0, 0, 0, 0], &mut m),
        Err(DispatchError::GuestMemory(Errno::FAULT))
    );
}
