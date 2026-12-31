//! AArch64 OpenSL ES timed-discard import boundary. Guest object/interface
//! cells, method tables, and IID data live in immutable guest storage; none
//! contain a host address. Only explicitly implemented methods have slots.
//! This implements the **silent** reference subset, not a physical mixer.
use super::{
    worker::{Receipt, TimedWorker, WorkerError},
    AudioError, PcmFormat, PlayState,
};
use std::{collections::BTreeMap, time::Duration};
pub trait GuestIo {
    fn read(&self, addr: u64, dst: &mut [u8]) -> bool;
    fn readable(&self, addr: u64, len: usize) -> bool;
    fn write(&mut self, addr: u64, src: &[u8]) -> bool;
    /// Map read-only to the guest, aligned to 8, unique, never reused until
    /// session shutdown. Input words must be serialized little-endian.
    fn pin(&mut self, words: &[u64]) -> Option<u64>;
    /// Mapping identity changes if guest code is unmapped, overwritten or replaced.
    fn code_id(&self, pc: u64) -> Option<u64>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Sl {
    Success = 0,
    Precondition = 1,
    Parameter = 2,
    Memory = 3,
    Insufficient = 7,
    Unsupported = 12,
    Internal = 13,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Method {
    Realize,
    Interface,
    Destroy,
    Player,
    Mix,
    Enqueue,
    Clear,
    QueueState,
    Callback,
    SetPlay,
    GetPlay,
    Position,
    SetConfig,
    GetConfig,
}
pub const METHODS: [Method; 14] = [
    Method::Realize,
    Method::Interface,
    Method::Destroy,
    Method::Player,
    Method::Mix,
    Method::Enqueue,
    Method::Clear,
    Method::QueueState,
    Method::Callback,
    Method::SetPlay,
    Method::GetPlay,
    Method::Position,
    Method::SetConfig,
    Method::GetConfig,
];
/// Exported SDK data IDs; not a list of supported effects.
pub const IIDS: [&str; crate::iid::TABLE.len()] = {
    let mut a = [""; crate::iid::TABLE.len()];
    let mut i = 0;
    while i < a.len() {
        a[i] = crate::iid::TABLE[i].name;
        i += 1;
    }
    a
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Object = 0,
    Engine,
    Play,
    Queue,
    Configuration,
}
struct Object {
    realized: bool,
    engine: u64,
    player: Option<Player>,
    kind: Kind,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Engine,
    Mix,
    Player,
}
struct Player {
    worker: TimedWorker,
    queue: u64,
    config: bool,
    performance: u32,
    stream: u32,
}
/// Returned only for a real timed buffer completion. Invoke on the session's
/// managed execution thread, not the clock worker; do not dispatch after Stop.
#[derive(Debug, Clone, Copy)]
pub struct Callback {
    pub pc: u64,
    pub args: [u64; 2],
    pub owner: u64,
    receipt: Receipt,
    code_id: u64,
}
impl Callback {
    pub fn valid_code(&self, io: &impl GuestIo) -> bool {
        io.code_id(self.pc) == Some(self.code_id)
    }
}
pub struct OpenSl {
    symbols: [u64; IIDS.len()],
    tables: [u64; 5],
    objects: BTreeMap<u64, Object>,
    views: BTreeMap<u64, (u64, View)>,
    allocated: usize,
    stopped: bool,
}
fn w32(io: &impl GuestIo, p: u64) -> Result<u32, Sl> {
    let mut b = [0u8; 4];
    if p != 0 && io.read(p, &mut b) {
        Ok(u32::from_le_bytes(b))
    } else {
        Err(Sl::Parameter)
    }
}
fn w64(io: &impl GuestIo, p: u64) -> Result<u64, Sl> {
    let mut b = [0u8; 8];
    if p != 0 && io.read(p, &mut b) {
        Ok(u64::from_le_bytes(b))
    } else {
        Err(Sl::Parameter)
    }
}
fn out(io: &mut impl GuestIo, p: u64, b: &[u8]) -> Result<(), Sl> {
    if p != 0 && io.write(p, b) {
        Ok(())
    } else {
        Err(Sl::Parameter)
    }
}
fn add(addr: u64, n: usize) -> Result<u64, Sl> {
    if addr == 0 {
        return Err(Sl::Parameter);
    }
    addr.checked_add(n as u64).ok_or(Sl::Parameter)
}
fn pin(io: &mut impl GuestIo, words: &[u64]) -> Result<u64, Sl> {
    io.pin(words)
        .filter(|p| *p != 0 && *p & 7 == 0)
        .ok_or(Sl::Memory)
}
fn worker_err(w: WorkerError) -> Sl {
    match w {
        WorkerError::Audio(AudioError::QueueFull) => Sl::Insufficient,
        WorkerError::Audio(
            AudioError::InvalidBuffer | AudioError::InvalidFormat | AudioError::InvalidCapacity,
        ) => Sl::Parameter,
        WorkerError::Spawn => Sl::Memory,
        _ => Sl::Internal,
    }
}
fn uuid(io: &impl GuestIo, address: u64) -> Result<[u8; 16], Sl> {
    let mut b = [0; 16];
    if address != 0 && io.read(address, &mut b) {
        Ok(b)
    } else {
        Err(Sl::Parameter)
    }
}
fn request(io: &impl GuestIo, target: u32, count: u64, ids: u64, flags: u64) -> Result<u32, Sl> {
    if count > 16 {
        return Err(Sl::Parameter);
    }
    let mut req = [crate::iid::Request::default(); 16];
    for (i, r) in req.iter_mut().take(count as usize).enumerate() {
        r.uuid = uuid(io, w64(io, add(ids, i * 8)?)?)?;
        r.required = w32(io, add(flags, i * 4)?)?;
    }
    crate::iid::negotiate(target, &req[..count as usize]).map_err(|r| {
        if r == 12 {
            Sl::Unsupported
        } else {
            Sl::Parameter
        }
    })
}
fn key(io: &impl GuestIo, p: u64) -> Result<Vec<u8>, Sl> {
    let mut val = Vec::new();
    for i in 0..64 {
        let mut b = [0];
        if !io.read(add(p, i)?, &mut b) {
            return Err(Sl::Parameter);
        }
        if b[0] == 0 {
            return Ok(val);
        }
        val.push(b[0]);
    }
    Err(Sl::Parameter)
}
impl OpenSl {
    /// Each slot address must refer to its own *checked* executable guest
    /// import trap. The runtime must validate the calling PC when dispatching.
    pub fn new(io: &mut impl GuestIo, cells: [u64; 14]) -> Result<Self, Sl> {
        if cells.iter().enumerate().any(|(i, p)| {
            *p == 0 || p & 3 != 0 || io.code_id(*p).is_none() || cells[..i].contains(p)
        }) {
            return Err(Sl::Parameter);
        }
        let mut s = Self {
            symbols: [0; IIDS.len()],
            tables: [0; 5],
            objects: BTreeMap::new(),
            views: BTreeMap::new(),
            allocated: 0,
            stopped: false,
        };
        for (i, entry) in crate::iid::TABLE.iter().enumerate() {
            let words = std::array::from_fn::<u64, 2, _>(|k| {
                u64::from_le_bytes(
                    entry.uuid[k * 8..k * 8 + 8]
                        .try_into()
                        .expect("8-byte word"),
                )
            });
            let iid = pin(io, &words)?;
            s.symbols[i] = pin(io, &[iid])?;
        }
        use Method::*;
        for (idx, count, slots) in [
            (0, 10, &[(0, Realize), (3, Interface), (6, Destroy)][..]),
            (1, 15, &[(2, Player), (7, Mix)][..]),
            (2, 12, &[(0, SetPlay), (1, GetPlay), (3, Position)][..]),
            (
                3,
                4,
                &[(0, Enqueue), (1, Clear), (2, QueueState), (3, Callback)][..],
            ),
            (4, 4, &[(0, SetConfig), (1, GetConfig)][..]),
        ] {
            let mut t = vec![0u64; count];
            for &(slot, m) in slots {
                t[slot] = cells[m as usize];
            }
            s.tables[idx] = pin(io, &t)?;
        }
        Ok(s)
    }
    /// Dynamic linker resolves SL_IID_* as a **data pointer to a pointer**.
    pub fn data_export(&self, name: &str) -> Option<u64> {
        if self.stopped {
            return None;
        }
        IIDS.iter()
            .position(|s| *s == name)
            .map(|i| self.symbols[i])
    }
    fn cell(&mut self, io: &mut impl GuestIo, v: View) -> Result<u64, Sl> {
        // Bounded quarantine: retired handle cells never denote another object.
        if self.allocated >= 8192 {
            return Err(Sl::Memory);
        }
        let p = pin(io, &[self.tables[v as usize]])?;
        self.allocated += 1;
        Ok(p)
    }
    fn make(
        &mut self,
        io: &mut impl GuestIo,
        outaddr: u64,
        kind: Kind,
        engine: u64,
        mut p: Option<Player>,
        queue: bool,
    ) -> Result<(), Sl> {
        if self.objects.len() >= 256 {
            return Err(Sl::Memory);
        }
        let h = self.cell(io, View::Object)?;
        let mut views = vec![(h, View::Object)];
        if kind == Kind::Engine {
            views.push((self.cell(io, View::Engine)?, View::Engine));
        }
        if let Some(p) = p.as_mut() {
            views.push((self.cell(io, View::Play)?, View::Play));
            if queue {
                p.queue = self.cell(io, View::Queue)?;
                views.push((p.queue, View::Queue));
            }
            if p.config {
                views.push((self.cell(io, View::Configuration)?, View::Configuration));
            }
        }
        out(io, outaddr, &h.to_le_bytes())?;
        for (k, v) in views {
            self.views.insert(k, (h, v));
        }
        self.objects.insert(
            h,
            Object {
                realized: false,
                engine,
                player: p,
                kind,
            },
        );
        Ok(())
    }
    pub fn create_engine(&mut self, x: [u64; 6], io: &mut impl GuestIo) -> Sl {
        let mut f = || {
            out(io, x[0], &0u64.to_le_bytes())?;
            if self.stopped || x[1] != 0 {
                return Err(Sl::Parameter);
            }
            request(io, 0, x[3], x[4], x[5])?;
            self.make(io, x[0], Kind::Engine, 0, None, false)
        };
        f().err().unwrap_or(Sl::Success)
    }
    fn owning(&self, h: u64, ty: View) -> Result<u64, Sl> {
        match self.views.get(&h) {
            Some((o, v)) if *v == ty => Ok(*o),
            _ => Err(Sl::Parameter),
        }
    }
    fn player(&mut self, h: u64, ty: View, require: bool) -> Result<&mut Player, Sl> {
        let owner = self.owning(h, ty)?;
        let obj = self.objects.get_mut(&owner).ok_or(Sl::Parameter)?;
        if require && !obj.realized {
            return Err(Sl::Precondition);
        }
        obj.player.as_mut().ok_or(Sl::Parameter)
    }
    fn make_player(&mut self, x: [u64; 8], engine: u64, io: &mut impl GuestIo) -> Result<(), Sl> {
        // Source/sink: two guest pointers each. Verify full descriptors; no PCM is read here.
        if x[2] == 0 || x[3] == 0 {
            return Err(Sl::Parameter);
        }
        let ql = w64(io, x[2])?;
        let fmt = w64(io, add(x[2], 8)?)?;
        let ol = w64(io, x[3])?;
        if w64(io, add(x[3], 8)?)? != 0 || w32(io, ol)? != 4 {
            return Err(Sl::Parameter);
        }
        let cap =
            super::queue_capacity(w32(io, ql)?, w32(io, add(ql, 4)?)?).ok_or(Sl::Parameter)?;
        let mix = w64(io, add(ol, 8)?)?;
        let o = self.objects.get(&mix).ok_or(Sl::Precondition)?;
        if o.kind != Kind::Mix || o.engine != engine || !o.realized {
            return Err(Sl::Precondition);
        }
        let format =
            PcmFormat::read_opensl(fmt, |a, b| io.read(a, b)).map_err(|_| Sl::Parameter)?;
        let bits = request(io, 4, x[4], x[5], x[6])?;
        let queue = bits & 1 != 0;
        let config = bits & 2 != 0;
        // Each realized app can request a bounded number of independent clock workers.
        if self
            .objects
            .values()
            .filter(|o| o.kind == Kind::Player)
            .count()
            >= 64
        {
            return Err(Sl::Memory);
        }
        let w = TimedWorker::new(format, cap).map_err(worker_err)?;
        self.make(
            io,
            x[1],
            Kind::Player,
            engine,
            Some(Player {
                worker: w,
                queue: 0,
                config,
                performance: 1,
                stream: 3,
            }),
            queue,
        )
    }
    /// Destroy is void at the guest ABI (caller must preserve X0); returned
    /// status permits a stale/double destroy to fail closed in the dispatcher.
    pub fn method(&mut self, m: Method, x: [u64; 8], io: &mut impl GuestIo) -> Sl {
        self.apply(m, x, io).err().unwrap_or(Sl::Success)
    }
    fn apply(&mut self, m: Method, x: [u64; 8], io: &mut impl GuestIo) -> Result<(), Sl> {
        if self.stopped {
            return Err(Sl::Precondition);
        }
        match m {
            Method::Realize => {
                let o = self.objects.get_mut(&x[0]).ok_or(Sl::Parameter)?;
                if x[1] > 1 {
                    return Err(Sl::Parameter);
                }
                o.realized = true;
                Ok(())
            }
            Method::Interface => {
                out(io, x[2], &0u64.to_le_bytes())?;
                let o = self.objects.get(&x[0]).ok_or(Sl::Parameter)?;
                let iid = crate::iid::kind(&uuid(io, x[1])?);
                if !(o.realized || o.kind == Kind::Player && matches!(iid, 1..=3)) {
                    return Err(Sl::Precondition);
                }
                let ty = match (o.kind, iid) {
                    (Kind::Engine, 0) => View::Engine,
                    (Kind::Player, 1) => View::Play,
                    (Kind::Player, 2) => View::Queue,
                    (Kind::Player, 3) => View::Configuration,
                    _ => return Err(Sl::Unsupported),
                };
                let h = self
                    .views
                    .iter()
                    .find_map(|(k, v)| (*v == (x[0], ty)).then_some(*k))
                    .ok_or(Sl::Unsupported)?;
                out(io, x[2], &h.to_le_bytes())
            }
            Method::Destroy => {
                if self.objects.remove(&x[0]).is_none() {
                    return Err(Sl::Parameter);
                } // joins worker on drop
                self.views.retain(|_, v| v.0 != x[0]);
                Ok(())
            }
            Method::Mix | Method::Player => {
                out(io, x[1], &0u64.to_le_bytes())?;
                let h = self.owning(x[0], View::Engine)?;
                if !self.objects.get(&h).is_some_and(|o| o.realized) {
                    return Err(Sl::Precondition);
                }
                if m == Method::Mix {
                    request(io, 1, x[2], x[3], x[4])?;
                    self.make(io, x[1], Kind::Mix, h, None, false)
                } else {
                    self.make_player(x, h, io)
                }
            }
            Method::Enqueue => {
                let p = self.player(x[0], View::Queue, true)?;
                let n = u32::try_from(x[2]).map_err(|_| Sl::Parameter)?;
                if x[1] == 0
                    || n == 0
                    || x[1].checked_add(u64::from(n) - 1).is_none()
                    || !io.readable(x[1], n as usize)
                {
                    return Err(Sl::Parameter);
                }
                p.worker.enqueue(n).map_err(worker_err)
            }
            Method::Clear => self
                .player(x[0], View::Queue, true)?
                .worker
                .clear()
                .map_err(worker_err),
            Method::QueueState => {
                let (_, _, (len, i)) = self
                    .player(x[0], View::Queue, true)?
                    .worker
                    .snapshot()
                    .map_err(worker_err)?;
                let mut buf = [0; 8];
                buf[..4].copy_from_slice(&(len as u32).to_le_bytes());
                buf[4..].copy_from_slice(&i.to_le_bytes());
                out(io, x[1], &buf)
            }
            Method::Callback => {
                let p = self.player(x[0], View::Queue, true)?;
                let callback = if x[1] == 0 {
                    None
                } else {
                    if x[1] & 3 != 0 {
                        return Err(Sl::Parameter);
                    }
                    Some((x[1], x[2], io.code_id(x[1]).ok_or(Sl::Parameter)?))
                };
                p.worker.register_hook(callback).map_err(worker_err)
            }
            Method::SetPlay => {
                let p = self.player(x[0], View::Play, true)?;
                let s = match x[1] as u32 {
                    1 => PlayState::Stopped,
                    2 => PlayState::Paused,
                    3 => PlayState::Playing,
                    _ => return Err(Sl::Parameter),
                };
                p.worker.set_state(s).map_err(worker_err)
            }
            Method::GetPlay | Method::Position => {
                let p = self.player(x[0], View::Play, true)?;
                let (s, pos, _) = p.worker.snapshot().map_err(worker_err)?;
                out(
                    io,
                    x[1],
                    &(if m == Method::GetPlay { s as u32 } else { pos }).to_le_bytes(),
                )
            }
            Method::SetConfig | Method::GetConfig => {
                let owner = self.owning(x[0], View::Configuration)?;
                if m == Method::SetConfig && self.objects[&owner].realized {
                    return Err(Sl::Precondition);
                }
                let p = self.player(x[0], View::Configuration, false)?;
                let key = key(io, x[1])?;
                let (val, limit) = match key.as_slice() {
                    b"androidPerformanceMode" => (&mut p.performance, 3),
                    b"androidPlaybackStreamType" => (&mut p.stream, 5),
                    _ => return Err(Sl::Unsupported),
                };
                if m == Method::SetConfig {
                    if x[3] != 4 {
                        return Err(Sl::Parameter);
                    }
                    let v = w32(io, x[2])?;
                    if v > limit {
                        return Err(Sl::Parameter);
                    }
                    *val = v;
                    Ok(())
                } else {
                    let n = w32(io, x[2])?;
                    out(io, x[2], &4u32.to_le_bytes())?;
                    if n < 4 {
                        return Err(Sl::Insufficient);
                    }
                    out(io, x[3], &val.to_le_bytes())
                }
            }
        }
    }
    /// poll each live queue at the owning guest scheduler's safe point.
    pub fn take_callback(
        &mut self,
        owner: u64,
        timeout: Duration,
        io: &impl GuestIo,
    ) -> Result<Option<Callback>, Sl> {
        let p = self
            .objects
            .get_mut(&owner)
            .and_then(|o| o.player.as_mut())
            .ok_or(Sl::Parameter)?;
        let Some(r) = p.worker.take_ready(timeout).map_err(worker_err)? else {
            return Ok(None);
        };
        let Some((pc, data, id)) = r.callback else {
            p.worker.acknowledge(r).map_err(worker_err)?;
            return Ok(None);
        };
        if io.code_id(pc) != Some(id) {
            p.worker.request_shutdown();
            return Err(Sl::Precondition);
        }
        Ok(Some(Callback {
            pc,
            args: [p.queue, data],
            owner,
            receipt: r,
            code_id: id,
        }))
    }
    pub fn acknowledge(&mut self, cb: Callback) -> Result<(), Sl> {
        let p = self
            .objects
            .get_mut(&cb.owner)
            .and_then(|o| o.player.as_mut())
            .ok_or(Sl::Parameter)?;
        p.worker.acknowledge(cb.receipt).map_err(worker_err)
    }
    pub fn shutdown(&mut self) {
        self.stopped = true;
        self.objects.clear();
        self.views.clear();
    }
}
