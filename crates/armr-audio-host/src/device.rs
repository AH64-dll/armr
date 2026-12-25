//! Real output through cpal: WASAPI shared mode on Windows, ALSA (which also
//! reaches PulseAudio and PipeWire through their ALSA plugins) on Linux.
//!
//! cpal streams are not `Send` on every platform, so the stream lives on a
//! dedicated thread for as long as the [`DeviceThread`] value exists.

use crate::engine::{DeviceInfo, Shared};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub struct DeviceThread {
    shared: Arc<Shared>,
    stop: Option<mpsc::Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl DeviceThread {
    pub fn start(make: fn(DeviceInfo) -> Arc<Shared>) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<Arc<Shared>, String>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let join = thread::Builder::new()
            .name("armr-audio-device".into())
            .spawn(move || match open_stream(make) {
                Ok((stream, shared)) => {
                    let _ = ready_tx.send(Ok(shared));
                    // Park until the owner drops us; the stream renders on
                    // the backend's own thread meanwhile.
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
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

impl Drop for DeviceThread {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn open_stream(make: fn(DeviceInfo) -> Arc<Shared>) -> Result<(cpal::Stream, Arc<Shared>), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default audio output device".to_string())?;
    let name = device.name().unwrap_or_else(|_| "default".into());
    let supported = device
        .default_output_config()
        .map_err(|e| format!("cannot query output format of '{name}': {e}"))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.config();
    let shared = make(DeviceInfo {
        name: name.clone(),
        sample_rate: config.sample_rate.0,
        channels: config.channels,
    });
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, &config, &shared),
        SampleFormat::F64 => build::<f64>(&device, &config, &shared),
        SampleFormat::I16 => build::<i16>(&device, &config, &shared),
        SampleFormat::U16 => build::<u16>(&device, &config, &shared),
        SampleFormat::I32 => build::<i32>(&device, &config, &shared),
        SampleFormat::U32 => build::<u32>(&device, &config, &shared),
        SampleFormat::I8 => build::<i8>(&device, &config, &shared),
        SampleFormat::U8 => build::<u8>(&device, &config, &shared),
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
    let render = shared.clone();
    let errors = shared.clone();
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                if scratch.len() < data.len() {
                    scratch.resize(data.len(), 0.0);
                }
                let buf = &mut scratch[..data.len()];
                render.render(buf);
                for (d, s) in data.iter_mut().zip(buf.iter()) {
                    *d = T::from_sample(*s);
                }
            },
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
