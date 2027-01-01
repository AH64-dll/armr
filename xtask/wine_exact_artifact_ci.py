"""Exercise an exact previously tested Windows ZIP on Wine, with owned fixtures.

The Windows executable and DLL files are never rebuilt, patched or replaced.
The only writes are in the disposable Wine prefix and harness-owned libraries.
"""
import argparse
import hashlib
import importlib.util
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

def load_mixed_helpers(source):
    path = source / "tests/migration/auto_mixed_library.py"
    spec = importlib.util.spec_from_file_location("armr_auto_mixed_library", path)
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot load mixed Activity helpers: {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    if module.ROOT.resolve() != source:
        raise SystemExit("mixed Activity helpers do not match --source")
    return module


def require_mixed_run(text, label, helpers, identity, native_calls, guest_logs):
    fields, line = helpers.summary_fields(text)
    expected = {
        "package": identity["package"],
        "logical": identity["logical"],
        "native_calls": native_calls,
        "finished": "true",
        "sessions_opened": "1",
        "load_requests_ok": "1",
        "guest_logs": guest_logs,
    }
    for key, want in expected.items():
        if fields.get(key) != want:
            raise SystemExit(
                f"{label} summary field {key} expected {want!r}, "
                f"got {fields.get(key)!r}\n{text}"
            )
    markers = {helpers.success_marker(item["tag"]) for item in helpers.IDENTITIES.values()}
    if guest_logs == "1":
        want_logs = [helpers.success_marker(identity["tag"])]
        if helpers.guest_log_lines(text) != want_logs:
            raise SystemExit(f"{label} guest markers mismatch\n{text}")
        for marker in markers:
            if marker != want_logs[0] and marker in text:
                raise SystemExit(f"{label} emitted an unexpected identity marker\n{text}")
    else:
        if helpers.guest_log_lines(text):
            raise SystemExit(f"{label} emitted unexpected guest logs\n{text}")
        for marker in markers:
            if marker in text:
                raise SystemExit(f"{label} emitted an unexpected success marker\n{text}")
    return line


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--source", type=Path, required=True)
    p.add_argument("--zip", type=Path, required=True)
    p.add_argument("--sha256", required=True)
    p.add_argument("--render-seconds", type=int, required=True)
    p.add_argument("--gdi-present", choices=("default", "off"), default="default")
    p.add_argument("--callback-trace", choices=("off", "on"), default="off")
    p.add_argument("--import-probe", choices=("off", "required"), default="off")
    p.add_argument("--callback-timing", choices=("off", "required"), default="off")
    args = p.parse_args()
    if (args.import_probe == "required" or args.callback_timing == "required") and args.callback_trace != "on":
        p.error("import probe and shared timing require callback trace on")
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
        # Ordinary mixed Activity path: real source-generated DEX+ARM64 fixture,
        # exact staged payload/save checks, and one altered native library update.
        mixed = load_mixed_helpers(source)
        mixed_normal, mixed_update = work / "mixed-normal", work / "mixed-update"
        mixed_builder = source / "fixtures/migration/dex-activity/build_fixture.py"
        subprocess.run([sys.executable, str(mixed_builder), "--out", str(mixed_normal),
                        "--mixed-call"], check=True, cwd=source, timeout=180)
        subprocess.run([sys.executable, str(mixed_builder), "--out", str(mixed_update),
                        "--mixed-call", "--mixed-addend", "18"],
                       check=True, cwd=source, timeout=180)
        mixed_first = mixed_normal / "owned-dex.apk"
        mixed_second = mixed_update / "owned-dex.apk"
        if not mixed_first.is_file() or not mixed_second.is_file():
            raise SystemExit("Wine mixed Activity fixture build produced no APK")
        with zipfile.ZipFile(mixed_first) as one, zipfile.ZipFile(mixed_second) as two:
            if (set(one.namelist()) != set(two.namelist())
                    or [name for name in one.namelist() if one.read(name) != two.read(name)]
                    != [mixed.ARM64_MEMBER]):
                raise SystemExit("Wine mixed control must change only the guest ARM64 ELF")
        mixed_library = work / "mixed-managed"
        call("mixed-prepare", [cli, "prepare-managed", "--trusted-owned-mixed-apk",
                               win(mixed_first), win(mixed_library)])
        mixed_payload = mixed_library / "payload/base.apk"
        if digest(mixed_payload) != digest(mixed_first):
            raise SystemExit("Wine mixed prepare did not retain the exact payload")
        _, out = call("mixed-run", [cli, "run", "app", "--wait",
                                    "--trusted-owned-mixed-apk"], home=mixed_library)
        require_mixed_run(out, "Wine mixed normal", mixed,
                          mixed.IDENTITIES["original"], "2", "1")
        mixed_sentinel_data = b"harness-owned Wine mixed save sentinel\n"
        mixed_sentinel = mixed_library / "saves" / "wine-mixed-sentinel.txt"
        mixed_sentinel.parent.mkdir(parents=True, exist_ok=True)
        mixed_sentinel.write_bytes(mixed_sentinel_data)
        call("mixed-force-reimport", [cli, "import", "app", win(mixed_second), "--force"],
             home=mixed_library)
        if (digest(mixed_payload) != digest(mixed_second)
                or mixed_sentinel.read_bytes() != mixed_sentinel_data):
            raise SystemExit("Wine mixed update did not install the exact replacement "
                             "or preserve the owned save")
        _, out = call("mixed-updated-run", [cli, "run", "app", "--wait",
                                            "--trusted-owned-mixed-apk"], home=mixed_library)
        require_mixed_run(out, "Wine mixed altered update", mixed,
                          mixed.IDENTITIES["original"], "1", "0")
        with zipfile.ZipFile(mixed_first) as archived:
            mixed_members = [(info.filename, archived.read(info.filename))
                             for info in archived.infolist()]
        if [name for name, _ in mixed_members].count(mixed.ARM64_MEMBER) != 1:
            raise SystemExit("mixed fixture has no unique original ARM64 library member")
        invalid_mixed = work / "mixed-invalid-library.apk"
        mixed.write_apk(invalid_mixed, [
            (name, b"not an ARM64 ELF" if name == mixed.ARM64_MEMBER else data)
            for name, data in mixed_members
        ])
        rc, out = call("mixed-invalid-library-refused",
                       [cli, "import", "app", win(invalid_mixed), "--force"],
                       home=mixed_library, allowed_failure=True)
        if (rc == 0 or not re.search(r"ARM64 ELF header", out, re.I)
                or digest(mixed_payload) != digest(mixed_second)
                or mixed_sentinel.read_bytes() != mixed_sentinel_data):
            raise SystemExit("Wine invalid mixed library was not refused or changed prior data")
        print("ARMR_WINE_MIXED=pass (normal call, altered update without success log, "
              "invalid library refused; harness-owned save)", flush=True)
        # Native guest/ANGLE/D3D path: actual independent authored app, actual
        # packaged Windows host and capture. Not a physical display/speaker.
        subprocess.run([sys.executable, str(source / "examples/signal_garden/build.py")],
                       check=True, cwd=source, timeout=180)
        apk = source / "examples/signal_garden/build/signal_garden.apk"
        native = work / "native"
        call("native-auto-prepare", [cli, "prepare-native", "--trusted-local-apk", win(apk), win(native)])
        frame = native / "frame.bmp"
        print(f"ARMR_WINE_RENDER_BUDGET={args.render_seconds}s (software backend, startup included)", flush=True)
        gdi_active = "0" if args.gdi_present == "off" else "1"
        print(f"ARMR_WINE_GDI_PRESENT_REQUESTED={args.gdi_present}", flush=True)
        print(f"ARMR_WINE_CALLBACK_TRACE_REQUESTED={args.callback_trace}", flush=True)
        print(f"ARMR_WINE_IMPORT_PROBE_REQUESTED={args.import_probe}", flush=True)
        native_rc, out = call("native-game", [cli, "run", "app", "--wait",
                                      f"native-render-timeout={args.render_seconds}"],
                      home=native, allowed_failure=True, timeout=args.render_seconds + 120,
                      extra={"ISOMR_PRESENT_CAPTURE_INDEX":"18", "ISOMR_PRESENT_CAPTURE_BMP":win(frame),
                             "ISOMR_ALLOW_SOFTWARE_GLES":"1", "ISOMR_GDI_PRESENT":gdi_active,
                             "ARMR_NATIVE_CALLBACK_TRACE":"1" if args.callback_trace == "on" else "0",
                             "WINEDEBUG":"+loaddll"})
        observed_gdi = re.findall(r"(?m)^ISOMR_GDI_PRESENT active=([01])\r?$", out)
        if not observed_gdi or set(observed_gdi) != {gdi_active}:
            raise SystemExit(
                f"Wine GDI presentation request {args.gdi_present!r} not confirmed by guest log; "
                f"expected active={gdi_active}, observed {observed_gdi!r}"
            )
        actual_gdi = observed_gdi[0]
        print(f"ARMR_WINE_GDI_PRESENT=requested:{args.gdi_present} actual_active:{actual_gdi} "
              f"mode:{'off/nondefault-direct-presentation' if actual_gdi == '0' else 'default-gdi-presentation'}",
              flush=True)
        begins = re.findall(r"(?m)^ARMR_NATIVE_CALLBACK event=begin gen=(\d+) module_offset=(0x[0-9a-f]+)", out)
        ends = re.findall(r"(?m)^ARMR_NATIVE_CALLBACK event=end gen=(\d+) module_offset=(0x[0-9a-f]+) elapsed_ms=(\d+) result=(\w+)", out)
        watchdog = re.findall(r"(?m)^ARMR_NATIVE_CALLBACK event=watchdog gen=(\d+) elapsed_ms=(\d+) reason=([a-z-]+)", out)
        if args.callback_trace == "on":
            print(f"ARMR_WINE_CALLBACK_TRACE begins={len(begins)} ends={len(ends)} watchdogs={watchdog!r}", flush=True)
            if not begins:
                raise SystemExit("Requested actual native callback trace did not appear")
            if args.import_probe == "required":
                counted = re.findall(r"(?m)^ARMR_NATIVE_CALLBACK event=end gen=(\d+) module_offset=(0x[0-9a-f]+) elapsed_ms=\d+ result=\w+ imports_seen=(\d+)\r?$", out)
                samples = re.findall(r"(?m)^ARMR_NATIVE_CALLBACK event=watchdog gen=(\d+) elapsed_ms=\d+ reason=[a-z-]+ in_flight=(none|raw_syscall|unresolved_import|import)(?: name=([^\r\n]+))?\r?$", out)
                print(f"ARMR_WINE_IMPORT_PROBE completed_callbacks={len(counted)} completed_dispatches={sum(int(n) for _,_,n in counted)} watchdog_samples={samples!r}", flush=True)
                if watchdog and [gen for gen, _, _ in watchdog] != [gen for gen, _, _ in samples]:
                    raise SystemExit("Requested watchdog import snapshot was missing; no diagnostic pass")
                if native_rc == 0 and ([(gen, offset) for gen, offset, _ in counted] != begins
                        or sum(int(n) for _, _, n in counted) == 0):
                    raise SystemExit("Successful native run lacked actual import-dispatch receipts")

            if args.callback_timing == "required":
                from callback_timing_receipts import validate
                phase_ends, phase_watchdogs = validate(out, [(gen, ms) for gen, _, ms, _ in ends],
                    [(gen, ms) for gen, ms, _ in watchdog], native_rc == 0, require_owner_ready=True)
                print(f"ARMR_WINE_CALLBACK_TIMING ends={len(phase_ends)} watchdog_samples={phase_watchdogs!r}", flush=True)
            if native_rc == 0 and (begins != [(gen, offset) for gen, offset, _, _ in ends]
                                  or watchdog or any(outcome != "ok" for _, _, _, outcome in ends)):
                raise SystemExit("Successful native game did not have matched clean callback receipts")
        elif begins or ends or watchdog or "ARMR_NATIVE_CALLBACK_TIMING event=" in out:
            raise SystemExit("Disabled native callback trace unexpectedly emitted receipts")
        if native_rc != 0:
            raise SystemExit(f"Wine native-game failed (exit {native_rc}); no video pass")
        presented = re.findall(r"(?m)^ARMR_NATIVE_ACTIVITY=pass frames=(\d+) exit=\S+ presentation=\S+", out)
        if len(presented) != 1 or int(presented[0]) < 18:
            raise SystemExit(f"Wine actual native presentation count did not reach frame 18: {presented!r}")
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
        if (w, abs(h)) != (1280, 720):
            raise SystemExit(f"Wine guest capture must be 1280x720, got {w}x{abs(h)}")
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
        if actual_gdi == "0":
            print("ARMR_WINE_GDI_PRESENT_SCOPE=conditional off/nondefault Wine guest framebuffer only; "
                  "no visible HWND or physical proof", flush=True)
            print("ARMR_WINE_DIAGNOSTIC_RESULT=pass; conditional off/nondefault Wine guest framebuffer only; "
                  "default Wine gate remains unverified, no visible HWND or physical proof; native Windows hardware and physical audio remain separate",
                  flush=True)
        elif args.callback_trace == "on":
            print("ARMR_WINE_DIAGNOSTIC_RESULT=pass; default GDI with callback tracing on; "
                  "repeat exact uninstrumented default gate before owner release", flush=True)
        else:
            print("ARMR_WINE_RESULT=pass; native Windows hardware and physical audio remain separate", flush=True)

if __name__ == "__main__":
    main()
