"""Compile four original ARM64 NativeActivity DSOs with an exact AOSP header.
No native SDK downloads, third-party APK assets, proprietary services or login.
"""
import argparse,hashlib,shutil,subprocess,tempfile
from pathlib import Path
HERE=Path(__file__).resolve().parent
HEADER="04f85d119fc222abd65aef1f57f8e03a94134c272b95ed781e8f3791c64d973a"
p=argparse.ArgumentParser(description=__doc__)
for key in ("clang","lld","native-header","subset","out"):p.add_argument("--"+key,required=True,type=Path)
a=p.parse_args()
if a.out.exists():p.error("output directory exists")
if hashlib.sha256(a.native_header.read_bytes()).hexdigest()!=HEADER:p.error("require original AOSP android-15.0.0_r1 native_activity.h")
with tempfile.TemporaryDirectory() as t:
    d=Path(t)
    for name in ("stddef.h","stdint.h","sys/types.h","jni.h","android/asset_manager.h","android/input.h","android/native_window.h","android/looper.h","stdlib.h","string.h"):
        h=d/name;h.parent.mkdir(exist_ok=True,parents=True);h.write_text('#include "subset.h"\n',encoding="ascii")
    shutil.copyfile(a.subset,d/"subset.h");shutil.copyfile(a.native_header,d/"android/native_activity.h")
    h=d/"checked.h";h.write_text("""#include <android/native_activity.h>
#define OFF(t,n,v) _Static_assert(__builtin_offsetof(t,n)==(v),"unexpected LP64 ABI")
_Static_assert(sizeof(ANativeActivity)==80 && sizeof(ANativeActivityCallbacks)==128,"unexpected sizes");
OFF(ANativeActivity,callbacks,0); OFF(ANativeActivity,vm,8); OFF(ANativeActivity,env,16);
OFF(ANativeActivity,clazz,24); OFF(ANativeActivity,instance,56);
OFF(ANativeActivityCallbacks,onSaveInstanceState,16); OFF(ANativeActivityCallbacks,onDestroy,40);
""",encoding="ascii")
    def elf(name,src,deps=()):
        obj=d/(name+".o")
        subprocess.run([str(a.clang),"--target=aarch64-linux-android35","-ffreestanding","-nostdinc","-include",h,"-I",d,"-I",HERE,"-fno-builtin","-fno-stack-protector","-fno-emulated-tls","-ftls-model=initial-exec","-fPIC","-O1","-fvisibility=hidden","-Wall","-Wextra","-Werror","-std=c11","-c",src,"-o",obj],check=True)
        subprocess.run([str(a.lld),"-shared","--hash-style=sysv","-z","max-page-size=4096","-soname",name,obj,*deps,"--allow-shlib-undefined","-o",d/name],check=True)
    # This declaration-only linker placeholder is never in the output catalog.
    (d/"libdl.c").write_text('\n'.join(f'__attribute__((visibility("default"))) void {n}(void){{}}' for n in ["dlopen","dlsym","dlclose","dlerror","dladdr","dl_iterate_phdr"]),encoding="ascii")
    elf("libdl.so",d/"libdl.c")
    elf("libarmrload-provider.so",HERE/"provider.c")
    elf("libarmrload-late.so",HERE/"late.c",[d/"libarmrload-provider.so",d/"libdl.so"])
    elf("libarmrload-newtls.so",HERE/"newtls.c")
    elf("libarmrfixture.so",HERE/"root.c",[d/"libarmrload-provider.so",d/"libdl.so"])
    a.out.mkdir()
    for name in ["libarmrfixture.so","libarmrload-provider.so","libarmrload-late.so","libarmrload-newtls.so"]:
        b=(d/name).read_bytes();(a.out/name).write_bytes(b);print(name,hashlib.sha256(b).hexdigest())
