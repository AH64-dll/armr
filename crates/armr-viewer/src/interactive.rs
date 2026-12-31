//! Only bounded user click coordinates cross the presenter pipe. All app code
//! and live Java object state remain in the parent process.
use std::io::{Read, Write};
#[derive(Clone, Copy)]
pub enum Event {
    Tap(i32, i32),
    Key(u8),
}
pub struct Input {
    pub replay: std::collections::VecDeque<Event>,
    down: Option<(i32, i32)>,
}
impl Input {
    pub fn new(args: &[std::ffi::OsString]) -> Result<Self, String> {
        if args.len() > 128 {
            return Err("At most 128 local rehearsal events".into());
        }
        let mut replay = std::collections::VecDeque::new();
        for a in args {
            if let Some(s) = a.to_str().and_then(|s| s.strip_prefix('k')) {
                let k = s.parse::<u8>().map_err(|_| "Invalid widget key")?;
                if k != 8 && !(32..127).contains(&k) {
                    return Err("Invalid widget key".into());
                }
                replay.push_back(Event::Key(k));
                continue;
            }
            let (x, y) = a
                .to_str()
                .and_then(|s| s.split_once(','))
                .ok_or("Bad replay coordinates")?;
            let x = x.parse::<i32>().map_err(|_| "Bad tap X")?;
            let y = y.parse::<i32>().map_err(|_| "Bad tap Y")?;
            if !(0..640).contains(&x) || !(0..360).contains(&y) {
                return Err("Replay tap outside viewport".into());
            }
            replay.push_back(Event::Tap(x, y));
        }
        Ok(Self { replay, down: None })
    }
    pub fn cancel(&mut self) {
        self.down = None;
    }
    pub fn button(&mut self, pressed: bool, x: i32, y: i32, w: i32, h: i32) -> Option<(i32, i32)> {
        if w <= 0 || h <= 0 || x < 0 || y < 0 || x >= w || y >= h {
            self.cancel();
            return None;
        }
        let at = (
            (i64::from(x) * 640 / i64::from(w)) as i32,
            (i64::from(y) * 360 / i64::from(h)) as i32,
        );
        if pressed {
            self.down = Some(at);
            return None;
        }
        self.down
            .take()
            .filter(|&(a, b)| a.abs_diff(at.0) <= 5 && b.abs_diff(at.1) <= 5)
            .map(|_| at)
    }
    pub fn response(&self, event: Event, pixels: &mut [u8]) -> Result<bool, String> {
        let mut stdout = std::io::stdout().lock();
        match event {
            Event::Tap(x, y) => writeln!(stdout, "tap {x} {y}"),
            Event::Key(k) => writeln!(stdout, "key {k}"),
        }
        .and_then(|_| stdout.flush())
        .map_err(|e| e.to_string())?;
        let mut stdin = std::io::stdin().lock();
        if stdin.read(&mut pixels[..1]).map_err(|e| e.to_string())? == 0 {
            return Ok(false);
        }
        stdin
            .read_exact(&mut pixels[1..])
            .map_err(|e| format!("Truncated next managed frame: {e}"))?;
        Ok(true)
    }
}
