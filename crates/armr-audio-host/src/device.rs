//! Real output through cpal: WASAPI shared mode on Windows, ALSA (which also
//! reaches PulseAudio and PipeWire through their ALSA plugins) on Linux.
//!
//! cpal streams are not `Send` on every platform, so the stream lives on a
//! dedicated thread for as long as the [`DeviceThread`] value exists.

use crate::engine::{DeviceInfo, Shared};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
#[cfg(not(target_os = "windows"))]
use std::sync::mpsc;
use std::sync::Arc;
#[cfg(not(target_os = "windows"))]
use std::thread::{self, JoinHandle};
#[cfg(not(target_os = "windows"))]
use std::time::Duration;

#[cfg(target_os = "windows")]
#[path = "device_windows.rs"]
mod windows;

pub struct DeviceThread {
    shared: Arc<Shared>,
    #[cfg(target_os = "windows")]
    id: Option<u64>,
    #[cfg(not(target_os = "windows"))]
    stop: Option<mpsc::Sender<()>>,
    #[cfg(not(target_os = "windows"))]
    join: Option<JoinHandle<()>>,
}

fn trace_open(stage: &str) {
    if cfg!(target_os = "windows")
        && std::env::var_os("ARMR_TRACE_AUDIO_OPEN").as_deref() == Some(std::ffi::OsStr::new("1"))
    {
        eprintln!("ARMR_AUDIO_OPEN stage={stage}");
    }
}

#[cfg(not(target_os = "windows"))]
impl DeviceThread {
    pub fn start(make: fn(DeviceInfo) -> Arc<Shared>) -> Result<Self, String> {
        trace_open("device-thread-start");
        let (ready_tx, ready_rx) = mpsc::channel::<Result<Arc<Shared>, String>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let join = thread::Builder::new()
            .name("armr-audio-device".into())
            .spawn(move || match open_stream(make) {
                Ok((stream, shared)) => {
                    trace_open("source-opened");
                    let _ = ready_tx.send(Ok(shared));
                    // Park until the owner drops us; the stream renders on
                    // the backend's own thread meanwhile.
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    trace_open("open-stream-failed");
                    let _ = ready_tx.send(Err(e));
                }
            })
            .map_err(|e| format!("cannot start audio device thread: {e}"))?;
        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(shared)) => Ok(Self {
                shared,
                stop: Some(stop_tx),
                join: Some(join),
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => Err("audio device did not start within 10 seconds".into()),
        }
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }
}

