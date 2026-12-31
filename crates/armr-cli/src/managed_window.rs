//! Local presenter transport: only fixed-sized frames out and bounded pointer
//! coordinates and focused ASCII key events in. No guest filenames, titles, commands or externally selected executable.
use armr_dex::{Surface, UserInput, VIEW_HEIGHT, VIEW_WIDTH};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
};
fn error(s: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, s.into())
}
pub(super) struct Window {
    child: Option<Child>,
    reader: Option<BufReader<ChildStdout>>,
    replay: Vec<UserInput>,
}
impl Window {
    pub(super) fn new(replay: &[UserInput]) -> Result<Self> {
        if replay.len() > 128 || replay.iter().any(|e| !e.valid()) {
            return Err(error("Invalid managed input rehearsal"));
        }
        Ok(Self {
            child: None,
            reader: None,
            replay: replay.to_vec(),
        })
    }
    pub(super) fn next(&mut self, s: &Surface) -> Result<Option<UserInput>> {
        if self.child.is_none() {
            let p = std::env::current_exe()
                .map_err(|e| error(e.to_string()))?
                .with_file_name(format!("armr-viewer{}", std::env::consts::EXE_SUFFIX));
            let mut command = Command::new(p);
            command.arg("--interactive-rgb24");
            for &e in &self.replay {
                command.arg(match e {
                    UserInput::Tap(x, y) => format!("{x},{y}"),
                    UserInput::Key(k) => format!("k{k}"),
                });
            }
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| error(format!("Cannot start the managed window: {e}")))?;
            self.reader = child.stdout.take().map(BufReader::new);
            self.child = Some(child);
        }
        let pixels = s.pixels(VIEW_WIDTH, VIEW_HEIGHT)?;
        let input = self
            .child
            .as_mut()
            .and_then(|v| v.stdin.as_mut())
            .ok_or_else(|| error("Window input missing"))?;
        input
            .write_all(&pixels)
            .and_then(|_| input.flush())
            .map_err(|e| error(format!("Cannot present managed pixels: {e}")))?;
        let mut answer = String::new();
        let r = self
            .reader
            .as_mut()
            .ok_or_else(|| error("Window output missing"))?;
        let n = std::io::Read::by_ref(r)
            .take(64)
            .read_line(&mut answer)
            .map_err(|e| error(format!("Cannot read managed input: {e}")))?;
        if n == 0 {
            self.finish()?;
            return Ok(None);
        }
        if !answer.ends_with('\n') {
            return Err(error("Oversized managed window event"));
        }
        let tokens = answer.split_ascii_whitespace().collect::<Vec<_>>();
        if let ["key", v] = tokens.as_slice() {
            let k = v.parse::<u8>().map_err(|_| error("invalid widget key"))?;
            let e = UserInput::Key(k);
            if !e.valid() {
                return Err(error("unexpected widget key"));
            }
            return Ok(Some(e));
        }
        let ["tap", x, y] = tokens.as_slice() else {
            return Err(error("Unknown managed window event"));
        };
        let num = |s: &str, dim: u32| {
            s.parse::<i32>()
                .ok()
                .filter(|v| (0..dim as i32).contains(v))
                .ok_or_else(|| error("Managed window coordinate outside viewport"))
        };
        Ok(Some(UserInput::Tap(
            num(x, VIEW_WIDTH)?,
            num(y, VIEW_HEIGHT)?,
        )))
    }
    pub(super) fn finish(&mut self) -> Result<()> {
        if let Some(mut c) = self.child.take() {
            drop(c.stdin.take());
            let status = c.wait().map_err(|e| error(e.to_string()))?;
            if !status.success() {
                return Err(error(format!("Managed window failed: {status}")));
            }
        }
        Ok(())
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            drop(c.stdin.take());
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
