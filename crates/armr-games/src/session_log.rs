//! Regular-file output for an owned launcher session. Each launch publishes
//! fresh files, so an old GUI reader can never follow a newer session's logs.
use crate::{Context, Result};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
const READ_BYTES: u64 = 64 * 1024;
const MAX_LINE_BYTES: usize = 4096;
const MAX_LINES: usize = 128;
const ROTATE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug)]
pub struct SessionLine {
    pub text: String,
    pub error: bool,
}

pub(crate) struct SessionLog {
    file: File,
    pending: Vec<u8>,
    truncated: bool,
    discard_prefix: bool,
    error: bool,
}

pub(crate) fn open(path: &Path, error: bool) -> Result<(File, SessionLog)> {
    // Never truncate a previous log through a symlink or unusual device.
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => {
            return Err(format!(
                "Refusing to replace non-regular log at {}",
                path.display()
            ))
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", path.display())),
    }
    for _ in 0..32 {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let temporary = path.with_extension(format!("{}.{}.log-new", std::process::id(), n));
        let writer = match OpenOptions::new()
            .append(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", temporary.display())),
        };
        let publication = (|| -> Result<File> {
            // A separate open (not dup/try_clone) gives an independent read
            // cursor, including on POSIX. Both handles retain the same inode
            // if a later host atomically publishes a new log pathname.
            let reader = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&temporary)
                .context(temporary.display())?;
            fs::rename(&temporary, path).context(path.display())?;
            Ok(reader)
        })();
        match publication {
            Ok(file) => {
                return Ok((
                    writer,
                    SessionLog {
                        file,
                        pending: Vec::new(),
                        truncated: false,
                        discard_prefix: false,
                        error,
                    },
                ))
            }
            Err(e) => {
                drop(writer);
                let _ = fs::remove_file(&temporary);
                return Err(e);
            }
        }
    }
    Err(format!(
        "Could not reserve a log file near {}",
        path.display()
    ))
}

impl SessionLog {
    fn marker(&self, lines: &mut Vec<SessionLine>, text: &str) {
        lines.push(SessionLine {
            text: text.into(),
            error: self.error,
        });
    }

    /// At most 64 KiB / 128 lines per stream per UI poll. File writers use
    /// append; after 8 MiB rotate this particular session's log at a poll,
    /// not a global log or another session's file. Rotation is deliberately
    /// lossy and not a hard OS quota between polls.
    pub(crate) fn poll(&mut self, finished: bool) -> Result<Vec<SessionLine>> {
        let mut lines = Vec::new();
        let len = self.file.metadata().context("Read log size")?.len();
        let pos = self.file.stream_position().context("Read log cursor")?;
        if pos > len || len.saturating_sub(pos) > READ_BYTES {
            self.file
                .seek(SeekFrom::Start(len.saturating_sub(READ_BYTES)))
                .context("Seek to bounded log tail")?;
            self.pending.clear();
            self.truncated = false;
            self.discard_prefix = len > READ_BYTES;
            self.marker(
                &mut lines,
                "[earlier log output skipped; showing recent tail]",
            );
        }
        let mut incoming = Vec::new();
        (&mut self.file)
            .take(READ_BYTES)
            .read_to_end(&mut incoming)
            .context("Read game log")?;
        let mut dropped = 0usize;
        let emit = |line: &mut Vec<u8>,
                    truncated: &mut bool,
                    lines: &mut Vec<SessionLine>,
                    dropped: &mut usize,
                    error: bool| {
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if lines.len() < MAX_LINES {
                let mut text = String::from_utf8_lossy(line).into_owned();
                if *truncated {
                    text.push_str(" [long line clipped]");
                }
                lines.push(SessionLine { text, error });
            } else {
                *dropped += 1;
            }
            line.clear();
            *truncated = false;
        };
        for byte in incoming {
            if self.discard_prefix {
                if byte == b'\n' {
                    self.discard_prefix = false;
                }
                continue;
            }
            if byte == b'\n' {
                emit(
                    &mut self.pending,
                    &mut self.truncated,
                    &mut lines,
                    &mut dropped,
                    self.error,
                );
            } else if self.pending.len() < MAX_LINE_BYTES {
                self.pending.push(byte);
            } else {
                self.truncated = true;
            }
        }
        if finished && (!self.pending.is_empty() || self.truncated) {
            emit(
                &mut self.pending,
                &mut self.truncated,
                &mut lines,
                &mut dropped,
                self.error,
            );
        }
        if dropped != 0 {
            self.marker(
                &mut lines,
                &format!("[{dropped} additional log lines skipped]"),
            );
        }
        if len > ROTATE_BYTES {
            // The writer is append-only, so it cannot resume at a stale
            // offset and create a sparse file. The GUI already has the tail.
            self.file.set_len(0).context("Rotate this session's log")?;
            self.file
                .seek(SeekFrom::Start(0))
                .context("Reset log cursor")?;
            self.pending.clear();
            self.truncated = false;
            self.discard_prefix = false;
            self.marker(&mut lines, "[GUI rotated its large output log]");
        }
        Ok(lines)
    }
}
