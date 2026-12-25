// Independent QA adapter: genuine paused guest register-frame service.
// This does not start the ARM64 JIT or pass guest pointers to host libm.
use armr_bionic::{imports::ImportBuilder, Services};
use armr_cpu::owned::Registers;
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;
use std::io::{self, BufRead};

const NAMES: &[&str] = &[
    "scalbln",
    "scalblnf",
    "scalbn",
    "scalbnf",
    "ldexp",
    "ldexpf",
    "frexp",
    "modf",
    "modff",
    "nearbyintf",
    "fmod",
    "fmodf",
    "difftime",
];
const IMPORT: u64 = 0x1000;
const TLS: u64 = 0x2000;
const OUT: u64 = 0x3000;

fn main() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    for n in NAMES {
        builder.register(n).unwrap();
    }
    let imports = builder.seal().unwrap();
    let mut map = AddressSpace::new(65536, 32);
    imports.map(&mut map).unwrap();
    map.map(TLS, 64, Permissions::RW, &[]).unwrap();
    map.map(OUT, 32, Permissions::RW, &[]).unwrap();
    let s = Services::new(SystemClocks);
    let tid = s.attach_serial(TLS, &mut map).unwrap();
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut it = line.split_whitespace();
        let name = it.next().unwrap();
        let parse = |s: &str| u64::from_str_radix(s, 16).unwrap();
        let a = parse(it.next().unwrap());
        let b = parse(it.next().unwrap());
        assert!(it.next().is_none());
        let slot = NAMES.iter().position(|n| *n == name).unwrap() as u32;
        let mut r = Registers::at(IMPORT + u64::from(slot) * 8 + 4, 0x4000);
        r.thread_pointer = TLS;
        r.x = std::array::from_fn(|i| 0xdec0_0010 + i as u64);
        r.v = std::array::from_fn(|i| [0x1234_0000 + i as u64, 0xfedc_0000 + i as u64]);
        r.v[0][0] = a;
        r.v[1][0] = b;
        r.fpsr = 0x10;
        match name {
            "frexp" | "modf" | "modff" => r.x[0] = OUT,
            "difftime" => {
                r.x[0] = a;
                r.x[1] = b;
            }
            "scalbln" | "scalblnf" | "scalbn" | "scalbnf" | "ldexp" | "ldexpf" => r.x[0] = b,
            _ => (),
        }
        let before_x = r.x;
        let before_v = r.v;
        let before_pc = r.pc;
        map.write(OUT, &[0xa5; 32]).unwrap();
        imports
            .dispatch_registers(slot + 1, &mut r, tid, &s, &mut map)
            .unwrap();
        assert_eq!(r.x, before_x);
        assert_eq!(r.v[1..], before_v[1..]);
        assert_eq!(r.v[0][1], 0);
        assert_eq!(r.pc, before_pc);
        assert_eq!(r.sp, 0x4000);
        assert_eq!(r.thread_pointer, TLS);
        assert_eq!(r.fpcr, 0);
        assert_eq!(r.fpsr, 0x10);
        let mut out = [0u8; 32];
        map.read(OUT, &mut out).unwrap();
        let width = match name {
            "frexp" | "modff" => 4,
            "modf" => 8,
            _ => 0,
        };
        assert!(out[width..].iter().all(|b| *b == 0xa5));
        let aux = u64::from_le_bytes(out[..8].try_into().unwrap());
        let mask = if width == 4 {
            0xffff_ffff
        } else if width == 8 {
            u64::MAX
        } else {
            0
        };
        println!("{:016x} {:016x}", r.v[0][0], aux & mask);
    }
}
