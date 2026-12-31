# AZ: Windows x64 managed-activity package

A real standalone Windows console executable is now delivered for the **bounded
Rust managed-activity path**. This is a separate package from the Linux native
ARM64 game runtime. It does not require Dynarmic, ANGLE, Wine, the Android SDK
or a Rust installation on the target PC. No commercial APKs or Google services.

Cross-build on Linux with the project's Rust 1.85.1 toolchain, installed
x86_64-pc-windows-gnu standard library, and MinGW-w64 GCC:

    cargo build --offline --locked --release --target x86_64-pc-windows-gnu -p armr-cli --features import-apk
    x86_64-w64-mingw32-strip --strip-unneeded -o armr.exe target/x86_64-pc-windows-gnu/release/armr.exe

For non-system MinGW installs set CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER
to the target GCC executable. Both included APKs are the unchanged original D8
builds from AX/AY; see fixtures/migration/dex-activity/build_d8_app.py.
Packaging runs from the repository with packaging/windows-managed/package.py
(see --help). No compilation or external downloads occur inside that packager.

The inspected PE32+ executable is an x64 console program. Its import table
contains Windows system DLLs only: KERNEL32, NTDLL, USER32, MSVCRT,
bcryptprimitives and api-ms-win-core-synch-l1-2-0, case-insensitive. It does
not import libgcc, libstdc++ or libwinpthread. Start on a modern x64 Windows
installation. Native Windows execution, SmartScreen behavior and hardware have
not been verified. The available Linux machine's Wine 10 server failed during
startup before running any target process (including its built-in version
command). This is not evidence of success or failure on a Windows installation.

The two entry scripts work by selecting ordinary file paths for the bundled
Android activities; they do not synthesize their reported output. In the
matching Linux build, exactly the same counter APK follows different DEX
branches with different integer arguments. The point of the Windows package
is to make this small, explicit feature testable now, not to imply that a full
Windows Android runtime is finished.
