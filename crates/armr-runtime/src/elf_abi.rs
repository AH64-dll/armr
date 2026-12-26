//! Native loader bridge. Each exported image handle owns an Arc. Metadata
//! borrows are immutable and valid until that handle is released.
use super::*;
use crate::elf::{Graph, Image, Resolver};
use armr_elf::{VersionRequirement, EXECUTE, WRITE};
use std::{
    path::Path,
    sync::{Arc, RwLock},
};
type Modules = RwLock<Graph>;
type Resolve = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> u64;
type Prepare = unsafe extern "C" fn(*mut c_void, *const View, usize) -> i32;
#[repr(C)]
struct View {
    p: *const u8,
    n: usize,
}
impl View {
    fn new(s: &str) -> Self {
        Self {
            p: s.as_ptr(),
            n: s.len(),
        }
    }
    unsafe fn text(&self) -> Result<&str, String> {
        if self.n == 0 {
            return Ok("");
        }
        // SAFETY: host lends a string view for this call.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.p, self.n) })
            .map_err(|_| "invalid UTF-8 ELF name".into())
    }
}
struct Standalone {
    context: *mut c_void,
    resolve: Resolve,
    prepare: Prepare,
}
impl Resolver for Standalone {
    fn prepare(&mut self, needed: &[String]) -> Result<(), String> {
        let names: Vec<_> = needed.iter().map(|s| View::new(s)).collect();
        // SAFETY: callback borrows all names synchronously.
        if unsafe { (self.prepare)(self.context, names.as_ptr(), names.len()) } == 0 {
            return Err("ELF dependency preparation failed".into());
        }
        Ok(())
    }
    fn resolve(&mut self, name: &[u8], version: Option<VersionRequirement<'_>>) -> Option<u64> {
        if version.is_some() {
            return None;
        }
        // SAFETY: name is borrowed synchronously.
        Some(unsafe { (self.resolve)(self.context, name.as_ptr(), name.len()) })
    }
}
fn boundary<T: Default>(f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_default()
}
#[no_mangle]
extern "C" fn armr_graph_new() -> *mut Modules {
    catch_unwind(|| Box::into_raw(Box::new(Modules::default()))).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_graph_destroy(g: *mut Modules) {
    // SAFETY: native owner has stopped all users.
    if !g.is_null() {
        boundary(|| unsafe { drop(Box::from_raw(g)) })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_graph_allow(g: &Modules, name: View) -> i32 {
    // SAFETY: borrowed name and live graph.
    boundary(|| unsafe {
        let Ok(n) = name.text() else { return 0 };
        if !crate::elf::safe(n) {
            return 0;
        }
        g.write().unwrap().allowed.insert(n.into());
        1
    })
}
#[no_mangle]
unsafe extern "C" fn armr_image_destroy(m: *const Image) {
    // SAFETY: consumes one reference from Arc::into_raw.
    if !m.is_null() {
        boundary(|| unsafe { drop(Arc::from_raw(m)) })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_image_load(
    name: View,
    base: u64,
    context: *mut c_void,
    resolve: Resolve,
    prepare: Prepare,
    out: *mut *const Image,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: native caller owns path and output slots. Callbacks do not escape.
    unsafe {
        guarded(error, cap, || {
            *out = Arc::into_raw(Image::load(
                Path::new(name.text()?),
                base,
                &mut Standalone {
                    context,
                    resolve,
                    prepare,
                },
            )?);
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_graph_load(
    g: &Modules,
    name: View,
    base: u64,
    sibling: i32,
    context: *mut c_void,
    resolve: Resolve,
    out: *mut u64,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: graph outlives call, resolver borrows each symbol synchronously.
    unsafe {
        guarded(error, cap, || {
            let mut h = |n: &[u8]| Some(resolve(context, n.as_ptr(), n.len())).filter(|&v| v != 0);
            let mut graph = g.write().unwrap();
            let path = name.text()?;
            let module = if sibling != 0 {
                graph.sibling(path, &mut h)?
            } else {
                graph.root(Path::new(path), base, &mut h)?
            };
            *out = module.base;
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_graph_finish(
    g: &Modules,
    images: *const u64,
    n: usize,
    commit: i32,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: caller lends n base addresses.
    unsafe {
        guarded(error, cap, || {
            let bases = if n == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(images, n)
            };
            g.write().unwrap().finish(bases, commit != 0)
        })
    }
}
#[repr(C)]
struct Info {
    name: View,
    base: u64,
    bias: u64,
    entry: u64,
    size: usize,
    stats: [usize; 5],
    headers: *const u8,
    header_bytes: usize,
    init: *const u64,
    init_count: usize,
    segments: usize,
    needed: usize,
}
#[no_mangle]
extern "C" fn armr_image_info(m: &Image, out: &mut Info) {
    boundary(|| {
        *out = Info {
            name: View::new(&m.name),
            base: m.base,
            bias: m.bias,
            entry: m.entry,
            size: m.size,
            stats: m.stats,
            headers: m.headers.as_ptr(),
            header_bytes: m.headers.len(),
            init: m.init.as_ptr(),
            init_count: m.init.len(),
            segments: m.segments.len(),
            needed: m.needed.len(),
        }
    })
}
#[no_mangle]
extern "C" fn armr_image_needed(m: &Image, i: usize, out: &mut View) {
    boundary(|| {
        if let Some(n) = m.needed.get(i) {
            *out = View::new(n)
        }
    })
}
#[no_mangle]
extern "C" fn armr_image_segment(m: &Image, i: usize, out: &mut [u64; 3]) {
    boundary(|| {
        if let Some(s) = m.segments.get(i) {
            *out = [s.virtual_address, s.memory_size, s.flags.into()]
        }
    })
}
#[no_mangle]
extern "C" fn armr_graph_image(g: &Modules, i: usize) -> *const Image {
    boundary(|| g.read().unwrap().order.get(i).cloned()).map_or(std::ptr::null(), Arc::into_raw)
}
#[no_mangle]
unsafe extern "C" fn armr_elf_query(
    g: *const Modules,
    m: *const Image,
    op: u32,
    name: View,
    a: u64,
    out: &mut u64,
) -> i32 {
    // SAFETY: one live graph or image handle. Borrowed symbol bytes.
    boundary(|| unsafe {
        let symbol = if name.n == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(name.p, name.n)
        };
        let result = if let Some(m) = m.as_ref() {
            match op {
                0 => m.export(symbol),
                1 => m
                    .bias
                    .checked_add(a)
                    .filter(|&x| m.offset(x, 1, 0).is_some()),
                _ => None,
            }
        } else {
            let graph = (*g).read().unwrap();
            match op {
                0 => graph.export(symbol),
                1 => graph.root.as_ref().and_then(|m| m.export(symbol)),
                2 => Some(graph.order.len() as u64),
                3 => Some(graph.used.len() as u64),
                4 => graph.root.as_ref().map(|m| m.base),
                5 => name.text().ok().and_then(|n| graph.find(n)).map(|m| m.base),
                6 => name
                    .text()
                    .ok()
                    .filter(|n| graph.allowed.contains(*n))
                    .map(|_| 1),
                8 => graph.settled().then_some(1),
                7 => graph
                    .at(a)
                    .filter(|m| m.offset(a, 1, EXECUTE).is_some())
                    .map(|m| m.base),
                _ => None,
            }
        };
        if let Some(v) = result {
            *out = v;
            1
        } else {
            0
        }
    })
}
#[no_mangle]
unsafe extern "C" fn armr_elf_access(
    g: *const Modules,
    m: *const Image,
    op: u32,
    a: u64,
    p: *mut u8,
    n: usize,
) -> i32 {
    // SAFETY: one live graph or referenced image. Read destinations are
    // exclusive and write sources immutable for n bytes.
    boundary(|| unsafe {
        let graph = g.as_ref().map(|g| g.read().unwrap());
        let Some(image) = m
            .as_ref()
            .or_else(|| graph.as_ref()?.at(a).map(AsRef::as_ref))
        else {
            return 0;
        };
        if n > image.size || (op != 3 && n > 0 && p.is_null()) {
            return 0;
        }
        match op {
            0 | 1 => image.read(
                a,
                if n == 0 {
                    &mut []
                } else {
                    std::slice::from_raw_parts_mut(p, n)
                },
                op == 1,
            ),
            2 => image.write(
                a,
                if n == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(p, n)
                },
            ),
            3 => image.offset(a, n, WRITE).is_some(),
            _ => false,
        }
        .into()
    })
}
#[no_mangle]
unsafe extern "C" fn armr_image_substitute(
    m: &Image,
    a: u64,
    expected: &[u8; 8],
    replacement: &[u8; 8],
    error: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: both fixed-size instruction pairs and the error slot live for this call.
    unsafe { guarded(error, cap, || m.substitute(a, expected, replacement)) }
}

// The profile owns the module set and callback context through shutdown.
// Calls into guest code borrow only scalar arguments, never a graph lock.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Services {
    graph: *const Modules,
    context: *mut c_void,
    resolve: Resolve,
    invoke: unsafe extern "C" fn(*mut c_void, u64, *const u64, *mut u64) -> i32,
    sync: unsafe extern "C" fn(*mut c_void) -> i32,
}
impl Services {
    pub fn graph(&self) -> &Modules {
        // SAFETY: borrow ends before the native profile is released.
        unsafe { &*self.graph }
    }
    pub fn resolve(&self, symbol: &[u8]) -> Option<u64> {
        // SAFETY: the native resolver consumes the name synchronously.
        let v = unsafe { (self.resolve)(self.context, symbol.as_ptr(), symbol.len()) };
        (v != 0).then_some(v)
    }
    pub fn invoke(&self, pc: u64, args: [u64; 8]) -> Result<u64, String> {
        let mut out = 0;
        // SAFETY: args and result live through this synchronous call.
        if unsafe { (self.invoke)(self.context, pc, args.as_ptr(), &mut out) } != 0 {
            Ok(out)
        } else {
            Err("guest dynamic-loader callback failed".into())
        }
    }
    pub fn sync(&self) -> bool {
        // SAFETY: mirrors newly committed metadata in the owning profile.
        unsafe { (self.sync)(self.context) != 0 }
    }
}
#[no_mangle]
unsafe extern "C" fn armr_dl_attach(
    rt: &Runtime,
    services: Services,
    names: *const View,
    n: usize,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: caller supplies a live profile plus an array of n borrowed names.
    unsafe {
        guarded(error, cap, || {
            if services.graph.is_null() {
                return Err("dynamic loader graph unavailable".into());
            }
            let names = if n == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(names, n)
            };
            let allowed = names
                .iter()
                .map(|v| v.text().map(str::to_owned))
                .collect::<Result<_, _>>()?;
            rt.dl.attach(&rt.host, services, allowed)
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_dl_control(
    rt: &Runtime,
    op: u32,
    out: &mut usize,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: runtime and native outputs remain live until return.
    unsafe {
        guarded(error, cap, || {
            *out = rt.dl.control(&rt.host, op)?;
            Ok(())
        })
    }
}
