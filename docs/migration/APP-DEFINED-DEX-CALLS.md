# BA: Android app-defined calls, rather than framework-only actions

Run the original included Paper Helpers APK on Linux with
`./Run-Managed-Helpers.sh [rounds]`. In the Windows managed pilot, launch
`Run-Paper-Helpers.cmd` for the default and use `bin\armr.exe run-owned-dex
--trusted-owned-apk examples\paper-helpers.apk --int-extra rounds 0` for another
input. This APK was made from Java using javac and official D8. It has two
overloaded score methods, including a recursive one, and a void recording
method. The CLI does not calculate or hard-code the scores.

* Same APK, Linux: 0 prints **Five**, 2 **Different**, 3 **Seventeen** and
  finishes, 4 and 22 **Different** and remain created. The former Linux
  executable rejected this APK because its Activity declared more than two
  methods. Input 1000000 stops at the 24-frame call depth limit. No partial
  success transcript is printed. The pre-existing total 2048-instruction limit
  still applies across the entire call chain, not separately per invocation.
* Rust gives a method its own checked register frame. Dispatch uses the declared
  DEX method ID (including the class and signature), not method-name matching.
  It preserves caller registers, validates integer arguments and returns, and
  rejects invalid call/return kinds. Only the optional standalone managed entry
  executes this. Native profile paths, Windows graphics and actual
  Google services are not implied.
* Scope: a direct Activity, one class, no fields/initializers, at most 16
  declared methods. Extra methods must be non-native, unsynchronized static
  methods with zero to five int arguments and int or void result. Catch blocks,
  wide/array/object arguments, general virtual dispatch, ART, and UI are still
  not implemented. The Windows binary is cross-linked, not tested on Windows.
