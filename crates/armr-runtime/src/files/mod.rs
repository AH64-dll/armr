//! Per-process Android descriptors. Mounts are directory capabilities, never
//! host paths formed by concatenating an untrusted guest string.
pub(crate) mod audio_wave;
mod dex_metadata;
mod epoll;
mod event_counter;
mod input_signal;
pub(crate) use input_signal::InputSignal;
pub(crate) mod image_input;
pub(crate) use epoll::epoll_dispatch;
mod readiness;
mod relative;
mod timer_counter;
pub(crate) use readiness::{kernel_ppoll, poll_dispatch};
pub(crate) mod java_asset;
mod java_data;
mod java_mutation;
mod java_preferences;
pub(crate) use java_data::portable_java_component;
pub(crate) use java_mutation::JavaFileMutation;
pub(crate) mod locks;
mod metadata;
mod virtual_assets;
mod virtual_files;
use crate::{Call, Host, Outcome};
use cap_std::fs::{Dir, OpenOptions};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, Cursor, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

type Result<T> = std::result::Result<T, i32>;
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
fn errno(e: io::Error) -> i32 {
    use io::ErrorKind::*;
    match e.kind() {
        NotFound => 2,
        PermissionDenied => 13,
        AlreadyExists => 17,
        NotADirectory => 20,
        IsADirectory => 21,
        DirectoryNotEmpty => 39,
        WouldBlock => 11,
        InvalidInput => 22,
        Interrupted => 4,
        BrokenPipe => 32,
        Unsupported => 95,
        _ => {
            #[cfg(unix)]
            {
                e.raw_os_error().unwrap_or(5)
            }
            #[cfg(windows)]
            {
                match e.raw_os_error() {
                    Some(32 | 33) => 11,
                    Some(112) => 28,
                    Some(145) => 39,
                    Some(267) => 20,
                    _ => 5,
                }
            }
        }
    }
}
fn write(host: &Host, at: u64, data: &[u8]) -> Result<()> {
    host.write(at, data).then_some(()).ok_or(14)
}
struct Mount {
    prefix: String,
    dir: Dir,
    root: PathBuf,
    writable: bool,
}
struct Location<'a> {
    mount: &'a Mount,
    path: &'a str,
}
impl Location<'_> {
    fn writable(&self) -> Result<()> {
        if self.mount.writable && self.path != "." {
            Ok(())
        } else {
            Err(13)
        }
    }
}
enum Source {
    Disk(File),
    Text(Cursor<Vec<u8>>),
    Random,
    Input,
    Output,
    Error,
    Reader(os_pipe::PipeReader),
    Writer(os_pipe::PipeWriter),
    ActivitySignal(Arc<std::sync::atomic::AtomicU8>),
    Event(Arc<event_counter::EventCounter>),
    Timer(Arc<timer_counter::TimerCounter>),
    Epoll(Arc<epoll::Epoll>),
}
struct Open {
    source: Source,
    read: bool,
    write: bool,
    append: bool,
    mount: Option<usize>,
    content: Option<(String, u64, u64)>,
    locks: Vec<locks::Range>,
}
type Record = Arc<Mutex<Open>>;
impl Open {
    fn new(source: Source, read: bool, write: bool) -> Self {
        Self {
            source,
            read,
            write,
            append: false,
            mount: None,
            content: None,
            locks: Vec::new(),
        }
    }
    fn disk(&self) -> Result<&File> {
        if let Source::Disk(f) = &self.source {
            Ok(f)
        } else {
            Err(22)
        }
    }
    fn seek(&mut self, offset: i64, origin: i32) -> Result<u64> {
        let position = match origin {
            0 if offset >= 0 => SeekFrom::Start(offset as u64),
            1 => SeekFrom::Current(offset),
            2 => SeekFrom::End(offset),
            _ => return Err(22),
        };
        match &mut self.source {
            Source::Text(f) => f.seek(position),
            Source::Disk(f) => f.seek(position),
            _ => return Err(29),
        }
        .map_err(errno)
    }
    fn transfer(
        &mut self,
        host: &Host,
        at: u64,
        size: usize,
        writing: bool,
        offset: Option<i64>,
    ) -> Result<u64> {
        if (writing && !self.write) || (!writing && !self.read) {
            return Err(13);
        }
        if size == 0 {
            return Ok(0);
        }
        let mut bytes = if writing {
            host.bytes(at, size as u64).map_err(|_| 14)?
        } else {
            if !host.writable(at, size) {
                return Err(14);
            }
            vec![0; size]
        };
        let saved = if let Some(start) = offset {
            let pos = self.seek(0, 1)?;
            self.seek(start, 0)?;
            Some(pos)
        } else {
            if writing && self.append {
                self.seek(0, 2)?;
            }
            None
        };
        let result = match (&mut self.source, writing) {
            (Source::Disk(f), false) => f.read(&mut bytes),
            (Source::Disk(f), true) => f.write(&bytes),
            (Source::Text(f), false) => f.read(&mut bytes),
            (Source::Reader(f), false) => f.read(&mut bytes),
            (Source::ActivitySignal(flag), false) => input_signal::read(flag, &mut bytes),
            (Source::Writer(f), true) => f.write(&bytes),
            (Source::Random, false) => getrandom::fill(&mut bytes)
                .map(|_| size)
                .map_err(io::Error::other),
            (Source::Input, false) => io::stdin().read(&mut bytes),
            (Source::Output, true) => io::stdout().write(&bytes),
            (Source::Error, true) => io::stderr().write(&bytes),
            _ => Err(io::ErrorKind::PermissionDenied.into()),
        };
        if let Some(pos) = saved {
            self.seek(pos as i64, 0)?;
        }
        let n = result.map_err(errno)?;
        if !writing {
            if let Some((_, count, hash)) = &mut self.content {
                for &byte in &bytes[..n] {
                    *hash = (*hash ^ u64::from(byte)).wrapping_mul(1099511628211);
                }
                *count = count.saturating_add(n as u64);
            }
            write(host, at, &bytes[..n])?;
        }
        Ok(n as u64)
    }
}
struct Directory {
    buffer: u64,
    entries: std::vec::IntoIter<(String, u8)>,
}
#[derive(Default)]
struct Table {
    fds: BTreeMap<i32, Record>,
    fd_epochs: BTreeMap<i32, u64>,
    cloexec: BTreeSet<i32>,
    next_fd_epoch: u64,
    dirs: BTreeMap<u64, Directory>,
    retained: BTreeMap<u64, Record>,
    next: u64,
}
impl Table {
    fn insert(&mut self, record: Record) -> Result<u64> {
        let fd = (0..i32::MAX)
            .find(|i| !self.fds.contains_key(i))
            .ok_or(24)?;
        self.install(fd, record)?;
        Ok(fd as u64)
    }
    fn install(&mut self, fd: i32, record: Record) -> Result<()> {
        self.next_fd_epoch = self.next_fd_epoch.checked_add(1).ok_or(24)?;
        self.cloexec.remove(&fd);
        self.fds.insert(fd, record);
        self.fd_epochs.insert(fd, self.next_fd_epoch);
        Ok(())
    }
    fn remove(&mut self, fd: i32) -> Option<Record> {
        self.cloexec.remove(&fd);
        self.fd_epochs.remove(&fd);
        self.fds.remove(&fd)
    }
    fn add(&mut self, file: Open) -> Result<u64> {
        self.insert(Arc::new(Mutex::new(file)))
    }
}
/// Registration identity belongs to a guest descriptor generation, not its
/// numeric host handle, and retains no file or pipe endpoint across polls.
#[derive(Clone, Copy)]
pub(crate) struct ReadinessWatch {
    fd: i32,
    epoch: u64,
    pipe: bool,
}
impl ReadinessWatch {
    pub(crate) fn is_pipe(self) -> bool {
        self.pipe
    }
    pub(crate) fn fd(self) -> i32 {
        self.fd
    }
}
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Readiness {
    Pending,
    Ready(i32), // Android ALOOPER_EVENT_{INPUT,OUTPUT,ERROR,HANGUP}
    Stale,
}
#[cfg(unix)]
fn pipe_readiness(reader: &os_pipe::PipeReader) -> Result<Readiness> {
    use std::os::fd::AsRawFd;
    let mut p = libc::pollfd {
        fd: reader.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: a single initialized pollfd and a borrowed real pipe reader.
    // Zero timeout: this does not consume data or block the guest owner.
    let rc = unsafe { libc::poll(&mut p, 1, 0) };
    if rc < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted {
            Ok(Readiness::Pending)
        } else {
            Err(errno(e))
        };
    }
    if p.revents & libc::POLLNVAL != 0 {
        return Ok(Readiness::Stale);
    }
    let mut events = 0;
    if p.revents & libc::POLLIN != 0 {
        events |= 1;
    }
    if p.revents & libc::POLLERR != 0 {
        events |= 4;
    }
    if p.revents & libc::POLLHUP != 0 {
        events |= 8;
    }
    Ok(if events == 0 {
        Readiness::Pending
    } else {
        Readiness::Ready(events)
    })
}
#[cfg(windows)]
fn pipe_readiness(reader: &os_pipe::PipeReader) -> Result<Readiness> {
    use std::{os::windows::io::AsRawHandle, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED},
        System::Pipes::PeekNamedPipe,
    };
    let mut available = 0u32;
    // SAFETY: an actual guest-created anonymous pipe reader, borrowed under
    // its open-description lock. All reads use that same lock; no competing
    // blocking read on a duplicate guest descriptor is active during peek.
    // Peek does not consume bytes, and no raw Windows handle leaves Rust.
    let ok = unsafe {
        PeekNamedPipe(
            reader.as_raw_handle(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            &mut available,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error().is_some_and(|code| {
            [ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED, ERROR_NO_DATA].contains(&(code as u32))
        }) {
            return Ok(Readiness::Ready(8));
        }
        return Err(errno(e));
    }
    Ok(if available == 0 {
        Readiness::Pending
    } else {
        Readiness::Ready(1)
    })
}
pub struct Files {
    mounts: Vec<Mount>,
    cwd: String,
    transfer: u64,
    max_path: u64,
    served: Arc<AtomicU64>,
    java_opened: Arc<AtomicU64>,
    table: Arc<Mutex<Table>>,
    asset_index: std::sync::OnceLock<Option<armr_package::AssetIndex>>,
    virtual_asset_index: std::sync::OnceLock<Result<Option<armr_package::VirtualAssetIndex>>>,
}
impl Files {
    pub fn new(transfer: u64, max_path: u64) -> Self {
        let mut table = Table::default();
        for (fd, source) in [Source::Input, Source::Output, Source::Error]
            .into_iter()
            .enumerate()
        {
            table
                .install(
                    fd as i32,
                    Arc::new(Mutex::new(Open::new(source, fd == 0, fd != 0))),
                )
                .expect("three initial descriptor epochs");
        }
        Self {
            mounts: Vec::new(),
            cwd: String::new(),
            transfer: transfer.min(crate::call::TRANSFER),
            max_path: max_path.min(32767),
            served: Default::default(),
            java_opened: Default::default(),
            table: Arc::new(Mutex::new(table)),
            asset_index: Default::default(),
            virtual_asset_index: Default::default(),
        }
    }
    pub fn mount(&mut self, prefix: &str, root: &Path, writable: bool) {
        let prefix = if prefix == "/" {
            prefix
        } else {
            prefix.trim_end_matches('/')
        };
        if !prefix.starts_with('/') || prefix.contains("..") || prefix.contains('\\') {
            return;
        }
        let Ok(dir) = Dir::open_ambient_dir(root, cap_std::ambient_authority()) else {
            return;
        };
        self.mounts.push(Mount {
            prefix: prefix.into(),
            dir,
            root: root.to_owned(),
            writable,
        });
        self.mounts
            .sort_by_key(|m| std::cmp::Reverse(m.prefix.len()));
    }
    pub fn configure(&mut self, cwd: &str) -> bool {
        if cwd.is_empty() {
            if let Some(m) = self
                .mounts
                .iter()
                .find(|m| m.prefix == "/app")
                .or(self.mounts.first())
            {
                self.cwd.clone_from(&m.prefix);
            }
            return true;
        }
        self.cwd = if cwd == "/" {
            cwd
        } else {
            cwd.trim_end_matches('/')
        }
        .into();
        self.mounts.iter().any(|m| m.prefix == self.cwd)
    }
    /// Virtual working directory configured by the guest launcher. Never reveal
    /// the backing host mount (or the native process working directory) to Java.
    pub(super) fn guest_cwd(&self) -> Option<&str> {
        self.mounts
            .iter()
            .any(|m| m.prefix == self.cwd)
            .then_some(self.cwd.as_str())
    }
    pub fn count(&self, which: u32) -> u64 {
        match which {
            0 => self.mounts.len() as u64,
            1 => {
                // A blocking pipe read must never prevent a writer looking
                // up its descriptor while diagnostics count live files.
                let records: Vec<_> = lock(&self.table).fds.values().cloned().collect();
                records
                    .iter()
                    .filter(|r| {
                        !matches!(
                            lock(r).source,
                            Source::Input | Source::Output | Source::Error
                        )
                    })
                    .count() as u64
                    + self.java_opened.load(Ordering::Relaxed)
            }
            2 => lock(&self.table).dirs.len() as u64,
            _ => self.served.load(Ordering::Relaxed),
        }
    }
    fn name(&self, host: &Host, addr: u64) -> Result<String> {
        let bytes = host.string(addr, self.max_path + 1).ok_or(14)?;
        if bytes.is_empty() {
            return Err(2);
        }
        String::from_utf8(bytes).map_err(|_| 84)
    }
    fn route(&self, name: &str) -> String {
        if let Some(asset) = name.strip_prefix("ASSET:") {
            let key = asset.trim_start_matches('/');
            return format!(
                "/data/{}",
                if key == "main.pak" {
                    "main.rsb.raw"
                } else {
                    key
                }
            );
        }
        if name == "/il2cpp" || name.starts_with("/il2cpp/") {
            format!("/data{name}")
        } else if name.starts_with("assets/") {
            format!("/app/{name}")
        } else if name.starts_with('/') {
            name.into()
        } else {
            format!("{}/{name}", self.cwd.trim_end_matches('/'))
        }
    }
    fn location<'a>(&'a self, path: &'a str) -> Result<Location<'a>> {
        let mount = self
            .mounts
            .iter()
            .find(|m| {
                m.prefix == "/"
                    || path
                        .strip_prefix(&m.prefix)
                        .is_some_and(|r| r.is_empty() || r.starts_with('/'))
            })
            .ok_or(2)?;
        let path = path[mount.prefix.len()..].trim_matches('/');
        if path.is_empty() {
            return Ok(Location { mount, path: "." });
        }
        if path.contains(['\\', ':']) || path.split('/').any(|p| matches!(p, "" | "." | "..")) {
            return Err(13);
        }
        Ok(Location { mount, path })
    }
    fn open(&self, host: &Host, addr: u64, flags: u64, mode: u64) -> Result<u64> {
        self.open_at(host, relative::CWD, addr, flags, mode)
    }
    fn open_at(&self, host: &Host, fd: i32, addr: u64, flags: u64, mode: u64) -> Result<u64> {
        let access = flags & 3;
        let read = access != 1;
        let write = access != 0;
        let create = flags & 64 != 0;
        let exclusive = flags & 128 != 0;
        let truncate = flags & 512 != 0;
        let append = flags & 1024 != 0;
        // Use the Android ARM64 ABI constants, not the x86 host's: O_DIRECTORY
        // is 0x4000, O_NOFOLLOW 0x8000 and O_LARGEFILE 0x20000.
        const DIRECTORY: u64 = 0x4000;
        const NOFOLLOW: u64 = 0x8000;
        let require_dir = flags & DIRECTORY != 0;
        if flags & !(0xa86c3 | DIRECTORY) != 0
            || require_dir && (create || truncate)
            || access == 3
            || (create && mode & !0o777 != 0)
            || (!write && (truncate || append))
        {
            return Err(22);
        }
        let name = self.name(host, addr)?;
        let virtual_source = (fd == relative::CWD || name.starts_with('/'))
            .then(|| virtual_files::source(host, &name))
            .flatten();
        let mut file = if let Some(source) = virtual_source {
            if require_dir {
                return Err(20);
            }
            if write || create || exclusive {
                return Err(13);
            }
            Open::new(source, true, false)
        } else {
            self.at_location(fd, &name, |dir, loc| {
                if write || create {
                    loc.writable()?;
                }
                if flags & NOFOLLOW != 0
                    && dir.symlink_metadata(loc.path).is_ok_and(|s| s.is_symlink())
                {
                    return Err(40);
                }
                let mut options = OpenOptions::new();
                options
                    .read(read)
                    .write(write || create)
                    .truncate(truncate)
                    .create(create)
                    .create_new(create && exclusive);
                #[cfg(unix)]
                {
                    use cap_std::fs::OpenOptionsExt;
                    options
                        .mode(if mode == 0 { 0o600 } else { mode as u32 })
                        .custom_flags(
                            libc::O_NONBLOCK
                                | if require_dir { libc::O_DIRECTORY } else { 0 }
                                | if flags & NOFOLLOW != 0 {
                                    libc::O_NOFOLLOW
                                } else {
                                    0
                                },
                        );
                }
                #[cfg(windows)]
                {
                    use cap_std::fs::OpenOptionsExt;
                    options.custom_flags(
                        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS,
                    );
                }
                let f = dir.open_with(loc.path, &options).map_err(errno)?.into_std();
                let meta = f.metadata().map_err(errno)?;
                if require_dir && !meta.is_dir() {
                    return Err(20);
                }
                if meta.is_dir() && write {
                    return Err(21);
                }
                if !meta.is_file() && !meta.is_dir() {
                    return Err(13);
                }
                let mut file = Open::new(Source::Disk(f), read, write);
                file.mount = self.mounts.iter().position(|m| std::ptr::eq(m, loc.mount));
                file.append = append;
                Ok(file)
            })?
        };
        if name.contains("catalog.json") || name.ends_with(".bundle") {
            file.content = Some((name, 0, 1469598103934665603));
        }
        let mut table = lock(&self.table);
        let fd = table.add(file)?;
        if flags & 0x80000 != 0 {
            table.cloexec.insert(fd as i32);
        }
        Ok(fd)
    }
    fn record(&self, fd: i32) -> Result<Record> {
        lock(&self.table).fds.get(&fd).cloned().ok_or(9)
    }
    /// The looper retains only a guest fd/epoch. Never expose OS descriptors,
    /// terminal handles, arbitrary files, or cyclic epoll watch graphs.
    pub(crate) fn watch_looper(&self, fd: i32) -> Result<ReadinessWatch> {
        let (epoch, record) = {
            let t = lock(&self.table);
            (
                *t.fd_epochs.get(&fd).ok_or(9)?,
                t.fds.get(&fd).cloned().ok_or(9)?,
            )
        };
        let file = record.try_lock().map_err(|e| match e {
            std::sync::TryLockError::WouldBlock => 11,
            std::sync::TryLockError::Poisoned(_) => 5,
        })?;
        let pipe = match &file.source {
            Source::Reader(_) => true, // native_app_glue command *reader* only
            Source::Event(_) | Source::Timer(_) | Source::Epoll(_) | Source::ActivitySignal(_) => {
                false
            }
            #[cfg(unix)]
            Source::Writer(_) => false,
            #[cfg(windows)]
            Source::Writer(_) => return Err(95), // no writable-capacity query
            _ => return Err(22),
        };
        drop(file);
        if lock(&self.table).fd_epochs.get(&fd) != Some(&epoch) {
            return Err(9);
        }
        Ok(ReadinessWatch { fd, epoch, pipe })
    }
    pub fn retain(&self, fd: i32) -> u64 {
        let mut t = lock(&self.table);
        let Some(file) = t.fds.get(&fd).cloned() else {
            return 0;
        };
        t.next += 1;
        let id = t.next;
        t.retained.insert(id, file);
        id
    }
    pub fn forget(&self, id: u64) {
        lock(&self.table).retained.remove(&id);
    }
    fn retained(&self, id: u64) -> Result<Record> {
        lock(&self.table).retained.get(&id).cloned().ok_or(9)
    }
    pub fn writable(&self, id: u64) -> bool {
        self.retained(id).is_ok_and(|f| lock(&f).write)
    }
    pub fn positioned(
        &self,
        host: &Host,
        id: u64,
        at: u64,
        n: u64,
        offset: u64,
        writing: bool,
    ) -> Result<u64> {
        if n > self.transfer {
            return Err(22);
        }
        lock(self.retained(id)?.as_ref()).transfer(
            host,
            at,
            n as usize,
            writing,
            Some(offset as i64),
        )
    }
}

impl Files {
    fn open_dir(&self, host: &Host, loc: Location<'_>) -> Result<u64> {
        let mut entries = vec![(".".to_string(), 4), ("..".to_string(), 4)];
        for entry in loc.mount.dir.read_dir(loc.path).map_err(errno)? {
            let entry = entry.map_err(errno)?;
            let name = entry.file_name().into_string().map_err(|_| 84)?;
            if name.len() > 255 {
                return Err(36);
            }
            let ty = entry.file_type().map_err(errno)?;
            let kind = if ty.is_dir() {
                4
            } else if ty.is_file() {
                8
            } else if ty.is_symlink() {
                10
            } else {
                0
            };
            entries.push((name, kind));
        }
        entries[2..].sort();
        let handle = host.allocate(8, true).ok_or(12)?;
        let Some(buffer) = host.allocate(280, true) else {
            host.release(handle);
            return Err(12);
        };
        lock(&self.table).dirs.insert(
            handle,
            Directory {
                buffer,
                entries: entries.into_iter(),
            },
        );
        Ok(handle)
    }

    fn directory(&self, host: &Host, handle: u64, close: bool) -> Result<u64> {
        let mut table = lock(&self.table);
        if close {
            let dir = table.dirs.remove(&handle).ok_or(9)?;
            let freed = host.release(dir.buffer);
            if !host.release(handle) || !freed {
                return Err(14);
            }
            return Ok(0);
        }
        let dir = table.dirs.get_mut(&handle).ok_or(9)?;
        let Some((name, kind)) = dir.entries.next() else {
            return Ok(0);
        };
        let mut entry = [0; 280];
        entry[16..18].copy_from_slice(&280u16.to_le_bytes());
        entry[18] = kind;
        entry[19..19 + name.len()].copy_from_slice(name.as_bytes());
        write(host, dir.buffer, &entry)?;
        Ok(dir.buffer)
    }

    fn pipe(&self, host: &Host, out: u64, flags: u32) -> Result<()> {
        if flags & !0x80000 != 0 {
            return Err(95);
        }
        if !host.writable(out, 8) {
            return Err(14);
        }
        let (reader, writer) = os_pipe::pipe().map_err(errno)?;
        let mut table = lock(&self.table);
        let r = table.add(Open::new(Source::Reader(reader), true, false))? as i32;
        let w = match table.add(Open::new(Source::Writer(writer), false, true)) {
            Ok(fd) => fd as i32,
            Err(e) => {
                table.remove(r);
                return Err(e);
            }
        };
        let result = write(host, out, &[r.to_le_bytes(), w.to_le_bytes()].concat());
        if result.is_err() {
            table.remove(r);
            table.remove(w);
        } else if flags & 0x80000 != 0 {
            table.cloexec.insert(r);
            table.cloexec.insert(w);
        }
        result
    }

    fn pair(&self, host: &Host, op: &str, a: u64, b: u64) -> Result<()> {
        let from = self.route(&self.name(host, a)?);
        let to = self.route(&self.name(host, b)?);
        let src = self.location(&from)?;
        let dst = self.location(&to)?;
        if !std::ptr::eq(src.mount, dst.mount) {
            return Err(18);
        }
        src.writable()?;
        dst.writable()?;
        let dir = &src.mount.dir;
        match op {
            "rename" => dir.rename(src.path, dir, dst.path),
            "link" => dir.hard_link(src.path, dir, dst.path),
            _ => {
                let meta = dir.metadata(src.path).map_err(errno)?;
                let mut target = PathBuf::new();
                for _ in dst.path.matches('/') {
                    target.push("..");
                }
                target.push(src.path);
                #[cfg(unix)]
                {
                    let _ = meta;
                    dir.symlink(target, dst.path)
                }
                #[cfg(windows)]
                {
                    if meta.is_dir() {
                        dir.symlink_dir(target, dst.path)
                    } else {
                        dir.symlink_file(target, dst.path)
                    }
                }
            }
        }
        .map_err(errno)
    }

    fn path_op(&self, host: &Host, op: &str, [a, b, c, d]: [u64; 4]) -> Result<u64> {
        let (addr, arg) = match op {
            "fchmodat" | "fchmodat2" | "utimensat" | "readlinkat" => (b, c),
            _ => (a, b),
        };
        let name = self.name(host, addr)?;
        if matches!(op, "readlink" | "readlinkat") {
            let size = if op == "readlink" { c } else { d };
            if size == 0 || arg == 0 {
                return Err(22);
            }
            if name.starts_with("/proc/") && name.ends_with("/exe") {
                let prefix = self.mounts.first().map_or("/app", |m| &m.prefix);
                let target = format!("{prefix}/lib/arm64-v8a/libmain.so");
                let n = target.len().min(size as usize);
                write(host, arg, &target.as_bytes()[..n])?;
                return Ok(n as u64);
            }
        }
        let path = self.route(&name);
        let loc = self.location(&path)?;
        let dir = &loc.mount.dir;
        match op {
            "opendir" => return self.open_dir(host, loc),
            "readlink" | "readlinkat" => return Err(22),
            "mkdir" => {
                if loc.path == "." {
                    return Err(17);
                }
                loc.writable()?;
                dir.create_dir(loc.path).map_err(errno)?;
            }
            "remove" | "unlink" | "rmdir" => {
                loc.writable()?;
                let meta = dir.symlink_metadata(loc.path).map_err(errno)?;
                if meta.is_dir() {
                    if op == "unlink" {
                        return Err(21);
                    }
                    dir.remove_dir(loc.path).map_err(errno)?;
                } else {
                    if op == "rmdir" {
                        return Err(20);
                    }
                    dir.remove_file(loc.path).map_err(errno)?;
                }
            }
            "statfs" | "statfs64" | "statvfs" | "statvfs64" => {
                dir.metadata(loc.path).map_err(errno)?;
                loc.mount.volume(host, arg, op.starts_with("statvfs"))?;
            }
            "chmod" | "fchmodat" | "fchmodat2" | "utimensat" => {
                loc.writable()?;
                let mut opts = OpenOptions::new();
                opts.read(true);
                #[cfg(windows)]
                opts.write(true);
                let f = dir.open_with(loc.path, &opts).map_err(errno)?.into_std();
                if op == "utimensat" {
                    metadata::times(host, arg, &f)?;
                } else {
                    chmod(&f, arg)?;
                }
            }
            _ => return Err(22),
        }
        Ok(0)
    }

    pub fn operation(&self, host: &Host, op: &str, args: [u64; 4]) -> Result<u64> {
        let [a, b, c, d] = args;
        let fd = a as i32;
        match op {
            "timerfd_create" => return self.open_timer(a as i32, b as u32),
            "timerfd_settime" => return self.timer(fd)?.set(host, b as u32, c, d),
            "timerfd_gettime" => return self.timer(fd)?.get(host, b),
            "eventfd" => return self.open_event_counter(a as u32, b as u32),
            "eventfd_read" => {
                self.event_counter(fd)?.read(host, b)?;
            }
            "eventfd_write" => {
                self.event_counter(fd)?.write(host, b)?;
            }
            "open" | "open64" | "__open_2" => {
                return self.open(host, a, b, if op == "__open_2" { 0 } else { c })
            }
            "openat" | "openat64" | "__openat_2" | "mkdirat" | "unlinkat" | "renameat"
            | "fstatat" | "fstatat64" | "faccessat" => return self.relative_op(host, op, args),
            "close" => {
                let record = lock(&self.table).remove(fd).ok_or(9)?;
                let file = lock(&record);
                if let Some((name, count, hash)) = &file.content {
                    crate::log(&format!(
                        "ISOMR_CONTENT_SUM path={name} served={count} fnv={hash:016x}"
                    ));
                    self.served.fetch_add(1, Ordering::Relaxed);
                }
            }
            "dup" | "dup2" | "dup3" => {
                let mut table = lock(&self.table);
                let file = table.fds.get(&fd).cloned().ok_or(9)?;
                if op == "dup" {
                    return table.insert(file);
                }
                let dest = b as i32;
                if dest < 0 {
                    return Err(9);
                }
                if op == "dup3" && (fd == dest || c & !0x80000 != 0) {
                    return Err(22);
                }
                if fd != dest {
                    table.install(dest, file)?;
                    if op == "dup3" && c & u64::from(event_counter::CLOEXEC) != 0 {
                        table.cloexec.insert(dest);
                    }
                }
                return Ok(dest as u64);
            }
            "read" | "__read" | "__read_chk" | "write" | "pread" | "pread64" | "pwrite" => {
                let positional = op.starts_with('p');
                let writing = op.ends_with("write");
                if (op == "__read_chk" && c > d)
                    || c > u32::MAX as u64
                    || self.transfer == 0
                    || (positional && d > i64::MAX as u64)
                    || ((positional || writing) && c > self.transfer)
                {
                    return Err(22);
                }
                let file = self.record(fd)?;
                let mut file = lock(&file);
                if matches!(file.source, Source::Epoll(_)) {
                    return Err(22);
                }
                if let Source::Timer(timer) = &file.source {
                    let timer = Arc::clone(timer);
                    drop(file);
                    return timer.transfer(host, b, c, writing, positional);
                }
                if let Source::Event(event) = &file.source {
                    let event = Arc::clone(event);
                    drop(file);
                    return event.transfer(host, b, c, writing, positional);
                }
                if c <= self.transfer {
                    return file.transfer(
                        host,
                        b,
                        c as usize,
                        writing,
                        positional.then_some(d as i64),
                    );
                }
                // One guest read may exceed the per-transfer allocation limit.
                // Keep a single open description across chunks even if another
                // thread closes the descriptor and reuses its number.
                let mut done = 0;
                while done < c {
                    let piece = (c - done).min(self.transfer);
                    let Some(at) = b.checked_add(done) else { break };
                    match file.transfer(host, at, piece as usize, false, None) {
                        Ok(n) => {
                            done += n;
                            if n < piece {
                                break;
                            }
                        }
                        Err(e) if done == 0 => return Err(e),
                        Err(_) => break,
                    }
                }
                return Ok(done);
            }
            "lseek" | "lseek64" => {
                let file = self.record(fd)?;
                return lock(&file).seek(b as i64, c as i32);
            }
            "fstat" | "fstat64" => {
                let file = self.record(fd)?;
                let open = lock(&file);
                let writable = open
                    .mount
                    .and_then(|id| self.mounts.get(id))
                    .is_some_and(|m| m.writable);
                write(host, b, &open.source.stat(writable)?)?;
            }
            "stat" | "stat64" | "lstat" | "lstat64" => {
                write(host, b, &self.stat_path(host, a, !op.starts_with('l'))?)?
            }
            "fstatvfs" | "fstatvfs64" => {
                let file = self.record(fd)?;
                let index = lock(&file).mount.ok_or(9)?;
                self.mounts[index].volume(host, b, true)?;
            }
            "ftruncate" | "fsync" | "fdatasync" | "futimens" | "fchmod" => {
                let file = self.record(fd)?;
                let file = lock(&file);
                let disk = file.disk()?;
                if !matches!(op, "fsync" | "fdatasync") && !file.write {
                    return Err(13);
                }
                match op {
                    "fsync" => disk.sync_all().map_err(errno)?,
                    // Never advertise successful persistence for an absent/invalid descriptor.
                    "fdatasync" => disk.sync_data().map_err(errno)?,
                    "ftruncate" if b > i64::MAX as u64 => return Err(22),
                    "ftruncate" => disk.set_len(b).map_err(errno)?,
                    "futimens" => metadata::times(host, b, disk)?,
                    _ => chmod(disk, b)?,
                }
            }
            "fcntl" | "fcntl64" => {
                // These commands belong to the guest descriptor itself, not
                // its underlying disk/pipe/counter. Dup preserves the open
                // description while having independent close-on-exec flags.
                match b as i32 {
                    0 | 1030 => {
                        let mut table = lock(&self.table);
                        let record = table.fds.get(&fd).cloned().ok_or(9)?;
                        let min = c as i32;
                        if min < 0 {
                            return Err(22);
                        }
                        let mut dest = min;
                        for (&occupied, _) in table.fds.range(min..) {
                            if occupied != dest {
                                break;
                            }
                            dest = dest.checked_add(1).ok_or(24)?;
                        }
                        table.install(dest, record)?;
                        if b as i32 == 1030 {
                            table.cloexec.insert(dest);
                        }
                        return Ok(dest as u64);
                    }
                    1 | 2 => {
                        let mut table = lock(&self.table);
                        if !table.fds.contains_key(&fd) {
                            return Err(9);
                        }
                        if b as i32 == 1 {
                            return Ok(u64::from(table.cloexec.contains(&fd)));
                        }
                        if c & 1 != 0 {
                            table.cloexec.insert(fd);
                        } else {
                            table.cloexec.remove(&fd);
                        }
                        return Ok(0);
                    }
                    _ => {}
                }
                if let Some(result) = self.special_control(fd, b as i32, c) {
                    return result;
                }
                let file = self.record(fd)?;
                lock(&file).control(host, b as i32, c)?;
            }
            "pipe" => self.pipe(host, a, 0)?,
            "pipe2" => self.pipe(host, a, b as u32)?,
            "access" => {
                if b & !4 != 0 {
                    return Err(13);
                }
                self.stat_path(host, a, true)?;
            }
            "getcwd" => {
                if a == 0 {
                    return Err(14);
                }
                if self.cwd.is_empty() {
                    return Err(2);
                }
                if b <= self.cwd.len() as u64 {
                    return Err(34);
                }
                write(host, a, &[self.cwd.as_bytes(), b"\0"].concat())?;
                return Ok(a);
            }
            "rename" | "link" | "symlink" => self.pair(host, op, a, b)?,
            "readdir" | "closedir" => return self.directory(host, a, op == "closedir"),
            _ => return self.path_op(host, op, args),
        }
        Ok(0)
    }
}

fn chmod(file: &File, mode: u64) -> Result<()> {
    let mut perms = file.metadata().map_err(errno)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(mode as u32 & 0o777);
    }
    #[cfg(windows)]
    perms.set_readonly(mode & 0o222 == 0);
    file.set_permissions(perms).map_err(errno)
}

