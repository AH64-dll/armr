use armr_bionic::{
    imports::ImportBuilder,
    workers::{Action, ThreadRuntime, WorkerConfig},
    Services,
};
use armr_cpu::{
    owned::{shared::Machine, Exit},
    Arg,
};
use armr_elf::modules::PreparedModules;
use armr_memory::{stack::GuestStack, Permissions};
use armr_platform::SystemClocks;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

const BASE: u64 = 0x1000_0000;
const IMPORT: u64 = 0x2000_0000;
const DATA: u64 = 0x3000_0000;
const TERM: u64 = 0x4000_0000;
const ARENA: u64 = 0x5000_0000;
const TP: u64 = 0x6000_0000;
const STACK: u64 = 0x7000_0000;
fn p16(b: &mut [u8], a: usize, v: u16) {
    b[a..a + 2].copy_from_slice(&v.to_le_bytes());
}
fn p32(b: &mut [u8], a: usize, v: u32) {
    b[a..a + 4].copy_from_slice(&v.to_le_bytes());
}
fn p64(b: &mut [u8], a: usize, v: u64) {
    b[a..a + 8].copy_from_slice(&v.to_le_bytes());
}
fn elf() -> Vec<u8> {
    let mut b = vec![0u8; 0x1000];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    p16(&mut b, 16, 3);
    p16(&mut b, 18, 183);
    p32(&mut b, 20, 1);
    p64(&mut b, 24, 0x800);
    p64(&mut b, 32, 64);
    p16(&mut b, 52, 64);
    p16(&mut b, 54, 56);
    p16(&mut b, 56, 2);
    let strings = b"\0main_worker_fixture\0worker_start\0worker_exit\0destructor\0";
    b[0x400..0x400 + strings.len()].copy_from_slice(strings);
    for (i, (name, at)) in [(1, 0x800), (21, 0x900), (34, 0x920), (46, 0x940)]
        .into_iter()
        .enumerate()
    {
        let s = 0x480 + 24 * (i + 1);
        p32(&mut b, s, name);
        b[s + 4] = 0x12;
        p16(&mut b, s + 6, 1);
        p64(&mut b, s + 8, at);
    }
    p32(&mut b, 0x560, 1);
    p32(&mut b, 0x564, 5);
    let d = [
        (5, 0x400),
        (10, strings.len() as u64),
        (6, 0x480),
        (11, 24),
        (4, 0x560),
        (0, 0),
    ];
    for (i, (tag, off, sz, flags)) in [(1, 0, 0x1000, 5), (2, 0x200, d.len() as u64 * 16, 4)]
        .into_iter()
        .enumerate()
    {
        let at = 64 + i * 56;
        p32(&mut b, at, tag);
        p32(&mut b, at + 4, flags);
        p64(&mut b, at + 8, off);
        p64(&mut b, at + 16, off);
        p64(&mut b, at + 32, sz);
        p64(&mut b, at + 40, sz);
        p64(&mut b, at + 48, 8);
    }
    for (i, (k, v)) in d.into_iter().enumerate() {
        p64(&mut b, 0x200 + i * 16, k);
        p64(&mut b, 0x208 + i * 16, v);
    }
    // Parent actual guest routine prepares pthread_create(out,NULL,start,arg).
    // Save out/result/stub/callback/arg/continuation in callee-saved regs.
    let code = [
        0xaa0003f3, // mov x19,x0 (output block)
        0xaa0103f4, // x20=start
        0xaa0203f5, // x21=arg
        0xaa0303f6, // x22=create
        0xaa0403f7, // x23=join
        0xaa1e03f8, // x24=return
        0xaa1303e0, 0xd2800001, 0xaa1403e2, 0xaa1503e3, 0xd63f02c0,
        0xf9000660, // str create rc,[x19,#8]
        0xf9400260, 0x91004261, 0xd63f02e0, // pthread_join(*out,out+16)
        0xf9000e60, // str join rc,[x19,#24]
        0xd61f0300,
    ];
    for (i, w) in code.into_iter().enumerate() {
        p32(&mut b, 0x800 + i * 4, w);
    }
    for (i, w) in [0x91000400, 0xd65f03c0].into_iter().enumerate() {
        p32(&mut b, 0x900 + i * 4, w);
    }
    // Explicit pthread_exit(arg is stub address): no fallthrough to BRK.
    for (i, w) in [0xaa0003e9, 0xd2800540, 0xd63f0120, 0xd4200000]
        .into_iter()
        .enumerate()
    {
        p32(&mut b, 0x920 + i * 4, w);
    }
    // Destructor argument is a guest pointer; store 42, RET.
    for (i, w) in [0xd2800541, 0xf9000001, 0xd65f03c0].into_iter().enumerate() {
        p32(&mut b, 0x940 + i * 4, w);
    }
    // worker arg points at [setspecific stub, destructor data pointer].
    for (i, w) in [
        0xaa1e03f3, 0xf940000a, 0xf9400401, 0xd2800000, 0xd63f0140, 0xd28000e0, 0xd61f0260,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0x960 + i * 4, w);
    }
    p32(&mut b, 0x980, 0x14000000); // bounded guest loop, interrupted on Stop

    // Each worker waits for the sibling's handle at arg+0, then calls the
    // joined import at arg+8 and stores result code at arg+24.
    for (i, w) in [
        0xaa0003f3, 0xaa1e03f4, 0xf940066a, 0xf9400260, 0xb4ffffe0, 0x91004261, 0xd63f0140,
        0xf9000e60, 0xd61f0280,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0x9a0 + i * 4, w);
    }
    // Worker saves a sentinel in its live stack frame, calls pthread_once
    // with arg block [control, initializer, once stub, counter, sleep stub],
    // then returns the sentinel. The real initializer must use current SP
    // and not replace/zero the suspended caller stack.
    for (i, w) in [
        0xaa1e03f3, 0xaa0003f5, 0xd10043ff, 0xd282468c, 0xf90003ec, 0xf94002a0, 0xf94006a1,
        0xf9400aaa, 0xd63f0140, 0xf90016a0, 0xf94003e0, 0x910043ff, 0xd61f0260,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0x9c4 + i * 4, w);
    }
    // Actual initializer increments shared counter, then calls cancellable
    // usleep to let the sibling guest worker enroll while running.
    for (i, w) in [
        0xf9400ea9, 0xf940012a, 0x9100054a, 0xf900012a, 0xa9bf7bfd, 0x910003fd, 0xf94012ab,
        0xd289c400, 0xd63f0160, 0xa8c17bfd, 0xd65f03c0,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0xa00 + i * 4, w);
    }
    p32(&mut b, 0xa40, 0xd4200000); // failing initializer, no ordinary return
                                    // Worker arg points at {time_t pointer, gmtime import, pointer-out}.
                                    // Execute real gmtime, report its pinned guest result address, return tm_year.
    for (i, w) in [
        0xaa1e03f3, 0xaa0003f4, 0xf940068a, 0xf9400280, 0xd63f0140, 0xf9400a89, 0xf9000120,
        0xb9401400, 0xd61f0260,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0xa80 + i * 4, w);
    }

    // Query inherited mask through actual pthread_sigmask; then clear the
    // child mask and return the original value. Parent's mask must remain.
    // args point at {sigmask stub, previous out, empty mask}.
    for (i, w) in [
        0xaa1e03f3, 0xaa0003f4, 0xf940028a, 0xf9400682, 0xd2800040, 0xd2800001, 0xd63f0140,
        0xf940028a, 0xf9400a81, 0xd2800040, 0xd2800002, 0xd63f0140, 0xf9400689, 0xf9400120,
        0xd61f0260,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0xac0 + i * 4, w);
    }
    // Extension worker receives its independently admitted import-cell address,
    // passes 37, and returns actual scalar result after SVC resumes.
    for (i, w) in [0xaa1e03f3, 0xaa0003ea, 0xd28004a0, 0xd63f0140, 0xd61f0260]
        .into_iter()
        .enumerate()
    {
        p32(&mut b, 0xb00 + i * 4, w);
    }
    // Direct worker calls actual pow(d0,d1) and returns its exact low bits;
    // arg block contains {pow stub, double a, double b}.
    for (i, w) in [
        0xaa1e03f3, 0xf940000a, 0xfd400400, 0xfd400801, 0xd63f0140, 0x9e660000, 0xd61f0260,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0xb40 + i * 4, w);
    }
    // Nested once initializer uses caller's live x21 and stack; typed result
    // travels through mutable callback frame rather than old scalar path.
    for (i, w) in [
        0xa9bf7bfd, 0xf9401aaa, 0xfd401ea0, 0xfd4022a1, 0xd63f0140, 0xf9400ea9, 0xfd000120,
        0xa8c17bfd, 0xd65f03c0,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0xb80 + i * 4, w);
    }
    // Invalid owned frame controls. Attempt a *normal* scalar gettid after
    // replacing SP with a separate writable nonstack mapping, or TP with
    // the same non-TLS argument. No privileged host instruction or host data.
    for (i, w) in [0xf940000a, 0x9100001f, 0xd63f0140, 0xd4200000]
        .into_iter()
        .enumerate()
    {
        p32(&mut b, 0xbc0 + i * 4, w);
    }
    for (i, w) in [0xf940000a, 0xd51bd040, 0xd63f0140, 0xd4200000]
        .into_iter()
        .enumerate()
    {
        p32(&mut b, 0xc00 + i * 4, w);
    }
    b
}
fn run_case(exit: bool, destructor: bool, detach: bool, stop: bool, invalid: bool) {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let exit_stub = builder.register("pthread_exit").unwrap();
    let detach_stub = builder.register("pthread_detach").unwrap();
    let set_stub = builder.register("pthread_setspecific").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = elf();
    let catalog = BTreeMap::from([("worker.so", bytes.as_slice())]);
    let mods = PreparedModules::prepare("worker.so", &catalog, BASE, &BTreeSet::new()).unwrap();
    let linked = mods.link(|n| imports.resolve(n)).unwrap();
    let image = linked
        .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
        .unwrap();
    let mut mem = image.memory;
    let code = image.code;
    let entry = image.entry;
    imports.map(&mut mem).unwrap();
    mem.map(DATA, 128, Permissions::RW, &[]).unwrap();
    mem.map(TP, 64, Permissions::RW, &[]).unwrap();
    mem.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let stack = GuestStack::map(&mut mem, STACK, 65536).unwrap();
    let s = Arc::new(Services::new(SystemClocks));
    if destructor {
        assert_eq!(s.threads.lock().unwrap().create(BASE + 0x940), Ok(0));
        mem.write(DATA + 64, &set_stub.to_le_bytes()).unwrap();
        mem.write(DATA + 72, &(DATA + 80).to_le_bytes()).unwrap();
    }

    let tid = s.attach_serial(TP, &mut mem).unwrap();
    let machine = Machine::new(mem, 3).unwrap();
    let runtime = ThreadRuntime::new(
        machine.clone(),
        s.clone(),
        imports,
        code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 2,
            max_created: 16,
            return_gate: TERM,
            slice_ticks: 4096,
            max_slices: 1024,
        },
    )
    .unwrap();
    let mut cpu = machine.attach().unwrap();
    let worker = if invalid {
        IMPORT
    } else if stop {
        BASE + 0x980
    } else if destructor {
        BASE + 0x960
    } else if exit {
        BASE + 0x920
    } else {
        BASE + 0x900
    };
    let arg = if destructor {
        DATA + 64
    } else if exit {
        exit_stub
    } else {
        41
    };
    let mut regs = cpu
        .prepare_call(
            entry,
            TERM,
            &stack,
            &[
                Arg::Gpr(DATA),
                Arg::Gpr(worker),
                Arg::Gpr(arg),
                Arg::Gpr(create),
                Arg::Gpr(if detach { detach_stub } else { join }),
            ],
            TP,
        )
        .unwrap();
    let mut n = 0;
    for _ in 0..32 {
        match cpu.run(&mut regs, 4096).unwrap().exit {
            Exit::Svc(0) => {
                assert_eq!(regs.pc, TERM + 4);
                break;
            }
            Exit::Svc(imm) => {
                match runtime
                    .dispatch(tid, imm, regs.pc, regs.x[..6].try_into().unwrap())
                    .unwrap()
                {
                    Action::Return(x) => regs.x[0] = x,
                    _ => panic!("parent exited"),
                };
                n += 1;
                if n == 1 && !invalid {
                    let handle = machine
                        .inspect(|m| {
                            let mut b = [0; 8];
                            m.read(DATA, &mut b).unwrap();
                            u64::from_le_bytes(b)
                        })
                        .unwrap();
                    // Joinable thread TLS storage must survive exit until join.
                    assert!(machine
                        .inspect(|m| m.read(handle, &mut [0; 1]).is_ok())
                        .unwrap());
                    if stop {
                        runtime.shutdown(Duration::from_secs(2)).unwrap();
                        assert!(machine
                            .inspect(|m| m.read(handle, &mut [0; 1]).is_err())
                            .unwrap());
                        return;
                    }
                }
            }
            other => panic!("unexpected parent exit {other:?}"),
        }
    }
    assert_eq!(n, 2);
    machine
        .inspect(|m| {
            let read = |at| {
                let mut b = [0; 8];
                m.read(at, &mut b).unwrap();
                u64::from_le_bytes(b)
            };
            let handle = read(DATA);
            if invalid {
                assert_eq!(handle, 0);
                assert_eq!(read(DATA + 8), 22);
                assert_eq!(read(DATA + 24), 3);
                return;
            }
            assert_ne!(handle, 0);
            assert_eq!(read(DATA + 8), 0);
            if !detach {
                assert_eq!(read(DATA + 16), if destructor { 7 } else { 42 });
            }
            if destructor {
                assert_eq!(read(DATA + 80), 42);
            }
            assert_eq!(read(DATA + 24), 0);
            if !detach {
                assert!(
                    m.read(handle, &mut [0; 1]).is_err(),
                    "joined TLS allocation must be released"
                );
            }
        })
        .unwrap();
    runtime.shutdown(Duration::from_secs(2)).unwrap();
    if detach {
        machine
            .inspect(|m| {
                let mut b = [0; 8];
                m.read(DATA, &mut b).unwrap();
                assert!(m.read(u64::from_le_bytes(b), &mut [0; 1]).is_err());
            })
            .unwrap();
    }
}
#[test]
fn actual_guest_pthread_create_and_join_returns_worker_value() {
    run_case(false, false, false, false, false)
}
#[test]
fn actual_guest_pthread_exit_terminates_worker_and_join_gets_value() {
    run_case(true, false, false, false, false)
}

