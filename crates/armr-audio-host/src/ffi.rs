//! C ABI, declared in `include/armr_audio_host.h`.
//!
//! Every entry point catches panics so that no Rust unwind crosses into the
//! C++ runtime. Handles are opaque boxes; passing a handle after
//! `armr_audio_source_close` is a caller bug, as with `free`.

use crate::engine::{BlockingWrite, Engine};
use crate::format::{PcmLayout, SampleKind};
use crate::mixer::SourceId;
use std::ffi::{c_char, c_int};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

pub const ABI_VERSION: u32 = 1;

pub const KIND_SIGNED: u32 = 0;
pub const KIND_UNSIGNED: u32 = 1;
pub const KIND_FLOAT: u32 = 2;

pub const WRITE_ACCEPTED: c_int = 1;
pub const WRITE_TIMED_OUT: c_int = 0;
pub const WRITE_INVALID: c_int = -1;
pub const WRITE_NO_DEVICE: c_int = -2;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ArmrAudioFormat {
    /// `sizeof(ArmrAudioFormat)`; lets later ABI versions append fields.
    pub struct_size: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub container_bits: u32,
    pub valid_bits: u32,
    /// `ARMR_AUDIO_KIND_*`.
    pub kind: u32,
    pub big_endian: u32,
    /// Ring length hint in frames; 0 picks 80 ms.
    pub ring_frames_hint: u32,
}

pub struct ArmrAudioSource {
    engine: Arc<Engine>,
    id: SourceId,
}

// The last source releases the output device, including on guest teardown.
static ENGINE: Mutex<Weak<Engine>> = Mutex::new(Weak::new());

pub(crate) fn engine() -> Result<Arc<Engine>, String> {
    let mut slot = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(engine) = slot.upgrade() {
        if !engine.device_lost() {
            return Ok(engine);
        }
    }
    let engine = Arc::new(Engine::open_default_device()?);
    *slot = Arc::downgrade(&engine);
    Ok(engine)
}

fn write_error(err: *mut c_char, err_len: usize, message: &str) {
    if err.is_null() || err_len == 0 {
        return;
    }
    let bytes = message.as_bytes();
    let n = bytes.len().min(err_len - 1);
    // SAFETY: the caller promises `err` points to `err_len` writable bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), err.cast::<u8>(), n);
        *err.add(n) = 0;
    }
}

#[no_mangle]
pub extern "C" fn armr_audio_abi_version() -> u32 {
    ABI_VERSION
}

/// Opens one PCM source on the default output device, opening the device on
/// first use. Returns null (and a message in `err`) when there is no usable
/// device or the format is invalid.
///
/// # Safety
/// `format` must point to a readable `ArmrAudioFormat` whose `struct_size`
/// is at least the version-1 size. `err` is null or points to `err_len`
/// writable bytes.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_open(
    format: *const ArmrAudioFormat,
    err: *mut c_char,
    err_len: usize,
) -> *mut ArmrAudioSource {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if format.is_null() {
            return Err("format is null".to_string());
        }
        // SAFETY: checked non-null; caller guarantees readability.
        let f = unsafe { *format };
        if (f.struct_size as usize) < std::mem::size_of::<ArmrAudioFormat>() {
            return Err("ArmrAudioFormat.struct_size is too small".into());
        }
        let kind = match f.kind {
            KIND_SIGNED => SampleKind::Signed,
            KIND_UNSIGNED => SampleKind::Unsigned,
            KIND_FLOAT => SampleKind::Float,
            _ => return Err("unknown sample kind".into()),
        };
        let layout = PcmLayout::new(
            f.sample_rate,
            f.channels,
            f.container_bits,
            f.valid_bits,
            kind,
            f.big_endian != 0,
        )
        .map_err(|e| e.to_string())?;
        let engine = engine()?;
        let id = engine.open_source(layout, f.ring_frames_hint as usize);
        Ok(Box::into_raw(Box::new(ArmrAudioSource { engine, id })))
    }));
    match result {
        Ok(Ok(handle)) => handle,
        Ok(Err(message)) => {
            write_error(err, err_len, &message);
            std::ptr::null_mut()
        }
        Err(_) => {
            write_error(err, err_len, "internal error while opening audio");
            std::ptr::null_mut()
        }
    }
}

