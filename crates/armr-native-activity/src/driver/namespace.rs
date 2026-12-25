//! Private, in-memory loader namespace for a caller-authorized, source-owned
//! diagnostic. A guest string can select no host path or native host DLL.
use super::*;
use armr_elf::modules::{
    handles::{Handles, HostLibraries},
    libdl::{GuestLibDl, Import, Reply},
    runtime::{inspect::PhdrSnapshot, OpenError, Registry},
    static_tls::StaticTls,
};
pub(super) const DL: &[(&str, Import)] = &[
    ("dlopen", Import::Open),
    ("dlsym", Import::Symbol),
    ("dlclose", Import::Close),
    ("dlerror", Import::Error),
    ("dladdr", Import::Address),
    ("dl_iterate_phdr", Import::Iterate),
];
const DL_ERR: u64 = 0x3800_0000;
const DL_HANDLES: u64 = 0x3810_0000;
const PHDR: u64 = DL_ERR + 4096;
pub(super) const MAX_DEPTH: usize = 8;
pub(super) const GAP: u64 = 0x20000;
const LOADER: Fault = Fault::Service("owned guest library namespace");
pub(super) struct Namespace {
    dl: GuestLibDl,
    catalog: BTreeMap<String, Vec<u8>>,
    pub(super) token: u64,
    pub(super) closing: bool,
    pub(super) ctors: usize,
    pub(super) callbacks: usize,
}
pub(super) struct Pending {
    reg: Registry,
    token: u64,
    host: HostLibraries,
    catalog: BTreeMap<String, Vec<u8>>,
}
impl Pending {
    pub(super) fn stage(
        root: &str,
        cat: &BTreeMap<&str, &[u8]>,
        imports: &[&str],
        mem: &mut AddressSpace,
    ) -> Result<(Self, StaticTls), Fault> {
        if cat
            .keys()
            .any(|s| s.len() > 255 || s.is_empty() || s.contains(['/', '\\', ':', '\0']))
        {
            return Err(Fault::Dependency);
        }
        let mut host = HostLibraries::new();
        for (i, name) in imports.iter().copied().enumerate() {
            let lib = if DL.iter().any(|(n, _)| *n == name) {
                "libdl.so"
            } else if LIBC.contains(&name) {
                "libc.so"
            } else if name.starts_with("egl") {
                "libEGL.so"
            } else if name.starts_with("gl") {
                "libGLESv2.so"
            } else if name.starts_with('A') {
                "libandroid.so"
            } else {
                return Err(Fault::InvalidMedia);
            };
            host.entry(lib.into())
                .or_default()
                .insert(name.as_bytes().to_vec(), TRAPS + 8 * i as u64);
        }
        if host.keys().any(|k| cat.contains_key(k.as_str())) {
            return Err(Fault::Dependency);
        }
        let mut reg = Registry::new(BASE).map_err(|_| LOADER)?;
        let (token, tls) = reg
            .stage_static_tls(
                root,
                cat,
                &host.keys().map(String::as_str).collect(),
                |name| host.values().find_map(|m| m.get(name).copied()),
                mem,
            )
            .map_err(|e| match e {
                OpenError::Elf(ModuleError::Missing(_)) => Fault::Dependency,
                _ => Fault::InvalidElf,
            })?;
        mem.map(DL_ERR, 8192, Permissions::RW, &[])
            .map_err(|_| Fault::Memory)?;
        let catalog = cat
            .iter()
            .map(|(&k, &v)| (k.to_owned(), v.to_vec()))
            .collect();
        Ok((
            Self {
                reg,
                token,
                host,
                catalog,
            },
            tls,
        ))
    }
    pub(super) fn attach(
        self,
        tid: u32,
        mem: &AddressSpace,
    ) -> Result<(Namespace, CodeMap), Fault> {
        let h = Handles::new_startup(self.reg, self.token, tid, self.host, DL_HANDLES, 128, 4096)
            .map_err(|_| LOADER)?;
        let mut dl = GuestLibDl::new(h);
        dl.attach_thread_with_tls(tid, DL_ERR, TLS, mem)
            .map_err(|_| LOADER)?;
        let code = dl.handles().code_map(tid, mem).map_err(|_| LOADER)?;
        Ok((
            Namespace {
                dl,
                catalog: self.catalog,
                token: self.token,
                closing: false,
                ctors: 0,
                callbacks: 0,
            },
            code,
        ))
    }
}
impl Namespace {
    pub(super) fn start(&mut self, tid: u32, m: &AddressSpace) -> Result<Reply, Fault> {
        self.dl
            .start_initializers(tid, self.token, m)
            .map_err(|_| LOADER)
    }
    pub(super) fn exports(
        &self,
        root: &str,
        entry: &[u8],
    ) -> Result<(u64, Option<u64>, Option<u64>), Fault> {
        let r = self.dl.handles().registry();
        Ok((
            r.export(root, entry).ok_or(Fault::MissingEntry)?,
            r.export(root, b"JNI_OnLoad"),
            r.export(root, b"JNI_OnUnload"),
        ))
    }
    pub(super) fn finalizers(&self) -> Result<Vec<u64>, Fault> {
        let f: Vec<_> = self
            .dl
            .handles()
            .registry()
            .finalizers()
            .take(MAX_PROCESS_HOOKS + 1)
            .collect();
        if f.len() > MAX_PROCESS_HOOKS {
            return Err(Fault::Bounds);
        }
        Ok(f)
    }
    pub(super) fn close(&mut self, tid: u32, m: &mut AddressSpace) -> Result<usize, Fault> {
        self.dl.detach_thread(tid).map_err(|_| LOADER)?;
        self.dl.discard_for_exit(m).map_err(|_| LOADER)
    }
}
impl<M: Media> Driver<M> {
    pub(super) fn refresh_code(&mut self) -> Result<(), Fault> {
        self.code = self
            .namespace
            .as_ref()
            .ok_or(LOADER)?
            .dl
            .handles()
            .code_map(self.tid, self.cpu.memory())
            .map_err(|_| LOADER)?;
        Ok(())
    }
    fn loader_call(&mut self, pc: u64, args: &[u64]) -> Result<u64, Fault> {
        if self.depth == 0 {
            self.checked_process_call(pc, args)
        } else {
            // A callback into guest code from a guest native call is not a new
            // Java->native transition; keep the caller's JNI local frame.
            self.call_inner(pc, args)
                .map_err(|e| self.last_fault.take().unwrap_or(Fault::Abi(e)))
        }
    }
    pub(super) fn loader_result(&mut self, mut r: Reply) -> Result<u64, Fault> {
        loop {
            match r {
                Reply::Return(v) => return Ok(v),
                Reply::Initializer { token, pc } => {
                    self.refresh_code()?; // only the selected owner's pending or committed code

                    let n = self.namespace.as_mut().ok_or(LOADER)?;
                    n.ctors += 1;
                    if n.ctors > MAX_PROCESS_HOOKS {
                        return Err(Fault::Bounds);
                    }
                    if let Err(e) = self.loader_call(pc, &[1, CTOR_ARGS, CTOR_ARGS + 16]) {
                        let n = self.namespace.as_mut().ok_or(LOADER)?;
                        n.dl.fail_initializer(self.tid, token, self.cpu.memory_mut())
                            .map_err(|_| LOADER)?;
                        self.refresh_code()?;
                        return Err(e);
                    }
                    r = self
                        .namespace
                        .as_mut()
                        .ok_or(LOADER)?
                        .dl
                        .initializer_returned(self.tid, token, pc, self.cpu.memory())
                        .map_err(|_| LOADER)?;
                    self.refresh_code()?;
                }
                Reply::Iterate {
                    callback,
                    data,
                    snapshot,
                } => {
                    for i in 0..snapshot.len() {
                        if self.depth >= MAX_DEPTH {
                            return Err(Fault::Bounds);
                        }
                        let out = PHDR + 64 * self.depth as u64;
                        let args = snapshot
                            .stage_next(i, self.cpu.memory_mut(), out, data)
                            .map_err(|_| LOADER)?
                            .ok_or(LOADER)?;
                        self.namespace.as_mut().ok_or(LOADER)?.callbacks += 1;
                        let v = self.loader_call(callback, &args)?;
                        if let Some(v) = PhdrSnapshot::callback_result(v) {
                            return Ok(v);
                        }
                    }
                    return Ok(0);
                }
            }
        }
    }
    pub(super) fn dyn_import(&mut self, op: Import, args: [u64; 2]) -> Result<u64, Fault> {
        let ns = self.namespace.as_mut().ok_or(LOADER)?;
        // While finalizing, existing objects/symbols are still visible, but
        // first-time opens cannot introduce unseen module finalizers.
        let cat = if ns.closing {
            BTreeMap::new()
        } else {
            ns.catalog
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_slice()))
                .collect()
        };
        let r = ns
            .dl
            .dispatch(self.tid, op, args, &cat, self.cpu.memory_mut())
            .map_err(|_| LOADER)?;
        if op == Import::Open {
            self.refresh_code()?;
        }
        self.loader_result(r)
    }
    pub fn namespace_observations(&self) -> Option<(usize, usize)> {
        self.namespace.as_ref().map(|n| (n.ctors, n.callbacks))
    }
}