#[test]
fn real_guest_tls_destructor_runs_before_join_releases_storage() {
    run_case(false, true, false, false, false);
}
#[test]
fn actual_guest_detach_is_drained_by_session_shutdown() {
    run_case(false, false, true, false, false);
}
#[test]
fn live_guest_worker_is_cancelled_and_storage_reclaimed_on_shutdown() {
    run_case(false, false, false, true, false);
}

#[test]
fn guest_create_refuses_import_trampoline_as_worker_start() {
    run_case(false, false, false, false, true);
}

#[test]
fn actual_reciprocal_guest_joins_break_cycle_and_no_worker_is_left_running() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = elf();
    let catalog = BTreeMap::from([("worker.so", bytes.as_slice())]);
    let mods = PreparedModules::prepare("worker.so", &catalog, BASE, &BTreeSet::new()).unwrap();
    let linked = mods.link(|n| imports.resolve(n)).unwrap();
    let image = linked
        .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
        .unwrap();
    let mut m = image.memory;
    imports.map(&mut m).unwrap();
    m.map(DATA, 128, Permissions::RW, &[]).unwrap();
    m.map(TP, 64, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let s = Arc::new(Services::new(SystemClocks));
    let tid = s.attach_serial(TP, &mut m).unwrap();
    let left = DATA + 32;
    let right = DATA + 64;
    for at in [left, right] {
        m.write(at + 8, &join.to_le_bytes()).unwrap();
        m.write(at + 24, &u64::MAX.to_le_bytes()).unwrap();
    }
    let machine = Machine::new(m, 3).unwrap();
    let runtime = ThreadRuntime::new(
        machine.clone(),
        s,
        imports,
        image.code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 2,
            max_created: 8,
            return_gate: TERM,
            slice_ticks: 1024,
            max_slices: 1_000_000,
        },
    )
    .unwrap();
    // Use the same real import gate to seed two explicit guest workers. Both
    // actual worker routines make guest→host joins on each other.
    assert_eq!(
        runtime
            .dispatch(tid, 1, create + 4, [DATA, 0, BASE + 0x9a0, left, 0, 0])
            .unwrap(),
        Action::Return(0)
    );
    assert_eq!(
        runtime
            .dispatch(tid, 1, create + 4, [DATA + 8, 0, BASE + 0x9a0, right, 0, 0])
            .unwrap(),
        Action::Return(0)
    );
    machine
        .edit(|m| {
            let mut handles = [0; 16];
            m.read(DATA, &mut handles).unwrap();
            m.write(left, &handles[8..]).unwrap();
            m.write(right, &handles[..8]).unwrap();
        })
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let result = machine
            .inspect(|m| {
                let mut b = [0; 8];
                m.read(left + 24, &mut b).unwrap();
                let a = u64::from_le_bytes(b);
                m.read(right + 24, &mut b).unwrap();
                [a, u64::from_le_bytes(b)]
            })
            .unwrap();
        if !result.contains(&u64::MAX) {
            let mut sorted = result;
            sorted.sort_unstable();
            assert_eq!(sorted, [0, 35]);
            break;
        }
        if std::time::Instant::now() >= deadline {
            runtime.shutdown(Duration::from_secs(2)).unwrap();
            panic!("join cycle was not resolved");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    runtime.shutdown(Duration::from_secs(2)).unwrap();
}

