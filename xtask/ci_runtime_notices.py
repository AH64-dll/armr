"""Collect actual bundled dependency notices from the pinned build workspace."""
from pathlib import Path
import os
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def copy(src, dst):
    if not src.is_file() or src.stat().st_size == 0:
        raise ValueError(f"Missing dependency notice: {src}")
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)


def collect(bundle, dynarmic, vcpkg=None, webp=None):
    lic = bundle / "LICENSES"
    for p in (ROOT / "LICENSES").rglob("*"):
        if p.is_file():
            copy(p, lic / "ARMR" / p.relative_to(ROOT / "LICENSES"))
    for name in ("LICENSE.txt", "externals/fmt/LICENSE.rst",
                 "externals/mcl/LICENSE", "externals/robin-map/LICENSE",
                 "externals/xbyak/COPYRIGHT", "externals/zydis/LICENSE",
                 "externals/zycore/LICENSE"):
        copy(dynarmic / name, lic / "dynarmic" / name)
    if vcpkg is not None:
        for name in ("angle", "luajit", "libvorbis", "libogg", "zlib", "imgui"):
            copy(vcpkg / "share" / name / "copyright", lic / "vcpkg" / name / "copyright")
        for p in sorted((vcpkg / "share").glob("*/copyright")):
            copy(p, lic / "vcpkg" / p.parent.name / "copyright")
    if webp is not None:
        for name in ("COPYING", "PATENTS"):
            copy(webp / name, lic / "libwebp" / name)

    collect_crate_notices(lic)


def collect_crate_notices(lic, target=None):
    # Cargo tree is for the actual host and features used by the build,
    # not all targets; all package source is already in the build cache.
    cmd = ["cargo", "tree", "--locked", "--offline", "-e", "normal",
           "--prefix", "none", "--format", "{p}", "--features", "armr-cli/import-apk"]
    if target is not None:
        cmd.extend(("--target", target))
    for package in ("armr-runtime", "armr-audio-host", "armr-cli"):
        cmd.extend(("-p", package))
    rows = subprocess.check_output(cmd, cwd=ROOT, text=True).splitlines()
    cache = Path(os.environ.get("CARGO_HOME", str(Path.home() / ".cargo"))) / "registry" / "src"
    versions = set()
    for row in rows:
        if not row.strip() or str(ROOT) in row:
            continue
        m = re.fullmatch(r"([\w.-]+) v([\w.+-]+)(?: .*)?", row.strip())
        if not m:
            raise ValueError(f"Unrecognized Cargo dependency: {row}")
        versions.add("-".join(m.groups()))
    for version in sorted(versions):
        found = sorted(cache.glob("*/" + version))
        if len(found) != 1:
            raise ValueError(f"Missing/ambiguous crate directory: {version}")
        cr = found[0]
        dest = lic / "crates" / version
        texts = [p for p in cr.iterdir() if p.is_file()
                 and p.name.upper().startswith(("LICENSE", "NOTICE", "COPYING", "COPYRIGHT"))]
        # Known upstream crates without their own root license file.
        if not texts and version in ("dasp_sample-0.11.0", "jni-sys-macros-0.4.1"):
            notices = ROOT / "packaging/windows-native/notices" / version
            for name in ("LICENSE-MIT", "SOURCE.txt"):
                copy(notices / name, dest / name)
        elif not texts and version == "winapi-x86_64-pc-windows-gnu-0.4.0":
            for name in ("LICENSE-APACHE", "LICENSE-MIT"):
                copy(cr.parent / "winapi-0.3.9" / name, dest / name)
        elif not texts:
            # Some crates place their license under a license directory.
            texts = [p for p in cr.rglob("*") if p.is_file()
                     and p.name.upper().startswith(("LICENSE", "NOTICE", "COPYING", "COPYRIGHT"))]
            if not texts:
                raise ValueError(f"No upstream dependency notice: {version}")
        for p in texts:
            copy(p, dest / p.relative_to(cr))
    (lic / "CRATES.txt").write_text("\n".join(sorted(versions)) + "\n", encoding="utf-8")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Usage: ci_runtime_notices.py BUNDLE DYNARMIC_SOURCE")
    collect(*(Path(v).resolve() for v in sys.argv[1:]))
