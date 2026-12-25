//! Opt-in *native* host for the explicitly owned/staged EGL fixture only.
//! X11/XWayland uses a true EGL window; Windows retains the known GDI fallback.
//! No input hook or desktop capture: only this process's focused client window.
use armr_android::{native::Delivery, Event, Phase};
use armr_gfx::{session::Target, Blit};
#[cfg(not(windows))]
use armr_gfx::{Extent, GfxError, PresentPath};
use armr_input::{KeyAction, PointerAction, Viewport};
use armr_native_activity::{
    owned_stage::{self, Variant},
    Driver,
};
use armr_native_gles::NativeGles;
use std::{
    ffi::c_void,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    ptr::NonNull,
    time::{Duration, Instant},
};
const WIN: u64 = 0x57494e01;
const W: i32 = 640;
const H: i32 = 400;
#[repr(C)]
#[derive(Default)]
struct Handles {
    abi: u32,
    kind: u32,
    display: usize,
    render: usize,
    visible: usize,
    visual: u32,
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Input {
    kind: u32,
    x: i32,
    y: i32,
}
extern "C" {
    fn armr_win_open(w: u32, h: u32, out: *mut Handles) -> *mut c_void;
    fn armr_win_poll(ptr: *mut c_void, timeout: u32, out: *mut Input) -> i32;
    fn armr_win_close(ptr: *mut c_void);
}
struct Window {
    handle: NonNull<c_void>,
    native: Handles,
}
impl Window {
    fn open() -> Result<Self, String> {
        let mut raw = Handles::default();
        // SAFETY: local writable out-struct, no external handles or threads involved.
        let ptr=NonNull::new(unsafe{armr_win_open(W as u32,H as u32,&mut raw)}).ok_or_else(||"could not create native window with a usable display; an X11/XWayland session (Linux) or Windows desktop is required".to_owned())?;
        let value = Self {
            handle: ptr,
            native: raw,
        };
        if value.native.abi != 1 || value.native.visible == 0 {
            return Err("native window ABI mismatch".into());
        }
        Ok(value)
    }
    fn target(&self) -> Result<Target, String> {
        let d = NonZeroUsize::new(self.native.display).ok_or("missing native display")?;
        let w = NonZeroUsize::new(self.native.render).ok_or("missing native window")?;
        match self.native.kind {
            #[cfg(target_os = "linux")]
            1 if self.native.visual != 0 => Ok(Target::X11Window {
                display: d,
                window: w,
                visual_id: self.native.visual,
            }),
            #[cfg(windows)]
            3 => Ok(Target::D3d11Window {
                device_context: d,
                window: w,
            }),
            _ => Err("unsupported actual host-window target".into()),
        }
    }
    fn poll(&self, timeout: u32) -> Result<Option<Input>, String> {
        let mut ev = Input::default();
        // SAFETY: handle is live and the window is owned by the current thread.
        match unsafe { armr_win_poll(self.handle.as_ptr(), timeout, &mut ev) } {
            0 => Ok(None),
            1 => Ok(Some(ev)),
            _ => Err("native event pump failed".into()),
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: live handle owned exactly once on creator thread.
        unsafe { armr_win_close(self.handle.as_ptr()) }
    }
}
#[cfg(not(windows))]
struct NoBlit;
#[cfg(not(windows))]
impl Blit for NoBlit {
    fn bottom_up_bgra(&mut self, _: Extent, _: &[u8]) -> Result<(), GfxError> {
        Err(GfxError::Blit)
    }
}
type GResult<T> = Result<T, String>;
fn check<T, E: std::fmt::Debug>(v: Result<T, E>) -> GResult<T> {
    v.map_err(|e| format!("{e:?}"))
}
fn event_loop<B: Blit>(
    win: &Window,
    backend: NativeGles<B>,
    elf: &[u8],
    entry: &[u8],
    limit: Option<Duration>,
) -> GResult<()> {
    let mut d = check(Driver::load(elf, entry, backend))?;
    let mut a = check(d.create(None))?;
    let q = d.queue();
    let mut mapped = false;
    let mut wants_focus = false;
    let mut finished_by_guest = false;
    let mut size = (W, H);
    let t = Instant::now();
    let loop_result = (|| -> GResult<()> {
        for e in [
            Event::Start,
            Event::WindowCreated(WIN),
            Event::InputQueueCreated(q),
        ] {
            if check(d.drain_finish_request(&mut a))? {
                finished_by_guest = true;
                return Ok(());
            }
            check(d.event(&mut a, e))?;
        }
        loop {
            if limit.is_some_and(|x| t.elapsed() >= x) {
                return Err("owned window smoke deadline reached; cancelled without executing further guest code".into());
            }
            if check(d.drain_finish_request(&mut a))? {
                finished_by_guest = true;
                break;
            }
            let Some(ev) = win.poll(50)? else {
                continue;
            };
            match ev.kind {
                13 => return Err("owned window was destroyed outside orderly close".into()),
                1 | 8 => break, // Close/Escape
                2 if (2..=4096).contains(&ev.x) && (2..=4096).contains(&ev.y) => {
                    size = (ev.x, ev.y);
                    check(d.event(
                        &mut a,
                        Event::WindowResized(WIN, size.0 as u32, size.1 as u32),
                    ))?;
                }
                3 if mapped => {
                    check(d.event(&mut a, Event::WindowRedraw(WIN)))?;
                }
                4 => {
                    wants_focus = ev.x != 0;
                    let focused = mapped && wants_focus;
                    if a.resources().2 != focused {
                        check(d.event(&mut a, Event::Focus(focused)))?;
                    }
                }
                11 | 12 if a.accepts_pointer_input() => {
                    let code = u32::try_from(ev.x).map_err(|_| "bad native key code")?;
                    let act = if ev.kind == 11 {
                        KeyAction::Down(code)
                    } else {
                        KeyAction::Up(code)
                    };
                    check(d.key(
                        &a,
                        act,
                        u64::try_from(t.elapsed().as_nanos()).unwrap_or(u64::MAX),
                    ))?;
                    check(d.pump(&a))?;
                }
                5 | 6 | 7 | 10 if a.accepts_pointer_input() => {
                    let act = match ev.kind {
                        5 => PointerAction::Down,
                        6 => PointerAction::Up,
                        7 => PointerAction::Move,
                        _ => PointerAction::Cancel,
                    };
                    check(d.pointer(
                        &a,
                        act,
                        (ev.x, ev.y),
                        check(Viewport::new(size.0, size.1))?,
                        u64::try_from(t.elapsed().as_nanos()).unwrap_or(u64::MAX),
                    ))?;
                    check(d.pump(&a))?;
                }
                9 => {
                    let next = ev.x != 0;
                    if next != mapped {
                        if next {
                            check(d.event(&mut a, Event::Resume))?;
                            if check(d.drain_finish_request(&mut a))? {
                                finished_by_guest = true;
                                break;
                            }
                            if wants_focus && !a.resources().2 {
                                check(d.event(&mut a, Event::Focus(true)))?;
                            }
                        } else {
                            if a.resources().2 {
                                check(d.event(&mut a, Event::Focus(false)))?;
                                if check(d.drain_finish_request(&mut a))? {
                                    finished_by_guest = true;
                                    break;
                                }
                            }
                            check(d.event(&mut a, Event::Pause))?;
                        }
                        mapped = next;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    })();
    // Native/guest failure and the hard deadline cancel without running any
    // further guest callbacks or process hooks. Only a healthy title-bar/Escape
    // close may dispatch orderly teardown while the window/DC are still live.
    if let Err(err) = loop_result {
        d.shutdown(&mut a);
        return Err(err);
    }
    let close = (|| -> GResult<()> {
        if finished_by_guest {
            return Ok(());
        }
        if a.resources().2 {
            check(d.event(&mut a, Event::Focus(false)))?;
        }
        if a.phase() == Phase::Resumed {
            check(d.event(&mut a, Event::Pause))?;
        }
        check(d.event(&mut a, Event::InputQueueDestroyed(q)))?;
        check(d.event(&mut a, Event::WindowDestroyed(WIN)))?;
        check(d.event(&mut a, Event::Stop))?;
        let delivered = check(d.event(&mut a, Event::Destroy))?;
        if delivered != Delivery::Called {
            return Err("original guest didn't run onDestroy".into());
        }
        Ok(())
    })();
    let swaps = d.media().swaps();
    let handled = d.handled();
    if let Err(err) = close {
        d.shutdown(&mut a);
        return Err(err);
    }
    let hooks = check(d.finish_process())?;
    if swaps == 0 && !finished_by_guest {
        return Err("no guest frame presented before close".into());
    }
    println!("owned_native_window session_closed=true swaps={swaps} guest_motion_handled={handled} process_finalizers={} jni_unload={}; visual correctness and physical GPU must be verified on this host.",hooks.finalizers,hooks.jni_on_unload);
    Ok(())
}
fn run(path: &Path, limit: Option<Duration>) -> GResult<()> {
    let (elf, entry) = check(owned_stage::read(path, Variant::Egl))?;
    let win = Window::open()?;
    let target = win.target()?;
    #[cfg(windows)]
    let (mode, blit) = (
        armr_gfx::default_windows_path(),
        Some(unsafe {
            // SAFETY: owned visible HWND outlives backend, which is dropped by event_loop.
            armr_gfx::win32::WindowBlit::borrow(
                NonNull::new(win.native.visible as *mut c_void).ok_or("missing visible HWND")?,
            )
        }),
    );
    #[cfg(not(windows))]
    let (mode, blit) = (PresentPath::Direct, None::<NoBlit>);
    // SAFETY: linked C tables and native window/display live throughout event_loop;
    // all work and teardown is confined to this same OS owner thread.
    let media = check(unsafe { NativeGles::open(target, WIN, mode, blit) })?;
    event_loop(&win, media, &elf, entry.as_bytes(), limit)
}
fn args() -> GResult<(PathBuf, Option<Duration>)> {
    let mut a = std::env::args_os().skip(1);
    let path = PathBuf::from(
        a.next()
            .ok_or("expected private owned fixture stage directory")?,
    );
    let limit = match a.next() {
        None => None,
        Some(s) if s == "--timeout-seconds" => {
            let n = a
                .next()
                .and_then(|n| n.to_str()?.parse::<u64>().ok())
                .filter(|n| (1..=3600).contains(n))
                .ok_or("timeout must be 1..3600 seconds")?;
            Some(Duration::from_secs(n))
        }
        _ => return Err("unexpected argument".into()),
    };
    if a.next().is_some() {
        return Err("unexpected trailing argument".into());
    }
    Ok((path, limit))
}
fn main() {
    if let Err(e) = args().and_then(|(p, t)| run(&p, t)) {
        eprintln!("ARMR owned native window: {e}");
        std::process::exit(1);
    }
}
