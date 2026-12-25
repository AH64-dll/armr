//! Fixed original guest worker/JNI route; not a generic ELF/APK executor.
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
use armr_native_activity::workers::WorkerVm;
use armr_platform::SystemClocks;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    sync::Arc,
    time::Duration,
};
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn main() -> Result<(), String> {
    const IMPORT: u64 = 0x2000_0000;
    const VM: u64 = 0x3100_0000;
    const ENV_ARENA: u64 = 0x3200_0000;
    const TERM: u64 = 0x4000_0000;
    const WORKERS: u64 = 0x5000_0000;
    const TP: u64 = 0x6000_0000;
    const STACK: u64 = 0x7000_0000;
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("original ARM64 worker ELF required")?;
    if args.next().is_some() {
        return Err("one ELF path only".into());
    }
    let mut bytes = vec![];
    std::fs::File::open(path)
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() > 1 << 20
        || format!("{:x}", Sha256::digest(&bytes))
            != "2b83e342e4563f4ce543d9492dba0796eba42773591996aac9f20fbc6045ae79"
    {
        return Err("not the original compiled worker fixture".into());
    }
    let mut builder = ImportBuilder::new(IMPORT).map_err(err)?;
    for name in ["pthread_create", "pthread_join"] {
        builder.register(name).map_err(err)?;
    }
    let imports = Arc::new(builder.seal().map_err(err)?);
    let cat = BTreeMap::from([("libarmrfixture.so", bytes.as_slice())]);
    let plan = PreparedModules::prepare("libarmrfixture.so", &cat, 0x1000_0000, &BTreeSet::new())
        .map_err(err)?;
    let set = plan.link(|n| imports.resolve(n)).map_err(err)?;
    let img = set
        .catalog_image(b"JNI_OnLoad", 4 << 20, 256)
        .map_err(err)?;
    if !img.initializers.is_empty() || !img.finalizers.is_empty() {
        return Err("unexpected fixture hooks".into());
    }
    let mut mem = img.memory;
    imports.map(&mut mem).map_err(err)?;
    mem.map(TP, 64, Permissions::RW, &[]).map_err(err)?;
    mem.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .map_err(err)?;
    let stack = GuestStack::map(&mut mem, STACK, 65536).map_err(err)?;
    let svc = Arc::new(Services::new(SystemClocks));
    let tid = svc.attach_serial(TP, &mut mem).map_err(err)?;
    let hooks = Arc::new(WorkerVm::install(&mut mem, VM, ENV_ARENA).map_err(err)?);
    let machine = Machine::new(mem, 3).map_err(err)?;
    hooks.admit_primary(tid, TP, &machine).map_err(err)?;
    let runtime = ThreadRuntime::new_with_hooks(
        machine.clone(),
        svc.clone(),
        imports,
        img.code,
        WorkerConfig {
            arena: WORKERS,
            stack_size: 65536,
            max_workers: 2,
            max_created: 8,
            return_gate: TERM,
            slice_ticks: 4096,
            max_slices: 128,
        },
        None,
        hooks.clone(),
    )
    .map_err(err)?;
    let mut cpu = machine.attach().map_err(err)?;
    let mut regs = cpu
        .prepare_call(
            img.entry,
            TERM,
            &stack,
            &[Arg::Gpr(hooks.pointer()), Arg::Gpr(0)],
            TP,
        )
        .map_err(err)?;
    let mut balanced = false;
    let result = (|| {
        for _ in 0..128 {
            match cpu.run(&mut regs, 4096).map_err(err)?.exit {
                Exit::Svc(0) if regs.pc == TERM + 4 && regs.sp == stack.top() => {
                    balanced = true;
                    break;
                }
                Exit::Svc(imm) => match runtime
                    .dispatch_frame(tid, imm, &mut cpu, &regs, &stack)
                    .map_err(err)?
                {
                    Action::Return(v) => regs.x[0] = v,
                    Action::Exit(_) => return Err("unexpected primary exit".into()),
                },
                Exit::Budget => {}
                other => return Err(format!("guest exit: {other:?}")),
            }
        }
        if !balanced || regs.x[0] as u32 != 0x10006 {
            return Err(format!(
                "JNI_OnLoad did not prove both worker lifecycles: x0={:x} stats={:?}",
                regs.x[0],
                hooks.observed()
            ));
        }
        Ok(())
    })();
    runtime.shutdown(Duration::from_secs(3)).map_err(err)?;
    hooks.retire_primary(tid, TP, &machine).map_err(err)?;
    svc.detach_thread(tid, true, &machine).map_err(err)?;
    result?;
    let s = hooks.observed().map_err(err)?;
    if (
        s.workers_admitted,
        s.worker_attaches,
        s.guest_detaches,
        s.worker_finishes,
        s.implicit_detaches,
        s.active,
        s.references,
    ) != (2, 3, 2, 2, 1, 0, 0)
    {
        return Err(format!("unexpected worker receipt {s:?}"));
    }
    if hooks.close(&machine).map_err(err)? != 0
        || hooks.close(&machine).is_ok()
        || machine
            .inspect(|m| m.check_read(VM, 8).is_ok())
            .map_err(err)?
    {
        return Err("VM teardown did not retire table exactly once".into());
    }
    println!("ARMR_GUEST_WORKER_JNI PASS created_joined=2 attached=3 explicit_detaches=2 redundant_detach=noop refused_version=-3 initially_detached=-2 fresh_env_after_reattach=true shared_global=true exception_isolated=true implicit_exit_cleanup=1 owners_after=0 refs_after=0");
    Ok(())
}
