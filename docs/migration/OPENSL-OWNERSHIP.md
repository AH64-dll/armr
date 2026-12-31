# Actual OpenSL object and control ownership (T)

Rust owns the live engine, output mix and audio player registry, each
typed interface handle, realized state, actual engine/mix parentage,
bounded retirement and local volume/mute/stereo/configuration state.
Native glue retains only real guest function-table allocations, selected
audio sink, Rust transport handles and managed guest worker resources.
A retired object's mapped vtable remains readable until process teardown
so a late guest table dispatch is rejected as stale instead of aliasing
a new object. Max 4096 live plus published retired objects per runtime.
Unpublished allocation rollback is distinct from retiring a guest-visible
object. Parent destruction requires child-before-parent teardown; unsupported
destruction ordering is refused rather than silently leaving dangling
engine/mix ownership. Public interface ownership is removed before a
potentially blocking native worker stop/join, while the actual retired
table allocations and worker lifetime remain safe.

Player creation checks that the actual realized output mix is owned by
the exact realized engine, both before preparing a transport and at
the final registration. Typed lookup rejects a different interface's
handle, even when the caller obtained the function pointer from a valid
interface. Engine and explicit player-interface realization boundaries
remain the supported compatibility subset, not all of OpenSL ES.

Rust validates volume, mute and stereo writes, and commits control
values only after the chosen real native endpoint accepts the operation
(or existing timed-discard local semantics). It supplies exact 16-bit
millibel/permille and 32-bit boolean guest getter widths. Invalid
booleans/positive gain/out-of-range pan are refused without updating state.
Stereo placement is only exposed for the real supported source/device
capability, not guessed for unavailable or old plugins. Rust accepts the
two supported local configuration keys and rejects mutation after
realization, while retaining read access to the requested value. These
settings are not claims of actual OS/device performance/stream routing.

## Actual native guest observations

The same final original ARM64 diagnostic APK on the previous S host
accepted a second engine's player on the first engine's output mix and
accepted invalid SLboolean 2; the two new checks failed (run exit8);
ordinary playback still worked. New T refused both, preserved valid
volume state, and produced seven successful ownership/controls checks:
cross-engine refusal, retired engine interface, implicit pre-realize
ownership, actual local pre-realize configuration read/write and
post-realize mutation refusal, volume/mute state and invalid boolean,
typed wrong interface and stale player interface. Both real original
native and mixed native launchers returned exit0, 214/220 checks,
ordinary queue callbacks and clean shutdown.

On the exact T release core the established cumulative native guest
PCM checker ran four actual modes, each requiring full native smoke
exit0 and the expected callback/destroy/seek event markers:
- WAV URI, end events and pan: 11,722 stereo PCM frames exactly.
- WAV positions and consumed-frame callbacks: 33,772 exactly.
- MP3: 20,542 marker frames, independent codec tolerance.
- Ogg/Vorbis: 20,542 marker frames, independent codec tolerance.

All marker counts, in-order output and no wrong or trailing frames
passed private virtual ALSA capture. The physical speaker, microphone,
Windows native host and hardware performance are not verified. The
actual Windows MSVC Rust target and genuine MinGW Windows OpenSL source
syntax with installed Xiph headers passed. Native library linking on
Windows still requires actual Windows ANGLE/JNI/JDK/Vorbis/LuaJIT and
supported compiler/dependencies.
