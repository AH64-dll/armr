//! Native loader oracle. Explicitly supplied original fixture ELFs only; no
//! arbitrary host paths, Android syscalls, or guest permissions are admitted.
use armr_cpu::{
    owned::{Exit, OwnedCpu, Registers},
    Arg,
};
use armr_elf::modules::{
    handles::Handles,
    libdl::{GuestLibDl, Import, Reply},
    runtime::{inspect::PhdrSnapshot, Open, Registry},
};
use armr_memory::{stack::GuestStack, AddressSpace, Permissions};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    io::Read,
};
const TID: u32 = 1;
const GATE: u64 = 0x7ff0_0000;
const IMPORT: u64 = GATE + 4096;
const AREA: u64 = 0x7dd0_0000;
const STACK: u64 = 0x7e00_0000;
const SLICES: u32 = 1024;
const STACK_COUNT: usize = 8;
const CALLS: [(&[u8], Import); 5] = [
    (b"dlopen", Import::Open),
    (b"dlsym", Import::Symbol),
    (b"dlclose", Import::Close),
    (b"dlerror", Import::Error),
    (b"dl_iterate_phdr", Import::Iterate),
];
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn read(p: &OsStr) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    File::open(p)
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut b)
        .map_err(err)?;
    if b.len() > 1 << 20 {
        return Err("fixture exceeds cap".into());
    }
    Ok(b)
}
struct Run<'a> {
    cpu: OwnedCpu,
    dl: GuestLibDl,
    stacks: Vec<GuestStack>,
    cat: BTreeMap<&'a str, &'a [u8]>,
    left: u32,
    ctors: u32,
    callbacks: u32,
}
impl Run<'_> {
    fn call(&mut self, depth: usize, pc: u64, args: &[Arg]) -> Result<u64, String> {
        let stack = self.stacks.get(depth).ok_or("guest nested call depth")?;
        let regs = self
            .cpu
            .prepare_call(pc, GATE, stack, args, 0)
            .map_err(err)?;
        self.drive(depth, regs)
    }
    fn drive(&mut self, depth: usize, mut regs: Registers) -> Result<u64, String> {
        let sp = regs.sp;
        loop {
            self.left = self
                .left
                .checked_sub(1)
                .ok_or("whole fixture execution budget")?;
            match self.cpu.run(&mut regs, 2048).map_err(err)?.exit {
                Exit::Budget => {}
                Exit::Svc(7) if regs.pc == GATE + 4 && regs.sp == sp => return Ok(regs.x[0]),
                Exit::Svc(n)
                    if (1..=CALLS.len() as u32).contains(&n)
                        && regs.pc == IMPORT + u64::from(n - 1) * 8 + 4 =>
                {
                    let import = CALLS[n as usize - 1].1;
                    let r = self
                        .dl
                        .dispatch(
                            TID,
                            import,
                            [regs.x[0], regs.x[1]],
                            &self.cat,
                            self.cpu.memory_mut(),
                        )
                        .map_err(err)?;
                    regs.x[0] = self.reply(depth, r)?;
                }
                e => return Err(format!("unexpected guest exit {e:?}")),
            }
        }
    }
    fn reply(&mut self, depth: usize, mut r: Reply) -> Result<u64, String> {
        loop {
            match r {
                Reply::Return(v) => return Ok(v),
                Reply::Initializer { token, pc } => {
                    self.ctors += 1;
                    if let Err(e) = self.call(depth + 1, pc, &[]) {
                        self.dl
                            .fail_initializer(TID, token, self.cpu.memory_mut())
                            .map_err(err)?;
                        return Err(e);
                    }
                    r = self
                        .dl
                        .initializer_returned(TID, token, pc, self.cpu.memory())
                        .map_err(err)?;
                }
                Reply::Iterate {
                    callback,
                    data,
                    snapshot,
                } => {
                    for index in 0..snapshot.len() {
                        let ptr = AREA + 4096 + (depth as u64) * 64;
                        let args = snapshot
                            .stage_next(index, self.cpu.memory_mut(), ptr, data)
                            .map_err(err)?
                            .ok_or("lost callback row")?
                            .map(Arg::Gpr);
                        self.callbacks += 1;
                        let v = self.call(depth + 1, callback, &args)?;
                        if let Some(r) = PhdrSnapshot::callback_result(v) {
                            return Ok(r);
                        }
                    }
                    return Ok(0);
                }
            }
        }
    }
}
fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let mut startup = false;
    let mut nested = false;
    let mut fault = false;
    while let Some(arg) = args.first() {
        if arg == "--startup" && !startup {
            startup = true;
            args.remove(0);
        } else if arg == "--nested" && !nested {
            nested = true;
            args.remove(0);
        } else if arg == "--nested-fault" && !fault {
            fault = true;
            args.remove(0);
        } else {
            break;
        }
    }
    if fault && (!nested || startup) {
        return Err("nested fault requires --nested without --startup".into());
    }
    if args.len() != if nested { 4 } else { 3 } {
        return Err(
            "fixture_reentrant [--startup] [--nested] <root.so> <plugin.so> <dep.so> [nested.so]"
                .into(),
        );
    }
    let blobs = args
        .iter()
        .map(|p| read(p))
        .collect::<Result<Vec<_>, _>>()?;
    let names = ["root.so", "plugin.so", "dep.so", "nested.so"];
    let cat = names
        .into_iter()
        .zip(blobs.iter().map(Vec::as_slice))
        .collect::<BTreeMap<_, _>>();
    let mut mem = AddressSpace::new(8 << 20, 256);
    mem.map(GATE, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    let host = CALLS
        .iter()
        .enumerate()
        .map(|(i, (n, _))| (n.to_vec(), IMPORT + i as u64 * 8))
        .collect::<BTreeMap<_, _>>();
    let mut stubs = Vec::new();
    for i in 1..=CALLS.len() {
        stubs.extend_from_slice(&(0xd4000001u32 | ((i as u32) << 5)).to_le_bytes());
        stubs.extend_from_slice(&0xd65f03c0u32.to_le_bytes());
    }
    mem.map(IMPORT, stubs.len(), Permissions::RX, &stubs)
        .map_err(err)?;
    mem.map(AREA, 8192, Permissions::RW, &[]).map_err(err)?;
    let mut stacks = Vec::new();
    for i in 0..STACK_COUNT {
        stacks.push(GuestStack::map(&mut mem, STACK + i as u64 * 65536, 32768).map_err(err)?);
    }
    let mut reg = Registry::new(0x10000000).map_err(err)?;
    let Open::Staged(t) = reg
        .stage(
            "root.so",
            &cat,
            &BTreeSet::from(["libdl.so"]),
            |k| host.get(k).copied(),
            &mut mem,
        )
        .map_err(err)?
    else {
        return Err("new root expected".into());
    };
    let host = BTreeMap::from([("libdl.so".to_owned(), host)]);
    let h = if startup {
        Handles::new_startup(reg, t, TID, host, AREA + 0x10000, 128, 4096)
    } else {
        reg.commit(t, &mem).map_err(err)?;
        Handles::new(reg, host, AREA + 0x10000, 128, 4096)
    }
    .map_err(err)?;
    let mut dl = GuestLibDl::new(h);
    dl.attach_thread(TID, AREA, &mem).map_err(err)?;
    let mut run = Run {
        cpu: OwnedCpu::new(mem).map_err(err)?,
        dl,
        stacks,
        cat,
        left: SLICES,
        ctors: 0,
        callbacks: 0,
    };
    if startup {
        let r = run
            .dl
            .start_initializers(TID, t, run.cpu.memory())
            .map_err(err)?;
        if run.reply(0, r)? != 0 {
            return Err("startup completion did not balance".into());
        }
    }
    let entry = run
        .dl
        .handles()
        .registry()
        .export("root.so", b"fixture_reentrant")
        .ok_or("missing root entry")?;
    let before = run.cpu.memory().mapped_bytes();
    let result = run.call(0, entry, &[]);
    if fault {
        let e = result
            .err()
            .ok_or("injected guest exception falsely succeeded")?;
        if !e.contains("Exception")
            || run.ctors != 2
            || run.callbacks != 7
            || run.dl.handles().registry().has_pending()
            || run.cpu.memory().mapped_bytes() != before
            || run
                .dl
                .handles()
                .registry()
                .committed_names()
                .collect::<Vec<_>>()
                != ["root.so"]
        {
            return Err(format!("nested failure not fully reclaimed: {e}"));
        }
        let mut addr = AREA + 512;
        for name in [b"plugin.so\0" as &[u8], b"nested.so\0"] {
            run.cpu.memory_mut().write(addr, name).map_err(err)?;
            if !matches!(
                run.dl
                    .dispatch(TID, Import::Open, [addr, 2], &run.cat, run.cpu.memory_mut())
                    .map_err(err)?,
                Reply::Return(0)
            ) {
                return Err("faulted graph reloaded".into());
            }
            addr += 32;
        }
        run.dl.detach_thread(TID).map_err(err)?;
        if run.dl.discard_for_exit(run.cpu.memory_mut()).map_err(err)? != 0
            || run.cpu.memory().mapped_bytes() != before
        {
            return Err("nested fault leaked handle or memory".into());
        }
        println!("ARMR_OWNED_NESTED_FAULT guest_exception=true constructors=2 callbacks=7 parent_child_rolled_back=true quarantined=true no_leak=true synthetic=true");
        return Ok(());
    }
    let v = result?;
    let expected_ctors = 1 + u32::from(startup) + u32::from(nested);
    let expected_callbacks = if nested { 7 } else { 3 };
    if (v, run.ctors, run.callbacks) != (79, expected_ctors, expected_callbacks) {
        return Err(format!(
            "guest result {v}, ctors {}, callbacks {}",
            run.ctors, run.callbacks
        ));
    }
    run.dl.detach_thread(TID).map_err(err)?;
    if run.dl.discard_for_exit(run.cpu.memory_mut()).map_err(err)? != 1 {
        return Err("incorrect retained ref cleanup".into());
    }
    if nested {
        println!("ARMR_OWNED_NESTED result=79 startup={startup} constructors={expected_ctors} callbacks={expected_callbacks} discarded_handles=1 fresh_child=true ancestor_binding=true synthetic=true")
    } else if startup {
        println!("ARMR_OWNED_STARTUP result=79 constructors=2 callbacks=3 discarded_handles=1 root_and_dependency_reentrant=true synthetic=true")
    } else {
        println!("ARMR_OWNED_REENTRANT result=79 constructors=1 callbacks=3 discarded_handles=1 reentrant=true synthetic=true")
    }
    Ok(())
}
