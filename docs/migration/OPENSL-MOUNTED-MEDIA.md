# CB: file-backed Android OpenSL media uses the Rust decoder selector

An Android app may supply a mounted file URI or a bounded region of an
already-open guest fd, an optional MIME type, and an OpenSL container.
The C++ host now marshals that descriptor once. Rust retains the mounted
file once, checks the allowed container and MIME, inspects the actual bytes
at the specified offset, and uses the matching bounded WAV, Vorbis or MP3
decoder. Java MediaPlayer shares the byte selector but retains its existing
PCM16-only transport restriction. A closed guest fd cannot redirect a live
player. Tagged or raw MP3 data still needs to pass the actual MP3 decoder.

MIME *type/subtype* are ASCII case-insensitive (e.g. `AuDiO/MpEg`).
An unspecified type may be inferred from data; an explicitly incompatible
container, MIME/bytes mismatch or unimplemented codec parameter is refused.
There is no network source, unrestricted host file, extra codec, or invented
provider. The previous low-level file APIs remain ABI-compatible.

## Reproduce through the installed application

On Linux run `./Run-Demo.sh --headless`. The native Android app opens its own
20 ms PCM marker and its own Vorbis and MP3 markers. The app’s OpenSL calls
exercise two file URIs and one descriptor; it closes the MP3 fd directly after
creation. Each stream is played through the virtual ALSA output until the
decoder's reported duration equals its actual terminal playback position.
A fourth, unspecified MIME case is detected from bytes. Conflicting data and
unsupported codec parameters must not create players. With audio explicitly
disabled, a valid source instead produces the distinct no-device outcome;
that run is not counted as evidence of playback.

The CA host failed the three mixed-case playback cases on the same APK; CB
passed all eight source-selection checks. This is not a physical Windows
speaker, hardware latency, commercial music, or arbitrary-format claim.
