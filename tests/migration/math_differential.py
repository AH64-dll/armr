"""Independent LP64 Linux libm oracle for selected real ARM64 Rust imports.

No guest execution. FP width, signed zero, subnormal/overflow, 64-bit long
exponents, output extent, and untouched register-state controls. NaN class
compared, not implementation-specific payload. Not errno/fenv/platform parity.
"""
import argparse
import ctypes as c
import io
import math
import os
from pathlib import Path
import random
import struct
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
MASK64 = (1 << 64)-1


def bits(value, width):
    return int.from_bytes(struct.pack("<f" if width == 32 else "<d", value), "little")


def value(encoded, width):
    return struct.unpack("<f" if width == 32 else "<d", encoded.to_bytes(width//8, "little"))[0]


def cases():
    rng = random.Random(0x41524d524d415448)
    for width, suffix in ((64, ""), (32, "f")):
        # Include all IEEE boundaries, both zeros and finite random bit patterns.
        mantissa = 52 if width == 64 else 23
        exp = 11 if width == 64 else 8
        sign = 1 << (width-1)
        largest = ((1<<exp)-1)<<mantissa
        values = [0, 1, 2, 3, (1<<mantissa)-1, 1<<mantissa,
                  (1<<mantissa)+1, largest-1, largest, largest+(1<<(mantissa-1))]
        vals = values+[x|sign for x in values]
        vals += [bits(x,width) for x in (-12.75,-2.5,-1.5,-.5,.5,1.5,2.5,3.75,7.)]
        vals += [rng.getrandbits(width) for _ in range(120)]
        for i,a in enumerate(vals):
            # Valid full LP64 long exponents, especially values lost by truncation.
            n=rng.choice([-4096,-1075,-1074,-1022,-151,-149,-127,-2,-1,0,1,2,
                          127,128,149,1023,1024,4096])
            exps=[n, (1<<32)+n, -(1<<32)+n]
            if i < len(values)*2:
                exps += [-(1<<63),(1<<63)-1,-1075,-150,-1,0,1,1024]
            for n in exps:
                yield "scalbln"+suffix, a, n&MASK64, width
            for func in ("scalbn", "ldexp"):
                yield func+suffix, a, (i-80)&MASK64, width
            yield "modf"+suffix, a, 0, width
            if width==64:
                yield "frexp",a,0,width
            else:
                yield "nearbyintf",a,0,width
            yield "fmod"+suffix,a,vals[(i*7+17)%len(vals)],width
    times = [-(1<<63), -(1<<63)+1, -1, 0, 1, (1<<53), (1<<53)+1,
             (1<<63)-2,(1<<63)-1]
    for a in times:
        for b in times:
            yield "difftime",a&MASK64,b&MASK64,64


def signed(x,width):
    x &= (1<<width)-1
    return x-(1<<width) if x>>(width-1) else x


def oracle(lib, name, a, b, width):
    fn = getattr(lib,name)
    typ = c.c_float if width==32 else c.c_double
    fn.restype = typ
    var = value(a,width) if name!="difftime" else None
    aux=0
    if name=="difftime":
        fn.argtypes=[c.c_long,c.c_long]
        ret=fn(signed(a,64),signed(b,64))
    elif name.startswith("scalbln"):
        fn.argtypes=[typ,c.c_long]
        ret=fn(var,signed(b,64))
    elif name.startswith(("scalbn","ldexp")):
        fn.argtypes=[typ,c.c_int]
        ret=fn(var,signed(b,32))
    elif name=="frexp":
        retarg=c.c_int()
        fn.argtypes=[typ,c.POINTER(c.c_int)]
        ret=fn(var,c.byref(retarg))
        aux=retarg.value&0xffffffff
    elif name.startswith("modf") and name not in ("fmod","fmodf"):
        retarg=typ()
        fn.argtypes=[typ,c.POINTER(typ)]
        ret=fn(var,c.byref(retarg))
        aux=bits(retarg.value,width)
    elif name.startswith("fmod"):
        fn.argtypes=[typ,typ]
        ret=fn(var,value(b,width))
    else:
        fn.argtypes=[typ]
        ret=fn(var)
    return bits(ret,width),aux


def equal(actual,want,width):
    return actual==want or (math.isnan(value(actual,width)) and math.isnan(value(want,width)))


def run(ref):
    if not sys.platform.startswith("linux") or c.sizeof(c.c_long)!=8:
        raise SystemExit("requires Linux LP64 host libm; not Windows oracle")
    sha=subprocess.check_output(["git","rev-parse","--verify",ref+"^{commit}"],
                                cwd=ROOT,text=True).strip()
    lib=c.CDLL("libm.so.6")
    rows=[(n,a,b,w,oracle(lib,n,a,b,w)) for n,a,b,w in cases()]
    lines="".join(f"{n} {a:016x} {b:016x}\n" for n,a,b,_,_ in rows)
    deps=["armr-bionic","armr-memory","armr-platform","armr-cpu","armr-elf"]
    with tempfile.TemporaryDirectory() as td:
        tmp=Path(td)
        data=subprocess.check_output(["git","archive",sha,*["crates/"+d for d in deps]],cwd=ROOT)
        with tarfile.open(fileobj=io.BytesIO(data)) as ar:
            for m in ar.getmembers():
                if not m.isdir():
                    if not m.isfile() or ".." in Path(m.name).parts or Path(m.name).parts[:2] not in [
                        ("crates",d) for d in deps]:
                        raise ValueError("unexpected archive entry")
                    path=tmp/m.name
                    path.parent.mkdir(parents=True,exist_ok=True)
                    path.write_bytes(ar.extractfile(m).read())
        driver=tmp/"driver"; driver.mkdir(); (driver/"src").mkdir()
        (driver/"src/main.rs").write_bytes((ROOT/"tests/migration/refsrc/math_oracle.rs").read_bytes())
        man='[package]\nname="armr-math-oracle"\nversion="0.0.0"\nedition="2021"\n[workspace]\n[dependencies]\n'
        for dep in deps:
            features=', features=["native-jit-fixture"]' if dep=="armr-bionic" else ', features=["native-jit"]' if dep=="armr-cpu" else ''
            man+=f'{dep}={{path="../crates/{dep}"{features}}}\n'
        (driver/"Cargo.toml").write_text(man)
        env=dict(os.environ,CARGO_TARGET_DIR=str(tmp/"target"))
        subprocess.run(["cargo","generate-lockfile","--offline"],cwd=driver,env=env,check=True)
        p=subprocess.run(["cargo","run","--locked","--offline","--quiet"],cwd=driver,env=env,
                         input=lines,text=True,capture_output=True,timeout=180)
        if p.returncode:
            raise RuntimeError(p.stderr)
        actual=p.stdout.splitlines()
        if len(actual)!=len(rows):raise ValueError("missing results")
        for (n,a,b,w,want),result in zip(rows,actual):
            r,aux=(int(x,16) for x in result.split())
            if not equal(r,want[0],w) or not (equal(aux,want[1],w) if n in ("modf","modff") else aux==want[1]):
                raise ValueError(f"{n} {a:#x} {b:#x}: got={r:#x},{aux:#x}; expected={want}")
    print(f"candidate={sha}: {len(rows)} real typed register dispatch / Linux LP64 libm comparisons, zero differences (NaN class; no guest execution)")


if __name__=="__main__":
    p=argparse.ArgumentParser(__doc__)
    p.add_argument("--candidate",default="HEAD")
    run(p.parse_args().candidate)