#[test]
fn checked_worker_attributes_apply_requested_stack_and_detach_policy() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let init = builder.register("pthread_attr_init").unwrap();
    let size = builder.register("pthread_attr_setstacksize").unwrap();
    let detach = builder.register("pthread_attr_setdetachstate").unwrap();
    let getattr = builder.register("pthread_getattr_np").unwrap();
    let getstack = builder.register("pthread_attr_getstack").unwrap();
    let destroy = builder.register("pthread_attr_destroy").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = elf();
    let catalog = BTreeMap::from([("worker.so", bytes.as_slice())]);
    let mods = PreparedModules::prepare("worker.so", &catalog, BASE, &BTreeSet::new()).unwrap();
    let linked = mods.link(|n| imports.resolve(n)).unwrap();
    let image = linked
        .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
        .unwrap();
    let mut m = image.memory;
    imports.map(&mut m).unwrap();
    m.map(DATA, 512, Permissions::RW, &[]).unwrap();
    m.map(TP, 64, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let s = Arc::new(Services::new(SystemClocks));
    let tid = s.attach_serial(TP, &mut m).unwrap();
    let machine = Machine::new(m, 2).unwrap();
    let runtime = ThreadRuntime::new(
        machine.clone(),
        s,
        imports,
        image.code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 1,
            max_created: 8,
            return_gate: TERM,
            slice_ticks: 1024,
            max_slices: 1_000_000,
        },
    )
    .unwrap();
    let call = |stub: u64, a, b, c, d| {
        runtime
            .dispatch(
                tid,
                ((stub - IMPORT) / 8 + 1) as u32,
                stub + 4,
                [a, b, c, d, 0, 0],
            )
            .unwrap()
    };
    let attr = DATA + 64;
    let live = DATA + 128;
    let out = DATA + 192;
    assert_eq!(call(init, attr, 0, 0, 0), Action::Return(0));
    assert_eq!(call(size, attr, 4096, 0, 0), Action::Return(22));
    assert_eq!(call(size, attr, 16384, 0, 0), Action::Return(0));
    assert_eq!(call(detach, attr, 1, 0, 0), Action::Return(0));
    assert_eq!(call(create, DATA, attr, BASE + 0x980, 0), Action::Return(0));
    let handle = machine
        .inspect(|m| {
            let mut b = [0; 8];
            m.read(DATA, &mut b).unwrap();
            u64::from_le_bytes(b)
        })
        .unwrap();
    assert_eq!(call(getattr, handle, live, 0, 0), Action::Return(0));
    assert_eq!(call(getstack, live, out, out + 8, 0), Action::Return(0));
    machine
        .inspect(|m| {
            let word = |a| {
                let mut b = [0; 8];
                m.read(a, &mut b).unwrap();
                u64::from_le_bytes(b)
            };
            let base = word(out);
            assert_eq!(word(out + 8), 16384);
            assert!(m.check_write(base, 16384).is_ok());
            assert!(m.read(base - 1, &mut [0; 1]).is_err());
            assert!(m.read(base + 16384, &mut [0; 1]).is_err());
        })
        .unwrap();
    assert_eq!(call(join, handle, 0, 0, 0), Action::Return(22));
    assert_eq!(call(destroy, attr, 0, 0, 0), Action::Return(0));
    assert_eq!(call(size, attr, 16384, 0, 0), Action::Return(22));
    runtime.shutdown(Duration::from_secs(2)).unwrap();
    assert!(machine
        .inspect(|m| m.read(handle, &mut [0; 1]).is_err())
        .unwrap());
}

