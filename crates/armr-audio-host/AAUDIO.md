# AAudio: shared output for owned native guests

A guest can open an output stream, prefill it, start it, write more PCM,
pause/flush or drain/stop it, and close it. Handles and canceled writes belong
to one worker; destroying that worker closes its streams. OpenSL and AAudio
use the same process mixer. The guest does not receive a host pointer or
access a microphone.

* Supported: shared-mode, default output, interleaved PCM I16 or float,
  1–8 channels, 8–192 kHz, sample-rate conversion, bounded buffering,
  blocking/nonblocking writes and timeouts. Unspecified rate/channels use the
  actual host configuration. Buffer-size setters return the negotiated size.
* Counters distinguish accepted source frames from source frames consumed
  by the output callback. They do **not** measure DAC time or hardware latency.
* Missing: data/error callbacks, input/duplex, hardware timestamps, explicit
  device selection, other sample formats and exclusive/low-latency contracts.
  Unsupported requests have explicit errors. A missing/disabled plugin does
  not register its imports. An available plugin without an output backend
  returns an unavailable error when opening a stream, never silent success.
* The import table lives in `src/aaudio/exports.rs`; for versioned Android
  imports, the loader requires a used `libaaudio.so` provider, `LIBAAUDIO`,
  a listed symbol, and a live host resolver. The runtime doesn't bundle
  Android's library. See the [NDK header](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/libaaudio/include/aaudio/AAudio.h)
  and [symbol map](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/libaaudio/src/libaaudio.map.txt).

## Reproduce on Linux

Build the current Rust audio plugin and the native `ArmrElf64Smoke` binary
with the matching Rust runtime. With GNU AArch64 binutils, Python 3, and ALSA
file/null plugins installed, run from the repo root:

```sh
cargo build --release -p armr-audio-host
f=crates/armr-audio-host/fixtures/aaudio-linked
sh "$f/build.sh" /tmp/armr-owned-aaudio
python3 "$f/check_pcm.py" native-runtime/linux/build/ArmrElf64Smoke \
  target/release/libarmr_audio_host.so /tmp/armr-owned-aaudio/libowned_aaudio.so
```

The source-only AArch64 fixture links against a temporary symbol provider;
only the owned guest DSO remains. Dynarmic executes its actual PLT calls.
The Linux check proves 256 distinguishable stereo sample frames reached
the virtual ALSA file sink, not that a speaker was audible. No real game,
physical audio device, latency benchmark, or Windows WASAPI playback is
covered by this proof. `cargo test -p armr-audio-host` also runs deterministic
signal, state, rejection, and session-lifetime checks without speakers.
