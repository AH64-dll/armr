"""Build the existing first-party CPU-window activity.c as a standalone ABI-only ELF.
No network, SDK, install, signing, proprietary game, redistributable APK or GMS."""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile

HEADER = "04f85d119fc222abd65aef1f57f8e03a94134c272b95ed781e8f3791c64d973a"
HERE = Path(__file__).resolve().parent


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("source-dir", "native-header", "clang", "lld", "out"):
        p.add_argument("--"+name, required=True, type=Path)
    p.add_argument("--egl-headers", type=Path, help="Khronos EGL/GLES include root (build the original EGL variant)")
    p.add_argument("--jni-probe", action="store_true", help="compile original callback+JNI overlap regression instead of CPU/EGL app")
    p.add_argument("--negative-jni-version", action="store_true", help="JNI probe deliberately reports an unsupported JNI version")
    p.add_argument("--asset-probe", action="store_true", help="original native owned-asset access fixture")
    p.add_argument("--desktop-probe", action="store_true", help="original opt-in fixed desktop Java worker test")
    p.add_argument("--registered-probe", action="store_true", help="original registered-native integer method test")
    p.add_argument("--strings-probe", action="store_true", help="original UTF16/modified-UTF8 buffer test")
    p.add_argument("--staged-asset-probe", action="store_true", help="read the two original unsigned fixture package assets")
    p.add_argument("--array-probe", action="store_true", help="primitive array elements modes and guest class identity fixture")
    p.add_argument("--process-probe", action="store_true", help="owned ordered ELF constructors + JNI load/unload + finalizers")
    p.add_argument("--process-helper-out", type=Path, help="build matching two-DSO initializer/finalizer variant")
    p.add_argument("--process-tls", action="store_true", help="two DSO original activity using native initial-exec static TLS")
    p.add_argument("--shutdown-probe", action="store_true", help="release intentionally outstanding JNI buffers on stop")
    p.add_argument("--process-package", action="store_true", help="combine TLS/constructors and real package-owned asset reads")
    p.add_argument("--callbacks-probe", action="store_true", help="original activity exercising every NativeActivity callback slot")
    p.add_argument("--finish-probe", action="store_true", help="asynchronous NativeActivity_finish and stale capability refusal")
    p.add_argument("--throwable-probe", action="store_true", help="original typed JNI exception identity and JavaVM round-trip")
    p.add_argument("--worker-jni", action="store_true", help="original genuine guest pthread / JavaVM attachment diagnostic")
    p.add_argument("--worker-activity", action="store_true", help="real NativeActivity lifecycle with pthread attach, save and cancelled active work")
    p.add_argument("--object-array-probe",action="store_true",help="original fixed JNI reference-array fixture")
    p.add_argument("--object-array-worker",action="store_true",help="same reference array with genuine guest pthread")
    p.add_argument("--java-assets",action="store_true",help="verified Java AssetManager to native, backed by staged assets")
    p.add_argument("--java-streams",action="store_true",help="owned staged Java stream canary")
    a = p.parse_args()
    if a.process_package and not a.process_tls: p.error("--process-package requires --process-tls")

    if a.process_tls and not a.process_helper_out: p.error("--process-tls requires --process-helper-out")

    if a.process_helper_out and (not a.process_probe or a.process_helper_out.exists() or a.process_helper_out.absolute()==a.out.absolute()):
        p.error("--process-helper-out requires distinct fresh output and --process-probe")

    if a.negative_jni_version and not a.jni_probe or sum(map(bool,(a.egl_headers,a.jni_probe,a.asset_probe,a.desktop_probe,a.registered_probe,a.strings_probe,a.staged_asset_probe,a.array_probe,a.process_probe,a.shutdown_probe,a.callbacks_probe,a.finish_probe,a.throwable_probe,a.worker_jni,a.worker_activity,a.object_array_probe,a.object_array_worker,a.java_assets,a.java_streams)))>1: p.error("incompatible fixture variants")
    source = (HERE/"jni_lifecycle.c") if a.jni_probe else (HERE/"asset_lifecycle.c") if a.asset_probe else (HERE/"desktop_lifecycle.c") if a.desktop_probe else (HERE/"registered_lifecycle.c") if a.registered_probe else (HERE/"strings_lifecycle.c") if a.strings_probe else (HERE/"staged_asset_canary.c") if a.staged_asset_probe else (HERE/"array_lifecycle.c") if a.array_probe else (HERE/"process_lifecycle.c") if a.process_probe else (HERE/"shutdown_lifecycle.c") if a.shutdown_probe else (HERE/"callbacks_lifecycle.c") if a.callbacks_probe else (HERE/"finish_lifecycle.c") if a.finish_probe else (HERE/"throwable_lifecycle.c") if a.throwable_probe else (HERE/"worker_jni.c") if a.worker_jni else (HERE/"worker_activity.c") if a.worker_activity else (HERE/"object_arrays.c") if a.object_array_probe or a.object_array_worker else (HERE/"java_assets.c") if a.java_assets else (HERE/"java_streams.c") if a.java_streams else (a.source_dir/"activity.c")
    if a.out.exists():
        p.error("destination exists")
    if hashlib.sha256(a.native_header.read_bytes()).hexdigest() != HEADER:
        p.error("use unmodified native_activity.h from frameworks/native, android-15.0.0_r1")
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        for include in ("stddef.h","stdint.h","sys/types.h","jni.h","android/asset_manager.h","android/input.h",
                        "android/native_window.h","android/looper.h","stdlib.h","string.h"):
            h = d / include
            h.parent.mkdir(exist_ok=True, parents=True)
            h.write_text('#include "subset.h"\n', encoding="ascii")
        shutil.copyfile(HERE/"subset.h", d/"subset.h")
        shutil.copyfile(a.native_header, d/"android/native_activity.h")
        h = d/"checked.h"
        h.write_text("""#include <android/native_activity.h>
#define OFF(t,n,v) _Static_assert(__builtin_offsetof(t,n)==(v), "unexpected LP64 layout")
_Static_assert(sizeof(ANativeActivity)==80 && sizeof(ANativeActivityCallbacks)==128,"unexpected ABI size");
OFF(ANativeActivity,callbacks,0); OFF(ANativeActivity,vm,8); OFF(ANativeActivity,env,16);
OFF(ANativeActivity,clazz,24); OFF(ANativeActivity,internalDataPath,32); OFF(ANativeActivity,externalDataPath,40);
OFF(ANativeActivity,sdkVersion,48);OFF(ANativeActivity,instance,56);OFF(ANativeActivity,assetManager,64);OFF(ANativeActivity,obbPath,72);
OFF(ANativeActivityCallbacks,onStart,0); OFF(ANativeActivityCallbacks,onResume,8);OFF(ANativeActivityCallbacks,onSaveInstanceState,16);
OFF(ANativeActivityCallbacks,onPause,24);OFF(ANativeActivityCallbacks,onStop,32);OFF(ANativeActivityCallbacks,onDestroy,40);
OFF(ANativeActivityCallbacks,onWindowFocusChanged,48);OFF(ANativeActivityCallbacks,onNativeWindowCreated,56);
OFF(ANativeActivityCallbacks,onNativeWindowResized,64);OFF(ANativeActivityCallbacks,onNativeWindowRedrawNeeded,72);OFF(ANativeActivityCallbacks,onNativeWindowDestroyed,80);
OFF(ANativeActivityCallbacks,onInputQueueCreated,88);OFF(ANativeActivityCallbacks,onInputQueueDestroyed,96);OFF(ANativeActivityCallbacks,onContentRectChanged,104);
OFF(ANativeActivityCallbacks,onConfigurationChanged,112);OFF(ANativeActivityCallbacks,onLowMemory,120);
""",encoding="ascii")
        o=d/"guest.o"; image=d/"activity.so"
        variant = ["-DARMR_EGL_VARIANT","-DEGL_NO_PLATFORM_SPECIFIC_TYPES","-I",a.egl_headers] if a.egl_headers else []
        if a.object_array_worker: variant.append("-DARMR_OBJECT_ARRAY_WORKER")
        if a.negative_jni_version: variant.append("-DARMR_NEGATIVE_JNI_VERSION")
        if a.process_package: variant.append("-DARMR_PACKAGE_ASSETS")
        if a.process_helper_out: variant.append("-DARMR_HELPER")
        if a.process_tls: variant.extend(["-DARMR_STATIC_TLS","-fno-emulated-tls","-ftls-model=initial-exec"])
        cc = [str(a.clang),*variant,("--target=aarch64-linux-android29" if a.process_tls else "--target=aarch64-linux-android26"),"-ffreestanding","-nostdinc","-include",h,"-I",d,
            "-O1","-fPIC","-fno-builtin","-fno-stack-protector","-fno-vectorize","-fno-slp-vectorize",
            "-fvisibility=hidden","-Wall","-Wextra","-Werror","-std=c11","-c"]
        linker = [str(a.lld),"-shared","--hash-style=sysv","-z","max-page-size=4096"]
        deps=[]
        if a.process_helper_out:
            helper=d/"libarmrprocess.so"
            subprocess.run([*cc,HERE/"process_helper.c","-o",d/"helper.o"],check=True)
            subprocess.run([*linker,"-soname",helper.name,"-o",helper,d/"helper.o"],check=True)
            deps=[helper]
        extra=[]
        if a.process_package:
            asset_o=d/"assets.o"
            subprocess.run([*cc,"-DANativeActivity_onCreate=armr_package_assets",HERE/"staged_asset_canary.c","-o",asset_o],check=True)
            extra.append(asset_o)
        subprocess.run([*cc,source,"-o",o],check=True)
        subprocess.run([*linker,"-soname","libarmrfixture.so","-o",image,o,*extra,*deps],check=True)
        if a.process_helper_out:
            with a.process_helper_out.open("xb") as dst, helper.open("rb") as src:
                shutil.copyfileobj(src,dst)
            print("helper_elf",hashlib.sha256(helper.read_bytes()).hexdigest())
        with a.out.open("xb") as dst, image.open("rb") as src:
            shutil.copyfileobj(src,dst)
        print("source",hashlib.sha256(source.read_bytes()).hexdigest(),"elf",hashlib.sha256(image.read_bytes()).hexdigest())

if __name__=="__main__": main()
