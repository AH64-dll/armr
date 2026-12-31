"""Provision *public build dependencies*, not private APKs, fixtures or credentials.

Standard GitHub Linux and Windows runners use the same checksum-pinned upstream
DejaVu face. The historical private Linux build used the distro's patched face;
the public build does not claim pixel-for-pixel equivalence with that build.
"""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.request import urlopen
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
ARCHIVE = "https://github.com/dejavu-fonts/dejavu-fonts/releases/download/version_2_37/dejavu-sans-ttf-2.37.zip"
ARCHIVE_SHA = "5c6e497a2f36552cb5ffb112c413a6af39c0f3c47653662b90b4fa6499822fd7"
FONT_SHA = "7da195a74c55bef988d0d48f9508bd5d849425c1770dba5d7bfc6ce9ed848954"
MAX_BYTES = 1024 * 1024

def main():
    with urlopen(ARCHIVE, timeout=40) as response:
        raw = response.read(MAX_BYTES + 1)
    if len(raw) > MAX_BYTES or sha256(raw).hexdigest() != ARCHIVE_SHA:
        raise SystemExit("Unexpected upstream DejaVu archive")
    with ZipFile(BytesIO(raw)) as z:
        font = z.read("dejavu-sans-ttf-2.37/ttf/DejaVuSans.ttf")
    if sha256(font).hexdigest() != FONT_SHA:
        raise SystemExit("Unexpected upstream font")
    dest = ROOT / "crates/armr-dex/resources/DejaVuSans.ttf"
    dest.parent.mkdir(exist_ok=True)
    dest.write_bytes(font)
    with tempfile.TemporaryDirectory() as temp:
        subprocess.run([sys.executable, "-m", "pip", "install", "--disable-pip-version-check",
                        "--only-binary=:all:", "--target", temp, "Pillow==11.3.0"], check=True)
        import os
        env = dict(os.environ, PYTHONPATH=temp)
        subprocess.run([sys.executable, str(ROOT / "xtask/generate_preview_atlas.py"), str(dest),
                        "--atlas-only"], check=True, env=env)
    print("Prepared licensed DejaVu 2.37 font and generated the scratch glyph atlas")

if __name__ == "__main__":
    main()
