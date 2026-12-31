# Signal Garden — direct owner EGL
This alternate build of the original authored Signal Garden Android ARM64
app uses the same actual JNI resources, input queue and garden scene,
but explicitly owns an EGL display initialization, context, virtual
window surface and swaps on the Activity owner thread. Build it with
`../signal_garden/build.py --guest-egl --aapt2 <aapt2> --framework-res <framework-res.apk>`
using the local authorized Android NDK and AAPT2. Import the resulting
`../signal_garden/build/signal_garden_egl.apk` into the separate
`signal_garden_egl` or `signal_garden_egl_recreate` library profile.
These profiles have distinct payload and save roots; they do not
overwrite normal Signal Garden or each other.

The actual guest validates logical EGL uninitialized/initialized state,
config generation expiry across terminate/reinitialize and refusal to
terminate while live guest objects remain. It creates its own context
and actual drawable during onNativeWindowCreated, swaps exactly when
painting, and explicitly unbinds/destroys/releases/terminates during
onNativeWindowDestroyed. Recreation transfers a genuine malloc-owned
16-byte state/checksum and shows a distinct green indicator when actual
saved instance restoration occurs. The private host display remains
available for final host cleanup. This is a limited GLES2+ native
Activity route, not general Android EGL/ART or Google compatibility.