#[cfg(not(target_os = "windows"))]
impl Drop for DeviceThread {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Ask CPAL for the preferred default output rate without creating a stream.
#[cfg(not(target_os = "windows"))]
pub(crate) fn preferred_output_rate() -> Option<u32> {
    cpal::default_host()
        .default_output_device()?
        .default_output_config()
        .ok()
        .map(|c| c.sample_rate().0)
}

#[cfg(target_os = "windows")]
pub(crate) fn preferred_output_rate() -> Option<u32> {
    windows::preferred_output_rate()
}

fn open_stream(make: fn(DeviceInfo) -> Arc<Shared>) -> Result<(cpal::Stream, Arc<Shared>), String> {
    let host = cpal::default_host();
    trace_open("default-output-query");
    let device = host.default_output_device().ok_or_else(|| {
        trace_open("no-default-output");
        "no default audio output device".to_string()
    })?;
    trace_open("default-output-found");
    let name = device.name().unwrap_or_else(|_| "default".into());
    trace_open("default-format-query");
    let supported = device.default_output_config().map_err(|e| {
        trace_open("default-format-failed");
        format!("cannot query output format of '{name}': {e}")
    })?;
    trace_open("default-format-ready");
    let format = supported.sample_format();
    trace_open("cpal-open-attempt");
    // Default remains the OS's choice. A local user may explicitly ask for
    // a smaller buffer; a device may round, reject, or replace the request.
    // Always report the observed period through the AudioManager, never this
    // requested value. On a rejected configuration retry the system default.
    let defaults = supported.config();
    if let Some(raw) = std::env::var_os("ARMR_AUDIO_BUFFER_FRAMES") {
        let requested = raw.to_str().and_then(|v| v.parse::<u32>().ok());
        match requested.filter(|n| (64..=8192).contains(n)) {
            Some(n) if within_range(supported.buffer_size(), n) => {
                let mut fixed = defaults.clone();
                fixed.buffer_size = cpal::BufferSize::Fixed(n);
                match open_config(&device, &name, format, &fixed, make) {
                    Ok(result) => {
                        eprintln!("ARMR_AUDIO requested-buffer={n} backend=fixed");
                        return Ok(result);
                    }
                    Err(err) => {
                        eprintln!("ARMR_AUDIO requested-buffer={n} fallback=system reason={err}")
                    }
                }
            }
            Some(n) => eprintln!(
                "ARMR_AUDIO requested-buffer={n} fallback=system reason=outside-device-range"
            ),
            None => eprintln!("ARMR_AUDIO buffer=fallback-system reason=invalid-frame-count"),
        }
    }
    open_config(&device, &name, format, &defaults, make)
}
fn within_range(range: &cpal::SupportedBufferSize, n: u32) -> bool {
    match range {
        cpal::SupportedBufferSize::Range { min, max } => (*min..=*max).contains(&n),
        cpal::SupportedBufferSize::Unknown => true,
    }
}
fn open_config(
    device: &cpal::Device,
    name: &str,
    format: SampleFormat,
    config: &cpal::StreamConfig,
    make: fn(DeviceInfo) -> Arc<Shared>,
) -> Result<(cpal::Stream, Arc<Shared>), String> {
    let shared = make(DeviceInfo {
        name: name.to_owned(),
        sample_rate: config.sample_rate.0,
        channels: config.channels,
    });
    let stream = match format {
        // Render into the backend's period directly: the mixer already
        // produces f32. No extra allocation, conversion, or copy per period.
        SampleFormat::F32 => build_with(device, config, &shared, Shared::render),
        SampleFormat::F64 => build::<f64>(device, config, &shared),
        SampleFormat::I16 => build::<i16>(device, config, &shared),
        SampleFormat::U16 => build::<u16>(device, config, &shared),
        SampleFormat::I32 => build::<i32>(device, config, &shared),
        SampleFormat::U32 => build::<u32>(device, config, &shared),
        SampleFormat::I8 => build::<i8>(device, config, &shared),
        SampleFormat::U8 => build::<u8>(device, config, &shared),
        other => Err(format!("unsupported device sample format {other:?}")),
    }?;
    stream
        .play()
        .map_err(|e| format!("cannot start output on '{name}': {e}"))?;
    Ok((stream, shared))
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    shared: &Arc<Shared>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let mut scratch: Vec<f32> = Vec::new();
    build_with(device, config, shared, move |render, data: &mut [T]| {
        if scratch.len() < data.len() {
            scratch.resize(data.len(), 0.0);
        }
        let buf = &mut scratch[..data.len()];
        render.render(buf);
        for (d, s) in data.iter_mut().zip(buf.iter()) {
            *d = T::from_sample(*s);
        }
    })
}

fn build_with<T: SizedSample>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    shared: &Arc<Shared>,
    mut fill: impl FnMut(&Shared, &mut [T]) + Send + 'static,
) -> Result<cpal::Stream, String> {
    let render = shared.clone();
    let errors = shared.clone();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| fill(&render, data),
            move |err| {
                eprintln!("ARMR_AUDIO device error: {err}");
                if ends_stream(&err) {
                    errors.mark_device_lost();
                }
            },
            None,
        )
        .map_err(|e| format!("cannot open output stream: {e}"))
}

/// Whether rendering is over for good. cpal's WASAPI thread reports an error
/// and exits whatever its kind (for example when the Windows Audio service
/// restarts), so waiting writers would never be released. ALSA reports
/// recoverable underruns the same way and keeps running.
fn ends_stream(err: &cpal::StreamError) -> bool {
    cfg!(windows) || matches!(err, cpal::StreamError::DeviceNotAvailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backend_errors_end_the_stream_only_where_the_backend_stops() {
        let backend = cpal::StreamError::BackendSpecific {
            err: cpal::BackendSpecificError {
                description: "service stopped".into(),
            },
        };
        assert_eq!(ends_stream(&backend), cfg!(windows));
        assert!(ends_stream(&cpal::StreamError::DeviceNotAvailable));
    }
}
