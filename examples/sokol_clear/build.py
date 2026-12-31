"""Build the pinned upstream Sokol sample as a locally owned Android APK.
Does not download, sign, install, or execute anything."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

p=argparse.ArgumentParser(description=__doc__)
for s in ("source","ndk","aapt2","android-jar","out"): p.add_argument("--"+s,type=Path,required=True)
a=p.parse_args()
if a.out.exists(): p.error("choose a new output APK")
root=Path(__file__).resolve().parent
for repo,ref in json.loads((root/"sources.json").read_text()).items():
    for name,digest in ref["files"].items():
        f=a.source/repo/name
        if hashlib.sha256(f.read_bytes()).hexdigest()!=digest: raise SystemExit(f"not the pinned file: {f}")
cc=a.ndk/"toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang"
engine=a.source/"sokol";sample=a.source/"sokol-samples"
with tempfile.TemporaryDirectory() as temp:
    tmp=Path(temp)
    common=[cc,"-std=gnu11","-O2","-DNDEBUG","-DSOKOL_GLES3","-I",engine,"-I",sample/"libs","-fPIC","-ffunction-sections","-fdata-sections"]
    subprocess.run([*common,"-fvisibility=hidden","-c",root/"implementation.c","-o",tmp/"impl.o"],check=True)
    subprocess.run([*common,"-c",sample/"sapp/clear-sapp.c","-o",tmp/"app.o"],check=True)
    lib=tmp/"libsokolclear.so"
    subprocess.run([cc,"-shared","-Wl,--no-undefined,--gc-sections,-soname,libsokolclear.so,-u,ANativeActivity_onCreate",tmp/"impl.o",tmp/"app.o","-landroid","-lEGL","-lGLESv3","-llog","-lm","-ldl","-o",lib],check=True)
    subprocess.run([a.aapt2,"link","-I",a.android_jar,"--manifest",root/"AndroidManifest.xml","--min-sdk-version","24","--target-sdk-version","28","-o",a.out],check=True)
    with zipfile.ZipFile(a.out,"a") as z: z.write(lib,"lib/arm64-v8a/libsokolclear.so",zipfile.ZIP_DEFLATED)
