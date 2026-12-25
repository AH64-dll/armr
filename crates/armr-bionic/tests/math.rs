#![cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
use armr_bionic::{
    imports::{Error, ImportBuilder, Imports},
    DispatchError, Errno, Services,
};
use armr_cpu::owned::Registers;
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;

const IMPORT: u64 = 0x1000;
const TLS: u64 = 0x2000;
const OUT: u64 = 0x3000;
const NAMES: &[&str] = &[
    "pow",
    "sqrtf",
    "frexp",
    "scalbln",
    "scalblnf",
    "sincos",
    "modff",
    "difftime",
    "nearbyintf",
    "drand48",
    "fmod",
    "ldexp",
    "scalbn",
    "ldexpf",
    "scalbnf",
    "modf",
];
struct Case {
    imports: Imports,
    mem: AddressSpace,
    services: Services<SystemClocks>,
    tid: u32,
    regs: Registers,
}
impl Case {
    fn new() -> Self {
        let mut b = ImportBuilder::new(IMPORT).unwrap();
        for name in NAMES {
            b.register(name).unwrap();
        }
        let imports = b.seal().unwrap();
        let mut mem = AddressSpace::new(65536, 32);
        imports.map(&mut mem).unwrap();
        mem.map(TLS, 64, Permissions::RW, &[]).unwrap();
        mem.map(OUT, 64, Permissions::RW, &[0xa5; 64]).unwrap();
        let services = Services::new(SystemClocks);
        let tid = services.attach_serial(TLS, &mut mem).unwrap();
        let mut regs = Registers::default();
        regs.thread_pointer = TLS;
        regs.x[19] = 0xbbbb;
        regs.sp = 0x4000;
        regs.v[8] = [77, 99];
        regs.fpsr = 0x10;
        Self {
            imports,
            mem,
            services,
            tid,
            regs,
        }
    }
    fn call(&mut self, name: &str) -> Result<(), Error> {
        let slot = NAMES.iter().position(|n| *n == name).unwrap() as u32;
        self.regs.pc = IMPORT + u64::from(slot) * 8 + 4;
        self.imports.dispatch_registers(
            slot + 1,
            &mut self.regs,
            self.tid,
            &self.services,
            &mut self.mem,
        )
    }
    fn put(&mut self, a: f64, b: f64) {
        self.regs.v[0] = [a.to_bits(), u64::MAX];
        self.regs.v[1] = [b.to_bits(), 0]
    }
    fn result(&self) -> f64 {
        f64::from_bits(self.regs.v[0][0])
    }
    fn get(&self, a: u64) -> [u8; 8] {
        let mut b = [0; 8];
        self.mem.read(a, &mut b).unwrap();
        b
    }
}
#[test]
fn typed_results_and_checked_outputs() {
    let mut c = Case::new();
    c.put(2.0, 10.0);
    c.call("pow").unwrap();
    assert_eq!(c.result(), 1024.);
    c.regs.v[0] = [u64::from(9.0f32.to_bits()), 99];
    c.call("sqrtf").unwrap();
    assert_eq!(c.regs.v[0], [u64::from(3.0f32.to_bits()), 0]);
    c.regs.x[0] = OUT;
    c.put(-12.0, 0.);
    c.call("frexp").unwrap();
    assert_eq!(c.result(), -0.75);
    assert_eq!(c.get(OUT), [4, 0, 0, 0, 0xa5, 0xa5, 0xa5, 0xa5]);
    c.regs.x[1] = 0x9999;
    c.put(0.5, 0.);
    let before = c.get(OUT);
    let before_v = c.regs.v;
    assert_eq!(
        c.call("sincos"),
        Err(Error::Dispatch(DispatchError::GuestMemory(Errno::FAULT)))
    );
    assert_eq!(c.get(OUT), before);
    assert_eq!(c.regs.v, before_v);
    c.regs.x[1] = OUT + 8;
    c.call("sincos").unwrap();
    assert_eq!(f64::from_le_bytes(c.get(OUT)), 0.5f64.sin());
    assert_eq!(f64::from_le_bytes(c.get(OUT + 8)), 0.5f64.cos());
    c.regs.x[0] = i64::MAX as u64;
    c.regs.x[1] = (i64::MAX - 1) as u64;
    c.call("difftime").unwrap();
    assert_eq!(c.result(), 1.);
    assert_eq!(c.regs.x[19], 0xbbbb);
    assert_eq!(c.regs.sp, 0x4000);
    assert_eq!(c.regs.v[8], [77, 99]);
    assert_eq!(c.regs.fpsr, 0x10);
    c.regs.fpcr = 1 << 22;
    assert_eq!(
        c.call("pow"),
        Err(Error::Dispatch(DispatchError::UnsupportedFpMode))
    );
    c.regs.fpcr = 0;
    c.regs.thread_pointer = TLS + 8;
    assert_eq!(
        c.call("pow"),
        Err(Error::Dispatch(DispatchError::InvalidThreadStorage))
    );
    assert_eq!(
        c.imports
            .dispatch(1, IMPORT + 4, [0; 6], c.tid, &c.services, &mut c.mem),
        Err(Error::Dispatch(DispatchError::FrameRequired))
    );
}
#[test]
fn shared_frame_and_lcg() {
    let c = Case::new();
    let mut r = c.regs;
    let m = std::sync::Mutex::new(c.mem);
    c.services
        .invoke(c.tid, "srand48", [42, 0, 0, 0, 0, 0], &m)
        .unwrap();
    let i = NAMES.iter().position(|n| *n == "drand48").unwrap() as u32;
    r.pc = IMPORT + u64::from(i) * 8 + 4;
    c.imports
        .dispatch_registers_shared(i + 1, &mut r, c.tid, &c.services, &m)
        .unwrap();
    let state = (((42u64 << 16) | 0x330e).wrapping_mul(0x5deece66d) + 11) & 0xffff_ffff_ffff;
    assert_eq!(f64::from_bits(r.v[0][0]), state as f64 / 281474976710656.0);
    let expected = ((state.wrapping_mul(0x5deece66d) + 11) & 0xffff_ffff_ffff) >> 17;
    assert_eq!(
        c.services.invoke(c.tid, "lrand48", [0; 6], &m).unwrap(),
        expected
    );
}
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[test]
fn exact_scaling_matches_libc_for_extreme_long_and_subnormal_values() {
    #[link(name = "m")]
    extern "C" {
        fn scalbln(x: f64, n: i64) -> f64;
        fn scalblnf(x: f32, n: i64) -> f32;
        fn frexp(x: f64, e: *mut i32) -> f64;
    }
    let mut c = Case::new();
    let ns = [
        i64::MIN,
        -(1i64 << 32),
        -4096,
        -1075,
        -1074,
        -1022,
        -151,
        -149,
        -127,
        -2,
        -1,
        0,
        1,
        2,
        127,
        128,
        149,
        1023,
        1024,
        4096,
        1i64 << 32,
        i64::MAX,
    ];
    for v in [
        0.,
        -0.,
        1.,
        -1.,
        1.5,
        -3.,
        f64::from_bits(1),
        f64::from_bits(3),
        f64::MIN_POSITIVE,
        f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ] {
        for n in ns {
            c.put(v, 0.);
            c.regs.x[0] = n as u64;
            c.call("scalbln").unwrap();
            let a = c.result();
            let b = unsafe { scalbln(v, n) };
            assert!(
                a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()),
                "{v:?} {n}: {a:?} != {b:?}"
            );
        }
        c.put(v, 0.);
        c.regs.x[0] = OUT;
        c.call("frexp").unwrap();
        let mut exp = 0;
        let b = unsafe { frexp(v, &mut exp) };
        let a = c.result();
        assert!(a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()));
        assert_eq!(i32::from_le_bytes(c.get(OUT)[..4].try_into().unwrap()), exp);
    }
    for v in [
        0f32,
        -0.,
        1.,
        -1.,
        1.5,
        -3.,
        f32::from_bits(1),
        f32::from_bits(3),
        f32::MIN_POSITIVE,
        f32::MAX,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ] {
        for n in ns {
            c.regs.v[0] = [u64::from(v.to_bits()), 0];
            c.regs.x[0] = n as u64;
            c.call("scalblnf").unwrap();
            let a = f32::from_bits(c.regs.v[0][0] as u32);
            let b = unsafe { scalblnf(v, n) };
            assert!(
                a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()),
                "{v:?} {n}: {a:?} != {b:?}"
            );
        }
    }
}
