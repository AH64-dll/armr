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
    fixture_with(&NAMES, &code)
}
fn fixture_with(names: &[&str], code: &[u32]) -> Vec<u8> {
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
    for (i, name) in names.iter().enumerate() {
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
    put32(&mut b, 0x554, (names.len() + 1) as u32);
    let dyns = [
        (5, 0x400),
        (10, strings.len() as u64),
        (6, 0x480),
        (11, 24),
        (4, 0x550),
        (23, 0x580),
        (2, (names.len() * 24) as u64),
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
    for (i, &w) in code.iter().enumerate() {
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

#[test]
fn native_elf_calls_real_mkdir_opendir_readdir_and_closedir() {
    use armr_memory::heap::GuestHeap;
    struct ScratchDir(std::path::PathBuf);
    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root =
        ScratchDir(std::env::temp_dir().join(format!("armr-native-dir-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
    let mut opt = OpenOptions::new();
    opt.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opt.custom_flags(0x02000000 | 0x00200000);
    }
    let dir = opt.open(&root.0).unwrap();
    let names = ["mkdir", "opendir", "readdir", "closedir"];
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    for name in names {
        builder.register(name).unwrap();
    }
    let imports = builder.seal().unwrap();
    let code = [
        // mkdir(x20+128,0755), opendir(x20+160)
        0x91020280, 0xd2803da1, 0xf940026a, 0xd63f0140, 0xf9000280, 0x91028280, 0xf940066a,
        0xd63f0140, 0xaa0003f7, 0xf9000680,
        // Consume two dot entries, then read actual created directory entry.
        0xaa1703e0, 0xf9400a6a, 0xd63f0140, 0xaa1703e0, 0xf9400a6a, 0xd63f0140, 0xaa1703e0,
        0xf9400a6a, 0xd63f0140, 0xf9000a80,
        // Native guest reads dirent64 reclen/kind/name bytes before close.
        0xb9401001, 0xb9001a81, 0xb9401401, 0xb9001e81,
        // EOF, close, return terminal.
        0xaa1703e0, 0xf9400a6a, 0xd63f0140, 0xf9001280, 0xaa1703e0, 0xf9400e6a, 0xd63f0140,
        0xf9001680, 0xd61f02c0,
    ];
    let elf = fixture_with(&names, &code);
    let plan = LoadPlan::parse(&elf, ELF_BASE).unwrap();
    let relocated = plan
        .dynamic()
        .unwrap()
        .relocate(|symbol| imports.resolve(symbol))
        .unwrap();
    let mut mem = relocated.address_space(1024 * 1024, 32).unwrap();
    imports.map(&mut mem).unwrap();
    mem.map(STACK, 65536, Permissions::RW, &[]).unwrap();
    mem.map(THREAD, 64, Permissions::RW, &[]).unwrap();
    mem.map(STOP, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    mem.write(DATA + 128, b"/data/cache\0").unwrap();
    mem.write(DATA + 160, b"/data\0").unwrap();
    let s = Services::new(SystemClocks);
    s.grants.lock().unwrap().mount(b"/data", dir, true).unwrap();
    s.install_heap(GuestHeap::new(0x5000_0000, 8192).unwrap())
        .unwrap();
    let tid = s.attach_serial(THREAD, &mut mem).unwrap();
    let mut cpu = OwnedCpu::new(mem).unwrap();
    let mut r = Registers::default();
    r.pc = plan.entry().unwrap();
    r.x[19] = ELF_BASE + 0x1000;
    r.x[20] = DATA;
    r.x[22] = STOP;
    r.sp = STACK + 65536;
    r.thread_pointer = THREAD;
    let mut count = 0;
    let mut done = false;
    for _ in 0..16 {
        match cpu.run(&mut r, 4096).unwrap().exit {
            Exit::Svc(0) => {
                assert_eq!(r.pc, STOP + 4);
                done = true;
                break;
            }
            Exit::Svc(imm) => {
                r.x[0] = imports
                    .dispatch(
                        imm,
                        r.pc,
                        r.x[..6].try_into().unwrap(),
                        tid,
                        &s,
                        cpu.memory_mut(),
                    )
                    .unwrap();
                count += 1;
            }
            other => panic!("unexpected native exit {other:?}"),
        }
    }
    assert!(done);
    assert_eq!(count, 7);
    assert!(root.0.join("cache").is_dir());
    assert_eq!(word(&cpu, DATA), 0);
    assert_ne!(word(&cpu, DATA + 8), 0);
    assert_ne!(word(&cpu, DATA + 16), 0);
    let mut dirent = [0; 8];
    cpu.memory().read(DATA + 24, &mut dirent).unwrap();
    assert_eq!(u16::from_le_bytes(dirent[..2].try_into().unwrap()), 280);
    assert_eq!(dirent[2], 4);
    assert_eq!(&dirent[3..8], b"cache");
    assert_eq!(word(&cpu, DATA + 32), 0);
    assert_eq!(word(&cpu, DATA + 40), 0);
    assert!(cpu
        .memory()
        .read(word(&cpu, DATA + 16), &mut [0; 1])
        .is_err());
}

#[test]
fn native_elf_calls_typed_pow_sqrtf_and_frexp() {
    let names = ["pow", "sqrtf", "frexp"];
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    for name in names {
        builder.register(name).unwrap();
    }
    let imports = builder.seal().unwrap();
    // Original AArch64 instructions use actual low FP lanes, preserve x19+,
    // persist double/float results, and invoke frexp with a guest pointer.
    let code = [
        0xf940026a, 0xd63f0140, 0xfd000280, // pow(d0,d1); str d0,[x20]
        0x1e204140, // fmov s0,s10, fixture f32 input
        0xf940066a, 0xd63f0140, 0xbd000a80, // sqrtf; str s0,[x20,#8]
        0x1e604160, // fmov d0,d11
        0x91006280, 0xf9400a6a, 0xd63f0140, 0xfd000a80, // frexp(d0,x20+24); str d0,[x20,#16]
        0xd61f02c0,
    ];
    let elf = fixture_with(&names, &code);
    let plan = LoadPlan::parse(&elf, ELF_BASE).unwrap();
    let relocated = plan
        .dynamic()
        .unwrap()
        .relocate(|s| imports.resolve(s))
        .unwrap();
    let mut mem = relocated.address_space(1024 * 1024, 16).unwrap();
    imports.map(&mut mem).unwrap();
    mem.map(STACK, 65536, Permissions::RW, &[]).unwrap();
    mem.map(THREAD, 64, Permissions::RW, &[]).unwrap();
    mem.map(STOP, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let s = Services::new(SystemClocks);
    let tid = s.attach_serial(THREAD, &mut mem).unwrap();
    let mut cpu = OwnedCpu::new(mem).unwrap();
    let mut r = Registers::at(plan.entry().unwrap(), STACK + 65536);
    r.x[19] = ELF_BASE + 0x1000;
    r.x[20] = DATA;
    r.x[22] = STOP;
    r.thread_pointer = THREAD;
    r.v[0] = [2f64.to_bits(), 0];
    r.v[1] = [10f64.to_bits(), 0];
    r.v[10] = [u64::from(9f32.to_bits()), 0];
    r.v[11] = [(-12f64).to_bits(), 0];
    let mut count = 0;
    for _ in 0..10 {
        match cpu.run(&mut r, 4096).unwrap().exit {
            Exit::Svc(0) => break,
            Exit::Svc(imm) => {
                imports
                    .dispatch_registers(imm, &mut r, tid, &s, cpu.memory_mut())
                    .unwrap();
                count += 1;
            }
            other => panic!("unexpected exit {other:?}"),
        }
    }
    assert_eq!(count, 3);
    assert_eq!(r.pc, STOP + 4);
    assert_eq!(r.sp, STACK + 65536);
    assert_eq!(r.x[19], ELF_BASE + 0x1000);
    assert_eq!(word(&cpu, DATA), 1024f64.to_bits());
    assert_eq!(
        word(&cpu, DATA + 8) & 0xffff_ffff,
        u64::from(3f32.to_bits())
    );
    assert_eq!(word(&cpu, DATA + 16), (-0.75f64).to_bits());
    assert_eq!(word(&cpu, DATA + 24) & 0xffff_ffff, 4);
}

#[test]
fn native_elf_formats_mixed_register_and_stack_arguments() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    builder.register("snprintf").unwrap();
    let imports = builder.seal().unwrap();
    // Original guest code executes the relocated import and stores its real
    // return count, while the fixture gives it a valid AAPCS64 frame.
    let elf = fixture_with(
        &["snprintf"],
        &[0xf940026a, 0xd63f0140, 0xf9000280, 0xd61f02c0],
    );
    let plan = LoadPlan::parse(&elf, ELF_BASE).unwrap();
    let rel = plan
        .dynamic()
        .unwrap()
        .relocate(|s| imports.resolve(s))
        .unwrap();
    let mut mem = rel.address_space(1024 * 1024, 16).unwrap();
    imports.map(&mut mem).unwrap();
    mem.map(STACK, 65536, Permissions::RW, &[]).unwrap();
    mem.map(THREAD, 64, Permissions::RW, &[]).unwrap();
    mem.map(STOP, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    mem.write(DATA + 16, b"%d/%x/%.2f/%s/%lld/%u/%c\0").unwrap();
    mem.write(DATA + 64, b"hello\0").unwrap();
    let sp = STACK + 65536 - 16;
    mem.write(sp, &u64::from(b'!').to_le_bytes()).unwrap();
    let s = Services::new(SystemClocks);
    let tid = s.attach_serial(THREAD, &mut mem).unwrap();
    let mut cpu = OwnedCpu::new(mem).unwrap();
    let mut r = Registers::at(plan.entry().unwrap(), sp);
    r.thread_pointer = THREAD;
    r.x[19] = ELF_BASE + 0x1000;
    r.x[20] = DATA;
    r.x[22] = STOP;
    r.x[0] = DATA + 128;
    r.x[1] = 64;
    r.x[2] = DATA + 16;
    r.x[3] = (-7i32) as u64;
    r.x[4] = 42;
    r.x[5] = DATA + 64;
    r.x[6] = (-99i64) as u64;
    r.x[7] = 8;
    r.v[0] = [3.25f64.to_bits(), 0];
    let mut count = 0;
    for _ in 0..5 {
        match cpu.run(&mut r, 4096).unwrap().exit {
            Exit::Svc(0) => break,
            Exit::Svc(imm) => {
                imports
                    .dispatch_registers(imm, &mut r, tid, &s, cpu.memory_mut())
                    .unwrap();
                count += 1;
            }
            other => panic!("unexpected exit {other:?}"),
        }
    }
    assert_eq!(count, 1);
    assert_eq!(r.pc, STOP + 4);
    assert_eq!(r.sp, sp);
    let expected = b"-7/2a/3.25/hello/-99/8/!\0";
    let mut b = vec![0; expected.len()];
    cpu.memory().read(DATA + 128, &mut b).unwrap();
    assert_eq!(b, expected);
    assert_eq!(word(&cpu, DATA), (expected.len() - 1) as u64);
}
