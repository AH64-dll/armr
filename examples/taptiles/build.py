"""Build ARMR's second, independent native app; no game download or Android signing key."""
from pathlib import Path
import runpy
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile

here=Path(__file__).resolve().parent
root=here.parents[1]
compiler=runpy.run_path(str(root/"tests/game/build.py"))["compiler"]()
manifest=runpy.run_path(str(root/"fixtures/migration/native-activity/build_unsigned_fixture.py"))["make_manifest"](root=ET.parse(here/"AndroidManifest.xml").getroot())
out=here/"build"
out.mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=out) as work:
    stage=Path(work)
    so=stage/"libtaptiles.so"
    palette=stage/"libtaptiles_palette.so"
    subprocess.run([str(compiler),"--target=aarch64-linux-android24","-std=c++17","-O2","-Wall","-Wextra","-Werror","-fPIC","-shared","-fno-exceptions","-fno-rtti","-nostdlib++","-Wl,--no-undefined","-Wl,-soname,libtaptiles.so",str(here/"src/taptiles.cpp"),"-o",str(so),"-lGLESv2","-llog","-ldl"],check=True)
    subprocess.run([str(compiler),"--target=aarch64-linux-android24","-std=c++17","-O2","-Wall","-Wextra","-Werror","-fPIC","-shared","-fno-exceptions","-fno-rtti","-nostdlib++","-Wl,--no-undefined","-Wl,-soname,libtaptiles_palette.so",str(here/"src/palette.cpp"),"-o",str(palette)],check=True)
    archive=stage/"taptiles.apk"
    with ZipFile(archive,"w") as z:
        z.write(so,"lib/arm64-v8a/libtaptiles.so")
        z.write(palette,"lib/arm64-v8a/libtaptiles_palette.so")
        z.writestr("AndroidManifest.xml",manifest)
    archive.replace(out/"taptiles.apk")
print(out/"taptiles.apk")
