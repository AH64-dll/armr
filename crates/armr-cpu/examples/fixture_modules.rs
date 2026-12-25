//! End-to-end control for an **owned** ET_DYN with a constructor + destructor
//! writing 0x93 / 0x71 respectively to the first writable data word at 0x1000.
//! No system/host services, game assets or downloaded code. This is not a sandbox.
use armr_cpu::owned::{Exit, OwnedCpu};
use armr_elf::modules::runtime::{Open, Registry};
use armr_memory::{stack::GuestStack, AddressSpace, Permissions};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::File,
    io::Read,
};
const BASE: u64 = 0x1000_0000;
const GATE: u64 = 0x7fff_0000;
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn word(map: &AddressSpace, addr: u64) -> Result<u64, String> {
    let mut b = [0; 8];
    map.read(addr, &mut b).map_err(err)?;
    Ok(u64::from_le_bytes(b))
}
fn call(cpu: &mut OwnedCpu, stack: &GuestStack, at: u64) -> Result<(), String> {
    let mut regs = cpu.prepare_call(at, GATE, stack, &[], 0).map_err(err)?;
    let sp = regs.sp;
    let slice = cpu.run(&mut regs, 256).map_err(err)?;
    if slice.exit != Exit::Svc(7) || regs.pc != GATE + 4 || sp != regs.sp {
        return Err("guest function failed bounded return check".into());
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 1 {
        return Err("usage: fixture_modules <owned synthetic init/fini ELF>".into());
    }
    let mut bytes = Vec::new();
    File::open(&args[0])
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() > 1 << 20 {
        return Err("owned fixture exceeds 1MiB".into());
    }
    let cat = BTreeMap::from([
        ("root.so", bytes.as_slice()),
        ("sibling.so", bytes.as_slice()),
    ]);
    let mut registry = Registry::new(BASE).map_err(err)?;
    let mut memory = AddressSpace::new(8 << 20, 64);
    memory
        .map(GATE, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    let stack = GuestStack::map(&mut memory, 0x7f00_0000, 16384).map_err(err)?;
    let mut cpu = OwnedCpu::new(memory).map_err(err)?;
    for (index, name) in ["root.so", "sibling.so"].iter().enumerate() {
        let base = BASE + (index as u64) * (1u64 << 32);
        let Open::Staged(t) = registry
            .stage(name, &cat, &BTreeSet::new(), |_| None, cpu.memory_mut())
            .map_err(err)?
        else {
            return Err("expected a new object".into());
        };
        let address = registry
            .next_initializer(t)
            .map_err(err)?
            .ok_or("missing constructor")?;
        if word(cpu.memory(), base + 0x1000)? == 0x93 {
            return Err("bad constructor negative control".into());
        }
        call(&mut cpu, &stack, address)?;
        if word(cpu.memory(), base + 0x1000)? != 0x93 {
            return Err("wrong constructor effect".into());
        }
        registry.initializer_returned(t, address).map_err(err)?;
        registry.commit(t, cpu.memory()).map_err(err)?;
    }
    let finis: Vec<_> = registry.finalizers().collect();
    if finis.len() != 2 {
        return Err("expected one destructor per object".into());
    }
    for (i, fini) in finis.into_iter().enumerate() {
        let base = BASE + ((1 - i) as u64) * (1u64 << 32);
        call(&mut cpu, &stack, fini)?;
        if word(cpu.memory(), base + 0x1000)? != 0x71 {
            return Err("wrong reverse-order destructor effect".into());
        }
    }
    println!("ARMR_OWNED_MODULES committed=2 constructors=2 destructor_returns=2 order=sibling,root synthetic=true");
    Ok(())
}
