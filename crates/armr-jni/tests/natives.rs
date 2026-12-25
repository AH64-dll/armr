use armr_jni::{abi::ReadGuest, native::*, vm::*};
struct Fixture([u8; 256]);
impl ReadGuest for Fixture {
    fn read(&self, at: u64, bytes: &mut [u8]) -> bool {
        let Ok(at) = usize::try_from(at) else {
            return false;
        };
        let Some(end) = at.checked_add(bytes.len()) else {
            return false;
        };
        let Some(src) = self.0.get(at..end) else {
            return false;
        };
        bytes.copy_from_slice(src);
        true
    }
}
struct Code(u64);
impl CodeMap for Code {
    fn executable_identity(&self, pc: u64) -> Option<u64> {
        (0x4000..0x4100).contains(&pc).then_some(self.0)
    }
}
fn fixture() -> Fixture {
    let mut f = Fixture([0; 256]);
    f.0[100..104].copy_from_slice(b"run\0");
    f.0[108..113].copy_from_slice(b"(I)V\0");
    for n in [8, 32] {
        for (o, x) in [(0, 100u64), (8, 108), (16, 0x4000)] {
            f.0[n + o..n + o + 8].copy_from_slice(&x.to_le_bytes());
        }
    }
    f
}
#[test]
fn registering_replacing_and_unload_never_reuses_stale_native() {
    let mut vm = Vm::new();
    let t = ThreadKey(9);
    let e = vm.attach(t).unwrap();
    vm.register_class("app/A").unwrap();
    let class = vm.find_class(t, e, "app/A").unwrap();
    let mut reg = Natives::default();
    let mut f = fixture();
    let mut code = Code(32);
    reg.register(&vm, (t, e), class, (8, 1), &f, &code).unwrap();
    let old = reg.find("app/A", "run", "(I)V").unwrap();
    assert_eq!(reg.resolve(old, &code).unwrap().guest_pc, 0x4000);
    f.0[24..32].copy_from_slice(&0x4010u64.to_le_bytes());
    reg.register(&vm, (t, e), class, (8, 1), &f, &code).unwrap();
    let new = reg.find("app/A", "run", "(I)V").unwrap();
    assert_ne!(new, old);
    assert_eq!(reg.resolve(old, &code).unwrap_err(), BindError::Stale);
    code.0 += 1;
    assert_eq!(reg.resolve(new, &code).unwrap_err(), BindError::InvalidCode);
    reg.unregister(&vm, (t, e), class).unwrap();
    assert_eq!(reg.resolve(new, &code).unwrap_err(), BindError::Stale);
}
#[test]
fn malformed_batch_does_not_overwrite_prior_good_target() {
    let mut vm = Vm::new();
    let t = ThreadKey(1);
    let e = vm.attach(t).unwrap();
    vm.register_class("app/X").unwrap();
    let c = vm.find_class(t, e, "app/X").unwrap();
    let mut r = Natives::default();
    let mut f = fixture();
    let code = Code(7);
    r.register(&vm, (t, e), c, (8, 1), &f, &code).unwrap();
    let old = r.find("app/X", "run", "(I)V").unwrap();
    assert_eq!(
        r.register(&vm, (t, e), c, (8, 2), &f, &code),
        Err(BindError::Duplicate)
    );
    for pc in [0u64, 0x4003, 0x9000] {
        f.0[48..56].copy_from_slice(&pc.to_le_bytes());
        assert_eq!(
            r.register(&vm, (t, e), c, (8, 2), &f, &code),
            Err(BindError::InvalidCode)
        );
    }
    assert!(r
        .register(&vm, (t, e), c, (u64::MAX, 1), &f, &code)
        .is_err());
    assert_eq!(
        r.register(&vm, (t, e), c, (0, -1), &f, &code),
        Err(BindError::BadCount)
    );
    assert_eq!(r.resolve(old, &code).unwrap().guest_pc, 0x4000);
}
