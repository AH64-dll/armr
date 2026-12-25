//! Host-independent state for a NativeActivity instance. This is not an
//! Android framework or a DEX interpreter. Guest callbacks are dispatched
//! by the session on its main thread at a safe point (never from input ISR).
#![forbid(unsafe_code)]

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Phase {
    New,
    Created,
    Started,
    Resumed,
    Paused,
    Stopped,
    Destroyed,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Event {
    Create,
    Start,
    Resume,
    Pause,
    Stop,
    Destroy,
    WindowCreated(u64),
    WindowResized(u64, u32, u32),
    WindowRedraw(u64),
    WindowDestroyed(u64),
    InputQueueCreated(u64),
    InputQueueDestroyed(u64),
    Focus(bool),
    LowMemory,
    ConfigurationChanged,
    ContentRectChanged([i32; 4]),
    SaveInstanceState,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LifecycleError {
    WrongThread,
    WrongPhase,
    LiveResource,
    UnexpectedResource,
    InvalidGeometry,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Activity {
    main_thread: u64,
    phase: Phase,
    window: Option<u64>,
    queue: Option<u64>,
    size: Option<(u32, u32)>,
    focused: bool,
}
impl Activity {
    pub fn new(main_thread: u64) -> Self {
        Self {
            main_thread,
            phase: Phase::New,
            window: None,
            queue: None,
            size: None,
            focused: false,
        }
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn window(&self) -> Option<u64> {
        self.window
    }
    pub fn queue(&self) -> Option<u64> {
        self.queue
    }
    pub fn focused(&self) -> bool {
        self.focused
    }
    pub fn window_size(&self) -> Option<(u32, u32)> {
        self.size
    }
    /// ARMR sends ordinary pointer events only to the resumed focused scene.
    /// Flush/cancel active pointers separately on focus loss or queue removal.
    pub fn accepts_pointer_input(&self) -> bool {
        self.focused
            && self.window.is_some()
            && self.queue.is_some()
            && self.phase == Phase::Resumed
    }

    /// Validate an incoming lifecycle event transactionally. A rejected event
    /// changes no state. If the actual callback faults, the session must stop;
    /// a state change is not evidence that guest code executed.
    pub fn transition(&mut self, from_thread: u64, event: Event) -> Result<(), LifecycleError> {
        use Event::*;
        use LifecycleError::*;
        if from_thread != self.main_thread {
            return Err(WrongThread);
        }
        match (self.phase, event) {
            (Phase::New, Create) => self.phase = Phase::Created,
            (Phase::Created | Phase::Stopped, Start) => self.phase = Phase::Started,
            (Phase::Started | Phase::Paused, Resume) => self.phase = Phase::Resumed,
            (Phase::Resumed, Pause) => self.phase = Phase::Paused,
            (Phase::Started | Phase::Paused, Stop) => self.phase = Phase::Stopped,
            (Phase::Created | Phase::Stopped, Destroy) => {
                if self.window.is_some() || self.queue.is_some() {
                    return Err(LiveResource);
                }
                self.focused = false;
                self.phase = Phase::Destroyed;
            }
            (Phase::New | Phase::Destroyed, _) => return Err(WrongPhase),
            (_, WindowCreated(id)) if id != 0 && self.window.is_none() => {
                self.window = Some(id);
                self.size = None;
            }
            (_, WindowResized(id, w, h)) if self.window == Some(id) => {
                if w == 0 || h == 0 {
                    return Err(InvalidGeometry);
                }
                self.size = Some((w, h));
            }
            (_, WindowRedraw(id)) if self.window == Some(id) => {}
            (_, WindowDestroyed(id)) if self.window == Some(id) => {
                self.window = None;
                self.size = None;
                self.focused = false;
            }
            (_, InputQueueCreated(id)) if id != 0 && self.queue.is_none() => self.queue = Some(id),
            (_, InputQueueDestroyed(id)) if self.queue == Some(id) => self.queue = None,
            (
                _,
                WindowCreated(_)
                | WindowRedraw(_)
                | WindowResized(..)
                | WindowDestroyed(_)
                | InputQueueCreated(_)
                | InputQueueDestroyed(_),
            ) => return Err(UnexpectedResource),
            (_, Focus(v)) => self.focused = v,
            (_, ContentRectChanged([left, top, right, bottom])) => {
                if right < left || bottom < top {
                    return Err(InvalidGeometry);
                }
            }
            (_, LowMemory | ConfigurationChanged | SaveInstanceState) => {}
            _ => return Err(WrongPhase),
        }
        Ok(())
    }
}

pub mod native;