fn once_fixture(fail_first: bool) {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let once = builder.register("pthread_once").unwrap();
    let sleep = builder.register("usleep").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = elf();
    let catalog = BTreeMap::from([("worker.so", bytes.as_slice())]);
    let prepared = PreparedModules::prepare("worker.so", &catalog, BASE, &BTreeSet::new()).unwrap();
    let linked = prepared.link(|n| imports.resolve(n)).unwrap();
    let image = linked
        .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
        .unwrap();
    let mut m = image.memory;
    imports.map(&mut m).unwrap();
    m.map(DATA, 512, Permissions::RW, &[]).unwrap();
    m.map(TP, 64, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let s = Arc::new(Services::new(SystemClocks));
    let tid = s.attach_serial(TP, &mut m).unwrap();
    let control = DATA + 32;
    let counter = DATA + 40;
    let a = DATA + 64;
    let b = DATA + 128;
    for ptr in [a, b] {
        for (i, value) in [control, BASE + 0xa00, once, counter, sleep, u64::MAX]
            .into_iter()
            .enumerate()
        {
            m.write(ptr + 8 * i as u64, &value.to_le_bytes()).unwrap();
        }
    }
    if fail_first {
        m.write(a + 8, &(BASE + 0xa40).to_le_bytes()).unwrap();
    }
    let machine = Machine::new(m, 3).unwrap();
    let runtime = ThreadRuntime::new(
        machine.clone(),
        s,
        imports,
        image.code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 2,
            max_created: 8,
            return_gate: TERM,
            slice_ticks: 2048,
            max_slices: 10240,
        },
    )
    .unwrap();
    let call = |stub: u64, a, b, c, d| {
        runtime.dispatch(
            tid,
            ((stub - IMPORT) / 8 + 1) as u32,
            stub + 4,
            [a, b, c, d, 0, 0],
        )
    };
    let word = |at| {
        machine
            .inspect(|m| {
                let mut b = [0; 8];
                m.read(at, &mut b).unwrap();
                u64::from_le_bytes(b)
            })
            .unwrap()
    };
    assert_eq!(
        call(create, DATA, 0, BASE + 0x9c4, a).unwrap(),
        Action::Return(0)
    );
    if fail_first {
        assert!(matches!(
            call(join, word(DATA), DATA + 16, 0, 0),
            Err(armr_bionic::workers::Error::GuestFault)
        ));
        assert_eq!(word(control) & 0xffffffff, 0);
    }
    assert_eq!(
        call(create, DATA + 8, 0, BASE + 0x9c4, b).unwrap(),
        Action::Return(0)
    );
    if !fail_first {
        assert_eq!(
            call(join, word(DATA), DATA + 16, 0, 0).unwrap(),
            Action::Return(0)
        );
        assert_eq!(word(DATA + 16), 0x1234);
        assert_eq!(word(a + 40), 0);
    }
    assert_eq!(
        call(join, word(DATA + 8), DATA + 24, 0, 0).unwrap(),
        Action::Return(0)
    );
    assert_eq!(word(DATA + 24), 0x1234);
    assert_eq!(word(b + 40), 0);
    assert_eq!(word(counter), 1);
    assert_eq!(word(control) & 0xffffffff, 2);
    runtime.shutdown(Duration::from_secs(2)).unwrap();
}
#[test]
fn actual_concurrent_pthread_once_preserves_stack_and_runs_initializer_exactly_once() {
    once_fixture(false)
}
#[test]
fn actual_failed_once_initializer_resets_control_and_allows_retry() {
    once_fixture(true)
}

