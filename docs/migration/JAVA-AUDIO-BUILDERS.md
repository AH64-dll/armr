# Modern Java audio builders and owned direct PCM writes (AM)

The existing native-profile PCM16 stream now also accepts the narrow
AudioAttributes.Builder (supported media/game/default usage and content
type), AudioFormat.Builder (explicit sample rate 8–192kHz, encoding PCM16,
mono/stereo mask), and AudioTrack.Builder (owned attributes/format snapshots,
frame-aligned bounded buffer, MODE_STREAM). Builder calls are typed and
return a real alias to the same builder identity. Build creates immutable
actual attribute/format snapshots, and constructing the track opens the
same real mixer source as the historical constructor. Changing/deleting
the original builder or configuration refs cannot change the copied
settings. Track getAudioAttributes/getFormat report those actual stored
values. Missing host output device produces typed builder failure rather
than returning a fake initialized track, while the legacy constructor's
documented uninitialized route remains. No audio focus, routing/session ID,
offload, static stream, microphone or arbitrary unsupported format claim.

The real direct ByteBuffer overload write(ByteBuffer,sizeInBytes,writeMode)
requires the existing allocation-lifetime-backed direct buffer. Requested
range is bounded by actual remaining bytes and native tracker capacity.
Rust copies a bounded complete-frame snapshot under the original guest
allocation lifetime guard. No raw guest address reaches the host sink;
only accepted bytes advance the Java buffer object's cursor. Oversized
requests and storage freed/replaced at the same address are refused.
Actual native host callback reports accepted counts and consumed frame
head; no simulated playback or hardware presentation timestamp.

Same authored native APK on unchanged AL completes the legacy AudioTrack
path and fails rc8 at the first unsupported modern builder call. AM
real guest succeeds: fluent aliases, immutable attributes/format after
source builder mutations and deletion, actual built stereo source, direct
write 768 then256 accepted bytes with exact alias cursor and position,
oversized/stale backing refusal, real release. Virtual ALSA captures all
832 exact authored PCM marker frames in order: previous 576 and new
192 stereo (4096,28672), 64 stereo (24576,-4096), no unexpected before
Java playback completion, no discarded paused marker, zero trailing bytes.
Three actual source opens/closes. Native320/mixed326, actual GLES2 299,
separate disabled-device native307 with legacy state0 and typed builder
unavailable. Cumulative native ELF rc0/import1241, actual sampler both
profiles and strict Rust/Windows target lint/check. Virtual Linux audio
only, no physical speaker/Windows/commercial/general ART claims.
