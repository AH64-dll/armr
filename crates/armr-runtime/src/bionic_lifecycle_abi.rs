//! Synchronous native callbacks borrowed only during a Rust lifecycle call.
use super::*;
type Operation = unsafe extern "C" fn(*mut c_void, *mut c_char, usize) -> c_int;
type Stage = unsafe extern "C" fn(*mut c_void, u32, *mut c_char, usize) -> c_int;
fn native_error(bytes: &[c_char], fallback: &str) -> String {
    let raw = bytes
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| b as u8)
        .collect::<Vec<_>>();
    if raw.is_empty() {
        fallback.to_owned()
    } else {
        String::from_utf8_lossy(&raw).into_owned()
    }
}
fn invoke(ctx: *mut c_void, op: Operation) -> crate::Outcome {
    let mut message = [0; 1024];
    if unsafe { op(ctx, message.as_mut_ptr(), message.len()) } != 0 {
        Ok(())
    } else {
        Err(native_error(&message, "native Bionic operation failed"))
    }
}
#[no_mangle]
unsafe extern "C" fn armr_rt_bionic_initialize_v1(
    r: *const Runtime,
    ctx: *mut c_void,
    op: Option<Operation>,
    error: *mut c_char,
    cap: usize,
) -> c_int {
    unsafe {
        guarded(error, cap, || {
            let r = r.as_ref().ok_or("native Bionic runtime unavailable")?;
            let op = op.ok_or("native initialization operation unavailable")?;
            if ctx.is_null() {
                return Err("native operation context unavailable".into());
            }
            r.bionic_lifecycle.initialize(|| invoke(ctx, op))
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_rt_bionic_live_v1(
    r: *const Runtime,
    ctx: *mut c_void,
    op: Option<Operation>,
    error: *mut c_char,
    cap: usize,
) -> c_int {
    unsafe {
        guarded(error, cap, || {
            let r = r.as_ref().ok_or("native Bionic runtime unavailable")?;
            let op = op.ok_or("native live operation unavailable")?;
            if ctx.is_null() {
                return Err("native operation context unavailable".into());
            }
            r.bionic_lifecycle.live(|| invoke(ctx, op))
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_rt_bionic_shutdown_v1(
    r: *const Runtime,
    ctx: *mut c_void,
    op: Option<Stage>,
    error: *mut c_char,
    cap: usize,
) -> c_int {
    unsafe {
        guarded(error, cap, || {
            let r = r.as_ref().ok_or("native Bionic runtime unavailable")?;
            let op = op.ok_or("native shutdown stages unavailable")?;
            if ctx.is_null() {
                return Err("native operation context unavailable".into());
            }
            r.bionic_lifecycle.shutdown(r, |stage| {
                let mut message = [0; 1024];
                if op(ctx, stage, message.as_mut_ptr(), message.len()) != 0 {
                    Ok(())
                } else {
                    Err(native_error(
                        &message,
                        "native Bionic shutdown stage failed",
                    ))
                }
            })
        })
    }
}
