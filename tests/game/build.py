"""Compile only ARMR's checked-in game.cpp with the installed Android NDK."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent


def compiler():
    windows = os.name == "nt"
    paths = [Path(os.environ[k]) for k in ("ANDROID_NDK_HOME", "ANDROID_NDK_ROOT")
             if os.environ.get(k)]
    if not paths:
        sdk = Path(os.environ.get("ANDROID_HOME", Path.home() / "Android" / "Sdk"))
        versions = (v for v in (sdk / "ndk").glob("*") if all(n.isdecimal() for n in v.name.split(".")))
        paths = sorted(versions, key=lambda v: tuple(map(int, v.name.split("."))), reverse=True)
    for ndk in paths:
        host = "windows-x86_64" if windows else "linux-x86_64"
        binary = ndk / "toolchains/llvm/prebuilt" / host / "bin" / ("clang++.exe" if windows else "clang++")
        if binary.is_file():
            return binary
    raise SystemExit("No native x86-64 Linux/Windows Android NDK compiler. Set ANDROID_NDK_HOME.")


def main():
    build = HERE / "build"
    package = build / "package"
    guest = package / "lib/arm64-v8a/libarmrtest.so"
    guest.parent.mkdir(parents=True, exist_ok=True)
    tool = compiler()
    print("ARM64 Android API 24 guest compiler:", tool, flush=True)
    subprocess.run([str(tool), "--target=aarch64-linux-android24", "-std=c++20", "-O2", "-Wall",
                    "-Wextra", "-Werror", "-fPIC", "-shared", "-Wl,-soname,libarmrtest.so",
                    "-Wl,--no-undefined", "-static-libstdc++", "src/game.cpp", "-o", str(guest),
                    "-landroid", "-lGLESv2", "-lOpenSLES", "-llog", "-ldl"], cwd=HERE, check=True)
    members = [guest]
    for src in sorted((HERE / "assets").glob("*")):
        if src.is_file():
            dst = package / "assets" / src.name
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dst)
            members.append(dst)
    # Do not import any leftover package-directory files. Publish only a
    # completed ZIP containing the just-built DSO and the checked-in assets.
    with tempfile.TemporaryDirectory(dir=build) as temporary:
        archive = Path(temporary) / "testgame.apk"
        with zipfile.ZipFile(archive, "w") as apk:
            for member in members:
                apk.write(member, member.relative_to(package).as_posix())
        archive.replace(build / "testgame.apk")
    print("Built", build / "testgame.apk")


if __name__ == "__main__":
    main()
