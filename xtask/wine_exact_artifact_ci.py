"""Exercise an exact previously tested Windows ZIP on Wine, with owned fixtures.

The Windows executable and DLL files are never rebuilt, patched or replaced.
The only writes are in the disposable Wine prefix and harness-owned libraries.
"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def win(path):
    return "Z:" + str(path.resolve()).replace("/", "\\")

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--source", type=Path, required=True)
    p.add_argument("--zip", type=Path, required=True)
    p.add_argument("--sha256", required=True)
    p.add_argument("--render-seconds", type=int, required=True)
    args = p.parse_args()
    if not 10 <= args.render_seconds <= 120:
        p.error("software Wine render budget must be 10..120 seconds")
    source, archive = args.source.resolve(strict=True), args.zip.resolve(strict=True)
    if digest(archive) != args.sha256:
        raise SystemExit("Exact Windows ZIP digest mismatch")
    print("ARMR_WINE_ARTIFACT_SHA256=" + args.sha256, flush=True)
    print("ARMR_WINE_VERSION=" + subprocess.check_output(["wine", "--version"], text=True).strip(), flush=True)
    print("ARMR_WINE_DISPLAY=" + os.environ.get("DISPLAY", "unset")
          + " renderer=Wine/ANGLE software-or-virtual; no physical hardware", flush=True)
    with tempfile.TemporaryDirectory(prefix="armr-wine-ci-") as raw:
        work = Path(raw)
        extracted = work / "extracted"
        subprocess.run([sys.executable, str(source / "xtask/package_windows_ci.py"),
                        "verify", str(archive), str(extracted)],
                       check=True, cwd=source, timeout=60)
        bundle = extracted / "armr-windows-runtime"
        cli = bundle / "armr.exe"
        # Keep the runner's Python/Android SDK/display variables but do not expose
        # any provider or repository credentials to the Windows process.
        env = {k:v for k,v in os.environ.items()
               if k.upper() not in {"OPENCODE_API_KEY", "GH_TOKEN", "GITHUB_TOKEN"}}
        env.update(WINEPREFIX=str(work / "prefix"), WINEARCH="win64",
                   WINEDLLOVERRIDES="mscoree,mshtml=", WINEDEBUG="-all",
                   LIBGL_ALWAYS_SOFTWARE="1",
                   ARMR_BUILD_DIR=win(bundle),
                   ARMR_AUDIO_HOST_LIBRARY=win(bundle / "armr_audio_host.dll"))

        def call(label, argv, *, home=None, allowed_failure=False, timeout=100, extra=None):
            e = env.copy()
            if home is not None:
                e["ARMR_HOME"] = win(home)
            if extra:
                e.update(extra)
            result = subprocess.run(["wine", *map(str,argv)], cwd=bundle, env=e,
                                    capture_output=True, text=True, errors="replace", timeout=timeout)
            output = result.stdout + "\n" + result.stderr
            print(f"ARMR_WINE_STEP={label} exit={result.returncode}", flush=True)
            print(output, flush=True)
            if result.returncode != 0 and not allowed_failure:
                raise SystemExit(f"Wine stage {label} failed (exit {result.returncode})")
            return result.returncode, output

        call("wine-built-in", ["cmd.exe", "/c", "ver"], timeout=120)
        call("windows-cli-load", [cli, "--help"])
        builder = source / "fixtures/migration/dex-activity/build_fixture.py"
        normal, update = work / "normal", work / "update"
        subprocess.run([sys.executable, str(builder), "--out", str(normal)], check=True)
        subprocess.run([sys.executable, str(builder), "--out", str(update), "--unused-arm64"], check=True)
        first, second = normal / "owned-dex.apk", update / "owned-dex.apk"
        library = work / "managed"
        call("managed-prepare", [cli, "prepare-managed", "--trusted-owned-apk", win(first), win(library)])
        _, out = call("managed-run", [cli, "run", "app", "--wait", "--trusted-owned-apk"], home=library)
        if 'android_log_info tag="ARMR_DEX_OWNED" message="onCreate executed"' not in out or "phase=destroyed_after_finish" not in out:
            raise SystemExit("Wine managed guest log or actual finish missing")
        print("ARMR_WINE_MANAGED=pass", flush=True)
        sentinel = library / "saves" / "owned-test-slot.sav"
        sentinel.write_bytes(b"owned Wine save sentinel")
        call("managed-force-reimport", [cli, "import", "app", win(second), "--force"], home=library)
        if digest(library / "payload/base.apk") != digest(second) or sentinel.read_bytes() != b"owned Wine save sentinel":
            raise SystemExit("Wine replacement did not preserve the owned save or exact payload")
        _, out = call("managed-updated-run", [cli, "run", "app", "--wait", "--trusted-owned-apk"], home=library)
        if 'android_log_info tag="ARMR_DEX_OWNED" message="onCreate executed"' not in out or "phase=destroyed_after_finish" not in out:
            raise SystemExit("Wine updated guest did not execute")
        invalid = work / "partial.apk"
        invalid.write_bytes(b"not an APK")
        rc, out = call("invalid-update-refused", [cli, "import", "app", win(invalid), "--force"],
                       home=library, allowed_failure=True)
        if rc == 0 or digest(library / "payload/base.apk") != digest(second) or sentinel.read_bytes() != b"owned Wine save sentinel":
            raise SystemExit("Wine invalid update corrupted prior data")
        print("ARMR_WINE_READ_WRITE_UPDATE=pass (harness-owned save, not guest file API)", flush=True)
        # Native guest/ANGLE/D3D path: actual independent authored app, actual
        # packaged Windows host and capture. Not a physical display/speaker.
        subprocess.run([sys.executable, str(source / "examples/signal_garden/build.py")],
                       check=True, cwd=source, timeout=180)
        apk = source / "examples/signal_garden/build/signal_garden.apk"
        native = work / "native"
        call("native-auto-prepare", [cli, "prepare-native", "--trusted-local-apk", win(apk), win(native)])
        frame = native / "frame.bmp"
        print(f"ARMR_WINE_RENDER_BUDGET={args.render_seconds}s (software backend, startup included)", flush=True)
        _, out = call("native-game", [cli, "run", "app", "--wait",
                                      f"native-render-timeout={args.render_seconds}"],
                      home=native, timeout=args.render_seconds + 120,
                      extra={"ISOMR_PRESENT_CAPTURE_INDEX":"18", "ISOMR_PRESENT_CAPTURE_BMP":win(frame),
                             "ISOMR_ALLOW_SOFTWARE_GLES":"1", "WINEDEBUG":"+loaddll"})
        if not frame.is_file():
            raise SystemExit("Wine native frame 18 capture missing; no video pass")
        raw = frame.read_bytes()
        if len(raw) < 54 or raw[:2] != b"BM":
            raise SystemExit("Wine native capture missing")
        offset = struct.unpack_from("<I",raw,10)[0]
        w,h = struct.unpack_from("<ii",raw,18)
        bpp = struct.unpack_from("<H",raw,28)[0]
        if not (128 <= w <= 8192 and 128 <= abs(h) <= 8192 and bpp in (24,32)):
            raise SystemExit("Wine guest capture dimensions/format invalid")
        stride = ((w*bpp+31)//32)*4
        if offset < 54 or offset + abs(h)*stride > len(raw):
            raise SystemExit("Wine guest capture truncated")
        colors = {raw[offset+y*stride+x*(bpp//8):offset+y*stride+x*(bpp//8)+3]
                  for y in range(0,abs(h),max(1,abs(h)//40))
                  for x in range(0,w,max(1,w//60))}
        if len(colors)<3 or "ARMR_NATIVE_ACTIVITY_SHUTDOWN=pass" not in out:
            raise SystemExit("Wine native game did not render nonuniform frame and clean shutdown")
        audio_loaded = bool(re.search(r'loaddll.*armr_audio_host\.dll', out, re.I))
        print(f"ARMR_WINE_NATIVE_VIDEO=pass {w}x{abs(h)} sampled_colors={len(colors)}", flush=True)
        print(f"ARMR_WINE_AUDIO_DLL_LOAD={'observed' if audio_loaded else 'not observed'}; physical playback not tested", flush=True)
        print("ARMR_WINE_RESULT=pass; native Windows hardware and physical audio remain separate", flush=True)

if __name__ == "__main__":
    main()