fn static_tls_elf() -> Vec<u8> {
    // Original ARM64 ET_DYN: RX text/dynamic metadata, RW seed/GOT, PT_TLS
    // with large alignment and zero-fill. GOT receives TLS_TPREL64, not VA.
    let mut b = vec![0u8; 0x4010];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    p16(&mut b, 16, 3);
    p16(&mut b, 18, 183);
    p32(&mut b, 20, 1);
    p64(&mut b, 24, 0x800);
    p64(&mut b, 32, 64);
    p16(&mut b, 52, 64);
    p16(&mut b, 54, 56);
    p16(&mut b, 56, 4);
    let strtab = b"\0tls_worker\0counter\0";
    b[0x400..0x400 + strtab.len()].copy_from_slice(strtab);
    p32(&mut b, 0x498, 1);
    b[0x49c] = 0x12;
    p16(&mut b, 0x49e, 1);
    p64(&mut b, 0x4a0, 0x800);
    p32(&mut b, 0x4b0, 12);
    b[0x4b4] = 0x16;
    p16(&mut b, 0x4b6, 1);
    p64(&mut b, 0x4b8, 0);
    p64(&mut b, 0x4c0, 8);
    p32(&mut b, 0x550, 1);
    p32(&mut b, 0x554, 3);
    p64(&mut b, 0x580, 0x4000);
    p64(&mut b, 0x588, (2u64 << 32) | 1030);
    let d = [
        (5, 0x400),
        (10, strtab.len() as u64),
        (6, 0x480),
        (11, 24),
        (4, 0x550),
        (7, 0x580),
        (8, 24),
        (9, 24),
        (0, 0),
    ];
    for (i, (kind, flags, off, filesz, memsz, align)) in [
        (1, 5, 0, 0x1000, 0x1000, 8),
        (1, 6, 0x2000, 0x2010, 0x2010, 8192),
        (2, 4, 0x200, d.len() as u64 * 16, d.len() as u64 * 16, 8),
        (7, 4, 0x2000, 8, 8192, 4096),
    ]
    .into_iter()
    .enumerate()
    {
        let at = 64 + i * 56;
        p32(&mut b, at, kind);
        p32(&mut b, at + 4, flags);
        p64(&mut b, at + 8, off);
        p64(&mut b, at + 16, off);
        p64(&mut b, at + 32, filesz);
        p64(&mut b, at + 40, memsz);
        p64(&mut b, at + 48, align);
    }
    for (i, (k, v)) in d.into_iter().enumerate() {
        p64(&mut b, 0x200 + i * 16, k);
        p64(&mut b, 0x208 + i * 16, v);
    }
    p64(&mut b, 0x2000, 41);
    // MRS x9,TPIDR_EL0; ADRP x10,GOT; LDR x10,[x10]; ADD x9,x9,x10;
    // LDR x0,[x9]; ADD x0,x0,#1; STR x0,[x9]; RET.
    for (i, w) in [
        0xd53bd049, 0x9000002a, 0xf940014a, 0x8b0a0129, 0xf9400120, 0x91000400, 0xf9000120,
        0xd65f03c0,
    ]
    .into_iter()
    .enumerate()
    {
        p32(&mut b, 0x800 + i * 4, w);
    }
    b
}
#[test]
fn actual_pthread_workers_get_independent_static_elf_tls_templates() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = static_tls_elf();
    let catalog = BTreeMap::from([("tls.so", bytes.as_slice())]);
    let prepared = PreparedModules::prepare("tls.so", &catalog, BASE, &BTreeSet::new()).unwrap();
    let (linked, tls) = prepared.link_static_tls(|n| imports.resolve(n)).unwrap();
    assert_eq!(tls.alignment(), 4096);
    let offset = tls.module_offset("tls.so").unwrap();
    assert!(offset >= 4096);
    let image = linked
        .catalog_image(b"tls_worker", 2 * 1024 * 1024, 64)
        .unwrap();
    let mut m = image.memory;
    imports.map(&mut m).unwrap();
    m.map(DATA, 128, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    tls.map(&mut m, TP).unwrap();
    let s = Arc::new(Services::new(SystemClocks));
    let tid = s.attach_serial(TP, &mut m).unwrap();
    let machine = Machine::new(m, 3).unwrap();
    let runtime = ThreadRuntime::new_with_tls(
        machine.clone(),
        s,
        imports,
        image.code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 2,
            max_created: 8,
            return_gate: TERM,
            slice_ticks: 2048,
            max_slices: 1024,
        },
        tls,
    )
    .unwrap();
    let call = |stub: u64, a, b, c, d| {
        runtime
            .dispatch(
                tid,
                ((stub - IMPORT) / 8 + 1) as u32,
                stub + 4,
                [a, b, c, d, 0, 0],
            )
            .unwrap()
    };
    let word = |at| {
        machine
            .inspect(|m| {
                let mut b = [0; 8];
                m.read(at, &mut b).unwrap();
                u64::from_le_bytes(b)
            })
            .unwrap()
    };
    assert_eq!(call(create, DATA, 0, image.entry, 0), Action::Return(0));
    assert_eq!(call(create, DATA + 8, 0, image.entry, 0), Action::Return(0));
    let a = word(DATA);
    let b = word(DATA + 8);
    assert_ne!(a, b);
    assert_eq!(a % 4096, 0);
    assert_eq!(b % 4096, 0);
    assert_eq!(call(join, a, DATA + 16, 0, 0), Action::Return(0));
    assert_eq!(call(join, b, DATA + 24, 0, 0), Action::Return(0));
    assert_eq!(word(DATA + 16), 42);
    assert_eq!(word(DATA + 24), 42);
    assert_eq!(word(TP + offset), 41);
    machine
        .inspect(|m| {
            assert!(m.read(a + offset, &mut [0; 8]).is_err());
            assert!(m.read(b + offset, &mut [0; 8]).is_err());
        })
        .unwrap();
    runtime.shutdown(Duration::from_secs(2)).unwrap();
}

#[test]
fn actual_guest_worker_calendar_pin_is_released_on_detach_before_join() {
    use armr_memory::heap::GuestHeap;
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let gmtime = builder.register("gmtime").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = elf();
    let catalog = BTreeMap::from([("worker.so", bytes.as_slice())]);
    let mods = PreparedModules::prepare("worker.so", &catalog, BASE, &BTreeSet::new()).unwrap();
    let image = mods
        .link(|n| imports.resolve(n))
        .unwrap()
        .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
        .unwrap();
    let mut m = image.memory;
    imports.map(&mut m).unwrap();
    m.map(DATA, 128, Permissions::RW, &[]).unwrap();
    m.map(TP, 64, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let stack = GuestStack::map(&mut m, STACK, 65536).unwrap();
    m.write(DATA + 64, &(DATA + 96).to_le_bytes()).unwrap();
    m.write(DATA + 72, &gmtime.to_le_bytes()).unwrap();
    m.write(DATA + 80, &(DATA + 104).to_le_bytes()).unwrap();
    m.write(DATA + 96, &951782400i64.to_le_bytes()).unwrap();
    let services = Arc::new(Services::new(SystemClocks));
    services
        .install_heap(GuestHeap::new(0x8000_0000, 65536).unwrap())
        .unwrap();
    let tid = services.attach_serial(TP, &mut m).unwrap();
    let machine = Machine::new(m, 3).unwrap();
    let runtime = ThreadRuntime::new(
        machine.clone(),
        services.clone(),
        imports,
        image.code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 2,
            max_created: 4,
            return_gate: TERM,
            slice_ticks: 4096,
            max_slices: 1024,
        },
    )
    .unwrap();
    let mut cpu = machine.attach().unwrap();
    let mut regs = cpu
        .prepare_call(
            image.entry,
            TERM,
            &stack,
            &[
                Arg::Gpr(DATA),
                Arg::Gpr(BASE + 0xa80),
                Arg::Gpr(DATA + 64),
                Arg::Gpr(create),
                Arg::Gpr(join),
            ],
            TP,
        )
        .unwrap();
    let mut completed = false;
    for _ in 0..32 {
        match cpu.run(&mut regs, 4096).unwrap().exit {
            Exit::Svc(0) => {
                assert_eq!(regs.pc, TERM + 4);
                completed = true;
                break;
            }
            Exit::Svc(imm) => match runtime
                .dispatch(tid, imm, regs.pc, regs.x[..6].try_into().unwrap())
                .unwrap()
            {
                Action::Return(x) => regs.x[0] = x,
                _ => panic!("unexpected parent exit"),
            },
            other => panic!("unexpected parent exit {other:?}"),
        }
    }
    assert!(completed);
    machine
        .inspect(|m| {
            let read = |at| {
                let mut b = [0; 8];
                m.read(at, &mut b).unwrap();
                u64::from_le_bytes(b)
            };
            assert_eq!(read(DATA + 8), 0);
            assert_eq!(read(DATA + 24), 0);
            assert_eq!(read(DATA + 16), 100); // tm_year from actual native guest gmtime
            let pointer = read(DATA + 104);
            assert_eq!(pointer, 0x8000_0000);
            assert!(
                m.read(pointer, &mut [0; 1]).is_err(),
                "thread-owned pinned calendar buffer must be unmapped before joined worker cleanup"
            );
        })
        .unwrap();
    runtime.shutdown(Duration::from_secs(2)).unwrap();
    services.detach_thread(tid, true, &machine).unwrap();
}

