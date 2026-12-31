//! Optional, separately launched presenter. Accepts only a fixed-size RGB frame or six-digit diagnostic color
//! derived by the managed runner, never guest-chosen paths, commands or titles.
use std::{process::ExitCode, time::Duration};
mod interactive;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let Some(v) = args.first() else {
        return Err("Usage: armr-viewer RRGGBB".into());
    };
    use std::io::Read;
    let mut interactive = if v == "--interactive-rgb24" {
        Some(interactive::Input::new(&args[1..])?)
    } else {
        None
    };
    if interactive.is_none() && args.len() != 1 {
        return Err("Unexpected extra presenter arguments".into());
    }
    let mut pixels = if interactive.is_some() {
        let mut raw = vec![0; 640 * 360 * 3];
        std::io::stdin()
            .lock()
            .read_exact(&mut raw)
            .map_err(|e| format!("Expected initial managed frame: {e}"))?;
        raw
    } else if v == "--surface-rgb24" {
        const LEN: usize = 640 * 360 * 3;
        let mut raw = Vec::with_capacity(LEN);
        std::io::stdin()
            .lock()
            .take((LEN + 1) as u64)
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
        if raw.len() != LEN {
            return Err("Expected one complete 640x360 RGB24 frame".into());
        }
        raw
    } else {
        let raw = v.to_str().ok_or("RGB must be ASCII")?;
        if raw.len() != 6 || !raw.as_bytes().iter().all(u8::is_ascii_hexdigit) {
            return Err("Expected --surface-rgb24 or six hex digits".into());
        }
        let [_, r, g, b] = u32::from_str_radix(raw, 16)
            .map_err(|_| "Invalid RGB")?
            .to_be_bytes();
        [r, g, b].repeat(640 * 360)
    };
    let timeout = match std::env::var_os("ARMR_VIEW_CLOSE_MS") {
        None => None,
        Some(x) => Some(Duration::from_millis(
            x.to_str()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|v| (50..=60000).contains(v))
                .ok_or("ARMR_VIEW_CLOSE_MS must be 50..60000")?,
        )),
    };
    #[cfg(target_os = "linux")]
    return linux::show(&mut pixels, timeout, interactive.as_mut());
    #[cfg(windows)]
    return win::show(&mut pixels, timeout, interactive.as_mut());
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (pixels, timeout);
        Err("Presentation supports Linux or Windows only".into())
    }
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
