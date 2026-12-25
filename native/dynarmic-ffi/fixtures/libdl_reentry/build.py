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
p.add_argument("--nested",action="store_true")
p.add_argument("--nested-fault",action="store_true")
a=p.parse_args()
if a.nested_fault and (not a.nested or a.startup):p.error("nested fault control requires --nested without --startup")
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
    nested_flags=["-DARMR_NESTED"] if a.nested else []
    elf(HERE/"plugin.c","plugin.so",[d/"dep.so",d/"libdl.so"],nested_flags)
    if a.nested:elf(HERE/"nested.c","nested.so",[d/"plugin.so",d/"libdl.so"],["-DARMR_NESTED_FAULT"] if a.nested_fault else [])
    elf(HERE/"root.c","root.so",[d/"plugin.so",d/"libdl.so"] if a.startup else [d/"libdl.so"],(["-DARMR_STARTUP"] if a.startup else [])+nested_flags)
    a.out.mkdir()
    for name in ["root.so","plugin.so","dep.so"]+(["nested.so"] if a.nested else []):
        b=(d/name).read_bytes();(a.out/name).write_bytes(b);print(name,hashlib.sha256(b).hexdigest())
