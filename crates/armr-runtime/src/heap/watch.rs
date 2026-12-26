//! Opt-in write provenance. Only matching allocations own an event ring.
use super::*;
#[derive(Default)]
pub struct Origin<'a> {
    pub regs: [u64; 4],
    pub thread: u64,
    pub dispatch: u64,
    pub jni_seq: u64,
    pub name: &'a str,
    pub jni: &'a str,
    pub note: &'a str,
    pub recent: &'a str,
    pub guest: bool,
}
struct Watch {
    generation: u64,
    initial: String,
    allocation: String,
    events: VecDeque<String>,
    overflow: bool,
}
pub struct Watches {
    pub config: [usize; 3],
    pub tag: String,
    next: u64,
    sequence: u64,
    live: BTreeMap<usize, Watch>,
}
impl Watches {
    pub fn new(config: [usize; 3]) -> Self {
        Self {
            config,
            tag: String::new(),
            next: 1,
            sequence: 1,
            live: BTreeMap::new(),
        }
    }
    pub fn remove(&mut self, x: usize) {
        self.live.remove(&x);
    }
    fn value(&self, arena: &Arena, x: usize) -> u64 {
        let mut b = [0; 8];
        arena.read(x + self.config[1], &mut b[..self.config[2]]);
        u64::from_le_bytes(b)
    }
    pub fn configure(&mut self, arena: &Arena, x: usize, n: usize, kind: Kind) {
        let size = self.config[0];
        if size == 0
            || (size != n && size.checked_add(slack()) != Some(n))
            || matches!(kind, Kind::Mapping(_))
        {
            return;
        }
        let label = if !self.tag.is_empty() {
            &self.tag
        } else if kind == Kind::Zero {
            "calloc-zero"
        } else {
            "malloc"
        };
        let initial = format!(
            "watch-generation{}-watch-initial-{label}-watch-initial-value0x{:x}",
            self.next,
            self.value(arena, x)
        );
        self.live.insert(
            x,
            Watch {
                generation: self.next,
                initial,
                allocation: String::new(),
                events: VecDeque::new(),
                overflow: false,
            },
        );
        self.next = self.next.saturating_add(1);
    }
    pub fn active(&self, x: usize) -> bool {
        self.live.contains_key(&x)
    }
    fn overlap(&self, r: &Span) -> Option<(usize, u64)> {
        let (&x, w) = self.live.range(..=r.start).next_back()?;
        let start = x + self.config[1];
        (r.start < start + self.config[2] && r.end > start).then_some((x, w.generation))
    }
    pub fn generation(&self, r: &Span) -> u64 {
        self.overlap(r).map_or(0, |v| v.1)
    }
    pub fn store(
        &mut self,
        arena: &mut Arena,
        r: Span,
        bytes: &[u8],
        origin: &Origin,
    ) -> Option<u64> {
        let Some((x, generation)) = self.overlap(&r) else {
            return arena.write(r.start, bytes).then_some(0);
        };
        let before = self.value(arena, x);
        if !arena.write(r.start, bytes) {
            return None;
        }
        let after = self.value(arena, x);
        let [pc, lr, tp, sp] = origin.regs;
        let name = if origin.guest {
            format!("guest-after-{}-jni-{}", origin.name, origin.jni)
        } else {
            origin.name.to_owned()
        };
        let event = format!(
            "seq{}-origin{name}-jni-note{}-write-offset{}-write-size{}\
             -before0x{before:x}-after0x{after:x}-guest-pc0x{pc:x}\
             -guest-lr0x{lr:x}-guest-tp0x{tp:x}-guest-sp0x{sp:x}\
             -dispatch-seq{}-last-jni-dispatch-seq{}-thread0x{:x}",
            self.sequence,
            origin.note,
            r.start - x,
            r.len(),
            origin.dispatch,
            origin.jni_seq,
            origin.thread
        );
        self.sequence = self.sequence.saturating_add(1);
        let w = self.live.get_mut(&x)?;
        if w.events.len() == 16 {
            w.events.pop_front();
            w.overflow = true
        }
        w.events.push_back(event);
        Some(generation)
    }
}
impl State {
    pub fn annotate(&mut self, address: u64, o: &Origin) {
        let x = address.wrapping_sub(self.base) as usize;
        if !self.watches.active(x) {
            return;
        }
        let [_, lr, fp, sp] = o.regs;
        let mut p = fp;
        let mut frames = String::new();
        for i in 0..16 {
            let mut data = [0; 16];
            let Some(r) = self.span(p, 16) else { break };
            if p % 16 != 0 || !self.access(&r, false) || !self.arena.read(r.start, &mut data) {
                break;
            }
            let next = u64::from_le_bytes(data[..8].try_into().unwrap());
            let ret = u64::from_le_bytes(data[8..].try_into().unwrap());
            if ret == 0 {
                break;
            }
            frames.push_str(&format!("{}0x{ret:x}", if i == 0 { "-" } else { "," }));
            if next <= p {
                break;
            }
            p = next;
        }
        let w = self.watches.live.get_mut(&x).unwrap();
        w.allocation = format!(
            "-watch-allocation-seq{}-watch-allocation-lr0x{lr:x}\
             -watch-allocation-fp0x{fp:x}-watch-allocation-sp0x{sp:x}\
             -watch-allocation-dispatch-seq{}-watch-allocation-last-jni-dispatch-seq{}\
             -watch-allocation-last-jni-{}-watch-allocation-jni-note-{}\
             -watch-allocation-recent-imports-{}-watch-allocation-frame-lrs{frames}",
            self.watches.sequence, o.dispatch, o.jni_seq, o.jni, o.note, o.recent
        );
        self.watches.sequence = self.watches.sequence.saturating_add(1);
    }
    pub fn describe(&self, address: u64, size: usize) -> String {
        let pos = address.wrapping_sub(self.base) as usize;
        let Some((x, b)) = self.block(pos).filter(|(_, b)| size <= b.end - pos) else {
            return "not-active-allocation".into();
        };
        let mut text = format!(
            "active-allocation-heap-offset{pos}-allocation-offset{x}\
             -allocation-size{}-range-offset{}-range-size{size}",
            b.end - x,
            pos - x
        );
        if let Some(w) = self.watches.live.get(&x) {
            text.push_str(&format!(
                "-{}{}-watch-events{}-watch-overflow{}",
                w.initial,
                w.allocation,
                w.events.len(),
                u8::from(w.overflow)
            ));
            for (i, event) in w.events.iter().enumerate() {
                text.push_str(&format!("-event{i}-{event}"))
            }
        }
        text
    }
    pub fn dump(&self, tag: &str) {
        for (&x, b) in &self.blocks {
            crate::log(&format!(
                "ISOMR_HEAP_LIVE tag={tag} offset={x:x} size={:x}",
                b.end - x
            ))
        }
    }
}
