# DA: Android app-defined offline mode

A bounded Java Activity can now call getPackageName, getPackageManager and
getPackageInfo(name, 0). Only the current application is installed in this
single-APK view. Its PackageInfo.versionCode and getLongVersionCode() come
from its own binary manifest. There is no Play provider, signed-in account,
certification or entitlement here. For an absent package the guest receives
the checked Android NameNotFoundException, not a fake success. Framework
resource lookups and unsupported package flags remain explicitly unsupported.

The Rust DEX loader reads bounded try-item spans and typed/catch-all handler
lists, validates code boundaries, handles move-exception, and propagates
modeled exceptions across app calls and explicit rethrows. Missing app
resources use the RuntimeException hierarchy, not the checked package-error
hierarchy. Broad VM exceptions, arbitrary Android methods, arbitrary package
flags, multi-app visibility and ART bytecode verification are not provided.

## Try it (Linux development archive)

    ./Try-Managed-APK.sh prepare examples/managed_lantern/offline-catalog.apk ./MyCatalog
    ./Try-Managed-APK.sh run --trusted-owned-apk ./MyCatalog
    ./Try-Managed-APK.sh run --trusted-owned-apk ./MyCatalog --int-extra mode 1

This is original Java compiled with javac + Google's D8 3.3.28 (bundletool
1.18.3) and placed in a real unsigned offline test APK. The old CZ binary
refuses the identical APK. DA reads version 41 using both Android APIs. The
APK itself detects missing Play services, catches the specific checked
exception, rethrows it to an AndroidException handler, chooses its own offline
behavior, calls finish and shuts down. Mode 1 also catches a missing private
resource. Mode 2 (package signature flags) and mode 3 (a framework string)
must be refused rather than mistaken for guest-catchable absence.

To rebuild the APK, run fixtures/migration/dex-activity/build_d8_app.py
--d8-classpath /path/to/bundletool-all-1.18.3.jar --variant offline-catalog
--output ./offline-catalog.apk. Only app bytecode is packaged; the compile
stubs are not distributed as Android services.

This is a managed Rust launcher change, not a new native GPU or audio host.
Linux guest behavior was exercised; a Windows cross-build is not a native
Windows trial. No commercial game or Google service was executed.
