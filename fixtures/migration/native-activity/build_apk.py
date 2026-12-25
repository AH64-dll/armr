"""Package a synthetic unsigned ARM64 APK using an already installed Android SDK/NDK. No downloads."""
import argparse
import hashlib
import os
import platform
import shutil
import subprocess
import tempfile
import zipfile
from pathlib import Path

HERE=Path(__file__).resolve().parent


def tool(directory,name):
    for suffix in ((".exe",".cmd",".bat","") if os.name=="nt" else ("",)):
        p=directory/(name+suffix)
        if p.is_file(): return str(p)
    raise SystemExit("required tool missing: "+str(directory/name))


def build(args):
    root=args.sdk.resolve();ndk=(args.ndk or root/"ndk"/"27.2.12479018").resolve()
    host_tag={"Linux":"linux-x86_64","Darwin":"darwin-x86_64","Windows":"windows-x86_64"}.get(platform.system())
    if host_tag is None:raise SystemExit("unsupported SDK build host")
    pre=ndk/"toolchains"/"llvm"/"prebuilt"/host_tag/"bin"
    build_tools=root/"build-tools"/"35.0.0"
    jar=root/"platforms"/"android-35"/"android.jar"
    if not jar.is_file():raise SystemExit("install platform android-35 first")
    clang=tool(pre,"clang");aapt=tool(build_tools,"aapt2");align=tool(build_tools,"zipalign")
    with tempfile.TemporaryDirectory() as folder:
        d=Path(folder); so=d/"libarmrfixture.so"; source=d/"fixture-unaligned.apk"; final=d/"fixture.apk"
        subprocess.run([clang,"--target=aarch64-linux-android26","-std=c11","-shared","-fPIC","-O2",
                        "-fvisibility=hidden","-Wall","-Wextra","-Werror","-Wl,--no-undefined",
                        "-Wl,-z,max-page-size=16384","-Wl,-soname,libarmrfixture.so",
                        *(["-DARMR_EGL_VARIANT"] if args.renderer=="egl" else []),
                        str(HERE/"activity.c"),"-landroid",*(["-lEGL","-lGLESv2"] if args.renderer=="egl" else []),
                        "-o",str(so)],check=True)
        subprocess.run([aapt,"link","-I",str(jar),"--manifest",str(HERE/"AndroidManifest.xml"),
                        *(["--rename-manifest-package","org.armr.fixture.egl"] if args.renderer=="egl" else []),
                        "-o",str(source)],check=True)
        libname="lib/arm64-v8a/libarmrfixture.so"
        with zipfile.ZipFile(source,"a") as z:
            info=zipfile.ZipInfo(libname,(2000,1,1,0,0,0));info.compress_type=zipfile.ZIP_STORED
            z.writestr(info,so.read_bytes())
        subprocess.run([align,"-P","16","4",str(source),str(final)],check=True)
        subprocess.run([align,"-c","-P","16","4",str(final)],check=True)
        with zipfile.ZipFile(final) as z:
            if z.testzip() is not None or "AndroidManifest.xml" not in z.namelist() or z.getinfo(libname).compress_type!=zipfile.ZIP_STORED:
                raise RuntimeError("final APK structure mismatch")
        with args.out.open("xb") as out, final.open("rb") as src: shutil.copyfileobj(src,out)
    print("Unsigned local fixture SHA256:",hashlib.sha256(args.out.read_bytes()).hexdigest())
    print("Not installed or launched. No signing key read or created.")


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--sdk",required=True,type=Path,help="preinstalled Android SDK root")
    ap.add_argument("--ndk",type=Path,help="default: SDK ndk/27.2.12479018")
    ap.add_argument("--renderer",choices=["window","egl"],default="egl",
                    help="egl = GLES2 window-surface; window = software ANativeWindow buffer")
    ap.add_argument("--out",required=True,type=Path,help="destination must not already exist")
    build(ap.parse_args())
