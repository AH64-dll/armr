use armr_jni::{
    abi::ReadGuest,
    dispatch::{call, DispatchError as D},
    vm::*,
};
struct M(Vec<u8>);
impl ReadGuest for M {
    fn read(&self, a: u64, b: &mut [u8]) -> bool {
        let Ok(p) = usize::try_from(a) else {
            return false;
        };
        let Some(n) = p.checked_add(b.len()) else {
            return false;
        };
        let Some(x) = self.0.get(p..n) else {
            return false;
        };
        b.copy_from_slice(x);
        true
    }
}
#[test]
fn strings_refs_and_role_aware_error_results() {
    let m = M(vec![0, 0x3d, 0xd8, 0x42, 0xde, 0, 0x78, 0xc0, 0x80, 0]);
    let mut vm = Vm::new();
    let t = ThreadKey(98);
    let e = vm.attach(t).unwrap();
    let mut c = |slot, a, b| call(&mut vm, t, e, slot, [a, b, 0], &m);
    let string = c(163, 1, 2).unwrap();
    assert_eq!(c(164, string, 0), Ok(2));
    assert_eq!(c(168, string, 0), Ok(6));
    let g = c(21, string, 0).unwrap();
    c(23, string, 0).unwrap();
    assert_eq!(c(168, g, 0), Ok(6));
    let second = c(167, 6, 0).unwrap();
    assert_eq!(c(164, second, 0), Ok(2));
    assert_eq!(c(168, second, 0), Ok(3));
    assert_eq!(c(42, g, 0), Err(D::UnsupportedSlot(42)));
    assert_eq!(c(163, u64::MAX, 1), Err(D::BadAddress));
    assert_eq!(c(163, 0, u32::MAX.into()), Err(D::InvalidLength));
}
#[test]
fn lookup_fails_as_exception_not_fabricated_class() {
    let m = M(b"!x/Thing\0no/Such\0".to_vec());
    let mut vm = Vm::new();
    let t = ThreadKey(8);
    let e = vm.attach(t).unwrap();
    vm.register_class("x/Thing").unwrap();
    let mut c = |slot, a| call(&mut vm, t, e, slot, [a, 0, 0], &m);
    assert_ne!(c(6, 1).unwrap(), 0);
    assert_eq!(c(6, 9), Ok(0));
    assert_eq!(c(228, 0), Ok(1));
    assert_ne!(c(15, 0).unwrap(), 0);
    c(17, 0).unwrap();
    assert_eq!(c(228, 0), Ok(0));
    assert_eq!(c(6, u64::MAX), Err(D::BadAddress));
}

