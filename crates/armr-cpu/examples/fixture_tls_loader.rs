//! Combined static TLS/guest loader oracle. Only original supplied ELFs; no
//! arbitrary host paths, Android syscalls, or guest permissions are admitted.
use armr_cpu::{
    owned::{Exit, OwnedCpu, Registers},
    Arg,
};
use armr_elf::modules::{
    handles::Handles,
    libdl::{GuestLibDl, Import, Reply},
    runtime::{inspect::PhdrSnapshot, Registry},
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
    tid: u32,
    tp: u64,
    ctors: u32,
    callbacks: u32,
}
impl Run<'_> {
    fn call(&mut self, depth: usize, pc: u64, args: &[Arg]) -> Result<u64, String> {
        let stack = self.stacks.get(depth).ok_or("guest nested call depth")?;
        let regs = self
            .cpu
            .prepare_call(pc, GATE, stack, args, self.tp)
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
                            self.tid,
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
                            .fail_initializer(self.tid, token, self.cpu.memory_mut())
                            .map_err(err)?;
                        return Err(e);
                    }
                    r = self
                        .dl
                        .initializer_returned(self.tid, token, pc, self.cpu.memory())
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

const TP: [u64; 2] = [0x6c000000, 0x6d000000];
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 4 {
        return Err("fixture_tls_loader <root.so> <provider.so> <late.so> <new-tls.so>".into());
    }
    let images = args
        .iter()
        .map(|p| read(p))
        .collect::<Result<Vec<_>, _>>()?;
    let cat = BTreeMap::from([
        ("root.so", images[0].as_slice()),
        ("provider.so", images[1].as_slice()),
        ("late.so", images[2].as_slice()),
        ("new-tls.so", images[3].as_slice()),
    ]);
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
    let mut stacks = vec![];
    for i in 0..STACK_COUNT {
        stacks.push(GuestStack::map(&mut mem, STACK + i as u64 * 65536, 32768).map_err(err)?);
    }
    let mut reg = Registry::new(0x10000000).map_err(err)?;
    let (token, tls) = reg
        .stage_static_tls(
            "root.so",
            &cat,
            &BTreeSet::from(["libdl.so"]),
            |k| host.get(k).copied(),
            &mut mem,
        )
        .map_err(err)?;
    for tp in TP {
        tls.map(&mut mem, tp).map_err(err)?;
    }
    let h = Handles::new_startup(
        reg,
        token,
        TID,
        BTreeMap::from([("libdl.so".into(), host)]),
        AREA + 65536,
        128,
        4096,
    )
    .map_err(err)?;
    let mut dl = GuestLibDl::new(h);
    if dl.attach_thread(1, AREA, &mem).is_ok() {
        return Err("TLS-bearing graph accepted attached thread without template".into());
    }
    dl.attach_thread_with_tls(1, AREA, TP[0], &mem)
        .map_err(err)?;
    let p = dl.start_initializers(1, token, &mem).map_err(err)?;
    let mut run = Run {
        cpu: OwnedCpu::new(mem).map_err(err)?,
        dl,
        stacks,
        cat,
        left: SLICES,
        ctors: 0,
        callbacks: 0,
        tid: TID,
        tp: TP[0],
    };
    if run.reply(0, p)? != 0 || run.ctors != 1 {
        return Err("startup constructor rejected".into());
    }
    if run
        .dl
        .attach_thread_with_tls(2, AREA + 256, TP[0], run.cpu.memory())
        .is_ok()
    {
        return Err("alias TLS block accepted".into());
    }
    run.dl
        .attach_thread_with_tls(2, AREA + 256, TP[1], run.cpu.memory())
        .map_err(err)?;
    let entry = run
        .dl
        .handles()
        .registry()
        .export("root.so", b"fixture_tls_loader")
        .ok_or("missing entry")?;
    for (i, expected) in [(0, 701300), (1, 701300), (0, 1001601), (1, 1201801)] {
        run.tid = i as u32 + 1;
        run.tp = TP[i];
        let step = if i == 0 { 3 } else { 5 };
        let v = run.call(0, entry, &[Arg::Gpr(step)])?;
        if v != expected {
            return Err(format!("thread {i}: {v} versus {expected}"));
        }
    }
    if run.callbacks != 12 {
        return Err("missing phdr observations".into());
    }
    if !run
        .dl
        .handles()
        .registry()
        .committed_names()
        .any(|s| s == "late.so")
        || run
            .dl
            .handles()
            .registry()
            .committed_names()
            .any(|s| s == "new-tls.so")
    {
        return Err("TLS-extension refusal failed".into());
    }
    run.dl.detach_thread(1).map_err(err)?;
    run.dl.detach_thread(2).map_err(err)?;
    if run.dl.discard_for_exit(run.cpu.memory_mut()).map_err(err)? != 0 {
        return Err("leaked loader handles".into());
    }
    println!("ARMR_OWNED_TLS_LOADER startup_ctor=1 logical_threads=2 dlsym_tls=true phdr_callbacks=12 late_ie_import=true new_tls_refused=true isolated=true synthetic=true");
    Ok(())
}
