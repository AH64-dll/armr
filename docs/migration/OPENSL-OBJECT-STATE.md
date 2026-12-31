# CV: an Android OpenSL engine can inspect the objects it really created

The OpenSL Android guest ABI exposes SLObjectItf::GetState in slot 2 with
a 32-bit SLuint32 result. Previously that slot was null for every object.
The actual Rust object registry now supplies UNREALIZED for a created object
and REALIZED only after its synchronous Realize succeeds. Engine, output mix
and audio player use their own records; GetState is independent of the
player's playing/paused/stopped transport status. Output is exactly four
bytes. Unsupported suspension is not invented.

An earlier bridge also treated Realize(SL_BOOLEAN_TRUE) as synchronous
success despite not installing any async completion machinery. CV explicitly
returns SL_RESULT_FEATURE_UNSUPPORTED without changing the object. Apps can
ask for synchronous realization instead. This is not async callback support,
and apps requiring it still need further work.

**Reproduction:** run ./Run-Demo.sh --headless. The same source-owned
Android ARM64 game on CU had no object-state slot and reported seven
failed checks (exit 8). On the current Linux host it queried created and
realized engine/player records and its realized mixer, checked the width and
error return, rejected the unavailable async path without mutating state,
then played its normal audio and completed all 427 in-game checks (exit 0).
No physical speaker or native Windows validation is implied.

ABI reference: Android NDK r27d SLES/OpenSLES.h (SLObjectItf_,
SL_OBJECT_STATE_UNREALIZED/REALIZED/SUSPENDED);
[Android OpenSL documentation](https://developer.android.com/ndk/guides/audio/opensl).
