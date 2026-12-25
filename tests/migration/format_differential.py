"""Independent authored snprintf/vsnprintf vectors vs native Linux C-locale libc.

All format strings are defined by this test, never supplied by a guest or user.
Only fixed lawful primitive argument types and owned byte strings reach host
snprintf. No host variadic calls with unknown formats; no guest execution.
"""
import argparse
import ctypes as c
import io
import locale
import os
from pathlib import Path
import random
import struct
import subprocess
import sys
import tarfile
import tempfile

from math_differential import ROOT, MASK64, signed


def vectors():
    rng=random.Random(0x41524d52464d54)
    # Literal, integer lengths, signed/unsigned flags, zero with precision 0.
    ints=[0,1,-1,42,-42,127,128,255,256,32767,32768,65535,65536,
          2**31-1,-2**31,2**32-1,2**63-1,-2**63,2**64-1]+[rng.getrandbits(64) for _ in range(18)]
    for fmt,kind in [(b"%+08d","i"),(b"% 9.6i","i"),(b"%-10hhd","i"),
                     (b"%hhu","i"),(b"%.4hd","i"),(b"%hu","i"),(b"%07u","u"),
                     (b"%#.0x","u"),(b"%#012X","u"),(b"%#.0o","u"),(b"%#12.5o","u"),
                     (b"%+020ld","l"),(b"%lld","L"),(b"%ju","q"),(b"%zu","q"),
                     (b"%td","l")]:
        for x in ints:
            yield fmt, [(kind,x)], 128
    # Valid byte strings and bounded field widths (including truncated output).
    for width in (-16,-3,0,4,20):
        for precision in (-1,0,3,11):
            for raw in (b"",b"hello",b"\x80\xff\x05bytes"):
                yield b"%*.*s|%c|%%", [("i",width),("i",precision),("s",raw),("i",0)], 64
    # Cross both register banks: enough integer and double arguments to spill.
    mix=b"%d|%.2f|%lld|%d|%.3e|%u|%s|%.1f|%d|%d|%.1f|%.1f|%.1f|%.1f|%.1f|%.1f|%d"
    args=[("i",-4),("d",1.25),("L",1234567890123),("i",7),("d",-.0125),
          ("u",0xffff_ffff),("s",b"owned"),("d",2.5),("i",-12),("i",8),
          ("d",3.),("d",4.),("d",5.),("d",6.),("d",7.),("d",8.),("i",9)]
    for n in (0,1,2,17,128,512):
        yield mix,args,n
    vals=[0.,-0.,.5,-.5,1.25,-13.5,1e-7,1e-4,1e-5,.99995,9.9995,9999.5,
          1e26,sys.float_info.min,sys.float_info.max,5e-324,float("inf"),float("-inf")]
    vals += [struct.unpack("<d",rng.getrandbits(64).to_bytes(8,"little"))[0] for _ in range(40)]
    for fmt in (b"%+010.3f",b"%#.0f",b"%.6e",b"%#.4G",b"%.1g",b"% 12.5g",b"%.17g"):
        for x in vals:
            yield fmt,[("d",x)],128


def wire(kind,x):
    if kind=="s":return x.hex()
    if kind=="d":return struct.pack("<d",x)[::-1].hex()
    return f"{x & MASK64:x}"


def call_host(lib,fmt,args,size):
    # Exactly this authored tuple determines the C variadic argument types.
    conv={"i":lambda v:c.c_int(signed(v,32)),
          "u":lambda v:c.c_uint(v&0xffffffff),
          "l":lambda v:c.c_long(signed(v,64)),
          "L":lambda v:c.c_longlong(signed(v,64)),
          "q":lambda v:c.c_ulong(v&MASK64),
          "d":c.c_double,"s":c.c_char_p}
    buf=c.create_string_buffer(max(1,size))
    n=lib.snprintf(buf if size else None,c.c_size_t(size),c.c_char_p(fmt),*[conv[k](v) for k,v in args])
    if n<0:raise ValueError("unexpected host formatting failure")
    return n,buf.raw[:min(size,n+1)]


