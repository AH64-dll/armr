//! Execute a compiler-protected original guest under actual ARMR. No guard
//! value is printed, no protection is disabled, no external APK is loaded.
use armr_bionic::{
    imports::{Error as ImportError, ImportBuilder},
    workers::{Error as WorkerError, ThreadRuntime, WorkerConfig},
    DispatchError, Errno, Services,
};
use armr_cpu::{
    owned::{shared::Machine, Exit, OwnedCpu},
    Arg,
};
use armr_elf::modules::{
    handles::Handles,
    host::HostBindings,
    probe::Disposition,
    runtime::{Open, Registry},
    PreparedModules,
};
use armr_memory::{stack::GuestStack, AddressSpace, Permissions};
use armr_platform::{SystemClocks, Wait};
use std::{collections::BTreeMap, fs::File, io::Read, sync::Arc, time::Duration};
const BASE: u64 = 0x1000_0000;
const GATE: u64 = 0x7000_0000;
const FAIL: u64 = 0x7000_1000;
const PROBE: u64 = 0x7000_2000;
const STACK: u64 = 0x7100_0000;
const TLS: u64 = 0x7200_0000;
const GUARD: u64 = 0x7200_1000;
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scenario {
    Protected,
    Mismatch,
    Write,
    Tls,
    SharedMismatch,
}
fn run(bytes: &[u8], scenario: Scenario) -> Result<(), String> {
    let svc = Arc::new(Services::new(SystemClocks));
    let mut mem = AddressSpace::new(4 << 20, 128);
    let guard = svc
        .install_global_stack_guard(GUARD, &mut mem)
        .map_err(err)?;
    mem.map(TLS, 64, Permissions::RW, &[]).map_err(err)?;
    let tid = svc.attach_serial(TLS, &mut mem).map_err(err)?;
    if svc.global_stack_guard_address(&mem).map_err(err)? != guard {
        return Err("guard data provenance failed".into());
    }
    let mut builder = ImportBuilder::new(FAIL).map_err(err)?;
    if builder.register("__stack_chk_fail").map_err(err)? != FAIL {
        return Err("wrong actual fail cell".into());
    }
    let imports = builder.seal().map_err(err)?;
    imports.map(&mut mem).map_err(err)?;
    mem.map(GATE, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    // Only this first-party fixture callback is granted, not an arbitrary SVC.
    let mut probe = vec![];
    probe.extend_from_slice(&(0xd4000001u32 | (100 << 5)).to_le_bytes());
    probe.extend_from_slice(&0xd65f03c0u32.to_le_bytes());
    mem.map(PROBE, 8, Permissions::RX, &probe).map_err(err)?;
    let mut host = HostBindings::new(BTreeMap::from([
        (
            "libc.so".into(),
            BTreeMap::from([
                (b"__stack_chk_guard".to_vec(), guard),
                (b"__stack_chk_fail".to_vec(), FAIL),
            ]),
        ),
        (
            "fixtureprobe.so".into(),
            BTreeMap::from([(b"armr_guard_checkpoint".to_vec(), PROBE)]),
        ),
    ]))
    .map_err(err)?;
    for n in [b"__stack_chk_guard".as_slice(), b"__stack_chk_fail"] {
        host.authorize_version("libc.so", n, b"LIBC").map_err(err)?;
    }
    let cat = BTreeMap::from([("root.so", bytes)]);
    let plans =
        PreparedModules::prepare("root.so", &cat, BASE, &host.dependencies()).map_err(err)?;
    let inspect = plans.inspect_bindings(&host).map_err(err)?;
    let requirements = &inspect.modules[0].bindings;
    if requirements.len() != 3
        || requirements
            .iter()
            .any(|b| b.disposition != Disposition::HostGrant)
    {
        return Err("actual compiler imports not exactly granted".into());
    }
    let mut registry = Registry::new(BASE).map_err(err)?;
    let Open::Staged(token) = registry
        .stage_bound("root.so", &cat, &host, &mut mem)
        .map_err(err)?
    else {
        return Err("expected fresh ELF".into());
    };
    registry.commit(token, &mem).map_err(err)?;
    let stack = GuestStack::map(&mut mem, STACK, 32768).map_err(err)?;
    if scenario == Scenario::SharedMismatch {
        return shared_mismatch(mem, registry, host, svc, imports, tid, stack);
    }
    let export = match scenario {
        Scenario::Protected | Scenario::Mismatch => b"fixture_protected".as_slice(),
        Scenario::Write => b"fixture_guard_write",
        Scenario::Tls => b"fixture_tls_matches",
        Scenario::SharedMismatch => unreachable!("handled above"),
    };
    let pc = registry
        .export("root.so", export)
        .ok_or("missing exact original export")?;
    let mut cpu = OwnedCpu::new(mem).map_err(err)?;
    let mut regs = cpu
        .prepare_call(pc, GATE, &stack, &[Arg::Gpr(9)], TLS)
        .map_err(err)?;
    let mut callbacks = 0;
    for _ in 0..64 {
        match cpu.run(&mut regs, 2048).map_err(err)?.exit {
            Exit::Budget => continue,
            Exit::Svc(100) if regs.pc == PROBE + 4 => {
                if !matches!(scenario, Scenario::Protected | Scenario::Mismatch)
                    || callbacks != 0
                    || regs.x[1] != 32
                    || regs.x[0] < STACK
                    || regs.x[0]
                        .checked_add(32)
                        .is_none_or(|end| end > stack.top())
                {
                    return Err("invalid actual protected frame callback".into());
                }
                stack.validate_sp(cpu.memory(), regs.sp).map_err(err)?;
                let mut local = [0; 32];
                cpu.memory().read(regs.x[0], &mut local).map_err(err)?;
                if local.iter().enumerate().any(|(i, &v)| v != 9 + i as u8) {
                    return Err("protected frame contents incorrect".into());
                }
                callbacks += 1;
                if scenario == Scenario::Mismatch {
                    // Deliberate corruption by the *trusted test owner* in a
                    // disposable original fixture. Normal guest services may
                    // not alter this readonly symbol. Resume solely to prove
                    // the actual compiled guard comparison terminates failure.
                    let mut wrong = [0; 8];
                    cpu.memory().read(guard, &mut wrong).map_err(err)?;
                    wrong[1] ^= 1;
                    cpu.memory_mut()
                        .protect(guard, Permissions::RW)
                        .map_err(err)?;
                    cpu.memory_mut().write(guard, &wrong).map_err(err)?;
                    cpu.memory_mut()
                        .protect(guard, Permissions::R)
                        .map_err(err)?;
                    if svc.global_stack_guard_address(cpu.memory()) != Err(Errno::FAULT) {
                        return Err("corrupt guard receipt accepted".into());
                    }
                }
                regs.x[0] = local.iter().map(|&v| u64::from(v)).sum();
            }
            Exit::Svc(1) if regs.pc == FAIL + 4 => {
                if scenario != Scenario::Mismatch || callbacks != 1 {
                    return Err("unexpected compiler guard failure".into());
                }
                let outcome = imports.dispatch(1, regs.pc, [0; 6], tid, &svc, cpu.memory_mut());
                if outcome != Err(ImportError::Dispatch(DispatchError::StackProtection))
                    || !matches!(
                        svc.stop.wait(Duration::ZERO).map_err(err)?,
                        Wait::Interrupted(_)
                    )
                {
                    return Err("stack failure returned or failed to stop waits".into());
                }
                // This serial owner terminates the session, never continues
                // through the compiler's noreturn failure branch.
                cpu.stop_token().request();
                if cpu.run(&mut regs, 64).map_err(err)?.exit != Exit::Cancelled {
                    return Err("failed guest continued after Stop".into());
                }
                return Ok(());
            }
            Exit::Svc(7) if regs.pc == GATE + 4 && regs.sp == stack.top() => {
                if (scenario == Scenario::Protected && callbacks == 1 && regs.x[0] == 833)
                    || (scenario == Scenario::Tls && callbacks == 0 && regs.x[0] == 1)
                {
                    return Ok(());
                }
                return Err("unexpected normal return".into());
            }
            Exit::Fault { access: 1, address }
                if scenario == Scenario::Write && address == guard =>
            {
                if svc.global_stack_guard_address(cpu.memory()).map_err(err)? != guard {
                    return Err("readonly guard changed on write".into());
                }
                return Ok(());
            }
            other => return Err(format!("unexpected guest exit {other:?}")),
        }
    }
    Err("guest slice limit".into())
}
// Two actual shared processors use the same one-way session Stop. This is
// serialized guest slices, not a claim of parallel CPU execution throughput.
fn shared_mismatch(
    mut mem: AddressSpace,
    registry: Registry,
    host: HostBindings,
    svc: Arc<Services<SystemClocks>>,
    imports: armr_bionic::imports::Imports,
    tid: u32,
    stack: GuestStack,
) -> Result<(), String> {
    let guard = svc.global_stack_guard_address(&mem).map_err(err)?;
    const TLS2: u64 = TLS + 0x2000;
    const STACK2: u64 = STACK + 0x10000;
    const SHARED_GATE: u64 = GATE + 0x3000;
    mem.map(TLS2, 64, Permissions::RW, &[]).map_err(err)?;
    let _tid2 = svc.attach_serial(TLS2, &mut mem).map_err(err)?;
    let other_stack = GuestStack::map(&mut mem, STACK2, 32768).map_err(err)?;
    mem.map(
        SHARED_GATE,
        4,
        Permissions::RX,
        &0xd4000001u32.to_le_bytes(),
    )
    .map_err(err)?;
    let mut handles = Handles::new_bound(registry, host, 0x76000000, 8, 4096).map_err(err)?;
    handles.attach_thread(tid).map_err(err)?;
    let code = handles.code_map(tid, &mem).map_err(err)?;
    let entry = handles
        .registry()
        .export("root.so", b"fixture_protected")
        .ok_or("missing shared protected export")?;
    let tls_entry = handles
        .registry()
        .export("root.so", b"fixture_tls_matches")
        .ok_or("missing second TLS export")?;
    let machine = Machine::new(mem, 2).map_err(err)?;
    let runtime = ThreadRuntime::new(
        machine.clone(),
        svc.clone(),
        Arc::new(imports),
        code,
        WorkerConfig {
            arena: 0x78000000,
            stack_size: 32768,
            max_workers: 1,
            max_created: 8,
            return_gate: SHARED_GATE,
            slice_ticks: 2048,
            max_slices: 64,
        },
    )
    .map_err(err)?;
    let mut first = machine.attach().map_err(err)?;
    let mut second = machine.attach().map_err(err)?;
    let mut other = second
        .prepare_call(tls_entry, SHARED_GATE, &other_stack, &[], TLS2)
        .map_err(err)?;
    if second.run(&mut other, 2048).map_err(err)?.exit != Exit::Svc(0)
        || other.pc != SHARED_GATE + 4
        || other.x[0] != 1
    {
        return Err("second shared TLS owner failed before Stop".into());
    }
    other = second
        .prepare_call(tls_entry, SHARED_GATE, &other_stack, &[], TLS2)
        .map_err(err)?;
    let mut regs = first
        .prepare_call(entry, SHARED_GATE, &stack, &[Arg::Gpr(9)], TLS)
        .map_err(err)?;
    let mut callbacks = 0;
    for _ in 0..64 {
        match first.run(&mut regs, 2048).map_err(err)?.exit {
            Exit::Budget => continue,
            Exit::Svc(100) if regs.pc == PROBE + 4 && callbacks == 0 => {
                if regs.x[1] != 32
                    || regs.x[0] < STACK
                    || regs.x[0]
                        .checked_add(32)
                        .is_none_or(|end| end > stack.top())
                {
                    return Err("shared checkpoint rejected".into());
                }
                let local = machine
                    .inspect(|m| {
                        let mut b = [0; 32];
                        m.read(regs.x[0], &mut b)?;
                        Ok::<_, armr_memory::Fault>(b)
                    })
                    .map_err(err)?
                    .map_err(err)?;
                if local.iter().enumerate().any(|(i, &v)| v != 9 + i as u8) {
                    return Err("shared protected frame mismatch".into());
                }
                machine
                    .edit(|m| {
                        let mut wrong = [0; 8];
                        m.read(guard, &mut wrong)?;
                        wrong[1] ^= 1;
                        m.protect(guard, Permissions::RW)?;
                        m.write(guard, &wrong)?;
                        m.protect(guard, Permissions::R)
                    })
                    .map_err(err)?
                    .map_err(err)?;
                regs.x[0] = local.iter().map(|&v| u64::from(v)).sum();
                callbacks += 1;
            }
            Exit::Svc(1) if regs.pc == FAIL + 4 && callbacks == 1 => {
                let result = runtime.dispatch(tid, 1, regs.pc, [0; 6]);
                if !matches!(
                    result,
                    Err(WorkerError::Import(ImportError::Dispatch(
                        DispatchError::StackProtection
                    )))
                ) {
                    return Err(format!("shared failure not terminal: {result:?}"));
                }
                if first.run(&mut regs, 64).map_err(err)?.exit != Exit::Cancelled
                    || second.run(&mut other, 64).map_err(err)?.exit != Exit::Cancelled
                {
                    return Err("shared process not stopped across processors".into());
                }
                runtime.shutdown(Duration::from_secs(1)).map_err(err)?;
                return Ok(());
            }
            other => return Err(format!("unexpected shared exit {other:?}")),
        }
    }
    Err("shared stack failure slice limit".into())
}
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 1 {
        return Err("stack-protector-abi <original global.so>".into());
    }
    let mut bytes = vec![];
    File::open(&args[0])
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() > 1 << 20 {
        return Err("oversized original fixture".into());
    }
    for scenario in [
        Scenario::Protected,
        Scenario::Tls,
        Scenario::Write,
        Scenario::Mismatch,
        Scenario::SharedMismatch,
    ] {
        run(&bytes, scenario)?;
    }
    println!("ARMR_OWNED_STACK_PROTECTION protected_return=833 tp_guard_matches=true readonly_guard_fault=true actual_compiler_failure_terminal=true shared_two_processors_stop=true stop=true synthetic=true");
    Ok(())
}
