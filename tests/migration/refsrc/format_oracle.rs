// Independent inert AAPCS64 snprintf/vsnprintf frame adapter.
// Inputs are deterministic test vectors; no guest code or native variadic calls.
use armr_bionic::{imports::ImportBuilder, Services};
use armr_cpu::owned::Registers;
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;
use std::io::{self, BufRead};

const I: u64 = 0x1000;
const TLS: u64 = 0x2000;
const FMT: u64 = 0x3000;
const OUT: u64 = 0x5000;
const STACK: u64 = 0x6000;
const GR: u64 = 0x6800;
const VR: u64 = 0x6900;
const VA: u64 = 0x6a00;
const STR: u64 = 0x7000;
const NAMES: &[&str] = &["snprintf", "vsnprintf"];

fn decode(x: &str) -> Vec<u8> {
    assert_eq!(x.len() % 2, 0);
    x.as_bytes()
        .chunks_exact(2)
        .map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 16).unwrap())
        .collect()
}
fn encode(x: &[u8]) -> String {
    x.iter().map(|b| format!("{b:02x}")).collect()
}
fn va_bytes(stack: u64, gr: i32, vr: i32) -> Vec<u8> {
    let mut b = vec![];
    for x in [stack, GR, VR] {
        b.extend(x.to_le_bytes());
    }
    b.extend(gr.to_le_bytes());
    b.extend(vr.to_le_bytes());
    b
}
fn main() {
    let mut builder = ImportBuilder::new(I).unwrap();
    for n in NAMES {
        builder.register(n).unwrap();
    }
    let imports = builder.seal().unwrap();
    let mut mem = AddressSpace::new(65536, 32);
    imports.map(&mut mem).unwrap();
    for (addr, len) in [
        (TLS, 64),
        (FMT, 4096),
        (OUT, 1024),
        (STACK, 4096),
        (STR, 4096),
    ] {
        mem.map(addr, len, Permissions::RW, &[]).unwrap();
    }
    let s = Services::new(SystemClocks);
    let tid = s.attach_serial(TLS, &mut mem).unwrap();
    for row in io::stdin().lock().lines() {
        let row = row.unwrap();
        let mut it = row.split_whitespace();
        let mode = it.next().unwrap();
        let size = it.next().unwrap().parse::<u64>().unwrap();
        let mut fmt = decode(it.next().unwrap());
        fmt.push(0);
        mem.write(FMT, &fmt).unwrap();
        mem.write(OUT, &[0xa5; 1024]).unwrap();
        let list = mode == "list";
        let mut r = Registers::at(I + if list { 12 } else { 4 }, STACK);
        r.thread_pointer = TLS;
        r.x[0] = if size == 0 { 0 } else { OUT };
        r.x[1] = size;
        r.x[2] = FMT;
        if list {
            r.x[3] = VA;
        }
        r.x[19] = 0xdecaf;
        r.v[18] = [0x1234, 0x5678];
        r.fpsr = 0x10;
        let mut gr = 0usize;
        let mut vr = 0usize;
        let mut stack = STACK;
        let mut strp = STR;
        mem.write(VA, &va_bytes(STACK, -40, -128)).unwrap();
        for token in it {
            let (kind, raw) = token.split_once(':').unwrap();
            let fp = kind == "d";
            let v = if kind == "s" {
                let mut data = decode(raw);
                data.push(0);
                let p = strp;
                strp += data.len() as u64;
                assert!(strp < STR + 4096);
                mem.write(p, &data).unwrap();
                p
            } else {
                u64::from_str_radix(raw, 16).unwrap()
            };
            if fp && vr < 8 {
                if list {
                    mem.write(VR - 128 + (vr as u64) * 16, &v.to_le_bytes())
                        .unwrap();
                } else {
                    r.v[vr][0] = v;
                }
                vr += 1;
            } else if !fp && gr < 5 {
                if list {
                    mem.write(GR - 40 + (gr as u64) * 8, &v.to_le_bytes())
                        .unwrap();
                } else {
                    r.x[3 + gr] = v;
                }
                gr += 1;
            } else {
                assert!(stack + 8 < GR - 64);
                mem.write(stack, &v.to_le_bytes()).unwrap();
                stack += 8;
            }
        }
        let before_x = r.x;
        let before_v = r.v;
        let before_pc = r.pc;
        let result =
            imports.dispatch_registers(if list { 2 } else { 1 }, &mut r, tid, &s, &mut mem);
        let mut out = [0u8; 1024];
        mem.read(OUT, &mut out).unwrap();
        let mut va = [0u8; 32];
        mem.read(VA, &mut va).unwrap();
        assert_eq!(r.x[1..], before_x[1..]);
        assert_eq!(r.v, before_v);
        assert_eq!(r.pc, before_pc);
        assert_eq!(r.sp, STACK);
        assert_eq!(r.thread_pointer, TLS);
        assert_eq!(r.fpsr, 0x10);
        match result {
            Ok(()) => {
                let n = if size == 0 {
                    0
                } else {
                    (r.x[0] + 1).min(size) as usize
                };
                assert!(
                    out[n..].iter().all(|&b| b == 0xa5),
                    "overwrite beyond termination"
                );
                if list {
                    assert_eq!(
                        va.as_slice(),
                        va_bytes(stack, -40 + gr as i32 * 8, -128 + vr as i32 * 16)
                    );
                } else {
                    assert_eq!(va.as_slice(), va_bytes(STACK, -40, -128));
                }
                println!("ok {} {}", r.x[0], encode(&out[..n]));
            }
            Err(e) => {
                assert_eq!(r.x, before_x);
                assert!(out.iter().all(|&b| b == 0xa5));
                assert_eq!(va.as_slice(), va_bytes(STACK, -40, -128));
                println!("error {e:?}");
            }
        }
    }
}
