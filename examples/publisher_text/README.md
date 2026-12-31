# A publisher-built Android TextView, no rebuilt or injected DEX

Two unchanged Apache-2.0 APKs by Vasya Drobushkov, from [krossovochkin/SmallestAPK at c6e1063](https://github.com/krossovochkin/SmallestAPK/tree/c6e1063d8b6c3b3ad852db534a8ccd63b877e92e). The complete upstream app creates a TextView, calls setText(android.R.string.ok), and attaches it. Neither APK includes resources, a screenshot, network permission, native libraries, or an ARMR profile. No signing key is needed or included. These are two distributions of one independent example, not two different games. See UPSTREAM-LICENSE and Apache-2.0.

- k-aapt-release.apk — 2,871 bytes, SHA-256 cf6e5505f633ac6df66580c81f9100b253ed336ff6555ee1ed6adbe446b6145d.
- k-release.apk — 2,980 bytes, SHA-256 4cd031dca892b0434274af0dee6f07cacc9163a5b685ba0f363f5642e0374318.

From the extracted development package, create a fresh library:
`./Try-Managed-APK.sh prepare ./examples/publisher_text/k-release.apk ./my-text`
Then `ARMR_RESOURCE_LOCALE=ar-EG ./Try-Managed-APK.sh run --trusted-owned-apk ./my-text --show-view`. The English default reads OK; the Android framework's Egyptian Arabic fallback is حسنًا. This is an ARMR content preview, not Android system chrome or platform-pixel parity. On Windows PowerShell, use `.\Try-Managed-APK.ps1 -Apk .\examples\publisher_text\k-release.apk -NewLibrary .\my-text`, then `$env:ARMR_RESOURCE_LOCALE="ar-EG"` and `.\Try-Managed-APK.ps1 -Library .\my-text -RunTrustedOwnedApp -ShowView`. Native Windows execution remains unverified.