#[test]
fn actual_guest_pthread_inherits_parent_signal_mask_but_changes_stay_local() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let mask = builder.register("pthread_sigmask").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = elf();
    let catalog = BTreeMap::from([("worker.so", bytes.as_slice())]);
    let mods = PreparedModules::prepare("worker.so", &catalog, BASE, &BTreeSet::new()).unwrap();
    let image = mods
        .link(|n| imports.resolve(n))
        .unwrap()
        .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
        .unwrap();
    let mut m = image.memory;
    imports.map(&mut m).unwrap();
    m.map(DATA, 128, Permissions::RW, &[]).unwrap();
    m.map(TP, 64, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let stack = GuestStack::map(&mut m, STACK, 65536).unwrap();
    let services = Arc::new(Services::new(SystemClocks));
    let tid = services.attach_serial(TP, &mut m).unwrap();
    let wanted = 1u64 << 9;
    m.write(DATA + 48, &wanted.to_le_bytes()).unwrap();
    assert_eq!(
        services.invoke_serial(tid, "pthread_sigmask", [2, DATA + 48, 0, 0, 0, 0], &mut m),
        Ok(0)
    );
    m.write(DATA + 64, &mask.to_le_bytes()).unwrap();
    m.write(DATA + 72, &(DATA + 96).to_le_bytes()).unwrap();
    m.write(DATA + 80, &(DATA + 104).to_le_bytes()).unwrap();
    let machine = Machine::new(m, 3).unwrap();
    let runtime = ThreadRuntime::new(
        machine.clone(),
        services.clone(),
        imports,
        image.code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 2,
            max_created: 4,
            return_gate: TERM,
            slice_ticks: 4096,
            max_slices: 1024,
        },
    )
    .unwrap();
    let mut cpu = machine.attach().unwrap();
    let mut regs = cpu
        .prepare_call(
            image.entry,
            TERM,
            &stack,
            &[
                Arg::Gpr(DATA),
                Arg::Gpr(BASE + 0xac0),
                Arg::Gpr(DATA + 64),
                Arg::Gpr(create),
                Arg::Gpr(join),
            ],
            TP,
        )
        .unwrap();
    let mut completed = false;
    for _ in 0..32 {
        match cpu.run(&mut regs, 4096).unwrap().exit {
            Exit::Svc(0) => {
                assert_eq!(regs.pc, TERM + 4);
                completed = true;
                break;
            }
            Exit::Svc(imm) => match runtime
                .dispatch(tid, imm, regs.pc, regs.x[..6].try_into().unwrap())
                .unwrap()
            {
                Action::Return(x) => regs.x[0] = x,
                _ => panic!("parent exit"),
            },
            other => panic!("unexpected parent exit {other:?}"),
        }
    }
    assert!(completed);
    assert_eq!(
        services.invoke(
            tid,
            "pthread_sigmask",
            [2, 0, DATA + 112, 0, 0, 0],
            &machine
        ),
        Ok(0)
    );
    machine
        .inspect(|m| {
            let read = |at| {
                let mut b = [0; 8];
                m.read(at, &mut b).unwrap();
                u64::from_le_bytes(b)
            };
            assert_eq!(read(DATA + 8), 0);
            assert_eq!(read(DATA + 24), 0);
            assert_eq!(read(DATA + 16), wanted);
            assert_eq!(read(DATA + 96), wanted);
            assert_eq!(read(DATA + 112), wanted); // child clear did not affect parent
        })
        .unwrap();
    runtime.shutdown(Duration::from_secs(2)).unwrap();
    services.detach_thread(tid, true, &machine).unwrap();
}

