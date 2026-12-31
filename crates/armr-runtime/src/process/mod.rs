//! Guest process identity, environment and scheduling.
mod globals;
mod syscall;
use crate::{threads::Threads, Call, Host, Outcome};
use globals::Globals;
use std::{collections::BTreeMap, sync::Mutex};
type Result<T> = std::result::Result<T, i32>;
const UID: u64 = 10000;
const MAX_ENV_ENTRIES: usize = 1024;
struct EnvEntry {
    base: u64,
    value: u64,
}
#[derive(Default)]
struct Identity {
    env: BTreeMap<Vec<u8>, EnvEntry>,
    globals: Option<Globals>,
    env_vector: u64,
    retired: Vec<u64>,
    passwd: u64,
}
impl Identity {
    fn retire(&mut self, h: &Host, address: u64) {
        if address != 0 && !h.release(address) {
            self.retired.push(address);
        }
    }
    // Publish a fully staged NUL-terminated vector in one guest pointer
    // write; retain the prior environment until publication succeeds.
    fn publish_environment(&mut self, h: &Host) -> Result<()> {
        let Some(g) = self.globals.as_ref() else {
            return Ok(());
        };
        let empty = g.empty_environment();
        let global = g.environ_address();
        let new = if self.env.is_empty() {
            0
        } else {
            let mut bytes = Vec::with_capacity((self.env.len() + 1) * 8);
            for entry in self.env.values() {
                bytes.extend_from_slice(&entry.base.to_le_bytes());
            }
            bytes.extend_from_slice(&0u64.to_le_bytes());
            let pointer = h.allocate(bytes.len() as u64, true).ok_or(12)?;
            if !h.write(pointer, &bytes) {
                self.retire(h, pointer);
                return Err(14);
            }
            pointer
        };
        if !h.write_u64(global, if new == 0 { empty } else { new }) {
            self.retire(h, new);
            return Err(14);
        }
        let old = std::mem::replace(&mut self.env_vector, new);
        self.retire(h, old);
        Ok(())
    }
    fn unset(&mut self, h: &Host, key: &[u8]) -> Result<u64> {
        let Some(old) = self.env.remove(key) else {
            return Ok(0);
        };
        if let Err(e) = self.publish_environment(h) {
            self.env.insert(key.to_vec(), old);
            return Err(e);
        }
        self.retire(h, old.base);
        Ok(0)
    }
    fn clear(&mut self, h: &Host) -> Result<u64> {
        let old = std::mem::take(&mut self.env);
        if let Err(e) = self.publish_environment(h) {
            self.env = old;
            return Err(e);
        }
        for (_, v) in old {
            self.retire(h, v.base);
        }
        Ok(0)
    }
}
#[derive(Default)]
pub struct Process {
    identity: Mutex<Identity>,
    calls: Mutex<syscall::Counts>,
}
impl Process {
    pub fn symbol(
        &self,
        h: &Host,
        index: usize,
    ) -> std::result::Result<Option<(&'static str, u64)>, String> {
        let Some(name) = Globals::name(index) else {
            return Ok(None);
        };
        let mut state = self.identity.lock().unwrap_or_else(|e| e.into_inner());
        if state.globals.is_none() {
            state.globals = Some(Globals::create(h)?);
            if let Err(e) = state.publish_environment(h) {
                if let Some(g) = state.globals.as_ref() {
                    g.release(h)?;
                }
                state.globals = None;
                return Err(format!("guest environment publication failed: {e}"));
            }
        }
        Ok(Some((
            name,
            state.globals.as_ref().expect("initialized").address(index),
        )))
    }
    pub fn release_symbols(&self, h: &Host) -> Outcome {
        let mut state = self.identity.lock().unwrap_or_else(|e| e.into_inner());
        if state.env_vector != 0 {
            if !h.release(state.env_vector) {
                return Err("guest environment vector release failed".into());
            }
            state.env_vector = 0;
        }
        if let Some(g) = state.globals.as_ref() {
            g.release(h)?;
        }
        state.globals = None;
        Ok(())
    }
    pub fn set(&self, h: &Host, key: &[u8], value: &[u8], overwrite: bool) -> Result<u64> {
        if key.is_empty()
            || key.contains(&b'=')
            || key.contains(&0)
            || value.contains(&0)
            || key.len() > 4096
            || value.len() > 4096
        {
            return Err(22);
        }
        let mut state = self.identity.lock().unwrap_or_else(|e| e.into_inner());
        if !overwrite && state.env.contains_key(key) {
            return Ok(0);
        }
        if state.env.len() >= MAX_ENV_ENTRIES && !state.env.contains_key(key) {
            return Err(12);
        }
        // One guest string serves both getenv and the exported environment.
        let mut bytes = Vec::with_capacity(key.len() + value.len() + 2);
        bytes.extend_from_slice(key);
        bytes.push(b'=');
        bytes.extend_from_slice(value);
        bytes.push(0);
        let base = h.allocate(bytes.len() as u64, true).ok_or(12)?;
        if !h.write(base, &bytes) {
            state.retire(h, base);
            return Err(14);
        }
        let old = state.env.insert(
            key.to_vec(),
            EnvEntry {
                base,
                value: base + key.len() as u64 + 1,
            },
        );
        if let Err(e) = state.publish_environment(h) {
            state.env.remove(key);
            if let Some(old) = old {
                state.env.insert(key.to_vec(), old);
            }
            state.retire(h, base);
            return Err(e);
        }
        if let Some(old) = old {
            state.retire(h, old.base);
        }
        Ok(0)
    }
    fn passwd(&self, h: &Host) -> Result<u64> {
        let mut state = self.identity.lock().unwrap_or_else(|e| e.into_inner());
        if state.passwd != 0 {
            return Ok(state.passwd);
        }
        let mut data = [0; 61];
        let p = h.allocate(data.len() as u64, true).ok_or(12)?;
        data[..8].copy_from_slice(&(p + 48).to_le_bytes());
        data[16..20].copy_from_slice(&(UID as u32).to_le_bytes());
        data[20..24].copy_from_slice(&(UID as u32).to_le_bytes());
        data[32..40].copy_from_slice(&(p + 54).to_le_bytes());
        data[40..48].copy_from_slice(&(p + 60).to_le_bytes());
        data[48..].copy_from_slice(b"isomr\0/data\0\0");
        if !h.write(p, &data) {
            h.release(p);
            return Err(14);
        }
        state.passwd = p;
        Ok(p)
    }
    pub fn shutdown(&self, h: &Host) -> Outcome {
        let mut state = self.identity.lock().unwrap_or_else(|e| e.into_inner());
        state
            .clear(h)
            .map_err(|e| format!("guest environment cleanup failed: {e}"))?;
        state.retired.retain(|p| !h.release(*p));
        if !state.retired.is_empty() {
            return Err("retired environment storage cleanup failed".into());
        }
        if state.passwd != 0 && !h.release(state.passwd) {
            return Err("guest passwd cleanup failed".into());
        }
        state.passwd = 0;
        Ok(())
    }
}
fn target(t: &Threads, who: u64) -> Result<u32> {
    let id = if who == 0 {
        t.id().ok_or(3)?
    } else {
        u32::try_from(who).map_err(|_| 3)?
    };
    t.nice(id, None).map_err(|_| 3)?;
    Ok(id)
}
fn write(h: &Host, addr: u64, data: &[u8]) -> Result<u64> {
    (addr != 0 && h.write(addr, data)).then_some(0).ok_or(14)
}
fn cpu_override() -> Option<u32> {
    std::env::var("ISOMR_CPU_COUNT")
        .ok()?
        .parse()
        .ok()
        .filter(|&n| n > 0)
}
fn affinity(h: &Host, who: u64, size: u64, addr: u64, set: bool) -> Result<u64> {
    if !(1..=4096).contains(&size) {
        return Err(22);
    }
    let mut data = vec![0; size as usize];
    if set {
        if !h.read(addr, &mut data) {
            return Err(14);
        }
        let mut bytes = [0; 8];
        let n = data.len().min(8);
        bytes[..n].copy_from_slice(&data[..n]);
        let t = h.threads().ok_or(3)?;
        let id = target(t, who)?;
        let mask = u64::from_le_bytes(bytes) & h.system(1);
        if mask == 0 {
            return Err(22);
        }
        t.affinity(id, Some(mask)).map_err(|_| 5)?;
        return Ok(0);
    }
    if let Some(count) = cpu_override() {
        for i in 0..(count as usize).min(data.len() * 8) {
            data[i / 8] |= 1 << (i % 8)
        }
    } else {
        let n = data.len().min(8);
        data[..n].copy_from_slice(&h.system(1).to_le_bytes()[..n]);
    }
    write(h, addr, &data)
}
fn prctl(h: &Host, option: u64, arg: u64) -> Result<u64> {
    let t = h.threads().ok_or(3)?;
    match option {
        15 => {
            if arg == 0 {
                return Err(14);
            }
            let (n, stop) = h.string_length(arg, 15);
            if stop == crate::call::Stop::Unreadable {
                return Err(14);
            }
            let name = h.bytes(arg, n).map_err(|_| 14)?;
            let rc = t.rename(&name, false);
            if rc != 0 {
                return Err(rc);
            }
            Ok(0)
        }
        16 => {
            let mut data = [0; 16];
            let name = t.name().unwrap_or_default();
            let n = name.len().min(15);
            data[..n].copy_from_slice(&name.as_bytes()[..n]);
            write(h, arg, &data)
        }
        3 => Ok(1),
        30 => Ok(50000),
        7 | 13 | 21 | 25 | 27 | 39 | 42 | 0x41836 => Ok(0),
        // Scheduling and memory-label hints have no host effect.
        29 | 31 | 32 | 0x53564d41 => Ok(0),
        _ => Err(22),
    }
}
fn environment(c: &mut Call, name: &str) -> Result<u64> {
    let state = &c.runtime.process;
    let h = c.host;
    if name == "clearenv" {
        let mut s = state.identity.lock().unwrap_or_else(|e| e.into_inner());
        return s.clear(h);
    }
    let key = h.string(c.x(0), 4097).ok_or(14)?;
    match name {
        "getenv" => {
            let s = state.identity.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = s.env.get(&key) {
                return Ok(entry.value);
            }
            let category = match key.as_slice() {
                b"HOME" | b"TMPDIR" | b"ANDROID_DATA" | b"ANDROID_ROOT" | b"EXTERNAL_STORAGE" => {
                    String::from_utf8_lossy(&key).into_owned()
                }
                _ => {
                    let hash = key.iter().fold(14695981039346656037u64, |x, &b| {
                        (x ^ u64::from(b)).wrapping_mul(1099511628211)
                    });
                    format!("other-len{}-fnv{hash}", key.len())
                }
            };
            c.trace = Some(format!("trace:getenv={category}"));
            return Ok(0);
        }
        "setenv" => {
            return state.set(
                h,
                &key,
                &h.string(c.x(1), 4097).ok_or(14)?,
                c.x(2) as i32 != 0,
            )
        }
        "putenv" => {
            if let Some(i) = key.iter().position(|&b| b == b'=') {
                return state.set(h, &key[..i], &key[i + 1..], true);
            }
        }
        _ => (),
    }
    if key.is_empty() || key.contains(&b'=') {
        return Err(22);
    }
    state
        .identity
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .unset(h, &key)
}
fn invoke(c: &mut Call, name: &str) -> Result<u64> {
    let (h, a, b, d) = (c.host, c.x(0), c.x(1), c.x(2));
    match name {
        "getenv" | "setenv" | "putenv" | "unsetenv" | "clearenv" => environment(c, name),
        "getpid" => Ok(std::process::id().into()),
        "getuid" | "geteuid" | "getgid" | "getegid" => Ok(UID),
        "getpwuid" if a == UID => c.runtime.process.passwd(h),
        "getpwuid" => Ok(0),
        "getpagesize" => Ok(4096),
        "getauxval" => match a {
            6 => Ok(4096),
            17 => Ok(100),
            16 | 23 | 26 => Ok(0),
            _ => Err(2),
        },
        "sysconf" => match a {
            6 => Ok(100),
            0x27 | 0x28 => Ok(4096),
            0x60 | 0x61 => Ok(cpu_override()
                .map(u64::from)
                .unwrap_or_else(|| h.system(2).max(1))),
            0x62 => {
                let pages = h.system(0) / 4096;
                if pages == 0 {
                    return Err(5);
                }
                c.trace = Some(format!("trace:sysconf-physical-pages={pages}"));
                Ok(pages)
            }
            _ => Err(22),
        },
        "prctl" => prctl(h, a, b),
        "getpriority" | "setpriority" => {
            if a != 0 {
                return Err(22);
            }
            let t = h.threads().ok_or(3)?;
            let id = target(t, b)?;
            if name == "getpriority" {
                return Ok(t.nice(id, None).map_err(|_| 3)? as u64);
            }
            if !(-20..=19).contains(&(d as i32)) {
                return Err(22);
            }
            t.nice(id, Some(d as i32)).map_err(|_| 5)?;
            Ok(0)
        }
        // Workers run with guest SCHED_OTHER. This reports the managed
        // guest policy only; never query arbitrary native TIDs or grant RT.
        "sched_getscheduler" | "sched_getparam" => {
            let pid = a as i32;
            if pid < 0 {
                return Err(22);
            }
            let threads = h.threads().ok_or(3)?;
            if pid as u32 == std::process::id() && pid != 0 {
                threads.id().ok_or(3)?;
            } else {
                target(threads, pid as u64)?;
            }
            if name == "sched_getparam" {
                write(h, b, &0i32.to_le_bytes())
            } else {
                Ok(0)
            }
        }
        "sched_get_priority_min" | "sched_get_priority_max" => match a as i32 {
            0 | 3 | 5 | 6 => Ok(0),
            1 | 2 => Ok(if name.ends_with("max") { 99 } else { 1 }),
            _ => Err(22),
        },
        "sched_getaffinity" | "sched_setaffinity" => {
            affinity(h, a, b, d, name == "sched_setaffinity")
        }
        "uname" => {
            let mut data = [0; 390];
            for (field, value) in data.chunks_exact_mut(65).zip([
                "Linux",
                "localhost",
                "5.10.107-android12-9-00000",
                "#1 SMP PREEMPT",
                "aarch64",
                "(none)",
            ]) {
                field[..value.len()].copy_from_slice(value.as_bytes());
            }
            write(h, a, &data)
        }
        "gethostname" => {
            let bytes = b"localhost\0";
            let len = b.min(bytes.len() as u64) as usize;
            if len > 0 {
                write(h, a, &bytes[..len])?;
            }
            if len < bytes.len() {
                return Err(36);
            }
            Ok(0)
        }
        "inet_pton" => {
            let text = h.string(b, 64).ok_or(14)?;
            let Ok(s) = std::str::from_utf8(&text) else {
                return Ok(0);
            };
            match a as i32 {
                2 => {
                    if let Ok(ip) = s.parse::<std::net::Ipv4Addr>() {
                        write(h, d, &ip.octets())?;
                    } else {
                        return Ok(0);
                    }
                }
                10 => {
                    if let Ok(ip) = s.parse::<std::net::Ipv6Addr>() {
                        write(h, d, &ip.octets())?;
                    } else {
                        return Ok(0);
                    }
                }
                _ => return Err(97),
            }
            Ok(1)
        }
        "strerror_r" => {
            if d == 0 {
                return Ok(34);
            }
            let mut data = message(a as i32).into_bytes();
            let short = data.len() as u64 >= d;
            data.truncate((d - 1) as usize);
            data.push(0);
            write(h, b, &data)?;
            Ok(if short { 34 } else { 0 })
        }
        _ => Err(38),
    }
}
pub(crate) fn raw_syscall(c: &mut Call) -> Outcome {
    syscall::dispatch(c)
}
pub fn dispatch(c: &mut Call, name: &str) -> Outcome {
    match name {
        "syscall" => return syscall::dispatch(c),
        "_exit" | "_Exit" | "exit" | "exit_group" | "abort" => {
            let mut fp = c.registers.saved[10];
            let mut chain = String::new();
            for _ in 0..10 {
                let mut bytes = [0; 16];
                if fp == 0 || !c.host.read(fp, &mut bytes) {
                    break;
                }
                fp = u64::from_le_bytes(bytes[..8].try_into().unwrap());
                let ra = u64::from_le_bytes(bytes[8..].try_into().unwrap());
                chain.push_str(&format!(" ra={ra:x}"));
            }
            // abort has no argument: an incidental zero in x0 is not success.
            let code = if name == "abort" { 134 } else { c.x(0) as i32 };
            crate::log(&format!(
                "ISOMR_EXIT_DIAG code={} lr={:x} fp={fp:x} chain={chain}",
                code, c.registers.saved[11]
            ));
            return c.host.request_exit(code);
        }
        // No guest type metadata is available to validate an indirect call.
        "__cfi_check" | "__cfi_slowpath" | "__cfi_slowpath_diag" => {
            return Err(format!("unsupported guest CFI validation: {name}"))
        }
        _ => (),
    }
    match invoke(c, name) {
        Ok(value) => c.ret(value),
        Err(_) if name == "getenv" => Err("getenv name is invalid or exceeds its bound".into()),
        Err(_) if name == "strerror_r" => Err("strerror_r output is outside guest memory".into()),
        Err(e) => {
            if matches!(name, "getauxval" | "getpwuid") {
                c.host.set_errno(e);
                c.ret(0)
            } else {
                c.errno_failure(e)
            }
        }
    }
}
fn message(n: i32) -> String {
    match n {
        1 => "Operation not permitted".into(),
        2 => "No such file or directory".into(),
        4 => "Interrupted system call".into(),
        5 => "I/O error".into(),
        9 => "Bad file descriptor".into(),
        11 => "Try again".into(),
        13 => "Permission denied".into(),
        14 => "Bad address".into(),
        17 => "File exists".into(),
        21 => "Is a directory".into(),
        22 => "Invalid argument".into(),
        24 => "Too many open files".into(),
        34 => "Numerical result out of range".into(),
        36 => "File name too long".into(),
        37 => "No locks available".into(),
        39 => "Directory not empty".into(),
        40 => "Too many symbolic links encountered".into(),
        75 => "Value too large for defined data type".into(),
        110 => "Connection timed out".into(),
        _ => format!("Unknown error {n}"),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;
    #[test]
    fn scheduler_reads_are_bounded_to_the_guest_and_report_android_ranges() {
        let g = Guest::new();
        let h = &g.runtime.host;
        h.threads().unwrap().attach(h, None).unwrap();
        let id = h.threads().unwrap().id().unwrap();
        g.write(g.data, &[0x55; 8]);
        assert_eq!(g.call("sched_getscheduler", &[0]), 0);
        assert_eq!(g.call("syscall", &[120, u64::from(id)]), 0);
        assert_eq!(g.call("syscall", &[121, 0, g.data]), 0);
        assert_eq!(g.bytes(g.data, 8), [0, 0, 0, 0, 0x55, 0x55, 0x55, 0x55]);
        assert_eq!(g.call("sched_getparam", &[0, 0]), u64::MAX);
        assert_eq!(g.errno(), 14);
        assert_eq!(g.call("sched_getscheduler", &[u64::MAX]), u64::MAX);
        assert_eq!(g.errno(), 22);
        assert_eq!(g.call("sched_getscheduler", &[0x7fff_fffe]), u64::MAX);
        assert_eq!(g.errno(), 3);
        for p in [0, 3, 5, 6] {
            assert_eq!(g.call("sched_get_priority_min", &[p]), 0);
            assert_eq!(g.call("sched_get_priority_max", &[p]), 0);
        }
        for p in [1, 2] {
            assert_eq!(g.call("syscall", &[125, p]), 99);
            assert_eq!(g.call("syscall", &[126, p]), 1);
        }
        assert_eq!(g.call("sched_get_priority_max", &[42]), u64::MAX);
        assert_eq!(g.errno(), 22);
        h.threads().unwrap().detach(h, true).unwrap();
    }
    #[test]
    fn android_data_symbols_and_environment_share_real_guest_storage() {
        let g = Guest::new();
        let h = &g.runtime.host;
        let p = &g.runtime.process;
        // A profile may set variables before exporting the data catalog.
        p.set(h, b"ONLY_GUEST", b"first", true).unwrap();
        let symbol = |i| p.symbol(h, i).unwrap().unwrap().1;
        let guard = h.read_u64(symbol(0)).unwrap();
        assert_ne!(guard, 0);
        assert_eq!(guard, h.threads().unwrap().guard());
        let environ = symbol(1);
        let table = h.read_u64(environ).unwrap();
        let entry = h.read_u64(table).unwrap();
        assert_eq!(g.bytes(entry, 17), b"ONLY_GUEST=first\0");
        assert_eq!(h.read_u64(table + 8), Some(0));
        assert_eq!(g.bytes(symbol(6), 4), 1i32.to_le_bytes());
        assert_eq!(g.bytes(symbol(7), 4), 1i32.to_le_bytes());
        let mut loopback = [0u8; 16];
        loopback[15] = 1;
        assert_eq!(g.bytes(symbol(13), 16), loopback);
        assert_eq!(g.bytes(symbol(12), 16), [0u8; 16]);
        p.set(h, b"ONLY_GUEST", b"second", true).unwrap();
        g.write(g.data, b"ONLY_GUEST\0");
        let table = h.read_u64(environ).unwrap();
        let entry = h.read_u64(table).unwrap();
        let value = g.call("getenv", &[g.data]);
        assert_eq!(value, entry + 11);
        assert_eq!(g.bytes(value, 7), b"second\0");
        assert_eq!(g.call("unsetenv", &[g.data]), 0);
        assert_eq!(h.read_u64(h.read_u64(environ).unwrap()), Some(0));
        assert_eq!(g.call("getenv", &[g.data]), 0);
        p.shutdown(h).unwrap();
        p.release_symbols(h).unwrap();
        assert_eq!(g.live_allocations(), 0);
    }
    #[test]
    fn guest_environment_is_private_and_reclaims_values() {
        let a = Guest::new();
        let b = Guest::new();
        for (g, v) in [(&a, b"one"), (&b, b"two")] {
            g.write(g.data, b"PATH\0");
            assert_eq!(g.call("getenv", &[g.data]), 0);
            g.write(g.data + 8, v);
            g.write(g.data + 11, &[0]);
            assert_eq!(g.call("setenv", &[g.data, g.data + 8, 1]), 0);
            assert_eq!(g.call("setenv", &[g.data, g.data + 8, 1]), 0);
            assert_eq!(g.live_allocations(), 1);
        }
        for (g, v) in [(&a, b"one"), (&b, b"two")] {
            assert_eq!(g.bytes(g.call("getenv", &[g.data]), 3), *v);
            assert_eq!(g.call("unsetenv", &[g.data]), 0);
            assert_eq!(g.live_allocations(), 0);
        }
    }
    #[test]
    fn self_read_stops_at_the_first_bad_guest_range() {
        let g = Guest::new();
        let p = g.data;
        for (i, n) in [p + 128, 8, p + 96, 4, 1, 4].into_iter().enumerate() {
            g.write(p + i as u64 * 8, &n.to_le_bytes())
        }
        g.write(p + 96, b"abcd");
        assert_eq!(
            g.call(
                "syscall",
                &[270, std::process::id().into(), p, 1, p + 16, 2, 0]
            ),
            4
        );
        assert_eq!(g.bytes(p + 128, 4), b"abcd");
        assert_eq!(g.call("syscall", &[270, 0, p, 1, p + 16, 2, 0]), u64::MAX);
        assert_eq!(g.errno(), 3);
    }
}
