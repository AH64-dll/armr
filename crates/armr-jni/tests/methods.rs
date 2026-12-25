use armr_jni::{
    abi::{Kind, RawArg, ReadGuest},
    methods::*,
    vm::*,
};
struct Mem([u8; 64]);
impl ReadGuest for Mem {
    fn read(&self, a: u64, b: &mut [u8]) -> bool {
        let Ok(p) = usize::try_from(a) else {
            return false;
        };
        let Some(end) = p.checked_add(b.len()) else {
            return false;
        };
        let Some(v) = self.0.get(p..end) else {
            return false;
        };
        b.copy_from_slice(v);
        true
    }
}
fn identity(vm: &mut Vm, caller: Caller, r: Ref, _: &[RawArg]) -> Result<RawArg, MethodError> {
    Ok(RawArg {
        kind: Kind::Object,
        bits: vm.new_local(caller.0, caller.1, r)?.raw(),
    })
}
fn apply(_: &mut Vm, _: Caller, _: Ref, args: &[RawArg]) -> Result<RawArg, MethodError> {
    Ok(RawArg {
        kind: Kind::Int,
        bits: ((args[0].bits as i32).wrapping_add(1) as u32).into(),
    })
}
fn raise(vm: &mut Vm, c: Caller, _: Ref, _: &[RawArg]) -> Result<RawArg, MethodError> {
    vm.throw_new(c.0, c.1, "example/ProcessingError")?;
    Ok(RawArg {
        kind: Kind::Int,
        bits: 123,
    })
}
#[test]
fn typed_instance_and_static_calls_keep_identity_after_class_local_deleted() {
    let mut v = Vm::new();
    let t = ThreadKey(1);
    let c = (t, v.attach(t).unwrap());
    v.register_class("x/T").unwrap();
    let mut m = Methods::default();
    m.define("x/T", "identity", "()Lx/T;", false, identity)
        .unwrap();
    m.define("x/T", "plus", "(I)I", true, apply).unwrap();
    let class = v.find_class(c.0, c.1, "x/T").unwrap();
    let g = v.new_global(c.0, c.1, class).unwrap();
    let obj = v.create_instance(c.0, c.1, "x/T").unwrap();
    let method = m
        .get_id(&mut v, c, class, "identity", "()Lx/T;", false)
        .unwrap();
    let plus = m.get_id(&mut v, c, class, "plus", "(I)I", true).unwrap();
    v.delete(c.0, c.1, class, RefKind::Local).unwrap();
    let mut mem = Mem([0; 64]);
    mem.0[8..12].copy_from_slice(&41i32.to_le_bytes());
    let r = m
        .call(
            &mut v,
            c,
            Call {
                receiver: obj,
                method_id: method,
                args_address: 0,
                slot: 36,
            },
            &mem,
        )
        .unwrap();
    assert!(v.same(c.0, c.1, obj, Ref::from_raw(r.bits)).unwrap());
    let val = m
        .call(
            &mut v,
            c,
            Call {
                receiver: g,
                method_id: plus,
                args_address: 8,
                slot: 131,
            },
            &mem,
        )
        .unwrap();
    assert_eq!(
        val,
        RawArg {
            kind: Kind::Int,
            bits: 42
        }
    );
    assert_eq!(
        m.call(
            &mut v,
            c,
            Call {
                receiver: obj,
                method_id: method,
                args_address: 8,
                slot: 63
            },
            &mem
        ),
        Err(MethodError::WrongCall)
    );
}
#[test]
fn lookup_exceptions_and_backend_exceptions_never_become_success_values() {
    let mut v = Vm::new();
    let t = ThreadKey(1);
    let c = (t, v.attach(t).unwrap());
    v.register_class("x/T").unwrap();
    let class = v.find_class(c.0, c.1, "x/T").unwrap();
    let mut m = Methods::default();
    m.define("x/T", "fail", "()I", true, raise).unwrap();
    assert_eq!(
        m.get_id(&mut v, c, class, "missing", "()I", true).unwrap(),
        0
    );
    assert_eq!(
        v.exception(c.0, c.1).unwrap(),
        Some("java/lang/NoSuchMethodError")
    );
    v.exception_clear(c.0, c.1).unwrap();
    let id = m.get_id(&mut v, c, class, "fail", "()I", true).unwrap();
    let r = m
        .call(
            &mut v,
            c,
            Call {
                receiver: class,
                method_id: id,
                args_address: 0,
                slot: 131,
            },
            &Mem([0; 64]),
        )
        .unwrap();
    assert_eq!(r.bits, 0);
    assert_eq!(
        v.exception(c.0, c.1).unwrap(),
        Some("example/ProcessingError")
    );
}
