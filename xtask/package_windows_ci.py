"""Package the Windows checkpoint's own native outputs, never a guest APK.

Use the ZIP contents themselves for the subsequent hosted guest run. A strict
file allowlist prevents runner data, games, credentials and test executables
from entering the download. The opt-in owned mixed route requires the
PE-validated armr_dynarmic_owned.dll; its import library is not packaged.
Microsoft Visual C++ x64 runtime is a prerequisite. Existing exact older
ordinary packages are verified with the package_windows_ci.py from their own
matching source snapshot.
"""
from hashlib import sha256
from pathlib import Path, PurePosixPath
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "armr-windows-runtime"
REQUIRED = (
    "armr.exe", "ArmrCtrEntryProbe.exe", "ArmrLauncher.exe",
    "armr_audio_host.dll", "armr_dynarmic_owned.dll", "ArmrWebP103.dll",
    "libEGL.dll", "libGLESv2.dll", "lua51.dll", "ogg.dll", "vorbis.dll",
    "vorbisfile.dll",
)
OPTIONAL = ("z.dll", "zlib1.dll", "imgui.dll")
START = """ARMR Windows x64 development checkpoint
Extract into a new folder, with the listed support DLLs next to armr.exe.
Requires Windows x64, a D3D11 graphics driver and Microsoft's official
Visual C++ x64 redistributable. This is not an Android security sandbox.
Use armr.exe --help and armr.exe inspect-routes YOUR.apk --imports for
offline inspection. A narrow supported native-only route can be prepared:
  armr.exe prepare-native --trusted-local-apk YOUR.apk NEW_LIBRARY
An explicitly trusted managed mixed APK can opt in with:
  armr.exe prepare-managed --trusted-owned-mixed-apk YOUR.apk NEW_LIBRARY
In a new Command Prompt, set ARMR_HOME to that new library's absolute path
and ARMR_BUILD_DIR to this extracted directory's absolute path, then run:
  armr.exe run app --wait
for the native-only route, or:
  armr.exe run app --trusted-owned-mixed-apk
for the managed mixed route. The managed mixed route uses the included
armr_dynarmic_owned.dll. --trusted-owned-apk remains Java-only.
Only execute a trusted APK. No APKs or credentials are included.
The adjacent BUILD-COMMIT records the source. SHA256SUMS covers every file.
Hosted runner tests do not verify every APK, physical inputs, real speakers,
commercial games, anti-cheat, hardware performance or Google Play services.
"""


def digest(p):
    with p.open("rb") as f:
        return sha256(f.read()).hexdigest()


def commit():
    return subprocess.check_output(["git", "rev-parse", "--verify", "HEAD"],
                                   cwd=ROOT, text=True).strip()


def put(src, dst, pe=False):
    if not src.is_file() or src.is_symlink() or not src.stat().st_size:
        raise ValueError(f"Missing required file: {src}")
    if pe:
        # Validate the actual hosted x64 PE outputs, not filenames alone.
        with src.open("rb") as f:
            dos = f.read(64)
            if len(dos) != 64 or dos[:2] != b"MZ":
                raise ValueError(f"Not a PE: {src}")
            f.seek(struct.unpack_from("<I", dos, 60)[0])
            nt = f.read(26)
            if (len(nt) != 26 or nt[:4] != b"PE\0\0"
                    or struct.unpack_from("<H", nt, 4)[0] != 0x8664
                    or struct.unpack_from("<H", nt, 24)[0] != 0x20B):
                raise ValueError(f"Not Windows x64 PE32+: {src}")
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)


def pack(build, out, vcpkg, dynarmic, webp):
    from ci_runtime_notices import collect
    with tempfile.TemporaryDirectory(dir=out.parent) as td:
        bundle = Path(td) / PREFIX
        bundle.mkdir()
        for name in REQUIRED:
            put(build / name, bundle / name, pe=True)
        for name in OPTIONAL:
            path = build / name
            # ImGui may be linked dynamically by this exact vcpkg port.
            if not path.is_file() and name == "imgui.dll":
                path = vcpkg / "bin" / name
            if path.is_file():
                put(path, bundle / name, pe=True)
        receipt = build / "armr.exe.sha256"
        if receipt.read_text(encoding="ascii").strip().lower() != digest(bundle / "armr.exe"):
            raise ValueError("CLI receipt differs from packaged CLI")
        put(receipt, bundle / receipt.name)
        for name in ("LICENSE", "NOTICE.md", "Cargo.lock"):
            put(ROOT / name, bundle / name)
        collect(bundle, dynarmic, vcpkg, webp)
        (bundle / "BUILD-COMMIT").write_text(commit() + "\n", encoding="ascii")
        (bundle / "START-HERE.txt").write_text(START, encoding="utf-8")
        paths = sorted(p for p in bundle.rglob("*") if p.is_file())
        (bundle / "SHA256SUMS").write_text("".join(
            f"{digest(p)}  {p.relative_to(bundle).as_posix()}\n" for p in paths),
            encoding="ascii", newline="\n")
        # Open exclusively. Never replace an earlier package.
        with zipfile.ZipFile(out, "x", zipfile.ZIP_DEFLATED, compresslevel=5) as z:
            for p in sorted(bundle.rglob("*")):
                if p.is_file():
                    z.write(p, p.relative_to(bundle.parent).as_posix())
        print(f"Windows runtime package SHA256={digest(out)}")


def verify(archive, dest):
    # Refuse duplicate names/traversal and arbitrary symlink entries. Extraction
    # goes only into a fresh directory; the manifest must cover every file.
    with zipfile.ZipFile(archive) as z:
        names = [i.filename for i in z.infolist()]
        if len(names) != len(set(n.casefold() for n in names)):
            raise ValueError("Duplicate ZIP paths")
        for info in z.infolist():
            name = info.filename
            p = PurePosixPath(name)
            if (p.is_absolute() or len(p.parts) < 2 or p.parts[0] != PREFIX
                    or any(x in (".", "..") or ":" in x for x in p.parts)
                    or "\\" in name or str(p) != name
                    or info.is_dir() or (info.external_attr >> 16) & 0o170000 == 0o120000):
                raise ValueError(f"Unexpected ZIP entry: {name}")
        dest.mkdir()
        z.extractall(dest)
    bundle = dest / PREFIX
    if (bundle / "BUILD-COMMIT").read_text().strip() != commit():
        raise ValueError("Extracted package does not match this checked-out commit")
    expected = {}
    for row in (bundle / "SHA256SUMS").read_text().splitlines():
        h, p = row.split("  ", 1)
        if p in expected:
            raise ValueError("Duplicate manifest path")
        expected[p] = h
    actual = {p.relative_to(bundle).as_posix(): digest(p)
              for p in bundle.rglob("*") if p.is_file() and p.name != "SHA256SUMS"}
    if expected != actual or not all(n in actual for n in REQUIRED):
        raise ValueError("Package checksum manifest mismatch")
    print(f"Verified {len(actual)} packaged files at {commit()}")


if __name__ == "__main__":
    verb, *argv = sys.argv[1:]
    if verb == "pack" and len(argv) == 5:
        pack(*(Path(v).resolve() for v in argv))
    elif verb == "verify" and len(argv) == 2:
        verify(*(Path(v).resolve() for v in argv))
    else:
        raise SystemExit("Usage: package_windows_ci.py pack BUILD ZIP VCPKG DYNARMIC WEBP | verify ZIP FRESH_DIR")
