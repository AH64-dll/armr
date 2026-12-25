//! Original synthetic root and plugin only. No host dlopen, OS path search, raw
//! syscalls, external game bytes or unbounded scheduling. Not a native sandbox.
use armr_cpu::owned::{Exit, OwnedCpu};
use armr_elf::{
    modules::{
        handles::{Handles, OpenReply},
        runtime::{Open, Registry},
    },
    LoadPlan,
};
use armr_memory::{stack::GuestStack, AddressSpace, Permissions};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsStr,
    fs::File,
    io::Read,
};
const BASE: u64 = 0x1000_0000;
const GATE: u64 = 0x7ff0_0000;
const LIBDL: u64 = GATE + 0x1000;
const TID: u32 = 1;
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn file(name: &OsStr) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    File::open(name)
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut b)
        .map_err(err)?;
    if b.len() > 1 << 20 {
        return Err("synthetic input exceeds 1 MiB".into());
    }
    Ok(b)
}
fn cstr(mem: &AddressSpace, ptr: u64) -> Result<Vec<u8>, String> {
    if ptr == 0 {
        return Err("unexpected null string".into());
    }
    let mut s = Vec::new();
    let mut b = [0];
    for n in 0..4096 {
        mem.read(ptr.checked_add(n).ok_or("string overflow")?, &mut b)
            .map_err(err)?;
        if b[0] == 0 {
            return Ok(s);
        }
        s.push(b[0]);
    }
    Err("unbounded guest string".into())
}
fn call_lifecycle(cpu: &mut OwnedCpu, stack: &GuestStack, pc: u64) -> Result<(), String> {
    let mut r = cpu.prepare_call(pc, GATE, stack, &[], 0).map_err(err)?;
    let sp = r.sp;
    let result = cpu.run(&mut r, 512).map_err(err)?;
    if result.exit != Exit::Svc(7) || r.pc != GATE + 4 || r.sp != sp {
        return Err("lifecycle did not return to owned address with balanced SP".into());
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: fixture_dlopen <owned root.elf> <owned plugin.elf>".into());
    }
    let root = file(&args[0])?;
    let plugin = file(&args[1])?;
    let catalog = BTreeMap::from([
        ("root.so", root.as_slice()),
        ("plugin.so", plugin.as_slice()),
    ]);
    let mut host = BTreeMap::new();
    let mut gate_bytes = Vec::new();
    for (i, name) in [b"dlopen" as &[u8], b"dlsym", b"dlclose"]
        .into_iter()
        .enumerate()
    {
        host.insert(name.to_vec(), LIBDL + (i as u64) * 8);
        gate_bytes.extend_from_slice(&(0xd4000001u32 | (((i as u32) + 1) << 5)).to_le_bytes());
        gate_bytes.extend_from_slice(&0xd65f03c0u32.to_le_bytes());
    }
    let mut m = AddressSpace::new(8 << 20, 128);
    m.map(GATE, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    m.map(LIBDL, gate_bytes.len(), Permissions::RX, &gate_bytes)
        .map_err(err)?;
    let main_stack = GuestStack::map(&mut m, 0x7f00_0000, 32768).map_err(err)?;
    let init_stack = GuestStack::map(&mut m, 0x7e00_0000, 32768).map_err(err)?;
    let entry = LoadPlan::parse(&root, BASE)
        .map_err(err)?
        .entry()
        .ok_or("missing root entry")?;
    let mut r = Registry::new(BASE).map_err(err)?;
    let Open::Staged(t) = r
        .stage(
            "root.so",
            &catalog,
            &BTreeSet::from(["libdl.so"]),
            |s| host.get(s).copied(),
            &mut m,
        )
        .map_err(err)?
    else {
        return Err("root was already initialized".into());
    };
    let mut cpu = OwnedCpu::new(m).map_err(err)?;
    while let Some(pc) = r.next_initializer(t).map_err(err)? {
        call_lifecycle(&mut cpu, &init_stack, pc)?;
        r.initializer_returned(t, pc).map_err(err)?;
    }
    r.commit(t, cpu.memory()).map_err(err)?;
    let mut dl = Handles::new(
        r,
        BTreeMap::from([("libdl.so".into(), host)]),
        0x7dd0_0000,
        8,
        4096,
    )
    .map_err(err)?;
    dl.attach_thread(TID).map_err(err)?;
    let mut regs = cpu
        .prepare_call(entry, GATE, &main_stack, &[], 0)
        .map_err(err)?;
    let sp = regs.sp;
    let mut counts = [0; 3];
    let mut ctors = 0;
    let mut root_return = None;
    for _ in 0..32 {
        let out = cpu.run(&mut regs, 1024).map_err(err)?;
        match out.exit {
            Exit::Svc(7) if regs.pc == GATE + 4 && regs.sp == sp => {
                root_return = Some(regs.x[0]);
                break;
            }
            Exit::Svc(k @ 1..=3) if regs.pc == LIBDL + u64::from(k - 1) * 8 + 4 => {
                counts[(k - 1) as usize] += 1;
                regs.x[0] = match k {
                    1 => {
                        let name = if regs.x[0] == 0 {
                            None
                        } else {
                            Some(cstr(cpu.memory(), regs.x[0])?)
                        };
                        let flags = u32::try_from(regs.x[1]).map_err(err)?;
                        let mut reply = dl
                            .open(TID, name.as_deref(), flags, &catalog, cpu.memory_mut())
                            .map_err(err)?;
                        loop {
                            match reply {
                                OpenReply::Handle(h) => break h,
                                OpenReply::CallInitializer { token, address } => {
                                    call_lifecycle(&mut cpu, &init_stack, address)?;
                                    ctors += 1;
                                    reply = dl
                                        .initializer_returned(TID, token, address, cpu.memory())
                                        .map_err(err)?;
                                }
                            }
                        }
                    }
                    2 => {
                        let name = cstr(cpu.memory(), regs.x[1])?;
                        dl.symbol(TID, regs.x[0], &name, cpu.memory())
                            .map_err(err)?
                    }
                    3 => {
                        dl.close(TID, regs.x[0], cpu.memory_mut()).map_err(err)?;
                        0
                    }
                    _ => unreachable!(),
                };
            }
            Exit::Budget => {}
            other => return Err(format!("not an authorized guest return/import: {other:?}")),
        }
    }
    if root_return != Some(57) || counts != [1, 1, 1] || ctors != 1 {
        return Err(format!(
            "unexpected root result {root_return:?}, imports {counts:?}, ctors {ctors}"
        ));
    }
    let plugin_data = BASE + (1u64 << 32) + 0x1000;
    let mut b = [0; 8];
    cpu.memory().read(plugin_data, &mut b).map_err(err)?;
    if u64::from_le_bytes(b) != 0x93 {
        return Err("plugin constructor did not write its marker".into());
    }
    let dtors: Vec<_> = dl.registry().finalizers().collect();
    if dtors.len() != 1 {
        return Err("missing plugin finalizer".into());
    }
    call_lifecycle(&mut cpu, &init_stack, dtors[0])?;
    cpu.memory().read(plugin_data, &mut b).map_err(err)?;
    if u64::from_le_bytes(b) != 0x71 {
        return Err("plugin finalizer did not write its marker".into());
    }
    println!("ARMR_OWNED_DLOPEN imports=open,symbol,close guest_function_return=57 constructor=0x93 destructor=0x71 synthetic=true");
    Ok(())
}