impl armr_jni::dispatch::WriteGuest for M {
    fn write(&mut self, addr: u64, bytes: &[u8]) -> bool {
        let Ok(p) = usize::try_from(addr) else {
            return false;
        };
        let Some(end) = p.checked_add(bytes.len()) else {
            return false;
        };
        let Some(out) = self.0.get_mut(p..end) else {
            return false;
        };
        out.copy_from_slice(bytes);
        true
    }
}
#[test]
fn primitive_arrays_use_guest_width_checked_regions_and_identity() {
    use armr_jni::dispatch::array_region;
    let mut m = M(vec![0; 56]);
    let mut vm = Vm::new();
    let t = ThreadKey(4);
    let e = vm.attach(t).unwrap();
    for (new, get, set, width) in [(176, 200, 208, 1), (179, 203, 211, 4), (180, 204, 212, 8)] {
        let a = call(&mut vm, t, e, new, [2, 0, 0], &m).unwrap();
        assert_eq!(vm.live_array_bytes(), 2 * width);
        assert_eq!(call(&mut vm, t, e, 171, [a, 0, 0], &m).unwrap(), 2);
        let g = call(&mut vm, t, e, 21, [a, 0, 0], &m).unwrap();
        m.0[8..8 + width].fill(0x8b);
        array_region(&vm, t, e, set, [g, 1, 1, 8], &mut m).unwrap();
        array_region(&vm, t, e, get, [a, 0, 2, 24], &mut m).unwrap();
        assert_eq!(&m.0[24..24 + width], vec![0; width]);
        assert_eq!(&m.0[24 + width..24 + 2 * width], vec![0x8b; width]);
        assert_eq!(
            array_region(&vm, t, e, set, [a, 2, 1, 8], &mut m),
            Err(D::Vm(Error::InvalidRange))
        );
        assert!(array_region(&vm, t, e, set, [a, 2, 0, 0], &mut m).is_ok());
        assert_eq!(
            array_region(&vm, t, e, get, [a, 0, 1, u64::MAX], &mut m),
            Err(D::BadAddress)
        );
        assert_eq!(
            array_region(&vm, t, e, set, [a, 1, 1, 59], &mut m),
            Err(D::BadAddress)
        ); // no mutation
        call(&mut vm, t, e, 23, [a, 0, 0], &m).unwrap();
        assert_eq!(vm.live_array_bytes(), 2 * width);
        call(&mut vm, t, e, 22, [g, 0, 0], &m).unwrap();
        assert_eq!(vm.live_array_bytes(), 0);
    }
}
#[test]
fn arrays_refuse_bad_types_sizes_and_stale_envs() {
    use armr_jni::dispatch::array_region;
    let mut m = M(vec![0; 8]);
    let mut vm = Vm::new();
    let t = ThreadKey(3);
    let e = vm.attach(t).unwrap();
    assert_eq!(
        call(&mut vm, t, e, 176, [0xffff_ffff, 0, 0], &m),
        Err(D::Vm(Error::InvalidRange))
    );
    assert_eq!(
        call(&mut vm, t, e, 180, [0x7fff_ffff, 0, 0], &m),
        Err(D::Vm(Error::Capacity))
    );
    let a = call(&mut vm, t, e, 176, [3, 0, 0], &m).unwrap();
    assert_eq!(
        array_region(&vm, t, e, 211, [a, 0, 0, 0], &mut m),
        Err(D::Vm(Error::WrongKind))
    );
    vm.detach(t, e).unwrap();
    assert_eq!(vm.live_array_bytes(), 0);
    assert_eq!(
        array_region(&vm, t, e, 200, [a, 0, 0, 0], &mut m),
        Err(D::Vm(Error::Detached))
    );
}

#[test]
fn arrays_accept_only_supported_real_class_tokens_and_release_alias_during_exception() {
    use armr_jni::{array::Element, vm::*};
    let mut vm = Vm::new();
    let t = ThreadKey(10);
    let e = vm.attach(t).unwrap();
    vm.register_class("[I").unwrap();
    assert!(vm.register_class("[Z").is_err());
    assert!(vm.create_instance(t, e, "[I").is_err());
    let a = vm.new_array(t, e, Element::Int, 2).unwrap();
    let other = vm.new_array(t, e, Element::Int, 2).unwrap();
    let alias = vm.new_local(t, e, a).unwrap();
    assert!(vm.array_copy(t, e, a, Element::Int, 7).is_err());
    let (lease, bytes) = vm.array_copy(t, e, a, Element::Int, 8).unwrap();
    assert_eq!(bytes, [0; 8]);
    vm.throw_new(t, e, "java/lang/IllegalStateException")
        .unwrap();
    assert!(lease.validate(&vm, t, e, other, Element::Int).is_err());
    assert!(lease.validate(&vm, t, e, alias, Element::Byte).is_err());
    lease
        .copy_back(&vm, (t, e), alias, Element::Int, &[1; 8])
        .unwrap();
    assert!(vm.array_copy(t, e, a, Element::Int, 8).is_err());
    vm.exception_clear(t, e).unwrap();
    assert_eq!(vm.array_copy(t, e, a, Element::Int, 8).unwrap().1, [1; 8]);
}
