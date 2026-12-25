"""Generate original combined startup TLS/dynamic libdl graph and refusal DSO."""
import argparse,hashlib,subprocess,tempfile
from pathlib import Path
HERE=Path(__file__).resolve().parent
p=argparse.ArgumentParser(description=__doc__)
for k in ("clang","lld","out"):p.add_argument("--"+k,type=Path,required=True)
a=p.parse_args()
if a.out.exists():p.error("output exists")
with tempfile.TemporaryDirectory() as t:
 d=Path(t)
 (d/"libdl.c").write_text("void dlopen(void){} void dlsym(void){} void dlclose(void){} void dlerror(void){} void dl_iterate_phdr(void){}\n",encoding="ascii")
 (d/"new.c").write_text("__thread unsigned long new_tls=17; unsigned long new_read(void){return new_tls;}\n",encoding="ascii")
 def elf(src,name,deps=()):
  obj=d/(name+".o")
  subprocess.run([str(a.clang),"--target=aarch64-linux-android35","-ffreestanding","-nostdinc","-fno-builtin","-fno-stack-protector","-fno-emulated-tls","-ftls-model=initial-exec","-fPIC","-O1","-Wall","-Wextra","-Werror","-std=c11","-c",src,"-o",obj],check=True)
  subprocess.run([str(a.lld),"-shared","--hash-style=sysv","-z","max-page-size=4096","-soname",name,obj,*deps,"--allow-shlib-undefined","-o",d/name],check=True)
 elf(d/"libdl.c","libdl.so");elf(HERE.parent/"static_tls"/"provider.c","provider.so")
 elf(HERE/"late.c","late.so",[d/"provider.so"]);elf(d/"new.c","new-tls.so")
 elf(HERE/"root.c","root.so",[d/"provider.so",d/"libdl.so"])
 a.out.mkdir()
 for name in ["root.so","provider.so","late.so","new-tls.so"]:
  b=(d/name).read_bytes();(a.out/name).write_bytes(b);print(name,hashlib.sha256(b).hexdigest())
