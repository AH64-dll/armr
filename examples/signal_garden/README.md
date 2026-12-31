# Signal Garden

Original NDK-native Android app using the actual NativeActivity ABI. It has no
DEX, Lua driver, accounts, managed framework, signing key or external assets.
Its callbacks create a genuine guest window scene, animate seven colored
stems, read a mounted APK palette, and maintain a per-app launch count in the
real mounted private Android files path. The narrow host route drives
window-redraw callbacks until the profile limit or window close. The app
attaches a real bounded NDK input queue, polls it and finishes each event;
click/drag among the seven stems or use Left/Right to select a stem. The
selection is highlighted and saved, and a canceled drag restores the prior
selection. On close it detaches the queue before ordinary window and
Activity teardown. Android saved-instance callbacks, native-app-glue worker
loopers/FDs, multi-touch and IME are not supplied by this route. The
software-pbuffer observations use real host SDL queued events, not physical
desktop input. See [input boundaries](../../docs/migration/NATIVE-ACTIVITY-INPUT.md).

Build using the installed Android NDK:
```sh
python3 examples/signal_garden/build.py
```
For the additional real resource-string path, pass the actual installed
AAPT2 and Android framework-res APK:
```sh
python3 examples/signal_garden/build.py --aapt2 /path/to/aapt2 --framework-res /path/to/framework-res.apk
```
The latter builds the project's original resource table, reads the real
AAPT2-generated string ID and links the standard Android Resources lookup
into the original guest. Do not package the framework APK or its tooling.

Run using ARMR's native Linux build, e.g. set ARMR_HOME to the absolute path
of examples/signal_garden, ARMR_BUILD_DIR to the native compiled host, then
`armr import signal_garden examples/signal_garden/build/signal_garden.apk`
and `armr run signal_garden --wait`. The profile deliberately specifies a
two-second render budget; use an explicitly longer render timeout for normal
desktop interaction. The host decodes the actual manifest and root
ELF, never requires or loads a per-game Lua script on this route. No general
managed Android, commercial-app, Windows or certified Play-services claim.

## Q focus and visibility

Left/Right commits on an ordinary matching key release. Actual focus loss
ends a captured drag and canceled held keys do not commit a selection.
The original owner app uses the actual focus and Pause/Resume callbacks.
Minimize retains the existing surface; restore resumes without invented
focus. See [Q actual host lifecycle observations](../../docs/migration/NATIVE-ACTIVITY-WINDOW-STATE.md).

## S explicit locale selection

The AAPT2 variant includes neutral, French and French-Canadian resources.
Set the **host** launch option, for example
`ARMR_RESOURCE_LOCALE=fr-CA armr run signal_garden --wait` (with the
normal library environment). It chooses the Canadian title, French
language fallback, localized integer/bool values and a real static
resource alias. Use fr-FR for French fallback or de-DE for neutral
fallback. With no setting the original neutral title is selected.
The original app verifies the NDK locale snapshot and scalar JNI
lookups before rendering. This is a limited locale-only base-table
selection, not full Android Configuration, locale scripts, density/night
matching, or a managed Android environment.

