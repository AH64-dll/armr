//! Actual original AArch64 ELF with a relocated read-only pointer and separate writable data.
//! This diagnostic is not an untrusted-code process sandbox or permission-bypass utility.
use armr_cpu::owned::{Exit, NativeError, OwnedCpu, Registers};
use armr_elf::LoadPlan;
use armr_memory::{Fault, Permissions};
use std::{env, fs::File, io::Read};

const GATE: u64 = 0x7000_0000;
const STACK: u64 = 0x7001_0000;
const TOP: u64 = STACK + 65536;
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn call(cpu: &mut OwnedCpu, entry: u64) -> Result<(Exit, u64), String> {
    let mut regs = Registers::at(entry, TOP);
    regs.x[30] = GATE;
    let slice = cpu.run(&mut regs, 65536).map_err(err)?;
    if slice.exit == Exit::Svc(0) && (regs.pc != GATE + 4 || regs.sp != TOP) {
        return Err("invalid return gate/frame".into());
    }
    Ok((slice.exit, regs.x[0]))
}
fn main() -> Result<(), String> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 1 {
        return Err("fixture_relro <original compiled root.so>".into());
    }
    let mut bytes = Vec::new();
    File::open(&args[0])
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() > 1 << 20 {
        return Err("oversize original fixture".into());
    }
    let p = LoadPlan::parse(&bytes, 0x1000_0000).map_err(err)?;
    let d = p.dynamic().map_err(err)?;
    if !d.needed().is_empty() || p.relro_pages().is_empty() {
        return Err("fixture must have actual RELRO and no imports".into());
    }
    let anchor = d.export(b"fixture_anchor").ok_or("missing anchor")?;
    let good = d.export(b"fixture_relro_good").ok_or("missing good")?;
    let mutable_address = d
        .export(b"fixture_mutable_address")
        .ok_or("missing data address")?;
    let bad = d.export(b"fixture_relro_write").ok_or("missing bad")?;
    let image = d.relocate(|_| None).map_err(err)?;
    let mut m = image.address_space(2 << 20, 128).map_err(err)?;
    m.map(GATE, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
        .map_err(err)?;
    m.map(STACK, 65536, Permissions::RW, &[]).map_err(err)?;
    let mut raw = [0; 8];
    m.read(anchor, &mut raw).map_err(err)?;
    let ptr = u64::from_le_bytes(raw);
    if m.permissions(anchor, 8) != Ok(Permissions::R)
        || m.permissions(ptr, 8) != Ok(Permissions::RW)
        || m.write(anchor, &[0; 8]) != Err(Fault::Denied)
    {
        return Err("incorrect final page permissions".into());
    }
    let mut cpu = OwnedCpu::new(m).map_err(err)?;
    if call(&mut cpu, mutable_address)? != (Exit::Svc(0), ptr)
        || call(&mut cpu, good)? != (Exit::Svc(0), 7)
    {
        return Err("relocated pointer or ordinary mutable value failed".into());
    }
    let (exit, _) = call(&mut cpu, bad)?;
    if exit
        != (Exit::Fault {
            access: 1,
            address: anchor,
        })
    {
        return Err(format!("invalid guest store did not fault: {exit:?}"));
    }
    cpu.memory().read(anchor, &mut raw).map_err(err)?;
    if u64::from_le_bytes(raw) != ptr || call(&mut cpu, good) != Err(err(NativeError::Poisoned)) {
        return Err("fault allowed mutation or subsequent guest execution".into());
    }
    cpu.memory().read(ptr, &mut raw).map_err(err)?;
    if u64::from_le_bytes(raw) != 7 {
        return Err("mutable data lost".into());
    }
    println!("ARMR_OWNED_RELRO relocated_pointer=true mutable_value=7 guest_write_fault=true unchanged=true poisoned=true synthetic=true");
    Ok(())
}
