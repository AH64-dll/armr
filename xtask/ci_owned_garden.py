"""Build a source-only Android guest and verify its rendered frame on a host runner."""
import argparse
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "examples" / "signal_garden"

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-dir", required=True, type=Path)
    args = parser.parse_args()
    build = args.build_dir.resolve(strict=True)
    cli = build / ("armr.exe" if os.name == "nt" else "armr")
    subprocess.run([sys.executable, str(SRC / "build.py")], cwd=ROOT, check=True, timeout=180)
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        (home / "games").mkdir()
        shutil.copyfile(SRC / "games/signal_garden.profile", home / "games/signal_garden.profile")
        frame = home / "frame.bmp"
        env = dict(os.environ, ARMR_HOME=str(home), ARMR_BUILD_DIR=str(build),
                   ISOMR_PRESENT_CAPTURE_INDEX="18", ISOMR_PRESENT_CAPTURE_BMP=str(frame),
                   ISOMR_ALLOW_SOFTWARE_GLES="1")
        if os.name != "nt":
            env.update(LIBGL_ALWAYS_SOFTWARE="1")
        def run(*argv, timeout):
            subprocess.run([str(cli), *argv], check=True, timeout=timeout, cwd=home, env=env)
        run("import", "signal_garden", str(SRC / "build/signal_garden.apk"), timeout=55)
        run("run", "signal_garden", "--wait", timeout=90)
        raw = frame.read_bytes()
        if len(raw) < 54 or raw[:2] != b"BM":
            raise RuntimeError("No complete BMP captured from the Android guest")
        offset = struct.unpack_from("<I",raw,10)[0]
        w,h = struct.unpack_from("<ii",raw,18)
        bpp = struct.unpack_from("<H",raw,28)[0]
        if not (128 <= w <= 8192 and 128 <= abs(h) <= 8192 and bpp in (24,32)):
            raise RuntimeError(f"Bad capture metadata: {w} x {h} / {bpp}")
        stride = ((w*bpp+31)//32)*4
        if offset < 54 or offset+abs(h)*stride > len(raw):
            raise RuntimeError("Truncated BMP surface")
        colors = {raw[offset+y*stride+x*(bpp//8):offset+y*stride+x*(bpp//8)+3]
                  for y in range(0,abs(h),max(1,abs(h)//40)) for x in range(0,w,max(1,w//60))}
        if len(colors)<3:
            raise RuntimeError("Guest capture appears blank or uniform")
        print(f"Actual ARM64 Signal Garden frame 18: {w} x {abs(h)}, {len(colors)} sampled colors; app exited.")
if __name__=="__main__":
    main()
