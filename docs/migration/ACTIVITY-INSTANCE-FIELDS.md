# DF: Android Activity state lives across callbacks

The bounded Rust managed runtime now stores ordinary declared instance fields on the actual Activity. The guest gets Java defaults for int, boolean, byte, char, short, long and View references; fields live through create, resume and clicks in that launch. A new launch starts fresh. Exact DEX declaration/opcode and receiver checks prevent writing unrelated platform fields. Private/final writes are checked. No host pointer or per-app preset is used. Static/volatile fields, float/double fields, general object graphs, full ART and process restoration are not implemented here.

## Try the Panel

1. Linux, from the distribution folder: `./Try-Managed-APK.sh prepare examples/field_panel/panel.apk ./PanelLibrary`.
2. `./Try-Managed-APK.sh run --trusted-owned-apk ./PanelLibrary --interact`.
3. The panel begins navy; first click changes it to amber, the second to jade, and the third requests finish. The colors and state transitions are implemented in `field_panel.java` inside the APK, not the presenter.
4. On Windows, from PowerShell in the distribution folder: `.\Try-Managed-APK.ps1 -Apk .\examples\field_panel\panel.apk -NewLibrary .\PanelLibrary`, then `$env:ARMR_HOME = (Resolve-Path .\PanelLibrary).Path` and `.\bin\armr.exe run app --wait --trusted-owned-apk --interact`. This Windows version is cross-built, not runtime-tested here. Full native Android games still use the separately supplied original prerequisites.

**Reproduction:** the same original javac/D8 APK was refused by DE because its Activity declares instance fields. DF admitted and ran it; the Activity itself verified default values, signed/narrow and 64-bit values, and retained View identity. The actual offscreen SDL presenter delivered three successive mouse-button pairs; the guest logged `fresh navy`, `resumed with same state`, `first amber`, `second jade`, `third closes`, and `destroy retained final state`. Each of three readbacks contained exactly 230,400 pixels matching the guest-selected color (#153258, #dea133, #2b966e); the presenter and guest shut down cleanly after the third tap. Separate otherwise equivalent APKs with static or floating-point storage were refused explicitly, not silently replaced. No claim of a real Google provider, Windows gameplay, general Android field support or commercial game performance.
