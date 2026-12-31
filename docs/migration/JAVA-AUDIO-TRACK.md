# Native-profile Java AudioTrack (AL)

The modeled historical AudioTrack(int streamType, int rate, int channels,
int format, int bufferBytes, int mode) has real Rust-owned object identity,
not a generic Java placeholder. Supported music stream, PCM16, mono/stereo,
8–192kHz, MODE_STREAM, frame-aligned positive bounded buffer size; invalid
configuration produces a typed Java exception. The compatibility minimum
buffer is the actual source mixer's 80ms/64-frame minimum, not a claimed
Android hardware minimum. Constructor selects max(requested, minimum)
and opens the existing real output backend without inventing success on
unavailable/disabled device. Actual source belongs to the Java identity;
global/local aliases share it, explicit release is idempotent, and last
reference reclaim/VM shutdown closes the real source.

Exact JNI short[] and byte[] offsets/counts are validated against owned
array bytes; writes copy at most 64KiB, complete interleaved PCM frames and
the actual source capacity. The return value is accepted samples/bytes,
not fake playback; bounded wait or zero-progress when unavailable for
nonblocking/full queue. Mono is mixed through the actual host source.
Playback head reflects source frames actually consumed, modulo Java int.
Play/pause control the real source. Flush while paused/stopped discards
actual queued bytes and resets head; flush while playing is a no-op.
Active streaming stop waits up to 250ms for actual drain, otherwise reports
a Java failure instead of falsely completing. Pause/stopped stop clears
its queued data. Single-channel-independent volume uses real optional
gain/mute capability within supported 0–1 range. No AudioRecord, Android
session/device routing, physical timestamp, arbitrary AudioTrack constructor,
static mode, offload, compressed Java audio or general managed Android
execution claim. The source positions are mixer-consumed, not speaker
hardware presentation timestamps.

Same exact authored APK on prior AK host fails rc8 at unsupported static
AudioTrack.getMinBufferSize. AL actual native JNI guest passed 12 new checks
with private virtual ALSA: first 256 stereo frames (-12288,20480), 128
(16384,-8192), 128 (8192,-16384), 64 mono -4096 delivered as matching stereo
pairs, total576 exact and ordered; zero other nonzero frames before
Java playback complete, no discarded 64-frame paused marker and zero
trailing bytes. Actual stop and release, explicit and last-local-reference
source close were observed through optional ARMR_AUDIO_TRACK_TRACE=1.
Later existing game's independent tone is not counted. Normal312/mixed318,
actual GLES2 291. Separate actual ARMR_AUDIO=0 process completes303,
AudioTrack reports uninitialized, play throws and write returns invalid
operation. It is not a silent fake initialized device. Existing full
native ELF and actual WAV URI/pan/HEADATEND 11,722 PCM markers and MP3
seek/events 20,542 markers also pass. Virtual Linux device only, no speaker,
Windows or commercial audio claim.

During clean Unicode/space relocation the earlier package helper exposed
a real libasound filename-list issue: ALSA_CONFIG_PATH was split at the
space, and legacy OpenSL transparently used its silent paced backend.
AL's truthful AudioTrack state made the unavailable device visible.
The corrected headless wrappers now use a unique mode-0600 space-free
temporary copy of the owned ALSA configuration, removed on wrapper exit;
desktop defaults are unaffected. Exact wrapper sources are retained in
fixtures/migration/linux-development. Real PCM capture from separately
verified private virtual devices remains the audio proof, not a callback
count. The corrected clean package must actually open the Java audio source
and pass its positive branch even when its extracted path contains spaces.
