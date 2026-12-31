#!/usr/bin/env python3
"""Compile pinned upstream controller example and engine source into a local unsigned Android APK."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

root = Path(__file__).resolve().parent
args = argparse.ArgumentParser()
args.add_argument("--source", required=True, type=Path,
                  help="Contains raylib/ source locked in sources.json; no downloads.")
args.add_argument("--ndk", required=True, type=Path)
args.add_argument("--aapt2", required=True, type=Path)
args.add_argument("--android-jar", required=True, type=Path)
args.add_argument("--out", required=True, type=Path)
a = args.parse_args()
for name, entry in json.loads((root / "sources.json").read_text()).items():
    for rel, digest in entry["files"].items():
        f = a.source / name / rel
        if not f.is_file() or hashlib.sha256(f.read_bytes()).hexdigest() != digest:
            raise SystemExit(f"Expected pinned source {name}/{rel} from {entry['revision']}")
src = a.source / "raylib/src"
glue = a.ndk / "sources/android/native_app_glue"
cc = a.ndk / "toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang"
def run(*cmd):
    subprocess.run([str(x) for x in cmd], check=True)
with tempfile.TemporaryDirectory() as scratch:
    tmp = Path(scratch)
    flags = ["-std=gnu99", "-O2", "-fPIC", "-fvisibility=hidden", "-ffunction-sections",
             "-fdata-sections", "-I", src, "-I", glue, "-DPLATFORM_ANDROID", "-DGRAPHICS_API_OPENGL_ES2",
             "-DEXTERNAL_CONFIG_FLAGS", "-DSUPPORT_MODULE_RSHAPES", "-DSUPPORT_MODULE_RTEXTURES",
             "-DSUPPORT_STANDARD_FILEIO", "-DSUPPORT_FILEFORMAT_PNG", "-DSUPPORT_TEXT_MANIPULATION", "-DSUPPORT_MODULE_RTEXT", "-DSUPPORT_DEFAULT_FONT", "-DSUPPORT_TRACELOG"]
    units = [src / (s + ".c") for s in ("rcore", "rshapes", "rtext", "rtextures", "utils")]
    units.extend((a.source / "raylib/examples/core/core_input_gamepad.c", glue / "android_native_app_glue.c"))
    objects = []
    for unit in units:
        obj = tmp / (unit.stem + ".o")
        # The NDK glue exports the NativeActivity entry. Do not hide it at link time.
        f = [v for v in flags if v != "-fvisibility=hidden"] if unit.parent == glue else flags
        run(cc, *f, "-c", unit, "-o", obj)
        objects.append(obj)
    lib = tmp / "libcontroller.so"
    run(cc, "-shared", *objects, "-Wl,--gc-sections,--no-undefined,-soname,libcontroller.so",
        "-landroid", "-lEGL", "-lGLESv2", "-llog", "-lm", "-ldl", "-o", lib)
    run(a.aapt2, "link", "-I", a.android_jar, "--manifest", root / "AndroidManifest.xml",
        "--min-sdk-version", "24", "--target-sdk-version", "28", "-o", a.out)
    with zipfile.ZipFile(a.out, "a") as z:
        z.write(lib, "lib/arm64-v8a/libcontroller.so", compress_type=zipfile.ZIP_DEFLATED)

        for name in ("ps3.png","xbox.png"):
            z.write(a.source/("raylib/examples/core/resources/"+name), "assets/resources/"+name, compress_type=zipfile.ZIP_DEFLATED)
