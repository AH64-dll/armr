//! Real two-worker AArch64 fixture, using native guest instructions and the
//! existing process-private futex import. No actual Android app or host account.
use armr_bionic::{imports::ImportBuilder, Services};
use armr_cpu::owned::{shared::Machine, Exit, Registers};
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
const CODE: u64 = 0x1000_0000;
const WAKE: u64 = CODE + 0x100;
const IMPORT: u64 = 0x2000_0000;
const DATA: u64 = 0x3000_0000;
const TERM: u64 = 0x4000_0000;
const TP: u64 = 0x5000_0000;
const STACK: u64 = 0x6000_0000;
fn encoded(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn scenario(cancel: bool) {
    let mut b = ImportBuilder::new(IMPORT).unwrap();
    let get = b.register("gettid").unwrap();
    let tls = b.register("pthread_setspecific").unwrap();
    let read = b.register("pthread_getspecific").unwrap();
    let sys = b.register("syscall").unwrap();
    let imports = Arc::new(b.seal().unwrap());
    // Guest A: gettid, set pthread value 1, futex WAIT private on DATA + 0 (initial 0),
    // then get its own TLS value and store both results.
    let a = [
        0xd63f0280, 0xf9001a60, // call gettid using x20; store +48
        0xd2800000, 0xd2800021, 0xd63f02a0, // setspecific(0,1)
        0xd2800c40, 0xaa1303e1, 0xd2801002, 0xd2800003, 0x91010264, 0xd63f02e0,
        0xf9000660, // syscall(98,DATA,128,0,timeout); store rc +8
        0xd2800000, 0xd63f02c0, 0xf9000a60, // getspecific(0) store +16
        0xd61f0300,
    ]; // br x24 (TERM)
       // Guest B: set value 2, stores 1 into futex, syscall WAKE max1,
       // query its own TLS and store result.
    let w = [
        0xd2800000, 0xd2800041, 0xd63f02a0, 0x52800020, 0xb9000260, // mov w0,1; str w0,[x19]
        0xd2800c40, 0xaa1303e1, 0xd2801022, 0xd2800023, 0xd2800004, 0xd63f02e0,
        0xf9000e60, // store wake rc +24
        0xd2800000, 0xd63f02c0, 0xf9001660, // TLS +40
        0xd61f0300,
    ];
    let mut m = AddressSpace::new(131072, 16);
    m.map(CODE, a.len() * 4, Permissions::RX, &encoded(&a))
        .unwrap();
    m.map(WAKE, w.len() * 4, Permissions::RX, &encoded(&w))
        .unwrap();
    imports.map(&mut m).unwrap();
    m.map(DATA, 128, Permissions::RW, &[]).unwrap();
    m.write(DATA + 64, &5i64.to_le_bytes()).unwrap(); // timeout timespec at +64
    m.map(TP, 128, Permissions::RW, &[]).unwrap();
    m.map(STACK, 32768, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let s = Arc::new(Services::new(SystemClocks));
    assert_eq!(s.threads.lock().unwrap().create(0), Ok(0));
    let machine = Machine::new(m, 2).unwrap();
    let ta = s.attach_thread_at(TP, &machine).unwrap();
    let tb = s.attach_thread_at(TP + 64, &machine).unwrap();
    let run = move |machine: Machine,
                    s: Arc<Services<SystemClocks>>,
                    imports: Arc<armr_bionic::imports::Imports>,
                    tid: u32,
                    tp: u64,
                    pc: u64,
                    stack: u64| {
        let mut cpu = machine.attach().unwrap();
        let mut r = Registers::default();
        r.pc = pc;
        r.sp = stack;
        r.thread_pointer = tp;
        r.x[19] = DATA;
        r.x[20] = get;
        r.x[21] = tls;
        r.x[22] = read;
        r.x[23] = sys;
        r.x[24] = TERM;
        for _ in 0..24 {
            match cpu.run(&mut r, 2048).unwrap().exit {
                Exit::Svc(0) => {
                    assert_eq!(r.pc, TERM + 4);
                    return;
                }
                Exit::Svc(imm) => {
                    r.x[0] = imports
                        .dispatch_shared(imm, r.pc, r.x[..6].try_into().unwrap(), tid, &s, &machine)
                        .unwrap();
                }
                other => panic!("unexpected guest worker exit {other:?}"),
            }
        }
        panic!("worker did not return");
    };
    let t = {
        let m = machine.clone();
        let s = s.clone();
        let imports = imports.clone();
        thread::spawn(move || run(m, s, imports, ta, TP, CODE, STACK + 16384))
    };
    // Wait for actual host wait registration (diagnostic only, bounded fixture).
    let until = Instant::now() + Duration::from_secs(2);
    while s.futexes.pending(DATA) == 0 {
        if Instant::now() >= until {
            s.request_stop();
            t.join().unwrap();
            panic!("guest A never enrolled in futex");
        }
        thread::sleep(Duration::from_millis(1));
    }
    if cancel {
        s.request_stop();
    } else {
        run(
            machine.clone(),
            s.clone(),
            imports,
            tb,
            TP + 64,
            WAKE,
            STACK + 32768,
        );
    }
    t.join().unwrap();
    machine
        .inspect(|m| {
            let word = |a| {
                let mut b = [0; 8];
                m.read(a, &mut b).unwrap();
                u64::from_le_bytes(b)
            };
            assert_eq!(word(DATA + 8), if cancel { u64::MAX } else { 0 });
            assert_eq!(word(DATA + 16), 1);
            assert_eq!(word(DATA + 24), u64::from(!cancel));
            assert_eq!(word(DATA + 40), if cancel { 0 } else { 2 });
            assert_eq!(word(TP) & 0xffff_ffff, if cancel { 4 } else { 0 });
            assert_eq!(word(DATA + 48), u64::from(ta));
        })
        .unwrap();
}

#[test]
fn actual_two_guest_threads_wait_wake_and_isolate_tls() {
    scenario(false);
}
#[test]
fn actual_guest_wait_is_interrupted_on_session_stop() {
    scenario(true);
}
