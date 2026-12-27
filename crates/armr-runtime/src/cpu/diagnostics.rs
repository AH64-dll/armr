//! Read-only snapshots for guest faults. Never follow a pointer outside a
//! validated guest range or hold a heap guard while formatting a report.
use crate::{elf::Graph, heap::Heap, registry::Registry};
use std::fmt::Write;
mod producer;

#[repr(C)]
pub struct Snapshot {
    pub x: [u64; 31],
    pub sp: u64,
    pub base: u64,
    pub top: u64,
}
pub struct Report<'a> {
    pub regs: &'a Snapshot,
    pub heap: &'a Heap,
    pub graph: &'a Graph,
    pub imports: &'a Registry,
}

pub fn instruction(word: u32) -> &'static str {
    match word {
        0xd503205f => "wait-for-event",
        0xd503207f => "wait-for-interrupt",
        w if w & 0x7c00_0000 == 0x1400_0000 => match w & 0x03ff_ffff {
            0 => "branch-self",
            1..=0x01ff_ffff => "branch-forward",
            _ => "branch-backward",
        },
        w if w & 0xff00_0010 == 0x5400_0000 || w & 0x7e00_0000 == 0x3400_0000 => {
            match (w >> 5) & 0x7ffff {
                0 => "conditional-branch-self",
                1..=0x3ffff => "conditional-branch-forward",
                _ => "conditional-branch-backward",
            }
        }
        w if w & 0x7e00_0000 == 0x3600_0000 => match (w >> 5) & 0x3fff {
            0 => "test-branch-self",
            1..=0x1fff => "test-branch-forward",
            _ => "test-branch-backward",
        },
        w if w & 0x3f00_0000 == 0x0800_0000 => {
            if w & 0x0040_0000 != 0 {
                "exclusive-load"
            } else {
                "exclusive-store"
            }
        }
        _ => "other",
    }
}
fn list(values: impl Iterator<Item = String>) -> String {
    let text = values.collect::<Vec<_>>().join(",");
    if text.is_empty() {
        "none".into()
    } else {
        text
    }
}
impl Report<'_> {
    fn word(&self, a: u64) -> Option<u64> {
        let mut buf = [0; 8];
        (self.heap.load(a, &mut buf, None, false, None) != 0).then(|| u64::from_le_bytes(buf))
    }
    fn words(&self, a: u64, n: usize) -> impl Iterator<Item = u64> + '_ {
        (0..n as u64).map_while(move |i| self.word(a.checked_add(i * 8)?))
    }
    fn module<const N: usize>(&self, a: u64, code: bool) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        self.graph.at(a)?.read(a, &mut bytes, code).then_some(bytes)
    }
    fn classify(&self, a: u64, code: bool) -> &'static str {
        if code {
            if a == 0 {
                return "null";
            }
            if a % 4 != 0 {
                return "unaligned";
            }
            if self.imports.read(a, 4).is_some() {
                return "import-cell";
            }
            if self.module::<4>(a, true).is_some() {
                return "module-code";
            }
            if self.module::<1>(a, false).is_some() {
                return "module-nonexecute";
            }
            if self.heap.contains(a) {
                return "guest-heap";
            }
            if a == 0x7fff_ffff_f000 {
                return "terminal";
            }
        } else {
            if (self.regs.base..self.regs.top).contains(&a) {
                return "guest-stack";
            }
            if self.heap.contains(a) {
                return "guest-heap";
            }
            if self.module::<1>(a, false).is_some() {
                return "module-data";
            }
        }
        "unmapped"
    }
    fn address(&self, a: u64, code: bool) -> String {
        match self.graph.at(a) {
            Some(m) => format!("{}+{:#x}", m.name, a - m.base),
            None => self.classify(a, code).into(),
        }
    }
    fn frames(&self) -> String {
        let mut a = self.regs.x[29];
        let mut frames = Vec::new();
        while frames.len() < 12
            && a % 16 == 0
            && a >= self.regs.base
            && a.checked_add(16).is_some_and(|end| end <= self.regs.top)
        {
            let mut pair = [0; 16];
            if self.heap.load(a, &mut pair, None, false, None) == 0 {
                break;
            }
            let next = u64::from_le_bytes(pair[..8].try_into().unwrap());
            let lr = u64::from_le_bytes(pair[8..].try_into().unwrap());
            frames.push(format!("{lr:#x}"));
            if next <= a {
                break;
            }
            a = next
        }
        list(frames.into_iter())
    }
    fn object(&self) -> Option<String> {
        let obj = self.regs.x[19];
        let mut text = String::new();
        if let Some(vt) = self.word(obj) {
            let _ = write!(text, "vt={}", self.address(vt, false));
            if let Some(slot) = vt.checked_add(24).and_then(|a| {
                self.module::<8>(a, false)
                    .map(u64::from_le_bytes)
                    .or_else(|| self.word(a))
            }) {
                let _ = write!(text, " vt3={}", self.address(slot, false));
            }
            text.push(' ');
        }
        for i in 0..9 {
            let offset = 0x100 + i * 8;
            let v = self.word(obj.checked_add(offset)?)?;
            if i > 0 {
                text.push(',')
            }
            let _ = write!(text, "+{offset:#x}={v:#x}");
        }
        Some(text)
    }
    fn registers(&self) -> String {
        let mut text = String::new();
        for i in (0..=8).chain([19, 20, 21, 22, 28, 29, 30]) {
            let _ = write!(text, " x{i:x}={:x}", self.regs.x[i]);
        }
        let _ = write!(text, " sp={:x}", self.regs.sp);
        for i in [0, 1, 6, 7, 19, 20, 21, 22, 29] {
            let a = self.regs.x[i];
            if let Some(v) = self.word(a).filter(|&v| a != 0 && v != 0) {
                let _ = write!(text, " *x{i:x}={v:x}");
            }
        }
        text
    }
    fn heap_registers(&self, ranges: bool) -> String {
        list(
            (19..=28)
                .filter(|&i| self.heap.contains(self.regs.x[i]))
                .take(8)
                .map(|i| {
                    let a = self.regs.x[i];
                    if ranges {
                        return format!("x{i}={}", self.heap.read().describe(a, 1));
                    }
                    let words = self.words(a, 24).collect::<Vec<_>>();
                    let mask = words
                        .iter()
                        .enumerate()
                        .fold(0u32, |m, (i, &v)| m | (u32::from(v != 0) << i));
                    let mut text = format!("x{i}-words{}-nz{mask:#x}", words.len());
                    for (j, value) in words.iter().enumerate() {
                        let _ = write!(text, "-w{j}={value:#x}");
                    }
                    if matches!(i, 19 | 20 | 24) {
                        for (j, &v) in words.iter().enumerate() {
                            if !self.heap.contains(v) {
                                continue;
                            }
                            let range = self.heap.read().describe(v, 1);
                            if range == "not-active-allocation" {
                                continue;
                            }
                            let _ = write!(text, "-w{j}-pointee-{range}");
                            for (k, head) in self.words(v, 8).enumerate() {
                                let _ = write!(text, "-h{k}={head:#x}");
                            }
                        }
                    }
                    text
                }),
        )
    }
    pub fn describe(&self, what: u32, a: u64) -> String {
        match what {
            0 => self.classify(a, true).into(),
            1 => self.classify(a, false).into(),
            2 => self.address(a, false),
            3 => self.address(a, true),
            4 => {
                let start = a.saturating_sub(16);
                let text = list((0..37).filter_map(|i| {
                    let pc = start.checked_add(i * 4)?;
                    let opcode = u32::from_le_bytes(self.module(pc, true)?);
                    Some(format!("{}{opcode:x}", if pc == a { '*' } else { '-' }))
                }));
                if text == "none" {
                    "unavailable".into()
                } else {
                    text
                }
            }
            5 => self
                .regs
                .x
                .iter()
                .position(|&v| v == a)
                .map(|i| format!("live-x{i}"))
                .unwrap_or_else(|| {
                    if self.regs.sp == a {
                        "live-sp".into()
                    } else {
                        "none".into()
                    }
                }),
            6 => self.heap_registers(false),
            7 => self.heap_registers(true),
            8 => self.frames(),
            9 => list(
                self.regs
                    .x
                    .iter()
                    .enumerate()
                    .map(|(i, v)| format!("x{i}={v:#x}")),
            ),
            10 => self.object().unwrap_or_else(|| "unavailable".into()),
            11 => list(
                self.words(self.regs.sp, 32)
                    .enumerate()
                    .map(|(i, v)| format!("{i}={v:#x}")),
            ),
            12 => list(
                self.words(self.regs.sp, 256)
                    .filter(|v| {
                        v.checked_sub(4)
                            .and_then(|pc| self.module::<4>(pc, true))
                            .is_some()
                    })
                    .take(12)
                    .map(|v| self.address(v, true)),
            ),
            13 => self.registers(),
            14 => instruction(a as u32).into(),
            15 => self.branch(a),
            16 => self.producer(a, 0),
            _ => "unavailable".into(),
        }
    }
}
