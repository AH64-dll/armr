"""Bounded independent C-locale LP64 integer differential for real Rust bionic imports.
The local Linux libc is a semantic oracle for this subset, not a Windows or Android run.
"""
import argparse
import ctypes as c
import locale
from pathlib import Path
import random
import subprocess
import sys
import tempfile

ROOT=Path(__file__).resolve().parents[2]
MASK=(1<<64)-1
NAMES=("strtol","strtoll","strtoul","strtoull","wcstol","wcstoll")
CASES=("", " ", "+", "-", "0", "-0", "0x", "+0X", "0xFF", "0Xg", "-0X1", "0b101", "+0b1", "0778",
       "9223372036854775807","9223372036854775808","-9223372036854775808","-9223372036854775809",
       "18446744073709551615","18446744073709551616","-18446744073709551615","-18446744073709551616",
       "z","Z","+ 1","- 1","++4","\t\n\v\f\r  -7...","42\x00tail","0"+("1"*110),"-"+"F"*80,
       "000"+"0"*110+"2", " +7!!!")


def controls():
    rng=random.Random(0x41524d52)
    for name in NAMES:
        for base in (0,2,8,10,16,17,36):
            for value in CASES:
                yield name,base,value
        # Arbitrary ASCII characters, sign, whitespace, digest-stable seed and base.
        for i in range(150):
            n=rng.randrange(0,80)
            b=rng.choice([0,*range(2,37)])
            text=rng.choice(["","-","+","\t -","   +"])+''.join(rng.choice("0123456789aAzZxX-+ #") for _ in range(n))
            if i%5==0: text=text[:5]+"\x00"+text[5:]
            yield name,b,text


def oracle(name,base,text,libc):
    fn=getattr(libc,name)
    wide=name.startswith("wcs")
    typ=c.c_ulonglong if name in ("strtoull","strtoul") else c.c_longlong
    fn.argtypes=[c.c_void_p,c.POINTER(c.c_void_p),c.c_int]
    fn.restype=typ
    data=text.encode("utf-32le")+b"\x00"*4 if wide else text.encode("ascii")+b"\x00"
    buf=c.create_string_buffer(data)
    end=c.c_void_p()
    c.set_errno(0)
    val=fn(c.addressof(buf),c.byref(end),base)
    result=(int(val)&MASK,c.get_errno(),end.value-c.addressof(buf))
    return data,result


def main(checkout):
    if not sys.platform.startswith("linux") or c.sizeof(c.c_long)!=8 or c.sizeof(c.c_wchar)!=4:
        sys.exit("C-locale Linux LP64 oracle required, do not claim Windows from this route")
    locale.setlocale(locale.LC_ALL,"C")
    libc=c.CDLL(None,use_errno=True)
    expected=[]; lines=[]
    for name,base,value in controls():
        data,want=oracle(name,base,value,libc)
        lines.append(f"{name} {base} {data.hex()}\n")
        expected.append((name,base,value,want))
    with tempfile.TemporaryDirectory() as folder:
        d=Path(folder)
        manifest='''[package]
name = "numbers-qa-oracle"
version = "0.0.0"
edition = "2021"
publish = false
[workspace]
[dependencies]
'''
        for dep in ("armr-bionic","armr-platform"):
            path=(checkout/"crates"/dep).as_posix()
            manifest+=dep+'={path="'+path+'"}\n'
        (d/"Cargo.toml").write_text(manifest)
        (d/"src").mkdir()
        (d/"src/main.rs").write_bytes((ROOT/"tests/migration/refsrc/numbers_oracle.rs").read_bytes())
        p=subprocess.run(["cargo","run","--offline","--quiet","--manifest-path",str(d/"Cargo.toml")],
                         input="".join(lines),capture_output=True,text=True,timeout=120)
        if p.returncode!=0: raise RuntimeError(p.stderr)
        actual=[tuple(map(int,l.split())) for l in p.stdout.splitlines()]
    assert len(actual)==len(expected),(len(actual),len(expected))
    for (name,base,value,want),got in zip(expected,actual):
        assert got==want,(name,base,repr(value),want,got)
    print(f"PASS {len(expected)} independent actual Rust LP64 C-locale comparisons (value, errno update, exact end pointer). No device/Android claim.")


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--checkout",type=Path,default=ROOT,help="exact frozen candidate checkout")
    main(ap.parse_args().checkout.resolve())