def main(ref):
    if not sys.platform.startswith("linux") or c.sizeof(c.c_long)!=8:
        raise SystemExit("Linux LP64 host required")
    locale.setlocale(locale.LC_ALL,"C")
    lib=c.CDLL(None)
    lib.snprintf.argtypes=[c.c_void_p,c.c_size_t,c.c_char_p]
    lib.snprintf.restype=c.c_int
    sha=subprocess.check_output(["git","rev-parse","--verify",ref+"^{commit}"],cwd=ROOT,text=True).strip()
    rows=[];lines=[]
    for fmt,args,size in vectors():
        expected=call_host(lib,fmt,args,size)
        for mode in ("direct","list"):
            rows.append((mode,fmt,args,size,expected))
            lines.append(f"{mode} {size} {fmt.hex()} "+" ".join(k+":"+wire(k,v) for k,v in args))
    bad=(b"%n",b"%m",b"%a",b"%Lf",b"%2$d",b"%ls",b"%",b"%5000d")
    for fmt in bad:
        for mode in ("direct","list"):
            rows.append((mode,fmt,[],128,None))
            lines.append(f"{mode} 128 {fmt.hex()}")
    deps=["armr-bionic","armr-memory","armr-platform","armr-cpu","armr-elf"]
    with tempfile.TemporaryDirectory() as td:
        tmp=Path(td)
        data=subprocess.check_output(["git","archive",sha,*["crates/"+d for d in deps]],cwd=ROOT)
        with tarfile.open(fileobj=io.BytesIO(data)) as ar:
            allowed={("crates",d) for d in deps}
            for m in ar.getmembers():
                if m.isdir():continue
                if not m.isfile() or ".." in Path(m.name).parts or Path(m.name).parts[:2] not in allowed:
                    raise ValueError("unexpected archive entry")
                path=tmp/m.name;path.parent.mkdir(parents=True,exist_ok=True)
                path.write_bytes(ar.extractfile(m).read())
        driver=tmp/"driver";driver.mkdir();(driver/"src").mkdir()
        (driver/"src/main.rs").write_bytes((ROOT/"tests/migration/refsrc/format_oracle.rs").read_bytes())
        man='[package]\nname="armr-format-oracle"\nversion="0.0.0"\nedition="2021"\n[workspace]\n[dependencies]\n'
        for dep in deps:
            features=', features=["native-jit-fixture"]' if dep=="armr-bionic" else ', features=["native-jit"]' if dep=="armr-cpu" else ''
            man+=f'{dep}={{path="../crates/{dep}"{features}}}\n'
        (driver/"Cargo.toml").write_text(man)
        env=dict(os.environ,CARGO_TARGET_DIR=str(tmp/"target"))
        subprocess.run(["cargo","generate-lockfile","--offline"],cwd=driver,env=env,check=True)
        p=subprocess.run(["cargo","run","--locked","--offline","--quiet"],cwd=driver,env=env,
                         input="\n".join(lines)+"\n",text=True,capture_output=True,timeout=180)
        if p.returncode:raise RuntimeError(p.stderr)
        actual=p.stdout.splitlines()
        if len(actual)!=len(rows):raise ValueError("missing results")
        matches=corrections=refusals=0;errors=[]
        for (mode,fmt,args,size,want),text in zip(rows,actual):
            if want is None:
                if text.startswith("error "):refusals+=1;continue
                errors.append((mode,fmt,"expected refusal",text));continue
            if not text.startswith("ok "):
                errors.append((mode,fmt,args,"unexpected refusal",text));continue
            parts=text.split()
            got=(int(parts[1]),bytes.fromhex(parts[2]) if len(parts)==3 else b"")
            if got==want:matches+=1;continue
            # Only the documented exact host-specific alternate %G boundary.
            if (fmt,args)==(b"%#.4G",[("d",9999.5)]) and got==(9,b"1.000E+04\0") and want==(6,b"1.E+04\0"):
                corrections+=1;continue
            errors.append((mode,fmt,args,want,got))
        print(f"candidate={sha} exact_rows={matches} explicit_refusals={refusals} documented_host_difference={corrections}; unexpected={len(errors)}")
        for e in errors[:20]:print(e)
        if errors:raise SystemExit(1)


if __name__=="__main__":
    p=argparse.ArgumentParser(__doc__)
    p.add_argument("--candidate",default="HEAD")
    main(p.parse_args().candidate)
