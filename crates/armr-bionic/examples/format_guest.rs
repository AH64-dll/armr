//! Run the original independently compiler-generated AArch64 format_guest.c
//! DSO. No downloaded game binary; supply only the owned generated fixture.
#[cfg(feature = "native-jit-fixture")]
fn main() {
    use armr_bionic::{imports::ImportBuilder, Services};
    use armr_cpu::owned::{Exit, OwnedCpu, Registers};
    use armr_elf::LoadPlan;
    use armr_memory::Permissions;
    use armr_platform::SystemClocks;
    const BASE: u64 = 0x1000_0000;
    const IMPORT: u64 = 0x2000_0000;
    const THREAD: u64 = 0x3000_0000;
    const OUT: u64 = 0x4000_0000;
    const STACK: u64 = 0x5000_0000;
    const STOP: u64 = 0x6000_0000;
    let args: Vec<_> = std::env::args_os().collect();
    assert_eq!(
        args.len(),
        2,
        "supply only the authored generated format_guest.so"
    );
    let elf = std::fs::read(&args[1]).unwrap();
    assert!(elf.len() <= 65536);
    let mut b = ImportBuilder::new(IMPORT).unwrap();
    b.register("vsnprintf").unwrap();
    let imports = b.seal().unwrap();
    let plan = LoadPlan::parse(&elf, BASE).unwrap();
    let linked = plan
        .dynamic()
        .unwrap()
        .relocate(|name| imports.resolve(name))
        .unwrap();
    let mut mem = linked.address_space(1024 * 1024, 32).unwrap();
    imports.map(&mut mem).unwrap();
    mem.map(THREAD, 64, Permissions::RW, &[]).unwrap();
    mem.map(OUT, 256, Permissions::RW, &[0xa5; 256]).unwrap();
    mem.map(STACK, 65536, Permissions::RW, &[]).unwrap();
    mem.map(STOP, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let services = Services::new(SystemClocks);
    let tid = services.attach_serial(THREAD, &mut mem).unwrap();
    let mut cpu = OwnedCpu::new(mem).unwrap();
    let mut r = Registers::at(plan.entry().unwrap(), STACK + 65536);
    r.thread_pointer = THREAD;
    r.x[0] = OUT;
    r.x[30] = STOP;
    let mut calls = 0;
    let mut returned = false;
    for _ in 0..50 {
        match cpu.run(&mut r, 4096).unwrap().exit {
            Exit::Svc(0) => {
                assert_eq!(r.pc, STOP + 4);
                returned = true;
                break;
            }
            Exit::Svc(imm) => {
                assert_eq!(imports.name(imm, r.pc, cpu.memory()).unwrap(), "vsnprintf");
                imports
                    .dispatch_registers(imm, &mut r, tid, &services, cpu.memory_mut())
                    .unwrap();
                calls += 1;
            }
            Exit::Budget => continue,
            other => panic!("unexpected guest exit {other:?}"),
        }
    }
    assert!(returned);
    assert_eq!(calls, 1);
    assert_eq!(r.sp, STACK + 65536);
    let expected = b"1,2,3,4,5,6,7 | 1.25,2.25,3.25,4.25,5.25,6.25,7.25,8.25,9.25 | done\0";
    let mut out = [0; 256];
    cpu.memory().read(OUT, &mut out).unwrap();
    assert_eq!(&out[..expected.len()], expected);
    assert_eq!(out[expected.len()], 0xa5);
    assert_eq!(r.x[0], (expected.len() - 1) as u64);
    println!("actual compiler AAPCS64 va_list dispatch: 7 GP ints, 9 FP doubles, final stack pointer argument, exact count + canary: PASS");
}
#[cfg(not(feature = "native-jit-fixture"))]
fn main() {
    eprintln!("requires native-jit-fixture and authored compiler-generated input");
    std::process::exit(2)
}
