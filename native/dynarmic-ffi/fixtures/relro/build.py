"""Compile an original freestanding AArch64 ELF with actual GNU_RELRO."""
import argparse
import hashlib
import subprocess
import tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
p = argparse.ArgumentParser(description=__doc__)
for name in ('clang', 'lld', 'out'):
    p.add_argument('--' + name, required=True, type=Path)
a = p.parse_args()
if a.out.exists():
    p.error('output already exists')
with tempfile.TemporaryDirectory() as t:
    obj = Path(t) / 'root.o'
    elf = Path(t) / 'root.so'
    subprocess.run([str(a.clang), '--target=aarch64-linux-android35',
                    '-ffreestanding', '-nostdinc', '-fno-builtin',
                    '-fno-stack-protector', '-fPIC', '-O1', '-Wall',
                    '-Wextra', '-Werror', '-std=c11', '-c', here / 'root.c',
                    '-o', obj], check=True)
    subprocess.run([str(a.lld), '-shared', '--hash-style=sysv', '-z',
                    'max-page-size=4096', '-z', 'relro', '-z', 'now',
                    '-soname', 'root.so', obj, '-o', elf], check=True)
    a.out.mkdir()
    data = elf.read_bytes()
    (a.out / 'root.so').write_bytes(data)
    print('root.so', hashlib.sha256(data).hexdigest())
