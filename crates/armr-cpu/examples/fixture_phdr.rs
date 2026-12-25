//! Explicit original pair only; a bounded control, not an APK sandbox.
use armr_cpu::{
    owned::{Exit, OwnedCpu, Registers},
    Arg,
};
use armr_elf::modules::runtime::{inspect::PhdrSnapshot, Open, Registry};
use armr_memory::{stack::GuestStack, AddressSpace, Permissions};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    io::Read,
};
const GATE: u64 = 0x69000000;
const IMPORT: u64 = GATE + 4096;
const SCRATCH: u64 = GATE + 8192;
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn read(path: &OsStr) -> Result<Vec<u8>, String> {
    let mut b = vec![];
    File::open(path)
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut b)
        .map_err(err)?;
    if b.len() > 1 << 20 {
        return Err("owned input over 1 MiB".into());
    }
    Ok(b)
}
struct Run {
    cpu: OwnedCpu,
    reg: Registry,
    callbacks: GuestStack,
    visited: u32,
    lookups: u32,
    left: u32,
}
impl Run {
    fn drive(&mut self, mut regs: Registers, nested: bool) -> Result<u64, String> {
        let sp = regs.sp;
        loop {
            self.left = self
                .left
                .checked_sub(1)
                .ok_or("fixture overall slice budget")?;
            let exit = self.cpu.run(&mut regs, 1024).map_err(err)?.exit;
            match (exit, regs.pc) {
                (Exit::Svc(7), pc) if pc == GATE + 4 && regs.sp == sp => return Ok(regs.x[0]),
                (Exit::Svc(2), pc) if pc == IMPORT + 12 => {
                    self.lookups += 1;
                    regs.x[0] = self
                        .reg
                        .dladdr(self.cpu.memory_mut(), regs.x[0], regs.x[1])
                        .map_err(err)? as u64;
                }
                (Exit::Svc(1), pc) if pc == IMPORT + 4 && !nested => {
                    let snap = self.reg.phdr_snapshot(self.cpu.memory()).map_err(err)?;
                    let cb = regs.x[0];
                    let data = regs.x[1];
                    let mut ret = 0;
                    for i in 0..snap.len() {
                        let vals = snap
                            .stage_next(i, self.cpu.memory_mut(), SCRATCH, data)
                            .map_err(err)?
                            .ok_or("lost row")?;
                        let args = vals.map(Arg::Gpr);
                        let r = self
                            .cpu
                            .prepare_call(cb, GATE, &self.callbacks, &args, 0)
                            .map_err(err)?;
                        self.visited += 1;
                        if let Some(v) = PhdrSnapshot::callback_result(self.drive(r, true)?) {
                            ret = v;
                            break;
                        }
                    }
                    regs.x[0] = ret;
                }
                (Exit::Budget, _) => {}
                _ => {
                    return Err(format!(
                        "unexpected guest exit or ungranted import: {exit:?} pc={:#x}",
                        regs.pc
                    ))
                }
            }
        }
    }
}
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 2 {
        return Err("fixture_phdr <owned root.so> <dep.so>".into());
    }
    let root = read(&args[0])?;
    let dep = read(&args[1])?;
    let cat = BTreeMap::from([("root.so", root.as_slice()), ("dep.so", dep.as_slice())]);
    let mut m = AddressSpace::new(8 << 20, 128);
    m.map(GATE, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    let gates = [0xd4000021u32, 0xd65f03c0, 0xd4000041, 0xd65f03c0]
        .map(u32::to_le_bytes)
        .concat();
    m.map(IMPORT, 16, Permissions::RX, &gates).map_err(err)?;
    m.map(SCRATCH, 64, Permissions::RW, &[]).map_err(err)?;
    let stack = GuestStack::map(&mut m, 0x6a000000, 32768).map_err(err)?;
    let callbacks = GuestStack::map(&mut m, 0x6b000000, 32768).map_err(err)?;
    let mut reg = Registry::new(0x10000000).map_err(err)?;
    let Open::Staged(t) = reg
        .stage(
            "root.so",
            &cat,
            &BTreeSet::from(["libdl.so"]),
            |n| match n {
                b"dl_iterate_phdr" => Some(IMPORT),
                b"dladdr" => Some(IMPORT + 8),
                _ => None,
            },
            &mut m,
        )
        .map_err(err)?
    else {
        return Err("not a new root".into());
    };
    reg.commit(t, &m).map_err(err)?;
    let entry = reg
        .export("root.so", b"fixture_phdr")
        .ok_or("missing owned entry")?;
    let mut run = Run {
        cpu: OwnedCpu::new(m).map_err(err)?,
        reg,
        callbacks,
        visited: 0,
        lookups: 0,
        left: 256,
    };
    let regs = run
        .cpu
        .prepare_call(entry, GATE, &stack, &[], 0)
        .map_err(err)?;
    let value = run.drive(regs, false)?;
    if (value, run.visited, run.lookups) != (73, 3, 4) {
        return Err(format!(
            "guest={value} visits={} lookups={}",
            run.visited, run.lookups
        ));
    }
    println!("ARMR_OWNED_PHDR result=73 callbacks=3 dladdr=4 early=-3 root_first=true reentrant=true synthetic=true");
    Ok(())
}
