#![cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
use armr_bionic::{
    imports::{Error, ImportBuilder, Imports},
    DispatchError, Services,
};
use armr_cpu::owned::Registers;
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;
const I: u64 = 0x1000;
const TLS: u64 = 0x2000;
const TEXT: u64 = 0x3000;
const OUT: u64 = 0x5000;
const STACK: u64 = 0x6000;
const NAMES: &[&str] = &[
    "snprintf",
    "sprintf",
    "vsnprintf",
    "vsprintf",
    "__vsnprintf_chk",
    "__vsprintf_chk",
];
struct Case {
    imports: Imports,
    mem: AddressSpace,
    s: Services<SystemClocks>,
    tid: u32,
    r: Registers,
}
impl Case {
    fn new() -> Self {
        let mut builder = ImportBuilder::new(I).unwrap();
        for n in NAMES {
            builder.register(n).unwrap();
        }
        let imports = builder.seal().unwrap();
        let mut mem = AddressSpace::new(65536, 16);
        imports.map(&mut mem).unwrap();
        mem.map(TLS, 64, Permissions::RW, &[]).unwrap();
        mem.map(TEXT, 4096, Permissions::RW, &[]).unwrap();
        mem.map(OUT, 256, Permissions::RW, &[0xaa; 256]).unwrap();
        mem.map(STACK, 4096, Permissions::RW, &[]).unwrap();
        let s = Services::new(SystemClocks);
        let tid = s.attach_serial(TLS, &mut mem).unwrap();
        let mut r = Registers::default();
        r.thread_pointer = TLS;
        r.sp = STACK;
        r.x[0] = OUT;
        r.x[1] = 256;
        r.x[2] = TEXT;
        Self {
            imports,
            mem,
            s,
            tid,
            r,
        }
    }
    fn call(&mut self, name: &str) -> Result<(), Error> {
        let i = NAMES.iter().position(|n| *n == name).unwrap() as u32;
        self.r.pc = I + u64::from(i) * 8 + 4;
        self.imports
            .dispatch_registers(i + 1, &mut self.r, self.tid, &self.s, &mut self.mem)
    }
    fn setfmt(&mut self, b: &[u8]) {
        assert_eq!(b.last(), Some(&0));
        self.mem.write(TEXT, b).unwrap();
    }
    fn out(&self, n: usize) -> Vec<u8> {
        let mut b = vec![0; n];
        self.mem.read(OUT, &mut b).unwrap();
        b
    }
    fn direct(&mut self) {
        self.r.x[0] = OUT;
        self.r.x[1] = 256;
        self.r.x[2] = TEXT;
    }
}
#[test]
fn direct_integer_float_string_stack_and_truncation() {
    let mut c = Case::new();
    c.setfmt(b"%+08d|%#x|%.3s|%04.2f|%lld|%u|%c|%%\0");
    // Last integer argument spills to a genuine guest stack slot while FP
    // arguments use independent vector lanes. Precision bounds the raw string.
    c.mem.write(TEXT + 128, b"abcdef").unwrap();
    c.r.x[3] = (-42i32) as u64;
    c.r.x[4] = 42;
    c.r.x[5] = TEXT + 128;
    c.r.x[6] = (-123i64) as u64;
    c.r.x[7] = 88;
    c.mem.write(STACK, &u64::from(b'C').to_le_bytes()).unwrap();
    c.r.v[0] = [1.5f64.to_bits(), 0];
    c.call("snprintf").unwrap();
    let expected = b"-0000042|0x2a|abc|1.50|-123|88|C|%\0";
    assert_eq!(c.r.x[0], (expected.len() - 1) as u64);
    assert_eq!(c.out(expected.len()), expected);
    assert_eq!(c.out(expected.len() + 1)[expected.len()], 0xaa);
    c.direct();
    c.r.x[1] = 5;
    c.call("snprintf").unwrap();
    assert_eq!(c.r.x[0], (expected.len() - 1) as u64);
    assert_eq!(&c.out(5), b"-000\0");
    c.direct();
    c.r.x[0] = 0;
    c.r.x[1] = 0;
    c.call("snprintf").unwrap();
    assert_eq!(c.r.x[0], (expected.len() - 1) as u64);
    assert_eq!(
        c.imports
            .dispatch(1, I + 4, [0; 6], c.tid, &c.s, &mut c.mem),
        Err(Error::Dispatch(DispatchError::FrameRequired))
    );
}
fn va_bytes(stack: u64, gr_top: u64, vr_top: u64, gr: i32, vr: i32) -> [u8; 32] {
    let mut b = [0; 32];
    b[..8].copy_from_slice(&stack.to_le_bytes());
    b[8..16].copy_from_slice(&gr_top.to_le_bytes());
    b[16..24].copy_from_slice(&vr_top.to_le_bytes());
    b[24..28].copy_from_slice(&gr.to_le_bytes());
    b[28..].copy_from_slice(&vr.to_le_bytes());
    b
}
#[test]
fn va_list_register_save_and_stack_atomic_success_or_refusal() {
    let mut c = Case::new();
    c.setfmt(b"%d|%.1f|%llu\0");
    let va = STACK + 0x100;
    let gr = STACK + 0x200;
    let vr = STACK + 0x300;
    let spill = STACK + 0x380;
    let orig = va_bytes(spill, gr, vr, -8, -16);
    c.mem.write(va, &orig).unwrap();
    c.mem.write(gr - 8, &(-5i64).to_le_bytes()).unwrap();
    c.mem.write(vr - 16, &2.5f64.to_le_bytes()).unwrap();
    c.mem
        .write(spill, &1234567890123456789u64.to_le_bytes())
        .unwrap();
    c.r.x[3] = va;
    c.call("vsnprintf").unwrap();
    let expected = b"-5|2.5|1234567890123456789\0";
    assert_eq!(c.out(expected.len()), expected);
    let mut got = [0; 32];
    c.mem.read(va, &mut got).unwrap();
    assert_eq!(got, va_bytes(spill + 8, gr, vr, 0, 0));
    c.mem.write(va, &orig).unwrap();
    c.direct();
    c.r.x[0] = 0x77777;
    assert!(c.call("vsnprintf").is_err());
    c.mem.read(va, &mut got).unwrap();
    assert_eq!(got, orig);
    c.direct();
    c.r.x[0] = va;
    assert_eq!(
        c.call("vsnprintf"),
        Err(Error::Dispatch(DispatchError::FormatUnsupported))
    );
    c.mem.read(va, &mut got).unwrap();
    assert_eq!(got, orig);
    c.direct();
    c.r.x[3] = 4;
    c.r.x[4] = TEXT;
    c.r.x[5] = va;
    assert_eq!(
        c.call("__vsnprintf_chk"),
        Err(Error::Dispatch(DispatchError::Fortify))
    );
    c.mem.read(va, &mut got).unwrap();
    assert_eq!(got, orig);
    c.direct();
    c.r.x[2] = 4;
    c.r.x[3] = TEXT;
    c.r.x[4] = va;
    assert_eq!(
        c.call("__vsprintf_chk"),
        Err(Error::Dispatch(DispatchError::Fortify))
    );
    c.mem.read(va, &mut got).unwrap();
    assert_eq!(got, orig);
    c.mem.write(va, &va_bytes(spill, gr, vr, -9, -16)).unwrap();
    c.direct();
    c.r.x[3] = va;
    assert_eq!(
        c.call("vsnprintf"),
        Err(Error::Dispatch(DispatchError::FormatUnsupported))
    );
}
#[test]
fn malformed_formats_never_mutate_output_or_registers_and_shared_raw_bytes() {
    let mut c = Case::new();
    for fmt in [
        b"%n\0".as_slice(),
        b"%m\0",
        b"%a\0",
        b"%Lf\0",
        b"%2$d\0",
        b"%ls\0",
        b"%\0",
    ] {
        c.setfmt(fmt);
        c.direct();
        let b = c.out(256);
        assert_eq!(
            c.call("snprintf"),
            Err(Error::Dispatch(DispatchError::FormatUnsupported))
        );
        assert_eq!(c.out(256), b);
        assert_eq!(c.r.x[0], OUT);
    }
    c.setfmt(b"%5000d\0");
    assert_eq!(
        c.call("snprintf"),
        Err(Error::Dispatch(DispatchError::FormatLimit))
    );
    c.setfmt(b"%.1f\0");
    c.r.fpcr = 1 << 22;
    assert_eq!(
        c.call("snprintf"),
        Err(Error::Dispatch(DispatchError::UnsupportedFpMode))
    );
    c.r.fpcr = 0;
    // Only two readable non-NUL bytes remain at the very end of a mapping.
    c.mem.write(TEXT + 4094, &[0x80, 0xff]).unwrap();
    c.setfmt(b"%*.*s|%hhd|%hd\0");
    c.direct();
    c.r.x[3] = (-4i32) as u64;
    c.r.x[4] = 2;
    c.r.x[5] = TEXT + 4094;
    c.r.x[6] = 255;
    c.r.x[7] = 65535;
    let m = std::sync::Mutex::new(c.mem);
    c.r.pc = I + 4;
    c.imports
        .dispatch_registers_shared(1, &mut c.r, c.tid, &c.s, &m)
        .unwrap();
    let expected = [
        0x80, 0xff, b' ', b' ', b'|', b'-', b'1', b'|', b'-', b'1', 0,
    ];
    let mut actual = [0; 11];
    m.lock().unwrap().read(OUT, &mut actual).unwrap();
    assert_eq!(actual, expected);
}
#[cfg(target_os = "linux")]
#[test]
fn supported_float_formats_match_fixed_libc_oracle() {
    use std::ffi::{c_char, c_int};
    extern "C" {
        fn snprintf(dst: *mut c_char, size: usize, fmt: *const c_char, ...) -> c_int;
    }
    let mut c = Case::new();
    // All host format strings are fixed, authored literals. Guest bytes never
    // become host printf control strings; actual guest service uses Rust only.
    for fmt in [
        b"%+010.3f\0".as_slice(),
        b"%#.0f\0",
        b"%.6e\0",
        b"%#.4G\0",
        b"%.1g\0",
        b"% 12.5g\0",
    ] {
        c.setfmt(fmt);
        for x in [
            0.,
            -0.,
            1.25,
            -13.5,
            1e-7,
            1e-4,
            1e-5,
            0.99995,
            9.9995,
            9999.5,
            1e26,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            f64::MAX,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            // Fixed format can exceed 256 output bytes; snprintf truncates.
            let mut b = [0u8; 256];
            let n = unsafe { snprintf(b.as_mut_ptr().cast(), b.len(), fmt.as_ptr().cast(), x) };
            assert!(n >= 0);
            c.direct();
            c.r.v[0] = [x.to_bits(), 0];
            c.call("snprintf").unwrap();
            // glibc drops requested alternate significant zeroes specifically
            // when rounding 9999.5 crosses its %G exponent style boundary.
            // Our defined representation retains all four significant digits;
            // this host-specific difference is not hidden as parity.
            if fmt == b"%#.4G\0" && x == 9999.5 {
                assert_eq!(c.r.x[0], 9);
                assert_eq!(c.out(10), b"1.000E+04\0");
                assert!(n == 6 || n == 9);
                continue;
            }
            assert_eq!(c.r.x[0], n as u64, "{fmt:?} {x:?}");
            let count = (n as usize + 1).min(256);
            assert_eq!(c.out(count), b[..count], "{fmt:?} {x:?}");
        }
    }
}