/// Copies a whole, frame-aligned buffer into the source, waiting up to
/// `timeout_ms` for room. Returns 1 when accepted, 0 on timeout (nothing was
/// copied; try again), -1 for an invalid handle/buffer, -2 when the device
/// is gone (fall back to silent playback).
///
/// # Safety
/// `source` is a live handle; `data` points to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_write(
    source: *mut ArmrAudioSource,
    data: *const u8,
    len: usize,
    timeout_ms: u32,
) -> c_int {
    if source.is_null() || data.is_null() {
        return WRITE_INVALID;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller contract above.
        let (src, bytes) = unsafe { (&*source, std::slice::from_raw_parts(data, len)) };
        match src
            .engine
            .write(src.id, bytes, Duration::from_millis(timeout_ms as u64))
        {
            BlockingWrite::Accepted => WRITE_ACCEPTED,
            BlockingWrite::TimedOut => WRITE_TIMED_OUT,
            BlockingWrite::Closed | BlockingWrite::Misaligned => WRITE_INVALID,
            BlockingWrite::DeviceLost => WRITE_NO_DEVICE,
        }
    }))
    .unwrap_or(WRITE_INVALID)
}

/// # Safety
/// `source` is null or a live handle.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_set_playing(
    source: *mut ArmrAudioSource,
    playing: c_int,
) {
    if source.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller contract.
        let src = unsafe { &*source };
        src.engine.set_playing(src.id, playing != 0);
    }));
}

/// Changes the effective gain of one player, including buffered frames.
/// Returns 1 on success or 0 for an invalid player, gain, or mute flag.
///
/// # Safety
/// `source` is null or a live handle.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_set_volume(
    source: *mut ArmrAudioSource,
    millibels: i32,
    muted: c_int,
) -> c_int {
    if source.is_null() || !matches!(muted, 0 | 1) {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees a live handle.
        let src = unsafe { &*source };
        c_int::from(src.engine.set_volume(src.id, millibels, muted != 0))
    }))
    .unwrap_or(0)
}

/// Atomically replace both linear output gains, including for queued samples.
///
/// # Safety
/// A non-null source must remain a live handle throughout the call.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_set_channel_gains(
    source: *mut ArmrAudioSource,
    left: f32,
    right: f32,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(src) = (unsafe { source.as_ref() }) else {
            return 0;
        };
        c_int::from(src.engine.set_channel_gains(src.id, left, right))
    }))
    .unwrap_or(0)
}

/// Set source stereo placement without modifying the buffered PCM.
/// # Safety
/// The source is live for the duration of this call. This additive v1
/// entry point does not alter the ABI of existing audio plugins.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_set_stereo_position(
    source: *mut ArmrAudioSource,
    enabled: c_int,
    position: i32,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(src) = (unsafe { source.as_ref() }) else {
            return 0;
        };
        if !matches!(enabled, 0 | 1) {
            return 0;
        }
        c_int::from(
            src.engine
                .set_stereo_position(src.id, enabled != 0, position),
        )
    }))
    .unwrap_or(0)
}

/// Reports terminal loss of this source's output device; zero otherwise.
///
/// # Safety
/// The caller must hold a live, non-concurrently-closed source.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_lost(source: *mut ArmrAudioSource) -> c_int {
    unsafe { source.as_ref() }.map_or(1, |s| i32::from(s.engine.device_lost()))
}

/// Drops all queued audio for the source.
///
/// # Safety
/// `source` is null or a live handle.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_clear(source: *mut ArmrAudioSource) {
    if source.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller contract.
        let src = unsafe { &*source };
        src.engine.clear(src.id);
    }));
}

/// Source frames consumed by the output callback; not a physical DAC timestamp.
///
/// # Safety
/// `source` is null or a live handle.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_played_frames(source: *mut ArmrAudioSource) -> u64 {
    if source.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller contract.
        let src = unsafe { &*source };
        src.engine.played_frames(src.id)
    }))
    .unwrap_or(0)
}

/// Closes the source and frees the handle. Wakes a writer blocked on it.
///
/// # Safety
/// `source` is null or a live handle that is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_source_close(source: *mut ArmrAudioSource) {
    if source.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller contract; ownership returns to Rust here.
        let src = unsafe { Box::from_raw(source) };
        src.engine.close_source(src.id);
    }));
}

