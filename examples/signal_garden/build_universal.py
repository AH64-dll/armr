"""Pack the owned Signal Garden native APK as a genuine bundletool universal APK set.

Needed only to rebuild the example, not to import/play it. Uses no account or Play
service. A disposable Java user home keeps any automatically generated debug
signing keys outside the project and package. No prebuilt tools are distributed.
"""
import argparse
from pathlib import Path
import subprocess
import tempfile
import zipfile

a = argparse.ArgumentParser(description=__doc__)
for option in ("apk", "bundletool", "aapt2", "framework-res", "output"):
    a.add_argument("--" + option, type=Path, required=True)
args = a.parse_args()
output = args.output.resolve()
if output.exists():
    a.error("choose a new output path")
manifest = Path(__file__).resolve().parent / "AndroidManifest.xml"
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    # Signal Garden has no Java code; its original native library and palette
    # are used unchanged. Resources are optional for this example fixture.
    proto = root / "proto.apk"
    subprocess.run([args.aapt2.resolve(), "link", "--proto-format", "--manifest",
                    manifest, "-I", args.framework_res.resolve(), "-o", proto], check=True)
    module = root / "base.zip"
    with zipfile.ZipFile(module, "w") as base, zipfile.ZipFile(proto) as compiled, zipfile.ZipFile(args.apk) as original:
        base.writestr("manifest/AndroidManifest.xml", compiled.read("AndroidManifest.xml"))
        if "resources.pb" in compiled.namelist():
            base.writestr("resources.pb", compiled.read("resources.pb"))
        for member in ("lib/arm64-v8a/libsignal_garden.so", "assets/palette.bin"):
            base.writestr(member, original.read(member))
    app = root / "garden.aab"
    home = root / "java-home"
    home.mkdir()
    java = ["java", "-Duser.home=" + str(home), "-jar", str(args.bundletool.resolve())]
    subprocess.run([*java, "build-bundle", "--modules=" + str(module), "--output=" + str(app)], check=True)
    subprocess.run([*java, "build-apks", "--mode=universal", "--bundle=" + str(app),
                    "--aapt2=" + str(args.aapt2.resolve()), "--output=" + str(output)], check=True)
print(output)