#[test]
fn genuine_native_extension_hook_worker_lifecycle_and_refusal() {
    use armr_bionic::{
        imports::Error as ImportError,
        workers::{Error, HookError, ThreadHooks},
    };
    use armr_cpu::owned::Registers;
    use armr_memory::MappingKey;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    };
    const EXT: u64 = 0x9000_0000;
    const IMM: u32 = 500;
    struct Probe {
        code: MappingKey,
        deny: bool,
        fail_finish: bool,
        threads: Mutex<BTreeMap<u32, (u64, MappingKey)>>,
        admitted: AtomicUsize,
        called: AtomicUsize,
        finished: AtomicUsize,
    }
    impl ThreadHooks for Probe {
        fn admit(&self, tid: u32, tp: u64, machine: &Machine) -> Result<(), HookError> {
            if self.deny {
                return Err(HookError::State);
            }
            let key = machine
                .inspect(|m| m.mapping_key(tp, 64))
                .map_err(|_| HookError::Memory)?
                .map_err(|_| HookError::Memory)?;
            let mut threads = self.threads.lock().map_err(|_| HookError::State)?;
            if threads.contains_key(&tid) {
                return Err(HookError::State);
            }
            threads.insert(tid, (tp, key));
            self.admitted.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn dispatch(
            &self,
            tid: u32,
            imm: u32,
            r: &Registers,
            machine: &Machine,
        ) -> Result<Option<u64>, HookError> {
            if imm != IMM || r.pc != EXT + 4 {
                return Ok(None);
            }
            let threads = self.threads.lock().map_err(|_| HookError::State)?;
            let (tp, key) = threads.get(&tid).ok_or(HookError::State)?;
            let valid = machine
                .inspect(|m| {
                    self.code.matches(m, EXT, 16)
                        && m.instruction(EXT) == Ok(0xd4000001 | (IMM << 5))
                        && m.instruction(EXT + 4) == Ok(0xd65f03c0)
                        && key.matches(m, *tp, 64)
                })
                .map_err(|_| HookError::Memory)?;
            if !valid || r.thread_pointer != *tp {
                return Err(HookError::InvalidCall);
            }
            self.called.fetch_add(1, Ordering::SeqCst);
            Ok(Some(r.x[0] + 5))
        }
        fn finish(&self, tid: u32, tp: u64, machine: &Machine) -> Result<(), HookError> {
            let mut threads = self.threads.lock().map_err(|_| HookError::State)?;
            let (stored, key) = threads.get(&tid).ok_or(HookError::State)?;
            if *stored != tp
                || !machine
                    .inspect(|m| key.matches(m, tp, 64) && m.check_read(tp, 64).is_ok())
                    .map_err(|_| HookError::Memory)?
            {
                return Err(HookError::Memory);
            }
            self.finished.fetch_add(1, Ordering::SeqCst);
            if self.fail_finish {
                return Err(HookError::State);
            }
            threads.remove(&tid);
            Ok(())
        }
    }
    // Successful extension, valid-but-unadmitted second cell, live Stop,
    // transactionally rejected admission, and failed extension teardown.
    // Each is a fresh actual JIT.
    for mode in 0..5 {
        let mut builder = ImportBuilder::new(IMPORT).unwrap();
        let create = builder.register("pthread_create").unwrap();
        let join = builder.register("pthread_join").unwrap();
        let imports = Arc::new(builder.seal().unwrap());
        let bytes = elf();
        let catalog = BTreeMap::from([("worker.so", bytes.as_slice())]);
        let mods = PreparedModules::prepare("worker.so", &catalog, BASE, &BTreeSet::new()).unwrap();
        let image = mods
            .link(|n| imports.resolve(n))
            .unwrap()
            .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
            .unwrap();
        let mut m = image.memory;
        imports.map(&mut m).unwrap();
        m.map(DATA, 128, Permissions::RW, &[]).unwrap();
        m.map(TP, 64, Permissions::RW, &[]).unwrap();
        m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
            .unwrap();
        let mut cells = [0; 16];
        for i in [0, 8] {
            p32(&mut cells, i, 0xd4000001 | (IMM << 5));
            p32(&mut cells, i + 4, 0xd65f03c0);
        }
        m.map(EXT, 16, Permissions::RX, &cells).unwrap();
        let code = m.mapping_key(EXT, 16).unwrap();
        let stack = GuestStack::map(&mut m, STACK, 65536).unwrap();
        let services = Arc::new(Services::new(SystemClocks));
        let tid = services.attach_serial(TP, &mut m).unwrap();
        let machine = Machine::new(m, 3).unwrap();
        let hooks = Arc::new(Probe {
            code,
            deny: mode == 3,
            fail_finish: mode == 4,
            threads: Mutex::default(),
            admitted: AtomicUsize::new(0),
            called: AtomicUsize::new(0),
            finished: AtomicUsize::new(0),
        });
        let runtime = ThreadRuntime::new_with_hooks(
            machine.clone(),
            services.clone(),
            imports,
            image.code,
            WorkerConfig {
                arena: ARENA,
                stack_size: 65536,
                max_workers: 2,
                max_created: 4,
                return_gate: TERM,
                slice_ticks: 4096,
                max_slices: 1024,
            },
            None,
            hooks.clone(),
        )
        .unwrap();
        let mut cpu = machine.attach().unwrap();
        let worker = if matches!(mode, 2 | 4) {
            BASE + 0x980
        } else {
            BASE + 0xb00
        };
        let arg = if mode == 1 { EXT + 8 } else { EXT };
        let mut regs = cpu
            .prepare_call(
                image.entry,
                TERM,
                &stack,
                &[
                    Arg::Gpr(DATA),
                    Arg::Gpr(worker),
                    Arg::Gpr(arg),
                    Arg::Gpr(create),
                    Arg::Gpr(join),
                ],
                TP,
            )
            .unwrap();
        let mut finished = false;
        for _ in 0..32 {
            match cpu.run(&mut regs, 4096).unwrap().exit {
                Exit::Svc(0) => {
                    assert_eq!(mode, 0);
                    assert_eq!(regs.pc, TERM + 4);
                    finished = true;
                    break;
                }
                Exit::Svc(imm) => {
                    let result = runtime.dispatch_frame(tid, imm, &mut cpu, &regs, &stack);
                    if mode == 3 {
                        assert_eq!(result, Err(Error::Hook(HookError::State)));
                        finished = true;
                        break;
                    }
                    if mode == 1 && result == Err(Error::Import(ImportError::WrongSite)) {
                        finished = true;
                        break;
                    }
                    match result.unwrap() {
                        Action::Return(x) => regs.x[0] = x,
                        _ => panic!("parent exit"),
                    };
                    if matches!(mode, 2 | 4) {
                        let shutdown = runtime.shutdown(Duration::from_secs(2));
                        if mode == 4 {
                            assert!(shutdown.is_err());
                            assert!(runtime.shutdown(Duration::from_secs(2)).is_err());
                        } else {
                            shutdown.unwrap();
                        }
                        finished = true;
                        break;
                    }
                }
                other => panic!("unexpected exit {other:?}"),
            }
        }
        assert!(finished);
        machine
            .inspect(|m| {
                let read = |at| {
                    let mut out = [0; 8];
                    m.read(at, &mut out).unwrap();
                    u64::from_le_bytes(out)
                };
                let handle = read(DATA);
                if mode == 3 {
                    assert_eq!(handle, 0);
                } else {
                    assert_ne!(handle, 0);
                    if mode == 4 {
                        assert!(m.read(handle, &mut [0; 1]).is_ok());
                    } else {
                        assert!(m.read(handle, &mut [0; 1]).is_err());
                    }
                }
                if mode == 0 {
                    assert_eq!(read(DATA + 8), 0);
                    assert_eq!(read(DATA + 24), 0);
                    assert_eq!(read(DATA + 16), 42);
                }
            })
            .unwrap();
        if mode == 4 {
            assert!(runtime.shutdown(Duration::from_secs(2)).is_err());
        } else {
            runtime.shutdown(Duration::from_secs(2)).unwrap();
        }
        assert_eq!(
            hooks.admitted.load(Ordering::SeqCst),
            usize::from(mode != 3)
        );
        assert_eq!(
            hooks.finished.load(Ordering::SeqCst),
            usize::from(mode != 3)
        );
        assert_eq!(hooks.called.load(Ordering::SeqCst), usize::from(mode == 0));
        assert_eq!(hooks.threads.lock().unwrap().len(), usize::from(mode == 4));
        services.detach_thread(tid, true, &machine).unwrap();
    }
}

