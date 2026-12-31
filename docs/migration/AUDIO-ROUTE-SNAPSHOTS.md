# BP: report the represented output device, not a phantom speaker

Android AudioManager.getDevices now builds reference arrays in Rust against the real audio backend. The normal JNI receiver, array, argument and local/global reference rules apply. No input route is invented. With no default output (or ARMR_AUDIO=0) getDevices(OUTPUTS) and getDevices(ALL) both return empty arrays. When the backend reports an available default output, it returns one sink with TYPE_UNKNOWN, not an assumed physical built-in speaker. getSampleRates returns the represented route's measured default/active rate in a fresh int[]. The snapshot survives deletion of the originating array while an app retains its own reference. This narrow contract does not enumerate all OS endpoints, all hardware-supported formats, plug events or microphones.

Primary contracts: [AudioManager device enumeration](https://developer.android.com/reference/android/media/AudioManager#getDevices(int)), [AudioDeviceInfo](https://developer.android.com/reference/android/media/AudioDeviceInfo). All flag selection is limited to supported endpoint roles. Internal compatibility audio properties must not be taken as hardware detection.

## Verified locally via APK import/run
The identical ARM64 app on BO reported one phantom output with ARMR_AUDIO=0, and failed querying the sample-rate array on an actual virtual output. On BP:
- CPAL + Linux virtual ALSA at 44,100 Hz: one sink, no source, one retained 44,100-Hz rate and no claim about speaker type. Normal/mixed app outputs: 362/368 in-app checks, no failures.
- ARMR_AUDIO=0: zero outputs, zero inputs; 331 in-app checks, normal shutdown.
- ARMR_AUDIO=1 but ALSA deliberately has no default output: again zero outputs and 331 in-app checks. This is separate from the disable switch.
- Strict Rust Clippy passed. The Windows x64 host cross-linked only. Physical sound/routing, capture devices and Windows runtime behavior still require an actual target machine.
