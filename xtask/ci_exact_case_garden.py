"""CI: guest-verified exact-case native APK assets and a real rendered frame."""
import argparse, os, re, struct, subprocess, sys, tempfile, warnings
from zipfile import ZipFile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "examples" / "signal_garden"

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--build-dir", required=True, type=Path)
    build = ap.parse_args().build_dir.resolve(strict=True)
    cli = build / ("armr.exe" if os.name == "nt" else "armr")
    subprocess.run([sys.executable, str(SRC / "build.py"), "--exact-case"],
                   cwd=ROOT, check=True, timeout=180)
    apk = SRC / "build/signal_garden-exact-case.apk"
    with tempfile.TemporaryDirectory() as t:
        tmp = Path(t); home = tmp / "library"; frame = tmp / "frame.bmp"
        subprocess.run([str(cli), "inspect-routes", str(apk), "--imports"],
                       cwd=tmp, check=True, timeout=55)
        subprocess.run([str(cli), "prepare-native", "--trusted-local-apk",
                        str(apk), str(home)], cwd=tmp, check=True, timeout=55)
        payload = home / "payload"
        def checked_backing():
            index = payload / ".armr-virtual-assets-v1"
            data = payload / ".armr-virtual-assets-data-v1"
            if not index.is_file() or not data.is_dir() or (payload / "assets").exists() or (payload / "res").exists():
                raise RuntimeError("Case-distinct APK was not privately numbered")
            expected = [f"{i:08x}" for i in range(8)]
            if sorted(x.name for x in data.iterdir()) != expected:
                raise RuntimeError("Unexpected virtual asset backing members")
            # Inspect actual copied bytes independently of the index's reader.
            with ZipFile(apk) as z:
                for i, name in enumerate(sorted(n for n in z.namelist() if n.startswith(("assets/","res/")))):
                    if (data / f"{i:08x}").read_bytes() != z.read(name):
                        raise RuntimeError("Virtual backing name/order/content mismatch")
        checked_backing()
        strict = tmp / "strict-stage"
        refused = subprocess.run([str(cli), "stage-apk", "--authorized-local-apk", str(apk), str(strict)],
                                 cwd=tmp, capture_output=True, timeout=55)
        if refused.returncode == 0 or strict.exists():
            raise RuntimeError("Ordinary host extraction admitted case-distinct names")
        saves = home / "saves"
        saves.mkdir(exist_ok=True)
        sentinel = saves / "virtual-proof.save"
        sentinel.write_bytes(b"owned-disposable-save")
        def snapshot():
            return {str(f.relative_to(home)): f.read_bytes()
                    for d in (payload,saves) for f in d.rglob("*") if f.is_file()}
        before = snapshot()
        with ZipFile(apk) as original:
            for label, name in [("duplicate","assets/ProbeStored.bin"),
                                ("nonvirtual-alias","ANDROIDMANIFEST.XML"),
                                ("directory-alias","assets/nested/other.bin"),
                                ("reserved",".ARMR-VIRTUAL-ASSETS-V1"),
                                ("traversal","assets/../outside")]:
                wrong = tmp / (label + ".apk")
                with ZipFile(wrong,"w") as modified:
                    for zi in original.infolist():
                        modified.writestr(zi, original.read(zi))
                    with warnings.catch_warnings():
                        warnings.simplefilter("ignore", UserWarning)
                        modified.writestr(name,b"negative")
                dest = tmp / (label + "-refused")
                result = subprocess.run([str(cli),"prepare-native","--trusted-local-apk",str(wrong),str(dest)],
                                        cwd=tmp,capture_output=True,timeout=55)
                if result.returncode == 0 or dest.exists():
                    raise RuntimeError("Unsafe exact-case negative not refused: "+label)
                forced = subprocess.run([str(cli),"import","app",str(wrong),"--force"],
                                        cwd=home,env=dict(os.environ,ARMR_HOME=str(home)),
                                        capture_output=True,timeout=55)
                if forced.returncode == 0 or snapshot() != before:
                    raise RuntimeError("Unsafe forced update changed payload/save: "+label)
        # A successful normal import update through the same generic route is
        # required too; keep the fixture's exact expected consumed bytes.
        updated=tmp/"updated.apk"
        with ZipFile(apk) as original, ZipFile(updated,"w") as replacement:
            for zi in original.infolist():
                data=original.read(zi)
                if zi.filename=="res/A.xml": data=b"changed-unused-resource-upper"
                replacement.writestr(zi,data)
        subprocess.run([str(cli),"import","app",str(updated),"--force"], cwd=home,
                       env=dict(os.environ,ARMR_HOME=str(home)),check=True,timeout=55)
        if sentinel.read_bytes()!=b"owned-disposable-save":
            raise RuntimeError("Accepted virtual update lost save data")
        apk=updated
        checked_backing()
        print("Exact-case package: all eight numbered backing entries verified, strict extraction plus five cold and forced unsafe variants refused, valid update retained save")
        env = dict(os.environ, ARMR_HOME=str(home), ARMR_BUILD_DIR=str(build),
                   ISOMR_PRESENT_CAPTURE_INDEX="18",
                   ISOMR_PRESENT_CAPTURE_BMP=str(frame),
                   ISOMR_ALLOW_SOFTWARE_GLES="1", ARMR_REPORT_MEMORY_PATH="1")
        if os.name != "nt": env["LIBGL_ALWAYS_SOFTWARE"] = "1"
        result = subprocess.run(
            [str(cli), "run", "app", "--wait", "native-render-timeout=2"],
            cwd=home, env=env, capture_output=True, text=True,
            encoding="utf-8", errors="replace", timeout=90)
        print(result.stdout, end="", flush=True)
        print(result.stderr, end="", file=sys.stderr, flush=True)
        result.check_returncode()
        trace = result.stdout + "\n" + result.stderr
        ok = re.findall(
            r"(?m)^I/armr: ARMR_EXACT_CASE result=ok stored_fd=2 "
            r"compressed_fd_refused=2 listed=5 wrong_case_misses=8$", trace)
        if len(ok) != 1 or "ARMR_EXACT_CASE result=fail" in trace or "ARMR_NATIVE_ACTIVITY_SHUTDOWN=pass" not in trace:
            raise RuntimeError("Guest exact-case AAssetManager probe failed")
        raw = frame.read_bytes()
        if len(raw) < 54 or raw[:2] != b"BM":
            raise RuntimeError("No complete BMP captured from guest")
        offset = struct.unpack_from("<I", raw, 10)[0]
        w, h = struct.unpack_from("<ii", raw, 18)
        bpp = struct.unpack_from("<H", raw, 28)[0]
        if not (128 <= w <= 8192 and 128 <= abs(h) <= 8192 and bpp in (24, 32)):
            raise RuntimeError(f"Bad capture metadata: {w} x {h} / {bpp}")
        stride = ((w * bpp + 31) // 32) * 4
        if offset < 54 or offset + abs(h) * stride > len(raw):
            raise RuntimeError("Truncated BMP surface")
        colors = {raw[offset + y * stride + x * (bpp // 8):
                      offset + y * stride + x * (bpp // 8) + 3]
                  for y in range(0, abs(h), max(1, abs(h) // 40))
                  for x in range(0, w, max(1, w // 60))}
        if len(colors) < 3:
            raise RuntimeError("Guest capture appears blank or uniform")
        print(f"Exact-case alias AAssetManager probe passed; actual frame {w} x {abs(h)}, "
              f"{len(colors)} sampled colors; guest exited normally.")

if __name__ == "__main__":
    main()
