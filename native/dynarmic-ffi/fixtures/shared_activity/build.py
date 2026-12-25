"""Build two project-authored Android ARM64 fixture DSOs, no network or APKs.
The root calls a dependency via its genuine PLT. The helper compiles the original
CPU-window fixture unchanged except for an explicit entry-symbol rename.
"""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    for key in ("fixture-source", "base-builder", "native-header", "clang", "lld", "out"):
        ap.add_argument("--" + key, type=Path, required=True)
    ap.add_argument("--with-jni", action="store_true",
                    help="use the original VM/env+callback fixture in the dependency")
    a = ap.parse_args()
    if a.out.exists():
        ap.error("output directory must not exist")
    # The base builder checks the published original Android header digest and
    # static ABI offsets; it takes an explicit compiler and performs no downloads.
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        guest = d / "guest"
        guest.mkdir()
        source = a.base_builder.with_name("jni_lifecycle.c") if a.with_jni else a.fixture_source / "activity.c"
        src = source.read_bytes()
        prefix = b"#define ANativeActivity_onCreate armr_dependency_create\n"
        if a.with_jni:
            prefix += b"#define JNI_OnLoad armr_dependency_onload\n"
        (guest / "activity.c").write_bytes(prefix + src)
        shutil.copyfile(a.fixture_source / "pattern.h", guest / "pattern.h")
        helper = d / "libarmrfixture.so"
        root = d / "root.so"
        subprocess.run([sys.executable, str(a.base_builder), "--source-dir", str(guest),
                        "--native-header", str(a.native_header), "--clang", str(a.clang),
                        "--lld", str(a.lld), "--out", str(helper)], check=True)
        obj = d / "root.o"
        subprocess.run([str(a.clang), *(["-DARMR_SHARED_JNI"] if a.with_jni else []),
                        "--target=aarch64-linux-android26", "-ffreestanding",
                        "-nostdinc", "-O1", "-fPIC", "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
                        "-std=c11", "-c", str(HERE / "facade.c"), "-o", str(obj)], check=True)
        subprocess.run([str(a.lld), "-shared", "--hash-style=sysv", "-z", "max-page-size=4096",
                        "-soname", "root.so", "--allow-shlib-undefined", "--no-as-needed",
                        "-o", str(root), str(obj), str(helper)], check=True)
        a.out.mkdir()
        for path in (root, helper):
            shutil.copyfile(path, a.out / path.name)
            print(path.name, hashlib.sha256(path.read_bytes()).hexdigest())
        print("original " + source.name, hashlib.sha256(src).hexdigest())

if __name__ == "__main__":
    main()
