"""Build owned NativeActivity + actual installed Android NDK native_app_glue."""
import hashlib
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile

here = Path(__file__).resolve().parent
root = here.parents[1]
cxx = runpy.run_path(str(root / "tests/game/build.py"))["compiler"]()
clang = cxx.with_name("clang.exe" if cxx.suffix == ".exe" else "clang")
ndk = cxx.parents[5]
glue = ndk / "sources/android/native_app_glue"
source = glue / "android_native_app_glue.c"
notice = glue / "NOTICE"
if not all(p.is_file() for p in (clang, source, glue / "android_native_app_glue.h", notice)):
    raise SystemExit("The installed NDK must include its official native_app_glue source, header and NOTICE")
out = here / "build"
out.mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=out) as work:
    temp = Path(work)
    manifest = runpy.run_path(str(root / "fixtures/migration/native-activity/build_unsigned_fixture.py"))[
        "make_manifest"](root=ET.parse(here / "AndroidManifest.xml").getroot())
    common = [str(clang), "--target=aarch64-linux-android24", "-std=c11", "-O2", "-fPIC", "-I", str(glue)]
    # Compile the upstream source unmodified, with its debug/configuration
    # logging enabled. No copied implementation or replacement callbacks.
    subprocess.run(common + ["-c", str(source), "-o", str(temp / "glue.o")], check=True)
    subprocess.run(common + ["-Wall", "-Wextra", "-Werror", "-c", str(here / "src/lantern_harbor.c"),
                             "-o", str(temp / "sample.o")], check=True)
    so = temp / "liblantern_harbor.so"
    subprocess.run([str(clang), "--target=aarch64-linux-android24", "-shared", "-Wl,--no-undefined",
                    "-Wl,-soname,liblantern_harbor.so", str(temp / "sample.o"), str(temp / "glue.o"),
                    "-o", str(so), "-landroid", "-lEGL", "-lGLESv2", "-llog"], check=True)
    archive = temp / "lantern_harbor.apk"
    with ZipFile(archive, "w") as apk:
        apk.write(so, "lib/arm64-v8a/liblantern_harbor.so")
        apk.writestr("AndroidManifest.xml", manifest)
        # The library embeds Apache-licensed NDK glue object code. Include
        # the official installed NDK's notice/license alongside that artifact.
        apk.write(notice, "META-INF/android-native-app-glue-NOTICE.txt")
        apk.write(here / "LICENSE-APACHE-2.0.txt", "META-INF/LICENSE-APACHE-2.0.txt")
    shutil.copyfile(so, out / "liblantern_harbor.so")
    archive.replace(out / "lantern_harbor.apk")
    print("Official NDK glue SHA256:", hashlib.sha256(source.read_bytes()).hexdigest())
print(out / "lantern_harbor.apk")
