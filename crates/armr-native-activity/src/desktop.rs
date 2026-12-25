//! Strictly opt-in, fixed original Probe class running in a separate desktop
//! OpenJDK process. No general command, classpath, URL or class-name RPC.
use crate::Fault;
use armr_jni::{
    abi::ReadGuest,
    vm::{Env, Ref, RefKind, ThreadKey, Vm},
};
use std::sync::atomic::{AtomicU64, Ordering};
fn unavailable() -> Fault {
    Fault::Service("owned desktop Java Probe unavailable or protocol fault")
}
static SERIAL: AtomicU64 = AtomicU64::new(1);
#[cfg(target_os = "linux")]
mod host {
    use super::{unavailable, Fault, Ordering, SERIAL};
    use std::{
        io::{Read, Write},
        path::PathBuf,
        process::{Child, ChildStdin, Command, Stdio},
        sync::mpsc::{sync_channel, Receiver},
        time::{Duration, Instant},
    };
    const JAVA: &str = "/usr/bin/java";
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    pub(super) struct Worker {
        child: Child,
        stdin: ChildStdin,
        rx: Receiver<[u8; 2]>,
        seq: u8,
        _temp: Temp,
    }
    fn command(root: &std::path::Path) -> Command {
        let mut c = Command::new(JAVA);
        c.env_clear()
            .env("LANG", "C")
            .env("HOME", root)
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // No ambient java agent, _JAVA_OPTIONS, project classpath, annotation processors, or shell.
        c.arg("-XX:-UsePerfData")
            .arg("-XX:+DisableAttachMechanism")
            .arg("-XX:ActiveProcessorCount=1")
            .arg("-Xms8m")
            .arg("-Xmx96m");
        c
    }
    impl Worker {
        pub(super) fn count(&self) -> u8 {
            self.seq
        }
        pub(super) fn launch() -> Result<Self, Fault> {
            use std::os::unix::fs::DirBuilderExt;
            let tmp = std::env::temp_dir()
                .canonicalize()
                .map_err(|_| unavailable())?;
            let mut base = None;
            for _ in 0..24 {
                let id = SERIAL.fetch_add(1, Ordering::Relaxed);
                let path = tmp.join(format!("armr-fixed-probe-{}-{}", std::process::id(), id));
                match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                    Ok(()) => {
                        base = Some(Temp(path));
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(_) => return Err(unavailable()),
                }
            }
            let temp = base.ok_or_else(unavailable)?;
            let root = &temp.0;
            let src = root.join("source");
            let classes = root.join("classes");
            std::fs::create_dir(&src).map_err(|_| unavailable())?;
            std::fs::create_dir(&classes).map_err(|_| unavailable())?;
            let probe = src.join("Probe.java");
            let wire = src.join("ProbeWire.java");
            std::fs::write(&probe, include_str!("../../../java-stubs/isomr/Probe.java"))
                .map_err(|_| unavailable())?;
            std::fs::write(&wire, include_str!("../java/ProbeWire.java"))
                .map_err(|_| unavailable())?;
            let mut compiler = command(root)
                .args([
                    "-m",
                    "jdk.compiler/com.sun.tools.javac.Main",
                    "-proc:none",
                    "-g:none",
                    "-encoding",
                    "UTF-8",
                    "-classpath",
                ])
                .arg(&classes)
                .arg("-d")
                .arg(&classes)
                .arg(&probe)
                .arg(&wire)
                .spawn()
                .map_err(|_| unavailable())?;
            let start = Instant::now();
            loop {
                match compiler.try_wait() {
                    Ok(Some(s)) if s.success() => break,
                    Ok(None) if start.elapsed() < Duration::from_secs(20) => {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    _ => {
                        let _ = compiler.kill();
                        let _ = compiler.wait();
                        return Err(unavailable());
                    }
                }
            }
            let mut child = command(root)
                .arg("-cp")
                .arg(&classes)
                .arg("isomr.ProbeWire")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|_| unavailable())?;
            let stdin = child.stdin.take().expect("configured pipe");
            let mut stdout = child.stdout.take().expect("configured pipe");
            let (tx, rx) = sync_channel(1);
            if std::thread::Builder::new()
                .name("owned-probe-replies".to_string())
                .spawn(move || {
                    let mut packet = [0; 2];
                    while stdout.read_exact(&mut packet).is_ok() {
                        if tx.send(packet).is_err() {
                            break;
                        }
                    }
                })
                .is_err()
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(unavailable());
            }
            let worker = Self {
                child,
                stdin,
                rx,
                seq: 0,
                _temp: temp,
            };
            if worker.rx.recv_timeout(Duration::from_secs(4)) != Ok([0, 0x57]) {
                return Err(unavailable());
            }
            Ok(worker)
        }
        pub(super) fn invoke(&mut self, op: u8) -> Result<u8, Fault> {
            if self.seq >= 64 {
                return Err(unavailable());
            }
            self.seq += 1;
            if self.stdin.write_all(&[op, self.seq]).is_err() || self.stdin.flush().is_err() {
                return Err(unavailable());
            }
            let [seq, value] = self
                .rx
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| unavailable())?;
            if seq != self.seq || value > 2 {
                return Err(unavailable());
            }
            Ok(value)
        }
    }
    impl Drop for Worker {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
// There is no supported desktop Java backend on any other host yet.
// Keep the feature compilable without claiming that the class ran.
#[cfg(not(target_os = "linux"))]
mod host {
    use super::{unavailable, Fault};
    pub(super) struct Worker;
    impl Worker {
        pub(super) fn launch() -> Result<Self, Fault> {
            Err(unavailable())
        }
        pub(super) fn count(&self) -> u8 {
            0
        }
        pub(super) fn invoke(&mut self, _op: u8) -> Result<u8, Fault> {
            Err(unavailable())
        }
    }
}
use host::Worker;
const CLASS: &str = "isomr/Probe";
const METHODS: [(&str, &str, bool, u16); 5] = [
    ("probe", "()Lisomr/Probe;", true, 116),
    ("instanceProbe", "()Lisomr/Probe;", false, 36),
    ("voidProbe", "()V", false, 63),
    ("voidProbeResult", "()Lisomr/Probe;", false, 36),
    ("staticVoidProbe", "()V", true, 143),
];
fn field(mem: &impl ReadGuest, at: u64) -> Result<String, Fault> {
    if at == 0 {
        return Err(unavailable());
    }
    let mut bytes = vec![];
    for i in 0..128 {
        let mut c = [0];
        if !mem.read(at.checked_add(i).ok_or_else(unavailable)?, &mut c) {
            return Err(unavailable());
        }
        if c[0] == 0 {
            return String::from_utf8(bytes).map_err(|_| unavailable());
        }
        bytes.push(c[0]);
    }
    Err(unavailable())
}
pub(crate) struct Probe {
    worker: Worker,
    ids: [Option<u64>; 5],
    global: Option<Ref>,
}
impl Probe {
    pub(crate) fn new(vm: &mut Vm) -> Result<Self, Fault> {
        let worker = Worker::launch()?;
        vm.register_class(CLASS).map_err(|_| unavailable())?;
        Ok(Self {
            worker,
            ids: [None; 5],
            global: None,
        })
    }
    pub(crate) fn calls(&self) -> u8 {
        self.worker.count()
    }
    pub(crate) fn close(self, vm: &mut Vm, t: ThreadKey, e: Env) -> Result<(), Fault> {
        if let Some(g) = self.global {
            vm.delete(t, e, g, RefKind::Global)
                .map_err(|_| unavailable())?
        }
        Ok(())
    }
    pub(crate) fn handles(slot: u16) -> bool {
        matches!(slot, 33 | 113 | 36 | 63 | 116 | 143)
    }
    pub(crate) fn call(
        &mut self,
        vm: &mut Vm,
        caller: (ThreadKey, Env),
        slot: u16,
        raw: [u64; 3],
        mem: &impl ReadGuest,
    ) -> Result<u64, Fault> {
        let (t, e) = caller;
        let receiver = Ref::from_raw(raw[0]);
        if matches!(slot, 33 | 113) {
            let class = vm.class_name(t, e, receiver).map_err(|_| unavailable())?;
            let name = field(mem, raw[1])?;
            let sig = field(mem, raw[2])?;
            if let Some(index) = METHODS.iter().position(|(n, s, k, _)| {
                class == CLASS && name == *n && sig == *s && *k == (slot == 113)
            }) {
                let id = match self.ids[index] {
                    Some(n) => n,
                    None => {
                        let id = SERIAL
                            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |x| {
                                x.checked_add(1)
                            })
                            .map_err(|_| unavailable())?;
                        self.ids[index] = Some(id);
                        id
                    }
                };
                return Ok(id);
            }
            vm.throw_new(t, e, "java/lang/NoSuchMethodError")
                .map_err(|_| unavailable())?;
            return Ok(0);
        }
        let index = self
            .ids
            .iter()
            .position(|&id| id == Some(raw[1]))
            .ok_or_else(unavailable)?;
        let (_, _, is_static, expected) = METHODS[index];
        if expected != slot {
            return Err(unavailable());
        }
        if is_static {
            if vm.class_name(t, e, receiver).map_err(|_| unavailable())? != CLASS {
                return Err(unavailable());
            }
        } else if !vm
            .same(t, e, self.global.ok_or_else(unavailable)?, receiver)
            .map_err(|_| unavailable())?
        {
            return Err(unavailable());
        }
        let result = self.worker.invoke((index + 1) as u8)?;
        match (slot, result) {
            (63 | 143, 0) => Ok(0),
            (36 | 116, 2) => Ok(Ref::NULL.raw()),
            (36 | 116, 1) => {
                let global = if let Some(r) = self.global {
                    r
                } else {
                    let r = vm.create_instance(t, e, CLASS).map_err(|_| unavailable())?;
                    let g = vm.new_global(t, e, r).map_err(|_| unavailable())?;
                    vm.delete(t, e, r, RefKind::Local)
                        .map_err(|_| unavailable())?;
                    self.global = Some(g);
                    g
                };
                Ok(vm.new_local(t, e, global).map_err(|_| unavailable())?.raw())
            }
            _ => Err(unavailable()),
        }
    }
}
