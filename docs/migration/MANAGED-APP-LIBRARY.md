# BB: install and launch an owned Android Activity through the local library

Previously the bounded Rust managed runner needed a direct APK path on every
launch. A dedicated, opt-in `managed_pilot` profile now uses the ordinary
import, list, run and remove commands. Run `./Run-Paper-Library.sh [rounds]`
in the Linux archive, or `Run-Paper-Library.cmd` in the Windows managed
pilot ZIP. The scripts import the bundled app **only if not installed**.
No install writes are made outside the package's chosen library.

Linux commands from the extracted package:

    ./armr.sh list
    ./armr.sh import paper examples/managed_lantern/paper-helpers.apk
    ./armr.sh run paper --trusted-owned-apk --int-extra rounds 3
    ./armr.sh remove paper

On Windows substitute `.\bin\armr.exe` and the APK in `.\examples\`.
The managed run stays in the console. It does not start a graphics window or
a native game host. Without `--trusted-owned-apk` it refuses managed execution.
Running an untrusted downloaded APK is not a supported use. A custom native
host, Lua transforms or a profile command-line fallback cannot be attached to
this driver.

Import makes a bounded private copy of the original direct APK (8 MiB maximum)
and checks the compiled manifest, package name and DEX image on the staged file
before committing the normal transactional replacement. No APK entries are
expanded onto host paths. The run path holds the library's normal game file/
save lease and checks the manifest again on the same opened file from which it
loads the code. Unsupported instructions remain execution errors: declaration
checks do not imply a whole app can run. Removing an app leaves saves by default.

Evidence: the actual installed Linux command accepted the original owned APK in
a library with an Arabic/emoji path, ran after the input file was deleted,
logged Seventeen or Five for different arguments, returned to Ready, and kept
both installed bytes and a save after a forced replacement with a different
package ID. Removing the app preserved its save. Broken profiles now make list
return failure without hiding valid entries. The previous native and mixed
Android demos are independent of this driver. The Windows pilot is cross-linked
and artifact-checked, not live-tested on a Windows PC. No ART, GMS, signing,
commercial-game or hardware performance claim.
