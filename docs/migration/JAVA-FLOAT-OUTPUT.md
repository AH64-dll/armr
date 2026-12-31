# Java AudioTrack: real float PCM to the output device

ARMR's offline JNI route now opens a float32 output source for a 32-bit
floating-point Android AudioFormat. Previously the exact same ARM64 app could
not open this track. This is a separate actual mixer source, not a change of
labels on a 16-bit channel. Old audio-device adapters may omit the optional
float opening callback and do not then claim a working float track.

The existing stream route supports 1 or 2 channels, rates from 8 to 192 kHz,
legacy construction or the modern AudioTrack.Builder. Float array offsets,
lengths, and return values count **samples**; direct ByteBuffer transfers
count **bytes** and advance the real buffer position on accepted writes.
The frame width, getMinBufferSize estimate, getAudioFormat, and published
format snapshot follow the selected encoding. Float arrays on 16-bit tracks
and integer arrays on float tracks return ERROR_INVALID_OPERATION. Partial
frames are not enqueued. Paused, released and unavailable source semantics
are not promoted to success. Existing transfer bounds still apply (maximum
64 KiB per call and the source queue capacity; blocking writes on a playing
track use a bounded wait). This is not all Media APIs, all Android write
modes, effects, a microphone, or an exact hardware latency emulation.

## Local app evidence

The same owned Android APK ran through the normal CLI import/run twice:
previous CQ failed its actual Java float-track creation, exited 8, and
emitted none of the two sample markers; CR completed **420 guest checks**.
At the actual *virtual Linux ALSA output*, an independent reader found
exactly 128 stereo frames (0.123456791, -0.333333343) from an offset
float array followed by exactly 64 frames (-0.745678902, 0.234567895)
from a positioned direct buffer, in order, with zero guard samples.
Their float precision cannot be reproduced by simply converting to PCM16.
No physical speaker, microphone, commercial game or Windows playback
test is implied. The Windows x64 native host is cross-compiled only.

Run the shipped example using `./Run-Demo.sh --headless`. For an independent
capture with a fresh local game library (Linux; Python 3, NumPy and ALSA file
PCM required):

    python3 tests/game/qa/observe_float_audio.py . "/new/path/float result"

The private temporary ALSA config affects this child process only; the helper
keeps its result counts and full app log but not the virtual silence stream.
For reference: [Android AudioTrack.write(float[], …)](https://developer.android.com/reference/android/media/AudioTrack#write(float%5B%5D,int,int,int))
and [AOSP AudioTrack implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/media/java/android/media/AudioTrack.java).
