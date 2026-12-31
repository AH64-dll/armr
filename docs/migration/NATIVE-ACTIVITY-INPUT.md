# Native-only Activity input queue (local N)

The real game host no longer registers the six token-1/synthetic looper
stubs. The Rust runtime owns per-guest-thread prepared looper identities,
reference counts and wake state, and one optional live NativeActivity
queue. A NativeActivity gets a prepared owner looper before its actual guest
entry; paired `onInputQueueCreated`/`onInputQueueDestroyed` callbacks opt in
to the queue. The host retains callback code provenance and supplies actual
SDL/Win32 window event transitions before native redraw, not arbitrary
Android success values. The queue is destroyed before Activity destruction;
all issued event handles are invalidated at finish or queue shutdown.

The independent 35-name import inventory includes the six migrated looper
names and 29 additional registrations. `ALooper_addFd`/`removeFd` are
explicit unavailable results; this is not a general FD, native-app-glue,
sensor, callback or worker-input looper. `ALooper_pollOnce` reports genuine
ready identity/data, wake or finite real timeout (0..250 ms; unavailable
nonready indefinite/longer wait is an error, because the owner drives host
events). The input queue validates ownership, output writes, attachment,
issued-event identity and matching finish. Pending and in-flight events,
pressed key state and release capacity are bounded. Raw host addresses and
OS descriptor handles are never exposed. Detaching does not invent event
completion. Runtime shutdown clears identities and wakes bounded waiters.

Host pointer events map to one virtual touchscreen pointer (ID 0; device
ID -1, not physical Android hardware). X/Y are actual render coordinates
and raw/local values agree on the untransformed surface. Keys are mapped
from a narrow known virtual-key subset to standard Android keycodes, with
real held-key repeat count. No raw hardware scan codes, modifier state,
multi-touch, IME, arbitrary device IDs or sensor support is claimed. Host
pointer/key queues are merged by actual event enqueue time before the owner
polls, with cancel delivered on the existing host close/capture-loss path.

## Real application observation

The project's original Signal Garden NDK APK is a genuine manifest-selected
NativeActivity without Lua or DEX. Its queue callback uses the actual NDK
`ALooper_prepare`, `ALooper_forThread`, acquire, attach with a real guest data
value and non-callback ident; redraw calls poll/getEvent, reads event
metadata and finishes each issued event. It highlights and saves the
selected stem in its ordinary private data directory.

On the supported Linux offscreen SDL/Mesa path, a separate private
observation helper enqueued real SDL mouse-down/move/up and keyboard
right-down/up on the actual hidden host window. The production dispatcher
and guest app (unchanged by the helper) received motion actions 0, 2, 1 at
(576,360) then (832,360), selected stems 2→5, recorded one tap, mapped the
Right key to Android code 22 and selected stem 6. On a separate run of the
same installed package with no observed input, stem 6 was restored. The
1280×720 framebuffer visibly acquired and preserved a gold selected-stem
marker. At pixel (970,653), actual first-candidate before/input/reopen
RGB values were (12,23,35), (244,190,103), (244,190,103). A final close with
an active drag delivered motion cancel 3, restored stem 6, recorded zero
taps, detached the queue, performed stop/destroy and returned Ready.
The prior original M native-only APK without queue callbacks also completed
under the final N runtime. These are actual software-rendered guest/host
queue observations, not hardware mouse/key latency or visible-desktop
verification. The helper is not part of product code or package.

An external native app using a real worker-driven Android event loop,
arbitrary Android lifecycle, system saved-instance callbacks, managed
ART/DEX or Google services requires further implementation. The local
explicitly bounded state must not be advertised as full Android input or
Windows gameplay.
