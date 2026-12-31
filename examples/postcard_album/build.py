"""Build original NDK Postcard Album and its two JPEG postcards, without Gradle."""
import argparse, pathlib, subprocess, tempfile, zipfile
p=argparse.ArgumentParser()
for name in ("ndk","aapt2","android-jar","out"): p.add_argument("--"+name,required=True,type=pathlib.Path)
a=p.parse_args(); src=pathlib.Path(__file__).resolve().parent
glue=a.ndk/"sources/android/native_app_glue"; tools=a.ndk/"toolchains/llvm/prebuilt/linux-x86_64/bin"
with tempfile.TemporaryDirectory() as tmp:
    d=pathlib.Path(tmp)
    def run(*args): subprocess.run([str(x) for x in args],check=True)
    run(tools/"aarch64-linux-android30-clang","-O2","-fPIC","-I",glue,"-c",glue/"android_native_app_glue.c","-o",d/"glue.o")
    run(tools/"aarch64-linux-android30-clang++","-O2","-std=c++17","-fPIC","-shared","-static-libstdc++","-I",glue,src/"main.cpp",d/"glue.o","-landroid","-ljnigraphics","-llog","-Wl,--version-script="+str(src.parent/"pulse_tiles/exports.map")+",-soname,libnative-activity.so","-o",d/"libnative-activity.so")
    run(a.aapt2,"link","-I",a.android_jar,"--manifest",src/"AndroidManifest.xml","--min-sdk-version","30","--target-sdk-version","33","-o",a.out)
    with zipfile.ZipFile(a.out,"a") as apk:
        apk.write(d/"libnative-activity.so","lib/arm64-v8a/libnative-activity.so",compress_type=zipfile.ZIP_DEFLATED)
        for asset in sorted((src/"assets").glob("*.jpg")): apk.write(asset,"assets/"+asset.name,compress_type=zipfile.ZIP_STORED)
