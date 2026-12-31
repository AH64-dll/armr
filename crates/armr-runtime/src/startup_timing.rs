//! Optional local milestones for investigating slow game startup. A completed
//! buffer swap may be a black frame; it is never a "game is playable" signal.
use std::io::Write;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

struct Startup {
    start: Instant,
    seen: AtomicU8,
}

static START: OnceLock<Option<Startup>> = OnceLock::new();

#[no_mangle]
pub extern "C" fn armr_startup_begin_v1() {
    START.get_or_init(|| {
        (std::env::var_os("ARMR_STARTUP_TIMING").as_deref() == Some(std::ffi::OsStr::new("1")))
            .then(|| Startup {
                start: Instant::now(),
                seen: AtomicU8::new(0),
            })
    });
}

#[no_mangle]
pub extern "C" fn armr_startup_mark_v1(stage: u32) {
    let Some(Some(trace)) = START.get() else {
        return;
    };
    let name = match stage {
        1 => "modules-loaded",
        2 => "guest-initializers-done",
        3 => "first-successful-surface-swap",
        _ => return,
    };
    let mask = 1_u8 << (stage - 1);
    if trace.seen.fetch_or(mask, Ordering::Relaxed) & mask == 0 {
        let us = trace.start.elapsed().as_micros();
        // Failure to write diagnostics must not affect guest execution.
        let _ = writeln!(
            std::io::stderr().lock(),
            "ARMR_STARTUP stage={name} elapsed_us={us}"
        );
    }
}
