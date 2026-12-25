//! Checked unbuffered FILE stream subset over actual owned descriptor I/O.
//! Opaque stream handles are not host FILE pointers. No formatted varargs or
//! fabricated stdin/out/err data symbols are exposed by this subset.
use crate::{
    fd::{Access, OpenFile},
    DispatchError, Errno, GuestMemory, Return, Services,
};
use armr_platform::ClockSource;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
pub(crate) const NAMES: &[&str] = &[
    "fopen",
    "fdopen",
    "fclose",
    "fread",
    "fwrite",
    "fgets",
    "fgets_unlocked",
    "fgetc",
    "fputc",
    "fputs",
    "fseek",
    "fseeko",
    "fseeko64",
    "ftell",
    "ftello",
    "ftello64",
    "rewind",
    "fflush",
    "feof",
    "ferror",
    "clearerr",
    "fileno",
];
static NEXT: AtomicU64 = AtomicU64::new(1);
fn token() -> Result<u64, Errno> {
    let id = NEXT
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            if n < 0xffff_ffff {
                Some(n + 1)
            } else {
                None
            }
        })
        .map_err(|_| Errno::AGAIN)?;
    Ok(0x7ffd_0000_0000 + id * 8)
}
struct Stream {
    fd: i32,
    file: Arc<Mutex<OpenFile>>,
    readable: bool,
    writable: bool,
    eof: bool,
    error: bool,
}
#[derive(Default)]
pub(crate) struct Streams {
    records: BTreeMap<u64, Stream>,
}
#[derive(Clone, Copy)]
struct Mode {
    access: Access,
    create: bool,
    truncate: bool,
    exclusive: bool,
    cloexec: bool,
}
impl Mode {
    fn parse(m: &impl GuestMemory, ptr: u64) -> Result<Self, Errno> {
        let mut b = [0; 1];
        let mut mode = Vec::new();
        for i in 0..8 {
            m.read(ptr.checked_add(i).ok_or(Errno::FAULT)?, &mut b)?;
            if b[0] == 0 {
                break;
            }
            mode.push(b[0]);
        }
        if mode.is_empty() || mode.len() >= 8 {
            return Err(Errno::INVAL);
        }
        let mut opts = 0u8;
        for &v in &mode[1..] {
            let bit = match v {
                b'+' => 1,
                b'b' => 2,
                b'x' => 4,
                b'e' => 8,
                _ => return Err(Errno::INVAL),
            };
            if opts & bit != 0 {
                return Err(Errno::INVAL);
            }
            opts |= bit;
        }
        let (access, create, truncate) = match mode[0] {
            b'r' => (
                if opts & 1 != 0 {
                    Access::ReadWrite
                } else {
                    Access::Read
                },
                false,
                false,
            ),
            b'w' => (
                if opts & 1 != 0 {
                    Access::ReadWrite
                } else {
                    Access::Write
                },
                true,
                true,
            ),
            b'a' => return Err(Errno::NOTSUP),
            _ => return Err(Errno::INVAL),
        };
        if opts & 4 != 0 && !create {
            return Err(Errno::INVAL);
        }
        Ok(Self {
            access,
            create,
            truncate,
            exclusive: opts & 4 != 0,
            cloexec: opts & 8 != 0,
        })
    }
    fn flags(self) -> u32 {
        let a = match self.access {
            Access::Read => 0,
            Access::Write => 1,
            Access::ReadWrite => 2,
        };
        a | if self.create { 0x40 } else { 0 }
            | if self.truncate { 0x200 } else { 0 }
            | if self.exclusive { 0x80 } else { 0 }
            | if self.cloexec { 0x80000 } else { 0 }
    }
}
fn normal(x0: u64) -> Return {
    Return {
        x0,
        set_errno: None,
    }
}
fn fail(x0: u64, e: Errno) -> Return {
    Return {
        x0,
        set_errno: Some(e),
    }
}
impl Streams {
    fn add(&mut self, fd: i32, file: Arc<Mutex<OpenFile>>, mode: Mode) -> Result<u64, Errno> {
        if self.records.len() >= 4096 {
            return Err(Errno::MFILE);
        }
        let access = file.lock().unwrap_or_else(|p| p.into_inner()).access();
        if access != Access::ReadWrite && mode.access != access {
            return Err(Errno::BADF);
        }
        if file.lock().unwrap_or_else(|p| p.into_inner()).is_random() {
            return Err(Errno::NOTSUP);
        }
        let h = token()?;
        self.records.insert(
            h,
            Stream {
                fd,
                file,
                readable: mode.access != Access::Write,
                writable: mode.access != Access::Read,
                eof: false,
                error: false,
            },
        );
        Ok(h)
    }
    pub(crate) fn run<C: ClockSource>(
        &mut self,
        svc: &Services<C>,
        _tid: u32,
        name: &str,
        a: [u64; 6],
        m: &mut impl GuestMemory,
    ) -> Result<Return, DispatchError> {
        if matches!(name, "fread" | "fwrite") && (a[1] == 0 || a[2] == 0) {
            return Ok(normal(0));
        }
        if matches!(name, "fopen" | "fdopen") {
            let mode = match Mode::parse(m, a[1]) {
                Ok(v) => v,
                Err(e) => return Ok(fail(0, e)),
            };
            if name == "fdopen" && (mode.cloexec || mode.exclusive) {
                return Ok(fail(0, Errno::NOTSUP));
            }
            if self.records.len() >= 4096 {
                return Ok(fail(0, Errno::MFILE));
            }
            let mut fds = svc.fds.lock().unwrap_or_else(|p| p.into_inner());
            let fd = if name == "fopen" {
                // Preserve grants -> FD lock order: use same checked service.
                drop(fds);
                let path = match crate::grants::guest_name(m, a[0]) {
                    Ok(v) => v,
                    Err(e) => return Ok(fail(0, e)),
                };
                let g = svc.grants.lock().unwrap_or_else(|p| p.into_inner());
                fds = svc.fds.lock().unwrap_or_else(|p| p.into_inner());
                match g.open(&path, mode.flags(), 0o666, &mut fds) {
                    Ok(v) => v,
                    Err(e) => return Ok(fail(0, e)),
                }
            } else {
                a[0] as i32
            };
            let file = match fds.get(fd) {
                Ok(v) => v,
                Err(e) => return Ok(fail(0, e)),
            };
            return Ok(match self.add(fd, file, mode) {
                Ok(h) => normal(h),
                Err(e) => {
                    if name == "fopen" {
                        let _ = fds.close(fd);
                    }
                    fail(0, e)
                }
            });
        }
        if name == "fflush" && a[0] == 0 {
            return Ok(normal(0));
        } // Unbuffered: no pending user-space data.
        let handle = match name {
            "fread" | "fwrite" => a[3],
            "fgets" | "fgets_unlocked" => a[2],
            "fputc" | "fputs" => a[1],
            _ => a[0],
        };
        let Some(stream) = self.records.get_mut(&handle) else {
            return Ok(fail(
                if matches!(name, "fread" | "fwrite" | "fgets" | "fgets_unlocked") {
                    0
                } else {
                    u64::MAX
                },
                Errno::BADF,
            ));
        };
        let mut fds = svc.fds.lock().unwrap_or_else(|p| p.into_inner());
        let alive = fds
            .get(stream.fd)
            .is_ok_and(|f| Arc::ptr_eq(&f, &stream.file));
        if name == "fclose" {
            let fd = stream.fd;
            self.records.remove(&handle);
            return Ok(if alive {
                match fds.close(fd) {
                    Ok(()) => normal(0),
                    Err(e) => fail(u64::MAX, e),
                }
            } else {
                fail(u64::MAX, Errno::BADF)
            });
        }
        if !alive {
            stream.error = true;
            return Ok(fail(
                if matches!(name, "fread" | "fwrite" | "fgets" | "fgets_unlocked") {
                    0
                } else {
                    u64::MAX
                },
                Errno::BADF,
            ));
        }
        // Retain the exact live open description, not merely its numeric FD;
        // closing/reusing descriptor numbers cannot redirect stream data.
        drop(fds);
        let report = |r: Result<u64, Errno>, stream: &mut Stream, fail_value| match r {
            Ok(v) => normal(v),
            Err(e) => {
                stream.error = true;
                fail(fail_value, e)
            }
        };
        match name {
            "feof" => Ok(normal(u64::from(stream.eof))),
            "ferror" => Ok(normal(u64::from(stream.error))),
            "clearerr" => {
                stream.eof = false;
                stream.error = false;
                Ok(normal(0))
            }
            "fileno" => Ok(normal(stream.fd as u64)),
            "fflush" => Ok(normal(0)),
            "fseek" | "fseeko" | "fseeko64" | "rewind" => {
                let mut file = stream.file.lock().unwrap_or_else(|p| p.into_inner());
                let r = if name == "rewind" {
                    file.seek(0, 0)
                } else {
                    file.seek(a[1] as i64, a[2] as i32)
                };
                drop(file);
                if r.is_ok() {
                    stream.eof = false;
                    if name == "rewind" {
                        stream.error = false;
                    }
                }
                Ok(report(r.map(|_| 0), stream, u64::MAX))
            }
            "ftell" | "ftello" | "ftello64" => Ok(normal(
                stream
                    .file
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .cursor(),
            )),
            "fread" | "fwrite" => {
                if a[1] == 0 || a[2] == 0 {
                    return Ok(normal(0));
                }
                let size = match a[1].checked_mul(a[2]) {
                    Some(n) if n <= u32::MAX as u64 => n as usize,
                    _ => {
                        stream.error = true;
                        return Ok(fail(0, Errno::OVERFLOW));
                    }
                };
                let reading = name == "fread";
                if reading && !stream.readable || !reading && !stream.writable {
                    stream.error = true;
                    return Ok(fail(0, Errno::BADF));
                }
                let checked = if reading {
                    m.check_write(a[0], size)
                } else {
                    m.check_read(a[0], size)
                };
                if let Err(e) = checked {
                    stream.error = true;
                    return Ok(fail(0, e));
                }
                let mut file = stream.file.lock().unwrap_or_else(|p| p.into_inner());
                let mut total = 0usize;
                let mut buf = vec![0; size.min(65536)];
                while total < size {
                    let n = (size - total).min(buf.len());
                    let addr = a[0] + total as u64;
                    let step = if reading {
                        let pos = file.cursor();
                        file.read(&mut buf[..n], Some(pos)).and_then(|got| {
                            m.write(addr, &buf[..got])?;
                            file.seek((pos + got as u64) as i64, 0)?;
                            Ok(got)
                        })
                    } else {
                        m.read(addr, &mut buf[..n])
                            .and_then(|()| file.write(&buf[..n], None))
                    };
                    match step {
                        Ok(nread) => {
                            total += nread;
                            if nread == 0 {
                                if reading {
                                    stream.eof = true;
                                    break;
                                }
                                stream.error = true;
                                return Ok(fail((total as u64) / a[1], Errno::IO));
                            }
                        }
                        Err(e) => {
                            stream.error = true;
                            return Ok(fail((total as u64) / a[1], e));
                        }
                    }
                }
                Ok(normal(total as u64 / a[1]))
            }
            "fgetc" => {
                if !stream.readable {
                    return Ok(report(Err(Errno::BADF), stream, u64::MAX));
                }
                let mut b = [0];
                let r = stream
                    .file
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .read(&mut b, None);
                match r {
                    Ok(0) => {
                        stream.eof = true;
                        Ok(normal(u64::MAX))
                    }
                    Ok(_) => Ok(normal(u64::from(b[0]))),
                    Err(e) => Ok(report(Err(e), stream, u64::MAX)),
                }
            }
            "fputc" | "fputs" => {
                if !stream.writable {
                    return Ok(report(Err(Errno::BADF), stream, u64::MAX));
                }
                let mut bytes = Vec::new();
                if name == "fputc" {
                    bytes.push(a[0] as u8);
                } else {
                    for i in 0..1_048_576u64 {
                        let mut b = [0];
                        if let Err(e) = m.read(
                            a[0].checked_add(i)
                                .ok_or(DispatchError::GuestMemory(Errno::FAULT))?,
                            &mut b,
                        ) {
                            return Ok(report(Err(e), stream, u64::MAX));
                        }
                        if b[0] == 0 {
                            break;
                        }
                        bytes.push(b[0]);
                        if i == 1_048_575 {
                            return Err(DispatchError::StringScanLimit);
                        }
                    }
                }
                let mut file = stream.file.lock().unwrap_or_else(|p| p.into_inner());
                let mut done = 0;
                while done < bytes.len() {
                    match file.write(&bytes[done..], None) {
                        Ok(0) => {
                            stream.error = true;
                            return Ok(fail(u64::MAX, Errno::IO));
                        }
                        Ok(v) => done += v,
                        Err(e) => {
                            stream.error = true;
                            return Ok(fail(u64::MAX, e));
                        }
                    }
                }
                Ok(normal(if name == "fputc" { a[0] & 255 } else { 0 }))
            }
            "fgets" | "fgets_unlocked" => {
                if !stream.readable {
                    return Ok(report(Err(Errno::BADF), stream, 0));
                }
                let n = a[1] as i32;
                if n <= 0 || n > 1_048_576 {
                    return Ok(report(Err(Errno::INVAL), stream, 0));
                }
                if let Err(e) = m.check_write(a[0], n as usize) {
                    return Ok(report(Err(e), stream, 0));
                }
                let mut file = stream.file.lock().unwrap_or_else(|p| p.into_inner());
                let pos = file.cursor();
                let max = n as usize - 1;
                let mut out = Vec::new();
                let mut buf = [0; 256];
                let mut eof = false;
                while out.len() < max {
                    let want = (max - out.len()).min(buf.len());
                    let at = match pos.checked_add(out.len() as u64) {
                        Some(v) => v,
                        None => {
                            stream.error = true;
                            return Ok(fail(0, Errno::OVERFLOW));
                        }
                    };
                    let got = match file.read(&mut buf[..want], Some(at)) {
                        Ok(v) => v,
                        Err(e) => {
                            stream.error = true;
                            return Ok(fail(0, e));
                        }
                    };
                    if let Some(i) = buf[..got].iter().position(|b| *b == b'\n') {
                        out.extend_from_slice(&buf[..i + 1]);
                        break;
                    }
                    out.extend_from_slice(&buf[..got]);
                    if got == 0 {
                        eof = true;
                        break;
                    }
                }
                if eof && out.is_empty() {
                    stream.eof = true;
                    return Ok(normal(0));
                }
                let consumed = out.len() as u64;
                out.push(0);
                if let Err(e) = m.write(a[0], &out) {
                    stream.error = true;
                    return Ok(fail(0, e));
                }
                if let Err(e) = file.seek((pos + consumed) as i64, 0) {
                    stream.error = true;
                    return Ok(fail(0, e));
                }
                stream.eof |= eof;
                Ok(normal(a[0]))
            }
            _ => Err(DispatchError::UnknownImport),
        }
    }
}
