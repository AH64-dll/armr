use armr_jni::{abi::ReadGuest, dispatch::WriteGuest, invocation::*, table::GuestTable, vm::*};
struct M([u8; 32]);
impl ReadGuest for M {
    fn read(&self, _: u64, _: &mut [u8]) -> bool {
        false
    }
}
impl WriteGuest for M {
    fn write(&mut self, a: u64, b: &[u8]) -> bool {
        let Ok(p) = usize::try_from(a) else {
            return false;
        };
        let Some(end) = p.checked_add(b.len()) else {
            return false;
        };
        let Some(out) = self.0.get_mut(p..end) else {
            return false;
        };
        out.copy_from_slice(b);
        true
    }
}
#[test]
fn get_env_zeros_output_on_detached_and_bad_version_but_not_a_bad_pointer() {
    let mut m = M([0xcc; 32]);
    let mut vm = Vm::new();
    let t = ThreadKey(4);
    let e = vm.attach(t).unwrap();
    let j = Invocation::new(0x20000, 0x22000).unwrap();
    let table = GuestTable::new(0x10000, 0x12000, t, e).unwrap();
    assert_eq!(
        j.call(&vm, t, Some(&table), 6, [8, JNI_VERSION as u64], &mut m),
        Ok(0)
    );
    assert_eq!(&m.0[8..16], &0x10000u64.to_le_bytes());
    assert_eq!(
        j.call(&vm, t, Some(&table), 6, [8, 0x10008], &mut m),
        Ok(u64::from((-3i32) as u32))
    );
    assert_eq!(&m.0[8..16], &[0; 8]);
    assert_eq!(
        j.call(&vm, t, Some(&table), 6, [0, JNI_VERSION as u64], &mut m),
        Err(InvokeError::BadOutput)
    );
    let bad = ThreadKey(8);
    let bad_env = vm.attach(bad).unwrap();
    let other = GuestTable::new(0x10000, 0x12000, bad, bad_env).unwrap();
    assert!(matches!(
        j.call(&vm, t, Some(&other), 6, [8, JNI_VERSION as u64], &mut m),
        Err(InvokeError::Table(_))
    ));
    vm.detach(t, e).unwrap();
    m.0[8..16].fill(0xcc);
    assert_eq!(
        j.call(&vm, t, None, 6, [8, JNI_VERSION as u64], &mut m),
        Ok(u64::from((-2i32) as u32))
    );
    assert_eq!(&m.0[8..16], &[0; 8]);
}