pub fn deny(c: &mut Call) -> Outcome {
    c.host.set_errno(1);
    c.ret(u64::MAX)
}

pub fn dispatch(c: &mut Call, op: &str) -> Outcome {
    let value = c.host.file_op(op, [c.x(0), c.x(1), c.x(2), c.x(3)]);
    let path = || {
        c.host.string(c.x(0), 256).map_or_else(
            || "invalid".into(),
            |bytes| {
                bytes
                    .into_iter()
                    .map(|b| {
                        if (32..127).contains(&b) {
                            b as char
                        } else {
                            '?'
                        }
                    })
                    .collect::<String>()
            },
        )
    };
    let status = if value == 0 { "hit" } else { "miss" };
    c.trace = match op {
        "open" | "open64" | "__open_2" => {
            let kind = if op == "__open_2" { "open2" } else { "open" };
            let result = if value == u64::MAX { "fail" } else { "ok" };
            Some(format!(
                "trace:file-{kind}-{result}-path-{}-flags{}",
                path(),
                c.x(1)
            ))
        }
        "opendir" => Some(format!(
            "trace:directory-open-{}-path-{}",
            if value == 0 { "fail" } else { "ok" },
            path()
        )),
        "stat" | "stat64" => Some(format!("trace:file-stat-{status}")),
        "lstat" | "lstat64" | "statfs" | "statfs64" | "statvfs" | "statvfs64" => Some(format!(
            "trace:file-{}-{status}-path-{}",
            op.trim_end_matches("64"),
            path()
        )),
        "fstatvfs" | "fstatvfs64" => Some(format!("trace:file-fstatvfs-{status}")),
        _ => None,
    };
    c.ret(value)
}

