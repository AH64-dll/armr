//! Guest import code is immutable after sealing. Callable cells occupy eight
//! bytes each. Data symbols consume capacity but never an SVC immediate.
use crate::Registers;
mod trace;
use std::{
    collections::HashMap,
    fmt::Write,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};

const CELLS: u64 = 8;
const HISTORY: usize = 64;
const DETAIL: usize = 159;
#[derive(Clone, Copy)]
pub enum Symbol {
    Cell(u32),
    Data(u64),
}
pub enum Entry {
    Handler,
    Inline(u32, u32),
    Data(u64),
}
pub struct Registry {
    trace: trace::Trace,
    pub base: u64,
    capacity: usize,
    pub sealed: bool,
    names: Vec<String>,
    symbols: HashMap<String, Symbol>,
    pub code: Vec<u8>,
    sequence: AtomicU64,
    journal: Option<Mutex<Vec<Record>>>,
}
#[derive(Default, Clone)]
struct Record {
    seq: u64,
    thread: u64,
    index: usize,
    args: [u64; 3],
    result: u64,
    platform: u64,
    lr: u64,
    status: Option<bool>,
    detail: String,
    truncated: bool,
}
impl Registry {
    pub fn new(base: u64, capacity: usize, journal: bool) -> Self {
        let valid = base % 4 == 0
            && capacity <= u16::MAX as usize
            && base.checked_add(capacity as u64 * CELLS).is_some();
        let capacity = if valid { capacity } else { 0 };
        Self {
            trace: trace::Trace::new(),
            base,
            capacity,
            sealed: false,
            names: vec![],
            symbols: HashMap::new(),
            code: Vec::with_capacity(capacity * 8),
            sequence: AtomicU64::new(0),
            journal: journal.then(|| Mutex::new(vec![Record::default(); HISTORY])),
        }
    }
    pub fn register(&mut self, name: &str, entry: Entry) -> Result<(), String> {
        if self.capacity == 0 {
            return Err("AArch64 import registry configuration is invalid".into());
        }
        if self.sealed {
            return Err("AArch64 import registry is sealed".into());
        }
        if name.is_empty() || name.len() > 1024 || matches!(entry, Entry::Data(0)) {
            return Err(match entry {
                Entry::Handler => "AArch64 import name or handler is invalid",
                Entry::Inline(..) => "AArch64 inline-stub import name is invalid",
                Entry::Data(_) => "AArch64 data import name or address is invalid",
            }
            .into());
        }
        if self.symbols.contains_key(name) {
            return Err(format!("duplicate AArch64 import: {name}"));
        }
        if self.symbols.len() >= self.capacity {
            return Err("AArch64 import registry is full".into());
        }
        let symbol = match entry {
            Entry::Data(address) => {
                if (self.base..self.base + self.capacity as u64 * CELLS).contains(&address) {
                    return Err("AArch64 data import overlaps reserved import code".into());
                }
                Symbol::Data(address)
            }
            callable => {
                let immediate = self.names.len() as u32 + 1;
                let (first, second) = match callable {
                    Entry::Inline(a, b) => (a, b),
                    _ => (0xd4000001 | (immediate << 5), 0xd65f03c0u32),
                };
                self.code.extend(first.to_le_bytes());
                self.code.extend(second.to_le_bytes());
                self.names.push(name.into());
                self.trace.add();
                Symbol::Cell(immediate)
            }
        };
        self.symbols.insert(name.into(), symbol);
        Ok(())
    }
    pub fn seal(&mut self) -> Result<(), String> {
        if self.symbols.is_empty() {
            return Err("cannot seal an invalid or empty AArch64 import registry".into());
        }
        self.sealed = true;
        Ok(())
    }
    pub fn count(&self) -> usize {
        self.symbols.len()
    }
    pub fn contains(&self, name: &str) -> bool {
        self.symbols.contains_key(name)
    }
    pub fn resolve(&self, name: &str, callable: bool) -> Option<u64> {
        if !self.sealed {
            return None;
        }
        match *self.symbols.get(name)? {
            Symbol::Cell(n) => Some(self.base + (n as u64 - 1) * CELLS),
            Symbol::Data(a) => (!callable).then_some(a),
        }
    }
    pub fn name(&self, n: u32) -> Option<&str> {
        if !self.sealed {
            return None;
        }
        self.names
            .get(n.checked_sub(1)? as usize)
            .map(String::as_str)
    }
    pub fn read(&self, addr: u64, n: usize) -> Option<&[u8]> {
        if !self.sealed {
            return None;
        }
        self.code
            .get(usize::try_from(addr.checked_sub(self.base)?).ok()?..)?
            .get(..n)
    }
    pub fn begin(&self, n: u32, thread: u64, r: &Registers) -> u64 {
        if self.name(n).is_none() {
            return 0;
        }
        let seq = self
            .sequence
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        if let Some(journal) = &self.journal {
            let mut records = journal.lock().unwrap_or_else(|e| e.into_inner());
            let slot = &mut records[(seq.wrapping_sub(1) as usize) % HISTORY];
            // A delayed publisher must not evict a newer generation.
            if slot.seq < seq {
                slot.seq = seq;
                slot.thread = thread;
                slot.index = (n - 1) as usize;
                slot.args.copy_from_slice(&r.x[..3]);
                slot.result = r.x[0];
                slot.platform = r.platform;
                slot.lr = r.saved[11];
                slot.status = None;
                slot.detail.clear();
                slot.truncated = false;
            }
        }
        seq
    }
    pub fn finish(&self, seq: u64, ok: bool, result: u64, detail: &[u8]) {
        if let Some(journal) = &self.journal {
            let mut records = journal.lock().unwrap_or_else(|e| e.into_inner());
            let slot = &mut records[seq.wrapping_sub(1) as usize % HISTORY];
            if slot.seq == seq && seq != 0 {
                slot.status = Some(ok);
                slot.result = result;
                slot.truncated = detail.len() > DETAIL;
                let bytes = &detail[..detail.len().min(DETAIL)];
                let bytes = bytes.split(|&v| v == 0).next().unwrap_or_default();
                slot.detail.push_str(&String::from_utf8_lossy(bytes));
            }
        }
    }
    pub fn recent(&self, limit: usize) -> String {
        let Some(journal) = &self.journal else {
            return String::new();
        };
        if limit == 0 {
            return String::new();
        }
        let mut records = journal.lock().unwrap_or_else(|e| e.into_inner()).clone();
        records.retain(|r| r.seq != 0);
        records.sort_unstable_by_key(|r| r.seq);
        let rows = &records[records.len().saturating_sub(limit)..];
        let overflow = self.sequence.load(Ordering::Relaxed) > HISTORY as u64;
        let mut text = format!("count{}-overflow{}:", rows.len(), u8::from(overflow));
        for (i, r) in rows.iter().enumerate() {
            if i != 0 {
                text.push('|')
            }
            let status = match r.status {
                Some(true) => "pass",
                Some(false) => "fail",
                None => "pending",
            };
            let detail = if r.detail.is_empty() {
                "none".to_string()
            } else {
                r.detail.replace(['|', '\r', '\n'], "_")
            };
            let _=write!(text,"seq{}-thread{:#x}-name{}-x0in{:#x}-x1in{:#x}-x2in{:#x}-x0out{:#x}-x18{:#x}-lr{:#x}-status{status}-detail{detail}-truncated{}",r.seq,r.thread,self.names[r.index],r.args[0],r.args[1],r.args[2],r.result,r.platform,r.lr,u8::from(r.truncated));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn symbols_are_transactional_and_data_skips_svc_numbers() {
        let mut r = Registry::new(0x1000, 3, false);
        assert!(r.seal().is_err());
        assert!(r.register("x", Entry::Data(0x1017)).is_err());
        r.register("x", Entry::Data(0x1018)).unwrap();
        assert!(r.register("x", Entry::Handler).is_err());
        r.register("a", Entry::Inline(1, 2)).unwrap();
        r.register("b", Entry::Handler).unwrap();
        assert!(r.register("full", Entry::Handler).is_err());
        assert!(r.resolve("x", false).is_none());
        assert!(r.read(0x1000, 8).is_none());
        r.seal().unwrap();
        assert!(r.register("sealed", Entry::Handler).is_err());
        assert_eq!(r.resolve("x", false), Some(0x1018));
        assert_eq!(r.resolve("x", true), None);
        assert_eq!(r.resolve("b", true), Some(0x1008));
        assert_eq!(
            r.read(0x1008, 8),
            Some(&[0x41, 0, 0, 0xd4, 0xc0, 3, 0x5f, 0xd6][..])
        );
        assert!(r.read(0x1001, usize::MAX).is_none());
        assert!(r.read(0x1010, 0).is_some());
        assert_eq!(r.name(0), None);
        assert_eq!(r.name(2), Some("b"));
        assert_eq!(r.begin(2, 1, &Registers::default()), 1);
        assert_eq!(r.recent(1), "");
    }
    #[test]
    fn nested_dispatch_preserves_jni_history_per_thread() {
        let mut r = Registry::new(0, 2, true);
        r.register("__isomr_jvm_get_env", Entry::Handler).unwrap();
        r.register("malloc", Entry::Handler).unwrap();
        r.seal().unwrap();
        let regs = Registers::default();
        let outer = r.begin(1, 1, &regs);
        r.enter(1, outer, &regs);
        let nested = r.begin(2, 1, &regs);
        r.enter(2, nested, &regs);
        r.finish(nested, true, 7, b"nested");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert_eq!(r.last(0), 0);
                let seq = r.begin(2, 2, &regs);
                r.enter(2, seq, &regs);
                assert_eq!(r.last(1), 0);
                assert_eq!(r.history(1, 2), "malloc");
                r.finish(seq, true, 9, b"worker");
            });
        });
        r.finish(outer, true, 8, b"outer");
        assert_eq!(r.last(0), nested);
        assert_eq!(r.last(1), outer);
        assert_eq!(r.history(1, 2), "__isomr_jvm_get_env,malloc");
        for tag in ["nested", "outer", "worker"] {
            assert!(r.recent(3).contains(tag));
        }
    }
    #[test]
    fn journal_ignores_late_returns_and_sanitizes_fields() {
        let mut r = Registry::new(0, 1, true);
        r.register("a", Entry::Handler).unwrap();
        r.seal().unwrap();
        for i in 1..=65 {
            assert_eq!(r.begin(1, 10, &Registers::default()), i)
        }
        r.finish(1, false, 0, b"stale");
        assert!(r
            .recent(1)
            .contains("count1-overflow1:seq65-thread0xa-namea"));
        assert!(r.recent(1).contains("statuspending"));
        r.finish(65, true, 42, b"ok|\r\n");
        assert!(r.recent(1).ends_with("statuspass-detailok___-truncated0"));
        assert!(!r.recent(64).contains("stale"));
    }
}
