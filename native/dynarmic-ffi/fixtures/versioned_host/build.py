"""Build original versioned libc ABI clients, never ship or load the link-only stubs."""
from pathlib import Path
import argparse,hashlib,subprocess,tempfile
HERE=Path(__file__).resolve().parent
p=argparse.ArgumentParser(description=__doc__)
for k in ("clang","lld","out"):p.add_argument("--"+k,required=True,type=Path)
a=p.parse_args()
if a.out.exists():p.error("output exists")
with tempfile.TemporaryDirectory() as t:
 d=Path(t)
 # Local declaration-only provider. No genuine Android libc bytes are needed.
 (d/"stub.c").write_text("""typedef __SIZE_TYPE__ n;
void*malloc(n v){(void)v;return 0;}void free(void*p){(void)p;}
void*memcpy(void*a,const void*b,n v){(void)b;(void)v;return a;}
void*memset(void*a,int b,n v){(void)b;(void)v;return a;}
n strlen(const char*p){(void)p;return 0;}
""",encoding="ascii")
 (d/"dl.c").write_text("void dlopen(void){} void dlsym(void){} void dlclose(void){}\n",encoding="ascii")
 (d/"correct.map").write_text("LIBC { global: malloc; free; memcpy; memset; strlen; local: *; };\n",encoding="ascii")
 (d/"wrong.map").write_text("ARMR_NOT_GRANTED { global: malloc; free; memcpy; memset; strlen; local: *; };\n",encoding="ascii")
 def elf(src,name,deps=(),soname=None):
  obj=d/(name+".o")
  subprocess.run([str(a.clang),"--target=aarch64-linux-android35","-ffreestanding","-nostdinc","-fno-builtin","-fno-stack-protector","-fPIC","-O1","-Wall","-Wextra","-Werror","-std=c11","-c",src,"-o",obj],check=True)
  subprocess.run([str(a.lld),"-shared","--hash-style=sysv","-z","max-page-size=4096","-soname",soname or name,obj,*deps,"--allow-shlib-undefined","-o",d/name],check=True)
 elf(d/"stub.c","libc.so",["--version-script",d/"correct.map"])
 elf(d/"stub.c","wrong-version.so",["--version-script",d/"wrong.map"],soname="libc.so")
 elf(d/"stub.c","foreign.so",["--version-script",d/"correct.map"])
 elf(d/"dl.c","libdl.so")
 elf(HERE/"root.c","root.so",[d/"libc.so",d/"libdl.so"])
 elf(HERE/"late.c","late.so",[d/"libc.so"])
 elf(HERE/"root.c","wrong-version-root.so",[d/"wrong-version.so",d/"libdl.so"],soname="root.so")
 elf(HERE/"root.c","wrong-provider-root.so",[d/"foreign.so",d/"libdl.so"],soname="root.so")
 a.out.mkdir()
 for name in ["root.so","late.so","wrong-version-root.so","wrong-provider-root.so"]:
  b=(d/name).read_bytes();(a.out/name).write_bytes(b);print(name,hashlib.sha256(b).hexdigest())
