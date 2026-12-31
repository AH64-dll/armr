# AAudio: shared output for owned native guests

A guest can open an output stream, prefill it, start it, write more PCM,
pause/flush or drain/stop it, and close it. Handles and canceled writes belong
to one worker; destroying that worker closes its streams. OpenSL and AAudio
use the same process mixer. The guest does not receive a host pointer or
access a microphone.

* Supported: shared-mode, default output, interleaved PCM I16, packed little-endian I24, I32 or float,
  1–8 channels, 8–192 kHz, sample-rate conversion, bounded buffering,
  blocking/nonblocking writes and timeouts, plus managed output data and error callbacks. Unspecified rate/channels use the
  actual host configuration. Buffer-size setters return the negotiated size.
  Integer guest data is decoded to the shared float32 mixer, not guaranteed
  bit-perfect at the physical output, particularly for 32-bit integers.
* Games can request exclusive sharing, low latency or power saving as
  preferences. As permitted by the [Android guide](https://developer.android.com/ndk/guides/audio/aaudio/aaudio#creating_an_audio_stream),
  the resulting stream reports **SHARED** and **NONE**; the mixer does not
  promise a private device or fast-path latency. Compressed offload stays
  unavailable, and exact requested PCM rate/format/channels are preserved.
* Counters distinguish accepted source frames from source frames consumed
  by the output callback. They do **not** measure DAC time or hardware latency.
* `getFramesPerBurst` recommends a write size from the last host callback,
  converted to source frames and bounded by stream capacity. Before the first
  device period it uses the guest scheduler quantum. `getXRunCount` counts
  distinct shortages observed at this stream's software mixer boundary, not
  DAC errors or the number of silent samples. Paused, drained, and deliberately
  ended callback streams do not accumulate false underruns.
* The optional error callback runs on a managed guest thread, not the host audio thread. A lost backend reports DISCONNECTED once; an invalid guest data-callback result reports INTERNAL. Closing or stopping normally does not manufacture an error. Older helpers without this extension still refuse error-callback builders.
* Missing: input/duplex, hardware timestamps, explicit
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
The Linux check verifies 256 packed-I24 blocking-write frames plus three separate
64-frame I32 buffers filled by an ARM64 guest data callback reached
the virtual ALSA file sink. The owned guest also observes a real INTERNAL callback on restarting the same stream with an invalid data-callback result. This is not an audible-speaker or physical-disconnect check. No real game,
physical audio device, latency benchmark, or Windows WASAPI playback is
covered by this proof. `cargo test -p armr-audio-host` also runs deterministic
signal, state, rejection, and session-lifetime checks without speakers.

## OpenSL Android-FD media (separate from AAudio)

`SLDataLocator_AndroidFD` can play a whole PCM RIFF/WAVE file, or a WAV
embedded at an offset and byte length in an already-mounted guest asset.
Use MIME format with WAV or unspecified container and an output mix. A
nonnegative range or the official `USE_FILE_SIZE` sentinel is required.
ARMR retains the guest's **regular readable mounted file**; it never opens a
path or seeks the guest's cursor. Closing or reusing the guest fd doesn't
change the media. Reading is incremental (4 KiB disk blocks); malformed
chunks, remote URIs, pipes, virtual devices and out-of-range data are refused.

Supports mono/stereo 8–192 kHz integer PCM (8, 16, 24 or 32 bits) or IEEE
float32. Duration and seek positions use the source clock; seek flushes stale
PCM, Stop rewinds, and natural end pauses at the last rendered frame. The Android whole-file `SLSeekItf::SetLoop` range (zero to `SL_TIME_UNKNOWN`)
repeats within the retained WAV range, with position based on consumed frames.
OpenSL `SLDataLocator_URI` also accepts host-free local `file:///...` WAV
URIs under an explicit guest mount. Valid UTF-8 percent-escaped filenames
are decoded once; network authorities, traversal, special files and
unmounted host paths are rejected. The opened regular file is retained
for the player. Mounted Ogg/Vorbis streams use the same FD or URI
capability via the host's already-linked libvorbisfile. A single seekable
mono/stereo stream, 8–192 kHz, at most 64 MiB compressed data, is decoded
incrementally to signed little-endian PCM16. The duration and seek clock use
actual source sample positions. No chained/multiplexed streams, remote media
or other compressed codecs. Arbitrary loop points and prefetch events
remain unsupported. File-backed players support Play markers and periodic position notifications
alongside `SL_PLAYEVENT_HEADATEND`. Rust owns the marker, period, mask, seek
and loop validation plus consumed-source-frame notification clock. Replacing
a callback, stopping or seeking cancels its stale pending events; crossing
a marker after a loop wrap may notify again. Periodic updates default to one
second, with a 100 ms effective minimum for file media (the getter retains
the requested period). A slow guest callback coalesces overdue notifications
rather than building an unbounded queue. The managed guest executor receives
actual event flags; no guest callback runs on the mixer/decoder thread.
Looping does not generate HEADATEND until disabled and the remainder drains.
Other event flags and seekable marker controls for indefinite PCM queues are
explicitly unsupported. A missing output device or an older plugin without loss reporting
cannot create a file-backed player; ordinary OpenSL queues keep their old
fallback. Nothing here measures physical latency or proves commercial-game support.

To verify with generated WAVs, after building the same smoke and plugin as above:

```sh
python3 crates/armr-audio-host/fixtures/aaudio-linked/check_pcm.py --wave \
  native-runtime/linux/build/ArmrElf64Smoke target/release/libarmr_audio_host.so
```

Use `--uri` in place of `--wave` to use a mounted local WAV URI for the mono clip and confirm remote and out-of-mount URIs are refused.

Use `--ogg --events` to create a short non-musical Vorbis marker signal
with FFmpeg and compare actual mounted Ogg seek/replay through the runtime.
The independent FFmpeg decoder can trim the final padding window; compare
overlapping samples to one PCM16 least-significant bit and the final
plateau approximately while requiring the exact total frame count.

Add `--pan` to verify real OpenSL stereo placement. Its optional version-1
plugin symbol keeps earlier helpers usable; the new player returns
unsupported for silent output, older helpers and sources with more than two
channels. The shared float mixer uses equal-power panning for mono and
linear balance for stereo, following Android's behavior. Disabling
positioning restores the original channel mapping without dropping queued
frames. Mono host output folds positioned left/right channels down; no
hardware-specific spatial audio claim.

Use `--positions` to play an owned 350 ms stationary PCM marker signal,
validate marker/period/seek argument errors and clear semantics, then seek
past its marker and replay the remainder. Compare exact output and actual
callback counts; a fast virtual sink may coalesce overdue periodic ticks.

Add `--events` to the WAV or URI run to exercise HEADATEND callback
registration, source drain, correct caller/context and unsupported event masks.
It can be combined with `--loop` to verify that wrapping does not report EOF.

Use `--loop` in place of `--wave` to run the player's Android whole-file
loop, disable it during playback and let it drain. The capture counts each
complete repeated signal and rejects partial or reordered loops. The number
of complete loops before the guest disables it depends on the virtual sink.

The check supplies a temporary read-only guest mount with two test WAVs
embedded between guard bytes. Playback after close, 50 ms seek, stop/replay,
22.05 kHz mono to 44.1 kHz stereo, duration and every emitted signal frame
are checked. The virtual Linux sink receives 11,025 file-backed frames, 256
AAudio frames and 441 OpenSL queue frames (480 guest frames at 48 kHz), in
order. The queue fixture overwrites its own guest bytes immediately after
enqueue to test the runtime's stronger snapshot behavior. Portable OpenSL
apps must still keep submitted buffers valid until their completion callback.
A callback releases the original guest buffer, not a guarantee that a DAC
has played it. A silent result or incorrect frame sequence fails.

For mounted OpenSL PCM/WAVE files, Rust owns the retained bounded file view,
decoder feeder and transport clock. Pause, stop, seek and teardown synchronize
with independent file reads; the native adapter only marshals the guest
interfaces and connects the existing PCM sink. The reported position is mixer
consumption, not a measurement of sound leaving physical speakers.


For Android simple buffer queues, Rust owns the FIFO, bounded guest snapshots
(16 MiB per player including pending copies), state, callback registration
and release timing, rendered-position accounting and paced silent fallback.
The existing managed guest thread alone executes each callback. `Clear`
removes all queued data and resets both buffer index and cumulative position
as specified by OpenSL ES. It does not report discarded frames as played.

The Linux fixture also destroys a player from its own managed callback (a
second real ARM64 vtable call), invalidates its guest-visible interfaces, and
holds the callback stack open while a host shutdown is requested. Shutdown
must wait for that stack and its worker TLS to unwind before returning.

The production OpenSL native bridge and staged Rust runtime share the pure
`armr-audio` wire parser. It reads seven words for plain PCM, and exactly one
more only for PCM_EX. Both the standard BufferQueue locator and Android's
simple queue feed the same Rust transport. Extended signed, unsigned and
32-bit float layouts retain byte order and valid bits; impossible float
layouts fail before opening an output device. The legacy compact descriptor
and its 44.1 kHz unset-rate fallback are retained.


For shared AAudio output, an optional v1 ABI tail lets the normal managed
guest worker invoke the app's data callback with guest-writable PCM. No guest
code runs on CPAL's device thread. Each callback stream may request a fixed
quantum of 1–4,096 frames; the host will negotiate a bounded default otherwise.
`AAUDIO_CALLBACK_RESULT_STOP` ends callbacks without claiming that the stream
entered STOPPED: the application still requests stop or pause. Blocking writes
are rejected on callback streams. External close waits for outstanding guest
code to return, and data from before a pause/flush/stop cannot be replayed.
Older v1 helpers retain their 36 guest imports and blocking-write behavior;
physical unplug events, exclusive mode, hardware latency and a real Oboe game are
not verified by this path.

### Mounted MP3 playback

OpenSL ES mounted regular-file FD slices and host-free `file:///` URIs may now
specify the MPEG Layer III container or MIME `audio/mpeg` / `audio/mp3`.
Only the MP3-only features of Symphonia 0.6.1 are compiled. A sequential
decode into bounded PCM16 pages is completed at player creation, with exact
decoded-frame duration and fast sample-addressed seek/loop from the cache.
Gapless trim is applied for supported MPEG tags. No decoder, read-ahead
file IO, allocation or metadata parse occurs in the mixer callback.
Per-source cap: 16 MiB compressed / 64 MiB decoded (roughly 6.3 minutes of
44.1 kHz stereo PCM16); total process PCM cache cap: 128 MiB. Larger sources
are explicitly unsupported, not silently shortened. Eager decoding shifts
some CPU work to player creation; streaming longer files is future work.

File access uses the same mounted guest regular-file capability as WAV and
Vorbis; it never opens an ambient host filename or remote source. Independent
MP3 comparison: use the existing `check_pcm.py --mp3 --events` fixture with
the linked ARM64 guest and virtual Linux ALSA sink. It generates a short
non-musical stereo marker locally and compares the retained FD and URI
decodes, 50ms seek/replay, and natural drain with FFmpeg's independent
decoder. AAC/MP4/DRM, real speakers and Windows playback are not implied.
