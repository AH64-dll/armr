//! Plays a two-second stereo test tone (440 Hz left, 660 Hz right) at
//! 44.1 kHz through the default output device, using the same code path the
//! runtime uses for OpenSL players.
//!
//! ```sh
//! cargo run --release -p armr-audio-host --example tone
//! ```

use armr_audio_host::{BlockingWrite, Engine, PcmLayout, SampleKind};
use std::time::{Duration, Instant};

fn main() {
    let engine = match Engine::open_default_device() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("no audio output: {e}");
            std::process::exit(2);
        }
    };
    let info = engine.info().clone();
    println!(
        "device: {} ({} Hz, {} channels)",
        info.name, info.sample_rate, info.channels
    );
    let rate = 44_100u32;
    let layout = PcmLayout::new(rate, 2, 16, 16, SampleKind::Signed, false).unwrap();
    let id = engine.open_source(layout, 0);
    engine.set_playing(id, true);

    // 10 ms buffers, like a typical OpenSL game.
    let frames_per_buffer = (rate / 100) as usize;
    let total_frames = rate as usize * 2;
    let started = Instant::now();
    let mut n = 0usize;
    while n < total_frames {
        let mut buf = Vec::with_capacity(frames_per_buffer * 4);
        for i in 0..frames_per_buffer {
            let t = (n + i) as f32 / rate as f32;
            let fade = ((total_frames - (n + i)) as f32 / 2000.0).min(1.0);
            let l = (t * 440.0 * std::f32::consts::TAU).sin() * 0.2 * fade;
            let r = (t * 660.0 * std::f32::consts::TAU).sin() * 0.2 * fade;
            buf.extend_from_slice(&((l * 32767.0) as i16).to_le_bytes());
            buf.extend_from_slice(&((r * 32767.0) as i16).to_le_bytes());
        }
        loop {
            match engine.write(id, &buf, Duration::from_millis(200)) {
                BlockingWrite::Accepted => break,
                BlockingWrite::TimedOut => continue,
                other => {
                    eprintln!("write failed: {other:?}");
                    std::process::exit(3);
                }
            }
        }
        n += frames_per_buffer;
    }
    while engine.queued_frames(id) > 1 && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let elapsed = started.elapsed().as_secs_f32();
    println!(
        "played {} frames in {:.2} s (expected about 2.0 s if the device paces playback)",
        engine.played_frames(id),
        elapsed
    );
}