#[test]
fn actual_guest_worker_and_once_callback_receive_typed_pow_result() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let once = builder.register("pthread_once").unwrap();
    let pow = builder.register("pow").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = elf();
    let catalog = BTreeMap::from([("worker.so", bytes.as_slice())]);
    let mods = PreparedModules::prepare("worker.so", &catalog, BASE, &BTreeSet::new()).unwrap();
    let image = mods
        .link(|n| imports.resolve(n))
        .unwrap()
        .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
        .unwrap();
    let mut m = image.memory;
    imports.map(&mut m).unwrap();
    m.map(DATA, 512, Permissions::RW, &[]).unwrap();
    m.map(TP, 64, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    let put =
        |m: &mut armr_memory::AddressSpace, p: u64, v: u64| m.write(p, &v.to_le_bytes()).unwrap();
    for (i, v) in [pow, 2f64.to_bits(), 10f64.to_bits()]
        .into_iter()
        .enumerate()
    {
        put(&mut m, DATA + 64 + i as u64 * 8, v)
    }
    let ctrl = DATA + 32;
    let result = DATA + 40;
    for (i, v) in [
        ctrl,
        BASE + 0xb80,
        once,
        result,
        0,
        u64::MAX,
        pow,
        3f64.to_bits(),
        4f64.to_bits(),
    ]
    .into_iter()
    .enumerate()
    {
        put(&mut m, DATA + 128 + i as u64 * 8, v)
    }
    let s = Arc::new(Services::new(SystemClocks));
    let tid = s.attach_serial(TP, &mut m).unwrap();
    let machine = Machine::new(m, 3).unwrap();
    let rt = ThreadRuntime::new(
        machine.clone(),
        s,
        imports,
        image.code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 2,
            max_created: 4,
            return_gate: TERM,
            slice_ticks: 2048,
            max_slices: 4096,
        },
    )
    .unwrap();
    let call = |stub: u64, a, b, c, d| {
        rt.dispatch(
            tid,
            ((stub - IMPORT) / 8 + 1) as u32,
            stub + 4,
            [a, b, c, d, 0, 0],
        )
        .unwrap()
    };
    let word = |at| {
        machine
            .inspect(|m| {
                let mut b = [0; 8];
                m.read(at, &mut b).unwrap();
                u64::from_le_bytes(b)
            })
            .unwrap()
    };
    assert_eq!(
        call(create, DATA, 0, BASE + 0xb40, DATA + 64),
        Action::Return(0)
    );
    assert_eq!(call(join, word(DATA), DATA + 16, 0, 0), Action::Return(0));
    assert_eq!(word(DATA + 16), 1024f64.to_bits());
    assert_eq!(
        call(create, DATA + 8, 0, BASE + 0x9c4, DATA + 128),
        Action::Return(0)
    );
    assert_eq!(
        call(join, word(DATA + 8), DATA + 24, 0, 0),
        Action::Return(0)
    );
    assert_eq!(word(DATA + 24), 0x1234);
    assert_eq!(word(ctrl) & 0xffff_ffff, 2);
    assert_eq!(word(result), 81f64.to_bits());
    assert_eq!(word(DATA + 168), 0);
    rt.shutdown(Duration::from_secs(2)).unwrap();
}

#[test]
fn genuine_scalar_guest_worker_rejects_wrong_stack_and_thread_pointer() {
    let mut builder = ImportBuilder::new(IMPORT).unwrap();
    let create = builder.register("pthread_create").unwrap();
    let join = builder.register("pthread_join").unwrap();
    let gettid = builder.register("gettid").unwrap();
    let imports = Arc::new(builder.seal().unwrap());
    let bytes = elf();
    let cat = BTreeMap::from([("worker.so", bytes.as_slice())]);
    let modules = PreparedModules::prepare("worker.so", &cat, BASE, &BTreeSet::new()).unwrap();
    let img = modules
        .link(|n| imports.resolve(n))
        .unwrap()
        .catalog_image(b"main_worker_fixture", 1024 * 1024, 64)
        .unwrap();
    let mut m = img.memory;
    imports.map(&mut m).unwrap();
    m.map(DATA, 128, Permissions::RW, &[]).unwrap();
    m.map(TP, 64, Permissions::RW, &[]).unwrap();
    m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .unwrap();
    m.write(DATA + 64, &gettid.to_le_bytes()).unwrap();
    m.write(DATA + 16, &0xa5a5a5a5a5a5a5a5u64.to_le_bytes())
        .unwrap();
    let s = Arc::new(Services::new(SystemClocks));
    let tid = s.attach_serial(TP, &mut m).unwrap();
    let machine = Machine::new(m, 2).unwrap();
    let rt = ThreadRuntime::new(
        machine.clone(),
        s,
        imports,
        img.code,
        WorkerConfig {
            arena: ARENA,
            stack_size: 65536,
            max_workers: 1,
            max_created: 4,
            return_gate: TERM,
            slice_ticks: 2048,
            max_slices: 4096,
        },
    )
    .unwrap();
    let call = |stub: u64, a, b, c, d| {
        rt.dispatch(
            tid,
            ((stub - IMPORT) / 8 + 1) as u32,
            stub + 4,
            [a, b, c, d, 0, 0],
        )
    };
    let word = |at| {
        machine
            .inspect(|m| {
                let mut b = [0; 8];
                m.read(at, &mut b).unwrap();
                u64::from_le_bytes(b)
            })
            .unwrap()
    };
    for entry in [BASE + 0xbc0, BASE + 0xc00] {
        assert_eq!(
            call(create, DATA, 0, entry, DATA + 64).unwrap(),
            Action::Return(0)
        );
        let handle = word(DATA);
        assert!(
            matches!(
                call(join, handle, DATA + 16, 0, 0),
                Err(armr_bionic::workers::Error::InvalidStart)
            ),
            "{entry:x}"
        );
        assert_eq!(word(DATA + 16), 0xa5a5a5a5a5a5a5a5);
        assert!(machine
            .inspect(|m| m.read(handle, &mut [0; 1]).is_err())
            .unwrap());
    }
    rt.shutdown(Duration::from_secs(2)).unwrap();
}
