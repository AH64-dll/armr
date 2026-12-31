//! Recent-call histories are local to the guest and thread. Sequence numbers
//! identify calls across threads. No lock or TLS borrow spans a guest call.
use super::Registry;
use crate::{log, Registers};
use std::{
    cell::RefCell,
    collections::{HashSet, VecDeque},
    fmt::Write,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};
static NEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Default)]
struct Recent {
    owner: u64,
    seq: u64,
    jni_seq: u64,
    calls: VecDeque<u32>,
    jni: VecDeque<u32>,
    notes: VecDeque<String>,
    jni_notes: VecDeque<String>,
    semantic: VecDeque<String>,
    distinct: VecDeque<String>,
}
thread_local! {static RECENT:RefCell<Recent>=RefCell::default();}
fn push<T>(q: &mut VecDeque<T>, item: T, n: usize) {
    if q.len() == n {
        q.pop_front();
    }
    q.push_back(item)
}
fn tail(q: &VecDeque<String>, limit: usize, sep: &str) -> String {
    q.iter()
        .skip(q.len().saturating_sub(limit))
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(sep)
}
fn jni(name: &str) -> bool {
    name.starts_with("__isomr_jni_") || name.starts_with("__isomr_jvm_")
}
pub(super) struct Trace {
    id: u64,
    global: Mutex<VecDeque<String>>,
    gl_seen: Mutex<HashSet<String>>,
    census: Option<Vec<AtomicU64>>,
    dispatch: bool,
    gl: bool,
    jni: bool,
}
impl Trace {
    pub(super) fn new() -> Self {
        let flag = |name| {
            std::env::var(name).is_ok_and(|v| !v.is_empty() && v.len() < 8 && !v.starts_with('0'))
        };
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            global: Mutex::default(),
            gl_seen: Mutex::default(),
            census: flag("ISOMR_IMPORT_CENSUS").then(Vec::new),
            dispatch: flag("ARMR_IMPORT_TRACE"),
            gl: flag("ISOMR_GLTRACE"),
            jni: flag("ISOMR_JNI_TRACE"),
        }
    }
    pub(super) fn add(&mut self) {
        if let Some(counts) = &mut self.census {
            counts.push(AtomicU64::new(0))
        }
    }
}
impl Registry {
    pub fn enter(&self, n: u32, seq: u64, r: &Registers) {
        let Some(name) = self.name(n) else { return };
        let t = &self.trace;
        let previous = RECENT.with_borrow_mut(|s| {
            if s.owner != t.id {
                *s = Recent {
                    owner: t.id,
                    ..Recent::default()
                }
            }
            let previous = s.calls.back().copied();
            push(&mut s.calls, n, 512);
            s.seq = seq;
            if jni(name) {
                push(&mut s.jni, n, 32);
                s.jni_seq = seq
            }
            previous
        });
        // Keep bounded recent-call history for failure diagnostics regardless;
        // allocate, format and write per-import lines only on request.
        if t.dispatch
            && seq <= 20000
            && previous != Some(n)
            && !matches!(
                name,
                "memcpy"
                    | "memset"
                    | "memmove"
                    | "memcmp"
                    | "strlen"
                    | "malloc"
                    | "free"
                    | "pthread_mutex_lock"
                    | "pthread_mutex_unlock"
                    | "__isomr_jni_exception_check"
                    | "__isomr_jvm_get_env"
                    | "pthread_mutexattr_init"
                    | "pthread_mutexattr_settype"
                    | "pthread_mutex_init"
                    | "__cxa_atexit"
                    | "getauxval"
            )
        {
            log(&format!("ISOMR_DISPATCH {name}"))
        }
        if t.gl && (name.starts_with("gl") || name.starts_with("egl")) {
            let mut line = format!("GLTRACE {name}");
            for (i, v) in r.x.iter().enumerate() {
                let _ = write!(line, " x{i}={v:x}");
            }
            log(&line);
        }
        if t.jni && jni(name) {
            log(&format!(
                "JINITRACE {name} x1={:x} x2={:x} x3={:x}",
                r.x[1], r.x[2], r.x[3]
            ))
        }
        if let Some(counts) = &t.census {
            counts[n as usize - 1].fetch_add(1, Ordering::Relaxed);
            if seq % 2_000_000 == 0 {
                let mut values = counts
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (c.load(Ordering::Relaxed), i))
                    .collect::<Vec<_>>();
                values.sort_unstable_by(|a, b| b.cmp(a));
                let mut line = "ISOMR_IMPORT_CENSUS".to_string();
                for (v, i) in values.iter().take(12) {
                    let _ = write!(line, " {}={v}", self.names[*i]);
                }
                log(&line)
            }
        }
    }
    pub fn record(
        &self,
        n: u32,
        input: [u64; 3],
        result: u64,
        lr: u64,
        detail: &str,
        events: bool,
    ) {
        let Some(name) = self.name(n) else { return };
        let [a, b, c] = input;
        let semantic = detail.strip_prefix("trace:");
        let note = match name {
            "strlen" => format!("strlen-len{result}-lr{lr:#x}"),
            "malloc" => format!("malloc-size{a}-result{result:#x}-lr{lr:#x}"),
            "calloc" => format!("calloc-count{a}-size{b}-result{result:#x}-lr{lr:#x}"),
            _ => semantic.unwrap_or_default().to_owned(),
        };
        if events {
            match name {
                "open" | "openat" | "access" | "stat" | "mkdir" | "unlink" | "rmdir"
                    if !note.is_empty() =>
                {
                    log(&format!("ISOMR_EV file {note}"))
                }
                "socket" | "connect" | "send" | "sendto" | "recv" | "recvfrom" | "getaddrinfo"
                | "shutdown" => log(&format!("ISOMR_EV net {name} a0={a:x} a1={b:x}")),
                "glTexImage2D" | "glTexSubImage2D" | "glCreateShader" | "glShaderSource"
                | "glCompileShader" | "glCreateProgram" | "glLinkProgram" | "glDrawElements"
                | "glDrawArrays" | "glClear" | "glViewport" => {
                    log(&format!("ISOMR_EV gl {name} a0={a:x} a1={b:x} a2={c:x}"))
                }
                _ if !note.is_empty()
                    && (name.starts_with("__isomr_jni_call_")
                        || name.starts_with("__isomr_jvm_")) =>
                {
                    log(&format!("ISOMR_EV jni {note}"))
                }
                _ => (),
            }
            if (name.starts_with("gl") || name.starts_with("egl"))
                && self.trace.gl_seen.lock().unwrap().insert(name.to_owned())
            {
                log(&format!("ISOMR_EV census {name}"))
            }
        }
        if note.is_empty() {
            return;
        }
        RECENT.with_borrow_mut(|s| {
            if s.owner != self.trace.id {
                return;
            }
            if let Some(text) = semantic {
                push(&mut s.semantic, text.into(), 128)
            }
            if jni(name) {
                if note.starts_with("jni-call-") {
                    let mut global = self.trace.global.lock().unwrap();
                    if global.back() != Some(&note) {
                        push(&mut global, note.clone(), 64)
                    }
                    if s.distinct.len() < 64 && !s.distinct.contains(&note) {
                        s.distinct.push_back(note.clone())
                    }
                }
                push(&mut s.jni_notes, note.clone(), 32)
            }
            push(&mut s.notes, note, 64)
        });
    }
    pub fn last(&self, kind: u32) -> u64 {
        RECENT.with_borrow(|s| {
            if s.owner != self.trace.id {
                return 0;
            }
            match kind {
                0 => s.seq,
                1 => s.jni_seq,
                2 => s.calls.back().copied().unwrap_or_default().into(),
                3 => s.jni.back().copied().unwrap_or_default().into(),
                _ => 0,
            }
        })
    }
    pub fn history(&self, kind: u32, limit: usize) -> String {
        if limit == 0 {
            return String::new();
        }
        if kind == 0 {
            return self.recent(limit);
        }
        if kind == 6 {
            let q = self.trace.global.lock().unwrap();
            return format!("count{}:{}", q.len().min(limit), tail(&q, limit, "|"));
        }
        RECENT.with_borrow(|s| {
            if s.owner != self.trace.id {
                return String::new();
            }
            match kind {
                1 | 2 => {
                    let q = if kind == 1 { &s.calls } else { &s.jni };
                    q.iter()
                        .skip(q.len().saturating_sub(limit))
                        .filter_map(|&n| self.name(n))
                        .collect::<Vec<_>>()
                        .join(",")
                }
                3 => tail(&s.distinct, limit, ","),
                4 => tail(&s.jni_notes, limit, "|"),
                5 => tail(&s.semantic, limit, ","),
                7 => tail(&s.notes, limit, ","),
                8 => tail(&s.jni_notes, limit, ","),
                _ => String::new(),
            }
        })
    }
}