/// Query the default output, without starting a playback stream. 0: native
/// output rate in Hz; 1: observed mixer callback period in output frames.
/// Return zero for an unknown selector, unavailable device, or unknown period.
#[no_mangle]
pub extern "C" fn armr_audio_output_property_v1(selector: u32) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if selector > 1 {
            return 0;
        }
        let active = ENGINE.lock().unwrap_or_else(|e| e.into_inner()).upgrade();
        if let Some(engine) = active.filter(|e| !e.device_lost()) {
            return if selector == 0 {
                engine.info().sample_rate
            } else {
                engine.observed_output_period()
            };
        }
        #[cfg(feature = "device")]
        if selector == 0 {
            return crate::device::preferred_output_rate().unwrap_or(0);
        }
        0
    }))
    .unwrap_or(0)
}

/// Writes "name|rate|channels" of the open device into `buf` (NUL-ended).
/// Returns 1 if a device is open, 0 otherwise.
///
/// # Safety
/// `buf` is null or points to `len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn armr_audio_device_info(buf: *mut c_char, len: usize) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let slot = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
        match slot.upgrade() {
            Some(engine) if !engine.device_lost() => {
                let i = engine.info();
                write_error(
                    buf,
                    len,
                    &format!("{}|{}|{}", i.name, i.sample_rate, i.channels),
                );
                1
            }
            _ => {
                write_error(buf, len, "");
                0
            }
        }
    }))
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_layout_is_stable() {
        assert_eq!(std::mem::size_of::<ArmrAudioFormat>(), 32);
    }

    #[test]
    fn invalid_format_is_reported_not_panicked() {
        let mut err = [0 as c_char; 128];
        let f = ArmrAudioFormat {
            struct_size: std::mem::size_of::<ArmrAudioFormat>() as u32,
            sample_rate: 44_100,
            channels: 2,
            container_bits: 12,
            valid_bits: 12,
            kind: KIND_SIGNED,
            big_endian: 0,
            ring_frames_hint: 0,
        };
        let h = unsafe { armr_audio_source_open(&f, err.as_mut_ptr(), err.len()) };
        assert!(h.is_null());
        let msg = unsafe { std::ffi::CStr::from_ptr(err.as_ptr()) };
        assert!(msg.to_str().unwrap().contains("container"));
    }

    #[test]
    fn volume_abi_preserves_gain_on_invalid_calls_and_mute_keeps_playing() {
        let engine = Arc::new(Engine::manual(48_000, 1));
        let layout = PcmLayout::new(48_000, 1, 16, 16, SampleKind::Signed, false).unwrap();
        let id = engine.open_source(layout, 0);
        let mut source = ArmrAudioSource {
            engine: engine.clone(),
            id,
        };
        let pcm: Vec<u8> = [16384i16; 3].iter().flat_map(|s| s.to_le_bytes()).collect();
        // SAFETY: the source and PCM remain alive for every ABI call below.
        unsafe {
            assert_eq!(
                armr_audio_source_write(&mut source, pcm.as_ptr(), pcm.len(), 0),
                1
            );
            armr_audio_source_set_playing(&mut source, 1);
            assert_eq!(armr_audio_source_set_volume(&mut source, -2000, 0), 1);
            for (level, mute) in [(0, -1), (0, 2), (-32_769, 0), (1, 0)] {
                assert_eq!(armr_audio_source_set_volume(&mut source, level, mute), 0);
            }
            assert!((engine.pump(1)[0] - 0.05).abs() < 1e-6);
            assert_eq!(armr_audio_source_set_volume(&mut source, -2000, 1), 1);
            assert_eq!(engine.pump(1), vec![0.0]);
            assert_eq!(armr_audio_source_set_volume(&mut source, 0, 0), 1);
            assert_eq!(engine.pump(1), vec![0.5]);
            assert_eq!(armr_audio_source_played_frames(&mut source), 3);
        }
    }

    #[test]
    fn null_handles_are_harmless() {
        unsafe {
            assert_eq!(
                armr_audio_source_write(std::ptr::null_mut(), [0u8].as_ptr(), 1, 0),
                WRITE_INVALID
            );
            assert_eq!(armr_audio_source_set_volume(std::ptr::null_mut(), 0, 0), 0);
            armr_audio_source_set_playing(std::ptr::null_mut(), 1);
            armr_audio_source_clear(std::ptr::null_mut());
            armr_audio_source_close(std::ptr::null_mut());
            assert_eq!(armr_audio_source_played_frames(std::ptr::null_mut()), 0);
        }
    }
}
