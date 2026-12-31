"""Build original, unsigned ARM64 APKs for Android JNI library admission. Offline NDK r27 + aapt2."""
from pathlib import Path
import argparse, subprocess, tempfile, zipfile
p=argparse.ArgumentParser()
for key in ('ndk','framework','aapt2','out'): p.add_argument('--'+key,required=True,type=Path)
a=p.parse_args()
d=Path(__file__).resolve().parent
cc=a.ndk/'toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang'
# The existing Packet Reader can only paint its known image if library loading succeeds.
app=d.parent/'packet_reader'
a.out.mkdir(parents=True,exist_ok=True)
for name,root,dep in [('legacy12','0x10002','0x10006'),('valid16','0x10006','0x10004'),('root18','0x10008','0x10006'),('dependency_error','0x10006','-1'),('dependency18','0x10006','0x10008')]:
    target=a.out/(name+'.apk')
    if target.exists(): raise SystemExit('Refusing to replace '+str(target))
    with tempfile.TemporaryDirectory() as tmp:
        t=Path(tmp); so=t/'libpacketreader.so'; dependency=t/'libpacketversion.so'
        obj=t/'packet.o'
        subprocess.run([cc,'-std=c11','-O2','-fPIC','-DANativeActivity_onCreate=packet_activity_on_create','-c',app/'packet.c','-o',obj],check=True)
        for src,dst,version,rest in [(d/'dependency.c',dependency,dep,[]),(d/'root.c',so,root,[obj,'-L'+str(t),'-lpacketversion','-llog','-landroid'])]:
            subprocess.run([cc,'-std=c11','-O2','-fPIC','-shared','-Wl,--no-undefined','-Wl,-soname,'+dst.name,'-DRETURN_VERSION='+version,src,*rest,'-o',dst],check=True)
        subprocess.run([a.aapt2,'link','--manifest',app/'AndroidManifest.xml','-I',a.framework,'-o',target],check=True)
        with zipfile.ZipFile(target,'a') as z:
            for f in (so,dependency): z.write(f,'lib/arm64-v8a/'+f.name,zipfile.ZIP_STORED)
