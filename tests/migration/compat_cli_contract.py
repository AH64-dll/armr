"""Structural legacy compatibility declaration inspection only; no API value replay."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import tempfile

ROOT=Path(__file__).resolve().parents[2]


def run(exe,root):
    passed=0
    flags="activation=unsupported values=not_replayed runtime_api_coverage=unverified"
    def call(path,expected=None):
        nonlocal passed
        p=subprocess.run([str(exe),"inspect-compat",str(path)],capture_output=True,text=True,encoding="utf-8",timeout=10)
        if expected is None:
            assert p.returncode!=0 and flags not in p.stdout,(p.stdout,p.stderr)
        else:
            assert p.returncode==0 and flags in p.stdout,(p.stdout,p.stderr)
            prefix="legacy_compat_rules={} exact={} wildcard={} nontrailing_wildcard={} repeated_selectors={}".format(*expected)
            assert p.stdout.startswith(prefix),(prefix,p.stdout)
        passed+=1
    for name,want in [("ctr.compat",(9,9,0,0,0)),("pvz1.compat",(59,40,19,1,0))]:
        path=root/"games"/name; before=hashlib.sha256(path.read_bytes()).digest()
        call(path,want)
        assert hashlib.sha256(path.read_bytes()).digest()==before
    with tempfile.TemporaryDirectory() as td:
        d=Path(td)
        p=d/"owned.compat"
        data=b"# Original inert synthetic selectors only\r\nint|own/Class|sum|()I|7\r\nint|own/Class|sum|()I|8\r\nvoid||m*|()V|\r\nvoid|own/Class|m*old|()V|\r\n"
        p.write_bytes(data)
        call(p,(4,2,2,1,1));assert p.read_bytes()==data
        blank=d/"blank.compat";blank.write_text("# no rules\n")
        call(blank,(0,0,0,0,0))
        for i,row in enumerate([
            b"unknown|own/Class|m|()V|",
            b"int|own/Class|m|()I|9223372036854775808",
            b"float|own/Class|m|()F|NaN",
            b"float|own/Class|m|()F|inf",
            b"void|own/Class|m|()V|bad",
            b"void|own/Class|m|()V|extra|delimiter",
            b"void|own Class|m|()V|",
            b"void|own/Class|m\x00|()V|",
            b"void|own/Class|m|()V",
            b"void|own/Class|"+b"x"*4097+b"|()V|",
            b"\xff",
            b"void|a|m|()V|\n"*4097,
            b"#"+b"x"*(256*1024+1),
        ]):
            dst=d/f"refuse-{i}.compat";dst.write_bytes(row)
            call(dst)
        linked=d/"linked.compat";linked.symlink_to(p)
        call(linked)
        call(d/"missing.compat")
        call(d)
    print(f"PASS {passed} actual read-only compatibility-structure CLI cases; original rules not activated, device/service values not replayed.")


if __name__=="__main__":
    p=argparse.ArgumentParser(__doc__)
    p.add_argument("--exe",type=Path,required=True)
    p.add_argument("--checkout",type=Path,default=ROOT)
    a=p.parse_args()
    run(a.exe.resolve(strict=True),a.checkout.resolve())