#[cfg(target_os = "linux")]
impl Files {
    /// Only packaged, read-only data can be backed by a live view. Mapping a
    /// truncatable file directly would let a guest truncate trigger SIGBUS.
    pub fn immutable_view(
        &self,
        host: &Host,
        id: u64,
        address: u64,
        size: u64,
        offset: u64,
    ) -> Option<u64> {
        let record = self.retained(id).ok()?;
        let open = lock(&record);
        if !open.read || self.mounts.get(open.mount?)?.writable {
            return None;
        }
        let file = open.disk().ok()?;
        let bytes = file.metadata().ok()?.len().saturating_sub(offset).min(size);
        if bytes == 0 {
            return Some(0);
        }
        host.map_private_file(address, bytes, offset, file)
            .then_some(bytes)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;
    #[test]
    fn duplicated_descriptors_retain_offsets_and_independent_opens_do_not() {
        let g = Guest::new();
        let path = std::env::temp_dir().join(format!("armr-dup-{}", std::process::id()));
        std::fs::write(&path, b"abcdef").unwrap();
        g.write(g.data, format!("{}\0", path.display()).as_bytes());
        let a = g.call("open", &[g.data, 0, 0]);
        let b = g.call("open64", &[g.data, 0, 0]);
        let copy = g.call("dup", &[a]);
        let out = g.data + 1024;
        assert_eq!(g.call("read", &[a, out, 2]), 2);
        assert_eq!(g.call("close", &[a]), 0);
        assert_eq!(g.call("read", &[copy, out + 2, 2]), 2);
        assert_eq!(g.call("pread64", &[copy, out + 4, 1, 0]), 1);
        assert_eq!(g.call("read", &[b, out + 5, 1]), 1);
        assert_eq!(g.bytes(out, 6), b"abcdaa");
        assert_eq!(g.call("lseek", &[copy, 0, 1]), 4);
        for fd in [b, copy] {
            assert_eq!(g.call("close", &[fd]), 0);
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn sequential_reads_stream_to_eof_and_fortified_reads_check_the_bound() {
        let g = Guest::with_transfer_limit(3);
        g.write(g.data, b"/sys/devices/system/cpu/cpu0/cpu_capacity\0");
        let fd = g.call("open", &[g.data, 0, 0]);
        let out = g.data + 128;
        assert_eq!(g.call("__read_chk", &[fd, out, 6, 3]), u64::MAX);
        assert_eq!(g.call("read", &[fd, out, 8]), 5);
        assert_eq!(g.bytes(out, 5), b"1024\n");
        assert_eq!(g.call("read", &[fd, out, 8]), 0);
        assert_eq!(g.call("close", &[fd]), 0);
    }

    #[test]
    fn live_pipe_looper_reports_bytes_eof_and_exact_fd_generation() {
        let g = Guest::new();
        assert_eq!(g.call("pipe", &[g.data]), 0);
        let raw = g.bytes(g.data, 8);
        let reader = u32::from_le_bytes(raw[..4].try_into().unwrap()) as u64;
        let writer = u32::from_le_bytes(raw[4..].try_into().unwrap()) as u64;
        let looper = g.call("ALooper_prepare", &[1]);
        let out = g.data + 64;
        let poll = || g.call("ALooper_pollOnce", &[0, out, out + 4, out + 8]) as i32;
        assert_ne!(looper, 0);
        // On Unix an INPUT-only watch of a writer is legal, but it is
        // not spontaneously readable. Replacing that interest with OUTPUT
        // observes the actual kernel pipe capacity.
        #[cfg(unix)]
        {
            assert_eq!(g.call("ALooper_addFd", &[looper, writer, 76, 1, 0, 93]), 1);
            assert_eq!(poll(), -3);
            assert_eq!(g.call("ALooper_addFd", &[looper, writer, 76, 2, 0, 93]), 1);
            assert_eq!(poll(), 76);
            assert_eq!(
                u32::from_le_bytes(g.bytes(out + 4, 4).try_into().unwrap()),
                2
            );
            assert_eq!(g.call("ALooper_removeFd", &[looper, writer]), 1);
        }
        #[cfg(windows)]
        assert_eq!(
            g.call("ALooper_addFd", &[looper, writer, 76, 2, 0, 93]) as i32,
            -1
        );
        assert_eq!(g.call("ALooper_addFd", &[looper, reader, 77, 1, 0, 93]), 1);
        assert_eq!(poll(), -3);
        g.write(g.data + 16, b"Q");
        assert_eq!(g.call("write", &[writer, g.data + 16, 1]), 1);
        assert_eq!(poll(), 77);
        assert_eq!(
            u32::from_le_bytes(g.bytes(out, 4).try_into().unwrap()),
            reader as u32
        );
        assert_eq!(
            u32::from_le_bytes(g.bytes(out + 4, 4).try_into().unwrap()),
            1
        );
        assert_eq!(
            u64::from_le_bytes(g.bytes(out + 8, 8).try_into().unwrap()),
            93
        );
        assert_eq!(poll(), 77); // polling never consumed the real byte.
        assert_eq!(g.call("read", &[reader, g.data + 32, 1]), 1);
        assert_eq!(g.bytes(g.data + 32, 1), b"Q");
        assert_eq!(poll(), -3);
        assert_eq!(g.call("close", &[writer]), 0);
        assert_eq!(poll(), 77);
        assert_eq!(
            u32::from_le_bytes(g.bytes(out + 4, 4).try_into().unwrap()) & 8,
            8
        );
        assert_eq!(g.call("read", &[reader, g.data + 32, 1]), 0);
        // Reinstall the *same* open description at the old numeric fd using
        // an alias. Pointer identity alone cannot detect this generation.
        let alias = g.call("dup", &[reader]);
        assert_eq!(g.call("close", &[reader]), 0);
        assert_eq!(g.call("dup2", &[alias, reader]), reader);
        assert_eq!(poll(), -3);
        assert_eq!(g.call("ALooper_addFd", &[looper, reader, 12, 1, 0, 4]), 1);
        assert_eq!(poll(), 12);
        assert_eq!(g.call("ALooper_removeFd", &[looper, reader]), 1);
        assert_eq!(g.call("ALooper_removeFd", &[looper, reader]), 0);
        assert_eq!(g.call("close", &[reader]), 0);
        assert_eq!(g.call("close", &[alias]), 0);
        g.call("ALooper_wake", &[looper]);
        assert_eq!(poll(), -1);
        assert_eq!(poll(), -3);
    }

    #[test]
    fn external_paths_and_network_are_denied() {
        let g = Guest::new();
        let path = std::env::temp_dir().join("../escape");
        g.write(g.data, format!("{}\0", path.display()).as_bytes());
        assert_eq!(g.call("open", &[g.data, 0, 0]), u64::MAX);
        assert_eq!(g.errno(), 13);
        assert_eq!(g.call("socket", &[2, 1, 0]), u64::MAX);
        assert_eq!(g.errno(), 1);
    }
}
