"""Make an offline, auditable Windows x64 managed-pilot ZIP."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import struct
import subprocess
import zipfile

parser = argparse.ArgumentParser(description=__doc__)
for arg in ("exe", "apks", "rust_licenses", "mingw_notices", "output"):
    parser.add_argument("--" + arg.replace("_", "-"), dest=arg, type=Path, required=True)
args = parser.parse_args()
root = Path(__file__).resolve().parents[2]
site = Path(__file__).resolve().parent
files = {}
def add(name, data):
    if name in files:
        raise ValueError("duplicate " + name)
    files[name] = data

pe = args.exe.read_bytes()
if len(pe) < 64 or pe[:2] != b"MZ":
    raise ValueError("missing DOS header")
off = struct.unpack_from("<I", pe, 0x3c)[0]
if (pe[off:off + 4] != b"PE\0\0" or struct.unpack_from("<H", pe, off+4)[0] != 0x8664
        or struct.unpack_from("<H", pe, off+24)[0] != 0x20b
        or struct.unpack_from("<H", pe, off+24+68)[0] != 3):
    raise ValueError("expected a Windows x86-64 console PE32+")
add("bin/armr.exe", pe)
for name in ("paper-lantern.apk", "paper-counter.apk", "paper-helpers.apk", "prism-family.apk"):
    p = args.apks / name
    with zipfile.ZipFile(p) as archive:
        if archive.testzip() or not {"AndroidManifest.xml", "classes.dex"} <= set(archive.namelist()):
            raise ValueError("invalid owned APK at " + str(p))
    add("examples/" + name, p.read_bytes())
for name in ("Run-Counter-Four.cmd", "Run-Paper-Lantern.cmd", "Run-Paper-Helpers.cmd", "Run-Paper-Library.cmd", "Run-Prism-Lantern.cmd", "START-HERE.txt"):
    add(name, (site / name).read_text().replace("\n", "\r\n").encode("utf-8"))
add("docs/WINDOWS-MANAGED-PILOT.md", (root / "docs/migration/WINDOWS-MANAGED-PILOT.md").read_bytes())
add("docs/APP-DEFINED-DEX-CALLS.md", (root / "docs/migration/APP-DEFINED-DEX-CALLS.md").read_bytes())
add("docs/MANAGED-APP-LIBRARY.md", (root / "docs/migration/MANAGED-APP-LIBRARY.md").read_bytes())
add("games/prism.profile", (root / "fixtures/migration/dex-activity/prism.profile").read_bytes())
add("docs/MANAGED-CLASS-FAMILY.md", (root / "docs/migration/MANAGED-CLASS-FAMILY.md").read_bytes())
add("games/paper.profile", (root / "fixtures/migration/dex-activity/paper.profile").read_bytes())
add("LICENSE", (root / "LICENSE").read_bytes())
add("Cargo.lock", (root / "Cargo.lock").read_bytes())
add("BUILD-COMMIT", subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root))
deps = subprocess.check_output(["cargo", "tree", "--locked", "--offline", "--target",
    "x86_64-pc-windows-gnu", "-p", "armr-cli", "--features", "import-apk", "-e", "normal",
    "--prefix", "none", "--format", "{p}"], text=True, cwd=root)
registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/src"
versions = set()
for line in deps.splitlines():
    if str(root) in line:
        continue
    m = re.fullmatch(r"([\w.-]+) v([\w.+-]+)(?: .*)?", line.strip())
    if not m:
        raise ValueError("unrecognized cargo tree line: " + line)
    versions.add("-".join(m.groups()))
for version in sorted(versions):
    candidates = sorted(registry.glob("*/" + version))
    if not candidates:
        raise ValueError("missing cached license sources: " + version)
    crate = candidates[0]
    licenses = sorted(p for p in crate.rglob("*") if p.is_file()
        and any(p.name.upper().startswith(s) for s in ("LICENSE", "COPYING", "NOTICE")))
    if not licenses and version == "winapi-x86_64-pc-windows-gnu-0.4.0":
        # This published import-libraries subcrate omits the workspace license
        # files. It declares MIT/Apache-2.0 from the same winapi-rs repository.
        # Retain its own metadata plus the checked-in upstream license texts.
        manifest = (crate / "Cargo.toml").read_bytes()
        if b'license = "MIT/Apache-2.0"' not in manifest or b'https://github.com/retep998/winapi-rs' not in manifest:
            raise ValueError("winapi import library metadata no longer matches")
        add("licenses/crates/" + version + "/manifest.toml", manifest)
        for name in ("LICENSE-APACHE", "LICENSE-MIT"):
            add("licenses/crates/" + version + "/" + name, (crate.parent / "winapi-0.3.9" / name).read_bytes())
        continue
    if not licenses:
        raise ValueError("missing crate license: " + version)
    for src in licenses:
        add("licenses/crates/" + version + "/" + src.relative_to(crate).as_posix(), src.read_bytes())
add("licenses/CRATES.txt", ("\n".join(sorted(versions)) + "\n").encode())
for name in ("COPYRIGHT", "LICENSE-APACHE", "LICENSE-MIT"):
    add("licenses/rust/" + name, (args.rust_licenses / name).read_bytes())
for pkg in ("mingw-w64-common", "gcc-mingw-w64-x86-64-posix-runtime"):
    add("licenses/mingw/" + pkg + "-copyright", (args.mingw_notices / pkg / "copyright").read_bytes())
add("SHA256SUMS", "".join(hashlib.sha256(b).hexdigest() + "  " + n + "\n"
    for n,b in sorted(files.items())).encode())
with zipfile.ZipFile(args.output, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for n,b in sorted(files.items()):
        z.writestr("ARMR-Windows-x64-Managed-Pilot/" + n, b)
print(str(args.output), len(files) - 1, "hashed members")
