//! Bounded AAudio data-callback scheduling, never on the device thread.
//! The sole native guest manager executes guest code outside all Rust locks.
use super::*;
#[repr(C)]
#[derive(Default, Copy, Clone)]
pub(super) struct Work {
    pub stream: u64,
    pub function: u64,
    pub user: u64,
    pub generation: u64,
    pub frames: u32,
    pub bytes: u32,
}
impl Session {
    pub(super) fn notify(&self) {
        let mut n = lock(&self.schedule);
        *n = n.wrapping_add(1);
        self.wakeup.notify_all();
    }
    pub(super) fn is_callback(&self, h: u64) -> bool {
        lock(&self.entries)
            .streams
            .get(&h)
            .is_some_and(|s| s.callback[0] != 0 || s.error[0] != 0)
    }
    pub(super) fn next_work(&self, last: u64) -> Option<Work> {
        loop {
            let seen = *lock(&self.schedule);
            if self.closed.load(Ordering::Acquire) {
                return None;
            }
            let mut active = false;
            let mut watch_errors = false;
            {
                let e = lock(&self.entries);
                // Prefer reporting a genuine endpoint failure once. The same
                // worker serializes data and error callbacks for each stream.
                let mut choice: Option<(u64, &Stream)> = None;
                for (&id, s) in &e.streams {
                    let mut c = lock(&s.control);
                    s.refresh(&mut c);
                    if c.state == CLOSED || c.inflight {
                        continue;
                    }
                    if s.error[0] != 0 && !c.error_sent {
                        if c.state == LOST || c.cb_failed {
                            c.inflight = true;
                            c.error_sent = true;
                            return Some(Work {
                                stream: id,
                                function: s.error[0],
                                user: s.error[1],
                                generation: c.generation,
                                frames: 0,
                                bytes: if c.state == LOST {
                                    (-DISCONNECTED) as u32
                                } else {
                                    (-INTERNAL) as u32
                                },
                            });
                        }
                        watch_errors = true;
                    }
                    if s.callback[0] == 0 || c.state != STARTED || c.cb_ended {
                        continue;
                    }
                    active = true;
                    if c.size.saturating_sub(s.engine.queued_frames(s.id)) < s.callback_frames {
                        continue;
                    }
                    if choice.is_none_or(|(p, _)| (id <= last, id) < (p <= last, p)) {
                        choice = Some((id, s));
                    }
                }
                if let Some((id, s)) = choice {
                    let mut c = lock(&s.control);
                    if c.state != STARTED || c.cb_ended || c.inflight {
                        continue;
                    }
                    c.inflight = true;
                    return Some(Work {
                        stream: id,
                        function: s.callback[0],
                        user: s.callback[1],
                        generation: c.generation,
                        frames: s.callback_frames as u32,
                        bytes: (s.callback_frames * s.layout.bytes_per_frame()) as u32,
                    });
                }
            }
            let n = lock(&self.schedule);
            if *n != seen {
                continue;
            }
            if active || watch_errors {
                drop(
                    self.wakeup
                        .wait_timeout(n, Duration::from_millis(if active { 2 } else { 40 }))
                        .unwrap_or_else(|e| e.into_inner()),
                );
            } else {
                drop(
                    self.wakeup
                        .wait_while(n, |v| *v == seen && !self.closed.load(Ordering::Acquire))
                        .unwrap_or_else(|e| e.into_inner()),
                );
            }
        }
    }
    pub(super) fn finish_work(&self, w: Work, outcome: i64, pcm: &[u8]) {
        let Some(s) = lock(&self.entries).streams.get(&w.stream).cloned() else {
            return;
        };
        let mut c = lock(&s.control);
        if !c.inflight {
            return;
        }
        c.inflight = false;
        s.returned.notify_all();
        if w.frames == 0 || c.state != STARTED || c.generation != w.generation {
            return;
        }
        let n = s.callback_frames;
        if outcome == 1 {
            // The final callback deliberately stops supplying more buffers.
            // Preserve queued audio but stop counting starvation before drain.
            s.engine.run_aaudio(s.id, true, false);
        }
        if !(0..=1).contains(&outcome)
            || pcm.len() != n * s.layout.bytes_per_frame()
            || !matches!(
                s.engine.write(s.id, pcm, Duration::ZERO),
                BlockingWrite::Accepted
            )
        {
            s.engine.set_playing(s.id, false);
            if s.engine.device_lost() {
                c.state = LOST;
            } else {
                c.state = STOPPED;
                c.cb_failed = true;
            }
            c.cb_ended = true;
        } else {
            // First successful callback primes the source ready to play.
            if outcome == 0 {
                s.engine.run_aaudio(s.id, true, true);
            }
            c.written = c.written.saturating_add(n as i64);
            // Android: STOP ends delivery; the application still requests
            // pause/stop explicitly. Do not discard this last filled buffer.
            c.cb_ended = outcome == 1;
        }
        drop(c);
        self.notify();
    }
}
