//! Test-only runner for a self-authored bounded ARM64 function. It makes no
//! Android host-service calls. A native JIT is not a security sandbox.
use armr_cpu::owned::{Exit, OwnedCpu, Registers};
use armr_memory::Permissions;
use std::{env, fs::File, io::Read};
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 3 {
        return Err("Usage: fixture_call <owned.elf> <arg0> <arg1>".into());
    }
    let mut bytes = Vec::new();
    File::open(&args[0])
        .map_err(|e| e.to_string())?
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("fixture exceeds 4 MiB".into());
    }
    let plan = armr_elf::LoadPlan::parse(&bytes, 0x1000_0000).map_err(|e| format!("ELF: {e:?}"))?;
    let dyns = plan.dynamic().map_err(|e| format!("dynamic: {e:?}"))?;
    if !dyns.needed().is_empty() {
        return Err("this fixture runner does not supply dependency modules".into());
    }
    let elf = dyns
        .relocate(|_| None)
        .map_err(|e| format!("relocate: {e:?}"))?;
    if !elf.initializers().is_empty() || !elf.finalizers().is_empty() {
        return Err("no guest lifecycle in single-call test".into());
    }
    let mut mem = elf
        .address_space(8 * 1024 * 1024, 128)
        .map_err(|e| format!("mapping: {e:?}"))?;
    const TERMINAL: u64 = 0x7fff_0000;
    const STACK: u64 = 0x7ff0_0000;
    mem.map(TERMINAL, 4, Permissions::RX, &0xd400_0001u32.to_le_bytes())
        .map_err(|e| format!("return gate: {e:?}"))?;
    mem.map(STACK, 65536, Permissions::RW, &[])
        .map_err(|e| format!("stack: {e:?}"))?;
    let mut regs = Registers::at(plan.entry().ok_or("no entry")?, STACK + 65536);
    regs.x[30] = TERMINAL;
    for (i, arg) in args[1..].iter().enumerate() {
        regs.x[i] = arg
            .to_str()
            .ok_or("invalid argument")?
            .parse()
            .map_err(|_| "expected a decimal u64")?;
    }
    let mut cpu = OwnedCpu::new(mem).map_err(|e| format!("CPU creation: {e:?}"))?;
    let s = cpu
        .run(&mut regs, 65536)
        .map_err(|e| format!("CPU: {e:?}"))?;
    if s.exit != Exit::Svc(0) || regs.pc != TERMINAL + 4 || regs.sp != STACK + 65536 {
        return Err(format!(
            "not a guest return: {:?} pc={:#x}",
            s.exit, regs.pc
        ));
    }
    println!(
        "ARMR_OWNED_RETURN x0={} ticks={}",
        regs.x[0], s.translated_ticks
    );
    Ok(())
}
