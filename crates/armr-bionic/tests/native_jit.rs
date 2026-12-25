//! Original ELF and opcodes below call bionic from real ARM64 guest execution.
use armr_bionic::{fd::Access, imports::ImportBuilder, Services};
use armr_cpu::owned::{Exit, OwnedCpu, Registers};
use armr_elf::LoadPlan;
use armr_memory::Permissions;
use armr_platform::SystemClocks;
use std::fs::{self, OpenOptions};

const ELF_BASE: u64 = 0x1000_0000;
const IMPORT: u64 = 0x2000_0000;
const STACK: u64 = 0x7ff0_0000;
const THREAD: u64 = 0x3000_0000;
const STOP: u64 = 0x7fff_0000;
const DATA: u64 = ELF_BASE + 0x1100;
const NAMES: [&str; 4] = ["gettid", "clock_gettime", "read", "__errno"];
fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
fn put64(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_le_bytes());
}
fn fixture() -> Vec<u8> {
    let mut b = vec![0u8; 0x1200];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put16(&mut b, 16, 3);
    put16(&mut b, 18, 183);
    put32(&mut b, 20, 1);
    put64(&mut b, 24, 0x800);
    put64(&mut b, 32, 64);
    put16(&mut b, 52, 64);
    put16(&mut b, 54, 56);
    put16(&mut b, 56, 3);
    // Symbols are unresolved imports. GOT slots at 0x1000..0x101f.
    let mut strings = vec![0];
    for (i, name) in NAMES.iter().enumerate() {
        let s = 0x480 + 24 * (i + 1);
        put32(&mut b, s, strings.len() as u32);
        b[s + 4] = 0x12;
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
        put64(&mut b, 0x580 + 24 * i, 0x1000 + 8 * i as u64);
        put64(&mut b, 0x588 + 24 * i, (((i + 1) as u64) << 32) | 1026);
    }
    b[0x400..0x400 + strings.len()].copy_from_slice(&strings);
    put32(&mut b, 0x550, 1);
    put32(&mut b, 0x554, (NAMES.len() + 1) as u32);
    let dyns = [
        (5, 0x400),
        (10, strings.len() as u64),
        (6, 0x480),
        (11, 24),
        (4, 0x550),
        (23, 0x580),
        (2, (NAMES.len() * 24) as u64),
        (20, 7),
        (0, 0),
    ];
    for (i, (k, flags, off, file, mem)) in [
        (1, 5, 0, 0x1000, 0x1000),
        (1, 6, 0x1000, 0x200, 0x200),
        (2, 4, 0x200, dyns.len() as u64 * 16, dyns.len() as u64 * 16),
    ]
    .into_iter()
    .enumerate()
    {
        let h = 64 + i * 56;
        put32(&mut b, h, k);
        put32(&mut b, h + 4, flags);
        put64(&mut b, h + 8, off);
        put64(&mut b, h + 16, off);
        put64(&mut b, h + 32, file);
        put64(&mut b, h + 40, mem);
        put64(&mut b, h + 48, 8);
    }
    for (i, (k, v)) in dyns.into_iter().enumerate() {
        put64(&mut b, 0x200 + 16 * i, k);
        put64(&mut b, 0x208 + 16 * i, v);
    }
    // x19=GOT, x20=output, x21=owned FD, x22=return PC, provided as
    // fixture callee-saved registers. Each ldr x10,[x19,#slot]; blr x10 invokes
    // one relocated dynamic import and returns via the trampoline RET.
    let code = [
        0xf940026a, 0xd63f0140, 0xf9000280, // gettid; str x0,[x20]
        0xd2800020, 0x91002281, 0xf940066a, 0xd63f0140,
        0xf9000e80, // clock_gettime(CLOCK_MONOTONIC,x20+8); rc at +24
        0xaa1503e0, 0x91008281, 0xd2800082, 0xf9400a6a, 0xd63f0140,
        0xf9001680, // read(fd,x20+32,4), rc at +40
        0x92800000, 0x91008281, 0xd2800022, 0xf9400a6a, 0xd63f0140,
        0xf9001a80, // read(-1,...,1), rc at +48
        0xf9400e6a, 0xd63f0140, 0xb9400001,
        0xb9003a81, // __errno(); ldr w1,[x0]; str w1,[x20,#56]
        0xd61f02c0, // br x22 (terminal)
    ];
    for (i, w) in code.into_iter().enumerate() {
        put32(&mut b, 0x800 + i * 4, w);
    }
    b
}
struct Scratch(std::path::PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn word(cpu: &OwnedCpu, at: u64) -> u64 {
    let mut b = [0; 8];
    cpu.memory().read(at, &mut b).unwrap();
    u64::from_le_bytes(b)
}
#[test]
fn real_elf_calls_clock_tls_and_owned_fd_then_returns() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    for name in NAMES {
        builder.register(name).unwrap();
    }
    let imports = builder.seal().unwrap();
    let elf = fixture();
    let plan = LoadPlan::parse(&elf, ELF_BASE).unwrap();
    let relocated = plan
        .dynamic()
        .unwrap()
        .relocate(|symbol| imports.resolve(symbol))
        .unwrap();
    let mut mem = relocated.address_space(1024 * 1024, 16).unwrap();
    imports.map(&mut mem).unwrap();
    mem.map(STACK, 65536, Permissions::RW, &[]).unwrap();
    mem.map(THREAD, 64, Permissions::RW, &[]).unwrap();
    mem.map(STOP, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let s = Services::new(SystemClocks);
    let path =
        Scratch(std::env::temp_dir().join(format!("armr-guest-fd-fixture-{}", std::process::id())));
    let mut f = OpenOptions::new()
        .write(true)
        .read(true)
        .create_new(true)
        .open(&path.0)
        .unwrap();
    use std::io::Write;
    f.write_all(b"ARMR fixture").unwrap();
    let fd = s
        .fds
        .lock()
        .unwrap()
        .grant_regular(f, Access::Read, false)
        .unwrap();
    let tid = s.attach_serial(THREAD, &mut mem).unwrap();
    let mut cpu = OwnedCpu::new(mem).unwrap();
    let mut r = Registers::default();
    r.pc = plan.entry().unwrap();
    r.x[19] = ELF_BASE + 0x1000;
    r.x[20] = DATA;
    r.x[21] = fd as u64;
    r.x[22] = STOP;
    r.sp = STACK + 65536;
    r.thread_pointer = THREAD;
    let mut count = 0;
    for _ in 0..16 {
        match cpu.run(&mut r, 4096).unwrap().exit {
            Exit::Svc(0) => {
                assert_eq!(r.pc, STOP + 4);
                break;
            }
            Exit::Svc(imm) => {
                let args = r.x[..6].try_into().unwrap();
                r.x[0] = imports
                    .dispatch(imm, r.pc, args, tid, &s, cpu.memory_mut())
                    .unwrap();
                count += 1;
            }
            other => panic!("unexpected native exit {other:?}"),
        }
    }
    assert_eq!(count, 5);
    assert_eq!(r.pc, STOP + 4);
    assert_eq!(word(&cpu, DATA), u64::from(tid));
    assert!(word(&cpu, DATA + 16) < 1_000_000_000);
    assert_eq!(word(&cpu, DATA + 24), 0);
    let mut b = [0; 4];
    cpu.memory().read(DATA + 32, &mut b).unwrap();
    assert_eq!(&b, b"ARMR");
    assert_eq!(word(&cpu, DATA + 40), 4);
    assert_eq!(word(&cpu, DATA + 48), u64::MAX);
    assert_eq!(word(&cpu, DATA + 56) & 0xffff_ffff, 9);
}
