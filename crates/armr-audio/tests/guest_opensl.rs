// No sound assets. Deterministic silence; expect callback/data behavior only.
use armr_audio::opensl::{GuestIo, Method, OpenSl, Sl};
use std::time::Duration;
const P: usize = 0x1000;
struct Mem {
    bytes: Vec<u8>,
    next: usize,
    code_revision: u64,
}
impl Mem {
    fn new() -> Self {
        Self {
            bytes: vec![0; 0x20000],
            next: 0x10000,
            code_revision: 1,
        }
    }
    fn u64(&self, p: usize) -> u64 {
        u64::from_le_bytes(self.bytes[p..p + 8].try_into().unwrap())
    }
    fn u32(&self, p: usize) -> u32 {
        u32::from_le_bytes(self.bytes[p..p + 4].try_into().unwrap())
    }
    fn put32(&mut self, p: usize, v: u32) {
        self.bytes[p..p + 4].copy_from_slice(&v.to_le_bytes())
    }
    fn put64(&mut self, p: usize, v: u64) {
        self.bytes[p..p + 8].copy_from_slice(&v.to_le_bytes())
    }
}
impl GuestIo for Mem {
    fn read(&self, p: u64, o: &mut [u8]) -> bool {
        if !self.readable(p, o.len()) {
            return false;
        }
        let p = p as usize;
        o.copy_from_slice(&self.bytes[p..p + o.len()]);
        true
    }
    fn readable(&self, p: u64, n: usize) -> bool {
        p >= P as u64
            && p.checked_add(n as u64)
                .is_some_and(|e| e <= self.bytes.len() as u64 && !(p < 0x7000 && e > 0x6800))
    }
    fn write(&mut self, p: u64, x: &[u8]) -> bool {
        if !self.readable(p, x.len()) || p + x.len() as u64 > 0x10000 {
            return false;
        }
        let p = p as usize;
        self.bytes[p..p + x.len()].copy_from_slice(x);
        true
    }
    fn pin(&mut self, x: &[u64]) -> Option<u64> {
        let at = self.next;
        if at + x.len() * 8 > self.bytes.len() {
            return None;
        }
        for v in x {
            self.put64(self.next, *v);
            self.next += 8;
        }
        Some(at as u64)
    }
    fn code_id(&self, pc: u64) -> Option<u64> {
        (pc & 3 == 0 && (0x4000_0000..0x4000_0100).contains(&pc)).then_some(self.code_revision)
    }
}
fn call(s: &mut OpenSl, m: &mut Mem, method: Method, args: &[u64]) -> Sl {
    let mut x = [0; 8];
    x[..args.len()].copy_from_slice(args);
    s.method(method, x, m)
}
fn iid(s: &OpenSl, m: &Mem, name: &str) -> u64 {
    m.u64(s.data_export(name).unwrap() as usize)
}
fn iface(s: &mut OpenSl, m: &mut Mem, obj: u64, name: &str) -> u64 {
    let i = iid(s, m, name);
    assert_eq!(
        call(s, m, Method::Interface, &[obj, i, 0x1100]),
        Sl::Success
    );
    m.u64(0x1100)
}
fn new() -> (OpenSl, Mem) {
    let mut m = Mem::new();
    let cells = std::array::from_fn(|i| 0x40000000 + 4 * i as u64);
    let s = OpenSl::new(&mut m, cells).unwrap();
    (s, m)
}
fn make(s: &mut OpenSl, m: &mut Mem) -> (u64, u64, u64, u64) {
    assert_eq!(s.create_engine([0x1100, 0, 0, 0, 0, 0], m), Sl::Success);
    let eng = m.u64(0x1100);
    assert_eq!(m.u64(m.u64(eng as usize) as usize + 3 * 8), 0x40000004); // real double-deref -> exact Interface cell
    let id = iid(s, m, "SL_IID_ENGINE");
    assert_eq!(
        call(s, m, Method::Interface, &[eng, id, 0x1100]),
        Sl::Precondition
    );
    assert_eq!(m.u64(0x1100), 0);
    assert_eq!(call(s, m, Method::Realize, &[eng, 0]), Sl::Success);
    let ei = iface(s, m, eng, "SL_IID_ENGINE");
    assert_eq!(call(s, m, Method::Mix, &[ei, 0x1100]), Sl::Success);
    let mix = m.u64(0x1100);
    assert_eq!(call(s, m, Method::Realize, &[mix, 0]), Sl::Success);
    m.put64(0x1500, 0x1600);
    m.put64(0x1508, 0x1700);
    m.put32(0x1600, 0x800007bd);
    m.put32(0x1604, 1);
    for (i, v) in [2, 1, 8_000_000, 16, 16, 0, 2].into_iter().enumerate() {
        m.put32(0x1700 + i * 4, v);
    }
    m.put64(0x1800, 0x1900);
    m.put64(0x1808, 0);
    m.put32(0x1900, 4);
    m.put64(0x1908, mix);
    m.put64(0x1a00, iid(s, m, "SL_IID_ANDROIDSIMPLEBUFFERQUEUE"));
    m.put64(0x1a08, iid(s, m, "SL_IID_ANDROIDCONFIGURATION"));
    m.put32(0x1b00, 1);
    m.put32(0x1b04, 1);
    assert_eq!(
        call(
            s,
            m,
            Method::Player,
            &[ei, 0x1100, 0x1500, 0x1800, 2, 0x1a00, 0x1b00]
        ),
        Sl::Success
    );
    let player = m.u64(0x1100);
    let q = iface(s, m, player, "SL_IID_BUFFERQUEUE");
    let play = iface(s, m, player, "SL_IID_PLAY");
    let cfg = iface(s, m, player, "SL_IID_ANDROIDCONFIGURATION");
    (player, q, play, cfg)
}
#[test]
fn playback_queue_callback_and_retirement_from_android_descriptors() {
    let (mut s, mut m) = new();
    let (p, q, play, cfg) = make(&mut s, &mut m);
    assert_eq!(
        call(&mut s, &mut m, Method::SetPlay, &[play, 3]),
        Sl::Precondition
    );
    m.bytes[0x2000..0x2000 + b"androidPerformanceMode\0".len()]
        .copy_from_slice(b"androidPerformanceMode\0");
    m.put32(0x2100, 2);
    assert_eq!(
        call(&mut s, &mut m, Method::SetConfig, &[cfg, 0x2000, 0x2100, 4]),
        Sl::Success
    );
    assert_eq!(call(&mut s, &mut m, Method::Realize, &[p, 0]), Sl::Success);
    assert_eq!(
        call(&mut s, &mut m, Method::SetConfig, &[cfg, 0x2000, 0x2100, 4]),
        Sl::Precondition
    );
    // Start and end of this wrapped span are mapped, interior is not.
    assert_eq!(
        call(&mut s, &mut m, Method::Enqueue, &[q, 0x6000, 0x2000]),
        Sl::Parameter
    );
    assert_eq!(
        call(&mut s, &mut m, Method::Enqueue, &[q, 0x6000, 160]),
        Sl::Success
    );
    assert_eq!(
        call(&mut s, &mut m, Method::Enqueue, &[q, 0x6000, 160]),
        Sl::Insufficient
    );
    assert_eq!(
        call(&mut s, &mut m, Method::Callback, &[q, 0x400000f0, 0x2345]),
        Sl::Success
    );
    assert_eq!(
        call(&mut s, &mut m, Method::SetPlay, &[play, 3]),
        Sl::Success
    );
    let cb = s
        .take_callback(p, Duration::from_secs(3), &m)
        .unwrap()
        .unwrap();
    assert!(cb.valid_code(&m));
    assert_eq!(cb.args, [q, 0x2345]);
    assert_eq!(
        call(&mut s, &mut m, Method::QueueState, &[q, 0x2200]),
        Sl::Success
    );
    assert_eq!(m.u64(0x2200), 1 << 32);
    assert_eq!(
        call(&mut s, &mut m, Method::Position, &[play, 0x2300]),
        Sl::Success
    );
    assert_eq!(m.u32(0x2300), 10);
    assert_eq!(s.acknowledge(cb), Ok(()));
    assert!(s.acknowledge(cb).is_err());
    assert_eq!(call(&mut s, &mut m, Method::Destroy, &[p]), Sl::Success);
    assert_eq!(
        call(&mut s, &mut m, Method::Enqueue, &[q, 0x6000, 160]),
        Sl::Parameter
    );
    assert_eq!(call(&mut s, &mut m, Method::Destroy, &[p]), Sl::Parameter);
    s.shutdown();
    assert!(s.data_export("SL_IID_ENGINE").is_none());
}
#[test]
fn changed_code_mapping_invalidates_callback_without_retargeting() {
    let (mut s, mut m) = new();
    let (p, q, play, _) = make(&mut s, &mut m);
    assert_eq!(call(&mut s, &mut m, Method::Realize, &[p, 0]), Sl::Success);
    assert_eq!(
        call(&mut s, &mut m, Method::Callback, &[q, 0x400000f0, 5]),
        Sl::Success
    );
    m.code_revision = 2;
    assert_eq!(
        call(&mut s, &mut m, Method::Enqueue, &[q, 0x6000, 2]),
        Sl::Success
    );
    assert_eq!(
        call(&mut s, &mut m, Method::SetPlay, &[play, 3]),
        Sl::Success
    );
    assert!(matches!(
        s.take_callback(p, Duration::from_secs(3), &m),
        Err(Sl::Precondition)
    ));
}
