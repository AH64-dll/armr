//! SDL2 is already required by the Linux native game package. Keep it out of
//! the headless CLI dependency graph. All SDL calls happen on the main thread.
use std::{
    ffi::{c_char, c_int, c_void, CStr},
    ptr,
    time::{Duration, Instant},
};
#[repr(C)]
struct Rect {
    x: c_int,
    y: c_int,
    w: c_int,
    h: c_int,
}
#[repr(C)]
struct Button {
    kind: u32,
    time: u32,
    window: u32,
    which: u32,
    button: u8,
    state: u8,
    clicks: u8,
    pad: u8,
    x: i32,
    y: i32,
}
#[link(name = "SDL2")]
extern "C" {
    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_Quit();
    fn SDL_StartTextInput();
    fn SDL_StopTextInput();
    fn SDL_GetWindowID(window: *mut c_void) -> u32;
    fn SDL_GetWindowSize(window: *mut c_void, width: *mut c_int, height: *mut c_int);
    fn SDL_PushEvent(event: *mut c_void) -> c_int;
    fn SDL_GetError() -> *const c_char;
    fn SDL_CreateWindow(
        title: *const c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        f: u32,
    ) -> *mut c_void;
    fn SDL_DestroyWindow(w: *mut c_void);
    fn SDL_CreateRenderer(w: *mut c_void, idx: c_int, flags: u32) -> *mut c_void;
    fn SDL_DestroyRenderer(r: *mut c_void);
    fn SDL_GetRendererOutputSize(r: *mut c_void, w: *mut c_int, h: *mut c_int) -> c_int;
    fn SDL_CreateTexture(
        r: *mut c_void,
        format: u32,
        access: c_int,
        w: c_int,
        h: c_int,
    ) -> *mut c_void;
    fn SDL_UpdateTexture(
        t: *mut c_void,
        rect: *const Rect,
        pixels: *const c_void,
        pitch: c_int,
    ) -> c_int;
    fn SDL_RenderCopy(r: *mut c_void, t: *mut c_void, src: *const Rect, dst: *const Rect) -> c_int;
    fn SDL_DestroyTexture(t: *mut c_void);

    fn SDL_RenderClear(r: *mut c_void) -> c_int;
    fn SDL_RenderReadPixels(
        r: *mut c_void,
        p: *const Rect,
        format: u32,
        pixels: *mut c_void,
        pitch: c_int,
    ) -> c_int;
    fn SDL_RenderPresent(r: *mut c_void);
    fn SDL_WaitEventTimeout(event: *mut c_void, timeout: c_int) -> c_int;

}
fn error() -> String {
    unsafe {
        let p = SDL_GetError();
        if p.is_null() {
            "SDL2 error".into()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}
struct Sdl;
impl Drop for Sdl {
    fn drop(&mut self) {
        unsafe {
            SDL_StopTextInput();
            SDL_Quit()
        }
    }
}
struct Window(*mut c_void);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe { SDL_DestroyWindow(self.0) }
    }
}
struct Renderer(*mut c_void);
impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe { SDL_DestroyRenderer(self.0) }
    }
}
struct Texture(*mut c_void);
impl Drop for Texture {
    fn drop(&mut self) {
        unsafe {
            SDL_DestroyTexture(self.0);
        }
    }
}
pub fn show(
    pixels: &mut [u8],
    timeout: Option<Duration>,
    mut input: Option<&mut crate::interactive::Input>,
) -> Result<(), String> {
    // SDL_Event is a 56-byte union on supported x64; this aligned 64-byte
    // storage also accommodates its pointer-valued members. We read only type.
    if pixels.len() != 640 * 360 * 3 {
        return Err("invalid managed frame size".into());
    }
    let mut event = [0_u64; 8];
    let started = Instant::now();
    unsafe {
        if SDL_Init(0x20) != 0 {
            return Err(error());
        }
        let _sdl = Sdl;
        let p = SDL_CreateWindow(
            c"ARMR - Android View".as_ptr(),
            0x2fff0000,
            0x2fff0000,
            640,
            360,
            0x24,
        );
        if p.is_null() {
            return Err(error());
        }
        let w = Window(p);
        let wid = SDL_GetWindowID(w.0);
        if input.is_some() {
            SDL_StartTextInput();
        }
        let p = SDL_CreateRenderer(w.0, -1, 1);
        if p.is_null() {
            return Err(error());
        }
        let renderer = Renderer(p);
        let p = SDL_CreateTexture(renderer.0, 0x17101803, 0, 640, 360);
        if p.is_null() {
            return Err(error());
        }
        let texture = Texture(p);
        if SDL_UpdateTexture(texture.0, ptr::null(), pixels.as_ptr().cast(), 640 * 3) != 0 {
            return Err(error());
        }
        let mut first = true;
        let mut dirty = true;
        loop {
            if dirty {
                if SDL_RenderClear(renderer.0) != 0
                    || SDL_RenderCopy(renderer.0, texture.0, ptr::null(), ptr::null()) != 0
                {
                    return Err(error());
                }
                if first {
                    // Window starts at 640x360; capture that fixed rectangle on
                    // the first paint. Only use the sample result as a probe when
                    // a compositor changes the initial physical output size.
                    let mut width = 0;
                    let mut height = 0;
                    if SDL_GetRendererOutputSize(renderer.0, &mut width, &mut height) != 0 {
                        return Err(error());
                    }
                    if width == 640 && height == 360 {
                        let mut actual = vec![0u8; pixels.len()];
                        if SDL_RenderReadPixels(
                            renderer.0,
                            ptr::null(),
                            0x17101803,
                            actual.as_mut_ptr().cast(),
                            1920,
                        ) != 0
                        {
                            return Err(error());
                        }
                        if actual.as_slice() != &*pixels {
                            return Err("SDL framebuffer readback differed".into());
                        }
                        let fingerprint = if std::env::var_os("ARMR_VERIFY_FRAME_SIGNATURE")
                            .as_deref()
                            == Some(std::ffi::OsStr::new("1"))
                        {
                            let value = actual.iter().fold(2166136261u32, |h, &b| {
                                (h ^ u32::from(b)).wrapping_mul(16777619)
                            });
                            format!(" frame={value:08x}")
                        } else {
                            String::new()
                        };
                        let [r, g, b] = [pixels[0], pixels[1], pixels[2]];
                        eprintln!("ARMR_VIEW_PRESENT backend=sdl2-software rgb={r:02x}{g:02x}{b:02x} verified_pixel=yes verified_pixels=230400{fingerprint} center={:06x} back={:06x} leaf={:06x}",sample(&actual,320,180),sample(&actual,210,110),sample(&actual,40,30));
                    } else {
                        eprintln!("ARMR_VIEW_PRESENT backend=sdl2-software drawable={width}x{height} scaled=no_exact_readback");
                    }
                    let event = input.as_deref_mut().and_then(|i| i.replay.pop_front());
                    if let Some(crate::interactive::Event::Key(k)) = event {
                        let mut raw = [0u64; 8];
                        let bytes = raw.as_mut_ptr().cast::<u8>();
                        ptr::write_unaligned(
                            bytes.cast::<u32>(),
                            if k == 8 { 0x300 } else { 0x303 },
                        );
                        ptr::write_unaligned(bytes.add(8).cast::<u32>(), wid);
                        if k == 8 {
                            ptr::write_unaligned(bytes.add(20).cast::<i32>(), 8);
                        } else {
                            *bytes.add(12) = k;
                        }
                        if SDL_PushEvent(bytes.cast()) != 1 {
                            return Err("SDL rejected requested key rehearsal".into());
                        }
                    }
                    if let Some(crate::interactive::Event::Tap(lx, ly)) = event {
                        let (mut sw, mut sh) = (0, 0);
                        SDL_GetWindowSize(w.0, &mut sw, &mut sh);
                        for (kind, state) in [(0x401, 1), (0x402, 0)] {
                            let mut ev = [0u64; 8];
                            ptr::write(
                                ev.as_mut_ptr().cast::<Button>(),
                                Button {
                                    kind,
                                    time: 0,
                                    window: wid,
                                    which: 0,
                                    button: 1,
                                    state,
                                    clicks: 1,
                                    pad: 0,
                                    x: (lx as i64 * sw as i64 / 640) as i32,
                                    y: (ly as i64 * sh as i64 / 360) as i32,
                                },
                            );
                            if SDL_PushEvent(ev.as_mut_ptr().cast()) != 1 {
                                return Err("SDL rejected requested pointer rehearsal".into());
                            }
                        }
                    }
                    first = false;
                }
                SDL_RenderPresent(renderer.0);
                dirty = false;
            }
            let wait = match timeout {
                Some(d) => {
                    let left = d.saturating_sub(started.elapsed());
                    if left.is_zero() {
                        return Ok(());
                    }
                    left.as_millis().clamp(1, 1000) as i32
                }
                None => 1000,
            };
            if SDL_WaitEventTimeout(ptr::addr_of_mut!(event).cast(), wait) != 0 {
                match event[0] as u32 {
                    0x100 => return Ok(()),
                    0x200 => {
                        let bytes = event.as_ptr().cast::<u8>();
                        if ptr::read_unaligned(bytes.add(8).cast::<u32>()) == wid {
                            match *bytes.add(12) {
                                13 => {
                                    if let Some(i) = input.as_deref_mut() {
                                        i.cancel();
                                    }
                                }
                                14 => return Ok(()),
                                _ => {}
                            }
                        }
                        dirty = true;
                    }
                    k @ (0x300 | 0x303) => {
                        let bytes = event.as_ptr().cast::<u8>();
                        if ptr::read_unaligned(bytes.add(8).cast::<u32>()) != wid {
                            continue;
                        }
                        if let Some(i) = input.as_deref_mut() {
                            let chars = if k == 0x300 {
                                if ptr::read_unaligned(bytes.add(20).cast::<i32>()) != 8 {
                                    continue;
                                }
                                vec![8u8]
                            } else {
                                let buf = std::slice::from_raw_parts(bytes.add(12), 32);
                                let end = buf.iter().position(|c| *c == 0).unwrap_or(32);
                                if !buf[..end].iter().all(|c| (32..127).contains(c)) {
                                    continue;
                                }
                                buf[..end].to_vec()
                            };
                            for k in chars {
                                if !i.response(crate::interactive::Event::Key(k), pixels)? {
                                    return Ok(());
                                }
                            }
                            if SDL_UpdateTexture(
                                texture.0,
                                ptr::null(),
                                pixels.as_ptr().cast(),
                                640 * 3,
                            ) != 0
                            {
                                return Err(error());
                            }
                            first = true;
                            dirty = true;
                        }
                    }
                    0x401 | 0x402 => {
                        let b = &*event.as_ptr().cast::<Button>();
                        if b.window != wid || b.button != 1 {
                            continue;
                        }
                        if let Some(i) = input.as_deref_mut() {
                            let (mut sw, mut sh) = (0, 0);
                            SDL_GetWindowSize(w.0, &mut sw, &mut sh);
                            if let Some(point) = i.button(b.kind == 0x401, b.x, b.y, sw, sh) {
                                if !i.response(
                                    crate::interactive::Event::Tap(point.0, point.1),
                                    pixels,
                                )? {
                                    return Ok(());
                                }
                                if SDL_UpdateTexture(
                                    texture.0,
                                    ptr::null(),
                                    pixels.as_ptr().cast(),
                                    640 * 3,
                                ) != 0
                                {
                                    return Err(error());
                                }
                                first = true;
                                dirty = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn sample(b: &[u8], x: usize, y: usize) -> u32 {
    let i = (640 * y + x) * 3;
    u32::from_be_bytes([0, b[i], b[i + 1], b[i + 2]])
}
