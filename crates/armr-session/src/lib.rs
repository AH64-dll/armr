//! Portable session-state contract. Guest backend integration is a later parity gate.
#![forbid(unsafe_code)]
#[cfg(feature = "native-fixture")]
pub mod native_fixture;
use armr_types::{ArmrError, ErrorKind, Result};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Created,
    Starting,
    Running,
    Paused,
    Stopping,
    Stopped,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Start,
    Ready,
    Pause,
    Resume,
    Stop,
    Stopped,
    Fail,
}
#[derive(Debug, Clone)]
pub struct StopToken(Arc<AtomicBool>);
impl StopToken {
    pub fn stop_requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub fn request_stop(&self) {
        self.0.store(true, Ordering::Release);
    }
}
#[derive(Debug)]
pub struct Session {
    state: State,
    stop: StopToken,
}
impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}
impl Session {
    pub fn new() -> Self {
        Self {
            state: State::Created,
            stop: StopToken(Arc::new(AtomicBool::new(false))),
        }
    }
    pub const fn state(&self) -> State {
        self.state
    }
    pub fn stop_token(&self) -> StopToken {
        self.stop.clone()
    }
    pub fn transition(&mut self, event: Event) -> Result<State> {
        use Event::*;
        use State as S;
        let next = match (self.state, event) {
            (S::Created, Start) if !self.stop.stop_requested() => S::Starting,
            (S::Starting, Ready) if !self.stop.stop_requested() => S::Running,
            (S::Running, Pause) => S::Paused,
            (S::Paused, Resume) if !self.stop.stop_requested() => S::Running,
            (S::Created | S::Starting | S::Running | S::Paused, Stop) => S::Stopping,
            (S::Stopping, Stop) => S::Stopping,
            (S::Stopping, Stopped) => S::Stopped,
            (S::Created | S::Starting | S::Running | S::Paused | S::Stopping, Fail) => S::Failed,
            (S::Stopped, Stop | Stopped) => S::Stopped,
            _ => {
                return Err(ArmrError::new(
                    ErrorKind::Protocol,
                    format!("invalid {:?}/{event:?} transition", self.state),
                ))
            }
        };
        if matches!(next, S::Stopping | S::Stopped | S::Failed) {
            self.stop.request_stop();
        }
        self.state = next;
        Ok(next)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lifecycle() {
        let mut s = Session::new();
        let t = s.stop_token();
        for e in [
            Event::Start,
            Event::Ready,
            Event::Pause,
            Event::Resume,
            Event::Stop,
            Event::Stopped,
        ] {
            s.transition(e).unwrap();
        }
        assert_eq!(s.state(), State::Stopped);
        assert!(t.stop_requested());
        assert!(s.transition(Event::Start).is_err());
    }
    #[test]
    fn cancellation_race() {
        let mut cancelled = Session::new();
        cancelled.stop_token().request_stop();
        assert!(cancelled.transition(Event::Start).is_err());
        let mut s = Session::new();
        s.transition(Event::Start).unwrap();
        s.stop_token().request_stop();
        assert!(s.transition(Event::Ready).is_err());
        s.transition(Event::Stop).unwrap();
        s.transition(Event::Stopped).unwrap();
    }
}