### BS: ALooper negative results clear the old event
A game can reuse the three return slots between polls. AOSP's
[Looper::pollOnce](https://android.googlesource.com/platform/system/core/+/refs/heads/main/libutils/Looper.cpp)
clears the descriptor, event mask and data pointer when an initialized looper
returns a wake, timeout, error, or completed callback rather than a positive
source identifier. Previously two Rust delivery paths left a prior guest event
pointer in those slots on wake and timeout. That could make callers process the
old command twice. The checked writer now publishes zeros, keeps a wake pending
on an invalid output range, and leaves actual input/fd readiness unchanged.

The updated ARM64 Signal Garden calls the public NDK APIs using populated
output slots. On BR the same APK stopped at startup with "wake retained stale
native poll outputs" (CLI exit 8); on BS both wake and timeout cleared all
three slots, it drew 102 frames, saved, and returned Ready, exit 0. The
unmodified independent raylib Snake APK still rendered and exited cleanly.
This is an offscreen Linux run, not a Windows runtime or physical display test.

### Android display configuration (BU)

On a fresh Linux extraction, run `./Run-Signal-Garden.sh --headless`.
To start the same Android app in portrait rather than its default
1280×720 landscape window, use:

    ARMR_NATIVE_VIEWPORT=720x1280 ./Run-Signal-Garden.sh --headless

The optional setting applies only to the native-activity launcher and must be
an ASCII WIDTHxHEIGHT pair (64–4096 per axis, at most 8,388,608 pixels).
It changes the backing drawable, not just the value returned by an Android
API. Signal Garden compares its actual native window with
`AConfiguration_getOrientation`, Java `Resources.getConfiguration().orientation`,
and the width and height returned by `Resources.getDisplayMetrics()`. As in
[AOSP's display configuration](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/pie-release/services/core/java/com/android/server/wm/DisplayContent.java),
a square window counts as portrait. The
[Java resource configuration](https://developer.android.com/reference/android/content/res/Resources#getConfiguration())
is read-only; guest overrides, sensor rotation, system-wide density discovery,
and Android resource matching for arbitrary qualifiers are not implied.

Orientation comes from the active logical viewport, independently of a game's
chosen EGL render size. A foreign or retired native Activity cannot supply it;
an unbound native snapshot stays unspecified. Windows cross-compilation is
not Windows gameplay verification.

### Compiled layout resources (BV)

The same Activity now reads layout strings, a string alias, an integer column
count and a Boolean from AAPT2-compiled base resources, not the host locale.
For example, in the Linux package:

    ARMR_RESOURCE_LOCALE=fr ARMR_NATIVE_VIEWPORT=720x1280 ./Run-Signal-Garden.sh --headless
    ARMR_RESOURCE_LOCALE=fr ARMR_NATIVE_VIEWPORT=1280x720 ./Run-Signal-Garden.sh --headless

French portrait chooses the language-only label and two columns. French
landscape chooses its matching horizontal label and four columns. An exact
French-Canadian label beats generic French landscape; a German launch with no
German variant still chooses the correctly oriented default-language resource.
Reference hops use the same selection. This follows Android's
[resource qualifier precedence](https://developer.android.com/guide/topics/resources/providing-resources#BestMatch).
Only two-letter locales/regions and portrait/landscape are joined here. Night
mode, arbitrary qualifiers, split/overlay tables and mutable resource
configuration are not implied. Resource-backed manifest metadata still requires
a configuration-invariant value.

### Let the APK choose its startup orientation (BW)

Run `./Run-Declared-Orientation.sh portrait --headless` and
`./Run-Declared-Orientation.sh landscape --headless` separately. The APKs use
byte-identical ARM64 game code and differ in their compiled Activity manifest.
ARMR checks the selected manifest under the game lease and respects a literal
[`android:screenOrientation` portrait/landscape mode](https://developer.android.com/reference/android/content/pm/ActivityInfo#SCREEN_ORIENTATION_PORTRAIT).
There is no need to pass a viewport parameter. Each launcher keeps its own
game data. In headless mode, inspect `demo-output/declared-portrait.bmp` or
`declared-landscape.bmp`. Set `ARMR_NATIVE_VIEWPORT=900x480` only when
intentionally overriding the simulated device size/orientation. Absent,
sensor-driven, reversed or resource-referenced modes do not imply hardware
rotation or claim support for Android rotation policy.

### Multiplex actual native descriptors in the Activity (BX)

Signal Garden registers a noncallback Android looper source for eventfd input
and output. It observes four states: empty/writable, partly full/readable and
writable, full/readable, and drained/writable. It also registers a real guest
epoll instance containing a one-shot eventfd watch, observes readiness twice
without consuming the counter, drains it itself, then observes no event. An
owned pipe reports peer close; on Linux the writer also reports actual kernel
capacity. These are guest descriptors, not ambient host file descriptors.
A Windows pipe writer is refused rather than reporting fabricated capacity.
Android looper fd callbacks and arbitrary Android services are not implemented
by this change. Run the installed `./Run-Signal-Garden.sh --headless`.


### Run native fd callbacks on the actual Android polling thread (BY)

The same command also runs compiled ARM64 callbacks, not simulated host
notifications. Three foreground operations deliver four callback invocations:
the original callback keeps its watch, then replaces itself and performs a
nested poll. Returning zero from the *old* callback leaves the replacement
registered. Its next zero return removes the current registration. The app
verifies thread identity, fd/event/user data, the exact values read, and an
event left available after retirement. A timeout has no stale output.
This is bounded ALooper_pollOnce support, not full ALooper_pollAll or Android
Binder/event service emulation.

### Register and remove looper sources from a separate guest pthread (CA)

The installed Signal Garden launcher also creates a real ARM64 worker. It
keeps separate registrations for the same event counter on two loopers,
removes and replaces only the foreground registration, signals value 19, and
exits. The original foreground thread receives the single callback, consumes
that exact counter value and retires the watch. The earlier BZ host returned
a registration error on the same APK. This tests Android's documented
cross-thread registration contract, not arbitrary host descriptors.
