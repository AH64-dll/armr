//! Actual versioned guest libc calls via the real checked Bionic import table.
//! All inputs are explicitly supplied original fixture bytes; no host libc or
//! native dynamic library is loaded from any guest name.
use armr_bionic::{
    imports::{ImportBuilder, Imports},
    Services,
};
use armr_cpu::{
    owned::{Exit, OwnedCpu, Registers},
    Arg,
};
use armr_elf::modules::{
    handles::Handles,
    host::{HostBindings, HostLibraries},
    libdl::{GuestLibDl, Import, Reply},
    probe::Disposition,
    runtime::Registry,
    PreparedModules,
};
use armr_memory::{heap::GuestHeap, stack::GuestStack, AddressSpace, Permissions};
use armr_platform::SystemClocks;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    io::Read,
};
const BASE: u64 = 0x10000000;
const GATE: u64 = 0x70000000;
const BIONIC: u64 = GATE + 4096;
const LIBDL: u64 = GATE + 8192;
const TLS: u64 = 0x71000000;
const ERROR: u64 = 0x71100000;
const STACK: u64 = 0x72000000;
const HEAP: u64 = 0x73000000;
const HANDLES: u64 = 0x74000000;
const NAMES: [&str; 5] = ["malloc", "free", "memcpy", "memset", "strlen"];
const DL: [(&str, Import); 3] = [
    ("dlopen", Import::Open),
    ("dlsym", Import::Symbol),
    ("dlclose", Import::Close),
];
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn read(p: &OsStr) -> Result<Vec<u8>, String> {
    let mut data = vec![];
    File::open(p)
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut data)
        .map_err(err)?;
    if data.len() > 1 << 20 {
        return Err("explicit owned ELF too large".into());
    }
    Ok(data)
}
struct Run<'a> {
    cpu: OwnedCpu,
    imports: Imports,
    services: Services<SystemClocks>,
    loader: GuestLibDl,
    cat: BTreeMap<&'a str, &'a [u8]>,
    stacks: Vec<GuestStack>,
    tid: u32,
    left: u32,
    mallocs: BTreeSet<u64>,
    calls: BTreeMap<String, u32>,
    ctors: usize,
}
impl Run<'_> {
    fn call(&mut self, depth: usize, pc: u64) -> Result<u64, String> {
        // Accept only original module addresses in the currently owner-visible graph.
        if !self
            .loader
            .handles()
            .callback_allowed(self.tid, self.cpu.memory(), pc)
            .map_err(err)?
        {
            return Err("unapproved guest call".into());
        }
        let regs = self
            .cpu
            .prepare_call(
                pc,
                GATE,
                self.stacks.get(depth).ok_or("guest recursion bound")?,
                &[] as &[Arg],
                TLS,
            )
            .map_err(err)?;
        self.drive(depth, regs)
    }
    fn drive(&mut self, depth: usize, mut r: Registers) -> Result<u64, String> {
        let sp = r.sp;
        loop {
            self.left = self.left.checked_sub(1).ok_or("total guest slice cap")?;
            match self.cpu.run(&mut r, 2048).map_err(err)?.exit {
                Exit::Budget => {}
                Exit::Svc(7) if r.pc == GATE + 4 && r.sp == sp => return Ok(r.x[0]),
                Exit::Svc(n)
                    if n >= 100
                        && n < 100 + DL.len() as u32
                        && r.pc == LIBDL + u64::from(n - 100) * 8 + 4 =>
                {
                    let imp = DL[(n - 100) as usize].1;
                    let reply = self
                        .loader
                        .dispatch(
                            self.tid,
                            imp,
                            [r.x[0], r.x[1]],
                            &self.cat,
                            self.cpu.memory_mut(),
                        )
                        .map_err(err)?;
                    r.x[0] = self.reply(depth, reply)?;
                }
                Exit::Svc(n) => {
                    let name = self
                        .imports
                        .name(n, r.pc, self.cpu.memory())
                        .map_err(err)?
                        .to_owned();
                    *self.calls.entry(name.clone()).or_default() += 1;
                    let value = self
                        .imports
                        .dispatch(
                            n,
                            r.pc,
                            r.x[..6].try_into().unwrap(),
                            self.tid,
                            &self.services,
                            self.cpu.memory_mut(),
                        )
                        .map_err(err)?;
                    if name == "malloc" && value != 0 {
                        self.mallocs.insert(value);
                    }
                    r.x[0] = value;
                }
                e => return Err(format!("unexpected guest exit {e:?}")),
            }
        }
    }
    fn reply(&mut self, depth: usize, mut reply: Reply) -> Result<u64, String> {
        loop {
            match reply {
                Reply::Return(v) => return Ok(v),
                Reply::Initializer { token, pc } => {
                    self.ctors += 1;
                    if self.call(depth + 1, pc).is_err() {
                        self.loader
                            .fail_initializer(self.tid, token, self.cpu.memory_mut())
                            .map_err(err)?;
                        return Err("constructor fault".into());
                    }
                    reply = self
                        .loader
                        .initializer_returned(self.tid, token, pc, self.cpu.memory())
                        .map_err(err)?;
                }
                _ => return Err("fixture did not grant a phdr callback import".into()),
            }
        }
    }
}
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 4 {
        return Err("host-version-fixture <root.so> <late.so> <wrong-version-root.so> <wrong-provider-root.so>".into());
    }
    let images = args
        .iter()
        .map(|p| read(p))
        .collect::<Result<Vec<_>, _>>()?;
    let cat = BTreeMap::from([
        ("root.so", images[0].as_slice()),
        ("late.so", images[1].as_slice()),
    ]);
    let mut builder = ImportBuilder::new(BIONIC).map_err(err)?;
    let mut libc = BTreeMap::new();
    for name in NAMES {
        libc.insert(
            name.as_bytes().to_vec(),
            builder.register(name).map_err(err)?,
        );
    }
    let imports = builder.seal().map_err(err)?;
    let libdl = DL
        .iter()
        .enumerate()
        .map(|(i, (name, _))| (name.as_bytes().to_vec(), LIBDL + i as u64 * 8))
        .collect();
    let libs: HostLibraries = BTreeMap::from([
        ("libc.so".into(), libc.clone()),
        ("foreign.so".into(), libc),
        ("libdl.so".into(), libdl),
    ]);
    // Same names/addresses are insufficient. The owner grants each implemented
    // base Bionic libc symbol individually; the foreign provider stays ungranted.
    let plain = HostBindings::new(libs.clone()).map_err(err)?;
    let mut bindings = HostBindings::new(libs).map_err(err)?;
    for n in NAMES {
        bindings
            .authorize_version("libc.so", n.as_bytes(), b"LIBC")
            .map_err(err)?;
    }
    for (bad, policy) in [
        (&images[0], &plain),
        (&images[2], &bindings),
        (&images[3], &bindings),
    ] {
        let mut m = AddressSpace::new(1 << 20, 64);
        let mut r = Registry::new(BASE).map_err(err)?;
        let catalog = BTreeMap::from([("root.so", bad.as_slice())]);
        let probe = PreparedModules::prepare("root.so", &catalog, BASE, &policy.dependencies())
            .map_err(err)?;
        let inspection = probe.inspect_bindings(policy).map_err(err)?;
        let imports = &inspection.modules[0].bindings;
        if imports
            .iter()
            .filter(|i| i.disposition == Disposition::Missing)
            .count()
            != 5
            || imports
                .iter()
                .filter(|i| i.disposition == Disposition::HostGrant)
                .count()
                != 3
        {
            return Err("static missing-version probe disagrees with grant policy".into());
        }

        if r.stage_static_tls_bound("root.so", &catalog, policy, &mut m)
            .is_ok()
            || m.mapped_bytes() != 0
            || m.generation() != 0
        {
            return Err("ungranted named import bound or published".into());
        }
    }
    let mut m = AddressSpace::new(16 << 20, 256);
    imports.map(&mut m).map_err(err)?;
    m.map(GATE, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    let mut dl_stubs = vec![];
    for i in 0..DL.len() {
        dl_stubs.extend_from_slice(&(0xd4000001u32 | ((100 + i as u32) << 5)).to_le_bytes());
        dl_stubs.extend_from_slice(&0xd65f03c0u32.to_le_bytes());
    }
    m.map(LIBDL, dl_stubs.len(), Permissions::RX, &dl_stubs)
        .map_err(err)?;
    m.map(ERROR, 4096, Permissions::RW, &[]).map_err(err)?;
    let mut stacks = vec![];
    for i in 0..8 {
        stacks.push(GuestStack::map(&mut m, STACK + i * 65536, 32768).map_err(err)?);
    }
    let probe =
        PreparedModules::prepare("root.so", &cat, BASE, &bindings.dependencies()).map_err(err)?;
    let inspection = probe.inspect_bindings(&bindings).map_err(err)?;
    let probe_imports = &inspection.modules[0].bindings;
    if probe_imports.len() != 8
        || probe_imports
            .iter()
            .any(|i| i.disposition != Disposition::HostGrant)
    {
        return Err("static probe missed an actually mapped service grant".into());
    }
    let mut registry = Registry::new(BASE).map_err(err)?;
    let (token, tls) = registry
        .stage_static_tls_bound("root.so", &cat, &bindings, &mut m)
        .map_err(err)?;
    tls.map(&mut m, TLS).map_err(err)?;
    let services = Services::new(SystemClocks);
    services
        .install_heap(GuestHeap::new(HEAP, 1 << 20).map_err(err)?)
        .map_err(err)?;
    let tid = services.attach_serial(TLS, &mut m).map_err(err)?;
    let handles = Handles::new_startup_bound(registry, token, tid, bindings, HANDLES, 128, 4096)
        .map_err(err)?;
    let mut loader = GuestLibDl::new(handles);
    loader
        .attach_thread_with_tls(tid, ERROR, TLS, &m)
        .map_err(err)?;
    let startup = loader.start_initializers(tid, token, &m).map_err(err)?;
    let mut run = Run {
        cpu: OwnedCpu::new(m).map_err(err)?,
        imports,
        services,
        loader,
        cat,
        stacks,
        tid,
        left: 1024,
        mallocs: BTreeSet::new(),
        calls: BTreeMap::new(),
        ctors: 0,
    };
    if run.reply(0, startup)? != 0 {
        return Err("root startup not committed".into());
    }
    let pc = run
        .loader
        .handles()
        .registry()
        .export("root.so", b"fixture_version_host")
        .ok_or("missing owned root entry")?;
    if run.call(0, pc)? != 81 || run.ctors != 1 {
        return Err("guest versioned libc workload discrepancy".into());
    }
    let fini = run
        .loader
        .handles()
        .registry()
        .finalizers()
        .collect::<Vec<_>>();
    if fini.len() != 1 {
        return Err("missing late finalizer".into());
    }
    for p in fini {
        run.call(0, p)?;
    }
    for name in NAMES {
        let expected = if name == "strlen" { 3 } else { 2 };
        if run.calls.get(name).copied() != Some(expected) {
            return Err(format!("actual {name} counts {:?}", run.calls));
        }
    }
    if run.mallocs.is_empty()
        || run
            .mallocs
            .iter()
            .any(|&a| run.cpu.memory().check_read(a, 1).is_ok())
    {
        return Err("actual guest allocation leaked".into());
    }
    run.loader.detach_thread(tid).map_err(err)?;
    if run
        .loader
        .discard_for_exit(run.cpu.memory_mut())
        .map_err(err)?
        != 0
    {
        return Err("loader handle leaked".into());
    }
    run.services
        .detach_serial(tid, false, run.cpu.memory_mut())
        .map_err(err)?;
    println!("ARMR_STATIC_HOST_POLICY exact_grants=8 three_negative_policies_missing=5_each actual_service_map=true synthetic=true");
    println!("ARMR_OWNED_HOST_VERSIONS value=81 exact_libc_grants=5 native_libc_calls=11 late_ctor=1 late_fini=1 no_heap_leak=true controls_refused=3 synthetic=true");
    Ok(())
}
