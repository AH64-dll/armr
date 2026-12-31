//! Window-class background painting uses the same guest colour used for BMP
//! capture; this executable needs system Win32/GDI only, not EGL, ANGLE or SDL.
use std::{
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Class(*const u16, HINSTANCE);
impl Drop for Class {
    fn drop(&mut self) {
        unsafe {
            UnregisterClassW(self.0, self.1);
        }
    }
}
struct Win(HWND);
impl Drop for Win {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.0) != 0 {
                DestroyWindow(self.0);
            }
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    DefWindowProcW(hwnd, msg, w, l)
}
pub fn show(
    pixels: &mut [u8],
    timeout: Option<Duration>,
    mut input: Option<&mut crate::interactive::Input>,
) -> Result<(), String> {
    let name = wide("ArmrManagedSurfaceCO");
    let title = wide("ARMR - Android View");
    if pixels.len() != 640 * 360 * 3 {
        return Err("invalid managed frame size".into());
    }
    let mut dib = pixels.to_vec();
    for p in dib.chunks_exact_mut(3) {
        p.swap(0, 2);
    }
    fn rgb(pixels: &[u8], x: usize, y: usize) -> u32 {
        let i = (y * 640 + x) * 3;
        u32::from_le_bytes([pixels[i], pixels[i + 1], pixels[i + 2], 0])
    }
    let started = Instant::now();
    unsafe {
        let h = GetModuleHandleW(ptr::null());
        if h.is_null() {
            return Err("GetModuleHandle failed".into());
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = 640;
        info.bmiHeader.biHeight = -360;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 24;
        info.bmiHeader.biCompression = BI_RGB;
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: h,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&class) == 0 {
            return Err("RegisterClass failed".into());
        }
        let _class = Class(name.as_ptr(), h);
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 360,
        };
        if AdjustWindowRect(&mut frame, WS_OVERLAPPEDWINDOW, 0) == 0 {
            return Err("AdjustWindowRect failed".into());
        }
        let hwnd = CreateWindowExW(
            0,
            name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            frame.right - frame.left,
            frame.bottom - frame.top,
            ptr::null_mut(),
            ptr::null_mut(),
            h,
            ptr::null(),
        );
        if hwnd.is_null() {
            return Err("CreateWindow failed".into());
        }
        let window = Win(hwnd);
        let mut first = true;
        let mut dirty = true;
        loop {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                if matches!(msg.message, WM_PAINT | WM_SIZE | WM_SHOWWINDOW) {
                    dirty = true;
                }
                if msg.hwnd == hwnd {
                    if let Some(i) = input.as_deref_mut() {
                        if msg.message == WM_CHAR
                            && (msg.wParam == 8 || (32..127).contains(&msg.wParam))
                        {
                            if !i.response(
                                crate::interactive::Event::Key(msg.wParam as u8),
                                pixels,
                            )? {
                                return Ok(());
                            }
                            dib.copy_from_slice(pixels);
                            for p in dib.chunks_exact_mut(3) {
                                p.swap(0, 2);
                            }
                            first = true;
                            dirty = true;
                        }
                        if msg.message == WM_KILLFOCUS {
                            i.cancel();
                        }
                        if matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
                            let (x, y) =
                                (msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32);
                            let mut box_: RECT = std::mem::zeroed();
                            if GetClientRect(hwnd, &mut box_) == 0 {
                                return Err("GetClientRect failed".into());
                            }
                            if let Some(at) = i.button(
                                msg.message == WM_LBUTTONDOWN,
                                x,
                                y,
                                box_.right,
                                box_.bottom,
                            ) {
                                if !i
                                    .response(crate::interactive::Event::Tap(at.0, at.1), pixels)?
                                {
                                    return Ok(());
                                }
                                dib.copy_from_slice(pixels);
                                for p in dib.chunks_exact_mut(3) {
                                    p.swap(0, 2);
                                }
                                first = true;
                                dirty = true;
                            }
                        }
                    }
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if IsWindow(window.0) == 0 {
                return Ok(());
            }
            let mut rc: RECT = std::mem::zeroed();
            if GetClientRect(hwnd, &mut rc) == 0 {
                return Err("GetClientRect failed".into());
            }
            if dirty && rc.right > 10 && rc.bottom > 10 && IsIconic(hwnd) == 0 {
                dirty = false;
                let dc = GetDC(hwnd);
                if dc.is_null() {
                    return Err("GetDC failed".into());
                }
                let ok = StretchDIBits(
                    dc,
                    0,
                    0,
                    rc.right,
                    rc.bottom,
                    0,
                    0,
                    640,
                    360,
                    dib.as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                ) > 0;
                let size_exact = rc.right == 640 && rc.bottom == 360;
                let matched = !first
                    || !size_exact
                    || [(10, 10), (320, 180), (360, 205)]
                        .iter()
                        .all(|&(x, y)| GetPixel(dc, x, y) == rgb(pixels, x as usize, y as usize));
                ReleaseDC(hwnd, dc);
                if !ok {
                    return Err("StretchDIBits failed".into());
                }
                if first {
                    if !matched {
                        return Err("GDI readback differed".into());
                    }
                    eprintln!("ARMR_VIEW_PRESENT backend=win32-gdi pixels=230400 exact_size_sample_checked={size_exact}");
                    let event = input.as_deref_mut().and_then(|i| i.replay.pop_front());
                    if let Some(crate::interactive::Event::Key(k)) = event {
                        if PostMessageW(hwnd, WM_CHAR, usize::from(k), 0) == 0 {
                            return Err("Windows rejected key rehearsal".into());
                        }
                    }
                    if let Some(crate::interactive::Event::Tap(lx, ly)) = event {
                        let x = (lx as i64 * rc.right as i64 / 640) as u16;
                        let y = (ly as i64 * rc.bottom as i64 / 360) as u16;
                        let packed = ((u32::from(y) << 16) | u32::from(x)) as isize;
                        if PostMessageW(hwnd, WM_LBUTTONDOWN, 1, packed) == 0
                            || PostMessageW(hwnd, WM_LBUTTONUP, 0, packed) == 0
                        {
                            return Err("Windows rejected the pointer rehearsal".into());
                        }
                    }
                    first = false;
                }
            }
            if timeout.is_some_and(|d| started.elapsed() >= d) {
                if first {
                    return Err("No window frame presented".into());
                }
                return Ok(());
            }
            let ms = timeout.map_or(1000, |d| {
                d.saturating_sub(started.elapsed())
                    .as_millis()
                    .clamp(1, 1000) as u32
            });
            MsgWaitForMultipleObjectsEx(0, ptr::null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}
