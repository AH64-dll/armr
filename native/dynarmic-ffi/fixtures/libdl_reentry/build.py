"""Build original reentrant ARM64 dynamic-loader oracle without an Android SDK."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import tempfile
HERE=Path(__file__).resolve().parent
p=argparse.ArgumentParser(description=__doc__)
for k in ("clang","lld","out"):p.add_argument("--"+k,type=Path,required=True)
p.add_argument("--startup",action="store_true")
a=p.parse_args()
if a.out.exists():p.error("output exists")
with tempfile.TemporaryDirectory() as t:
    d=Path(t)
    (d/"dep.c").write_text("unsigned long dependency_value(void){return 11;}\n",encoding="ascii")
    (d/"imports.c").write_text("void dlopen(void){} void dlsym(void){} void dlerror(void){} void dlclose(void){} void dl_iterate_phdr(void){}\n",encoding="ascii")
    def elf(source,name,dependencies=(),flags=()):
        obj=d/(name+".o")
        subprocess.run([str(a.clang),*flags,"--target=aarch64-linux-android26","-ffreestanding","-nostdinc","-fno-builtin","-fno-stack-protector","-fPIC","-O1","-Wall","-Wextra","-Werror","-std=c11","-c",source,"-o",obj],check=True)
        subprocess.run([str(a.lld),"-shared","--hash-style=sysv","-z","max-page-size=4096","-soname",name,obj,*dependencies,"--allow-shlib-undefined","-o",d/name],check=True)
    elf(d/"dep.c","dep.so");elf(d/"imports.c","libdl.so")
    elf(HERE/"plugin.c","plugin.so",[d/"dep.so",d/"libdl.so"])
    elf(HERE/"root.c","root.so",[d/"plugin.so",d/"libdl.so"] if a.startup else [d/"libdl.so"],["-DARMR_STARTUP"] if a.startup else [])
    a.out.mkdir()
    for name in ["root.so","plugin.so","dep.so"]:
        b=(d/name).read_bytes();(a.out/name).write_bytes(b);print(name,hashlib.sha256(b).hexdigest())
