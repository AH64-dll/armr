"""Execute only this repository's short owned synthetic guest with a built fixture_call or armr executable."""
import argparse
import hashlib
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
sys.path.insert(0,str(Path(__file__).resolve().parents[2]/"fixtures/migration"))
from bare_guest import build


def main(exe,engine_cli):
    argv0=str(Path(exe).resolve(strict=True))
    image=build()
    if hashlib.sha256(image).hexdigest()!="ce43604adeda6a77d388a41820280626da0d049632bbcb359630a183cc5d5ab8":
        raise ValueError("unexpected positive fixture byte identity; review input changes first")
    count=0
    with tempfile.TemporaryDirectory() as td:
        p=Path(td)/"owned.elf"
        p.write_bytes(image)
        def check_case(a,b,want,export):
            cmd=([argv0,"fixture-run","--trusted-owned-fixture",str(p),export,str(a),str(b)] if engine_cli
                 else [argv0,str(p),str(a),str(b)])
            proc=subprocess.run(cmd,capture_output=True,text=True,encoding="utf-8",timeout=10,check=True)
            pat=(r"ARMR_NATIVE_FIXTURE_RETURN x0=(\d+) state=Stopped apps_playable=unverified\s*" if engine_cli
                 else r"ARMR_OWNED_RETURN x0=(\d+) ticks=(\d+)\s*")
            match=re.fullmatch(pat,proc.stdout)
            if not match or int(match[1])!=want or (not engine_cli and not 0<int(match[2])<=64):
                raise RuntimeError(f"incorrect guest result: {proc.stdout!r}")
        for a,b in [(19,31),(0,0),(2**64-1,1),(100,242),(2**32-1,2**32+2)]:
            check_case(a,b,(a+b+7) % (1<<64),"armr_qa_add7"); count+=1
        # Second valid entry point writes guest .data, reads it back into x0 and returns.
        if not engine_cli:
            struct.pack_into("<Q",image,24,0x210);p.write_bytes(image)
        for b in (0,21,0x8800111122223333):
            check_case(0x10001000,b,b,"armr_qa_store"); count+=1
        if engine_cli:
            for args in (["fixture-run",str(p),"armr_qa_add7","1","2"],
                         ["fixture-run","--trusted-owned-fixture",str(p),"armr_qa_missing","1"]):
                rejected=subprocess.run([argv0,*args],capture_output=True,text=True,encoding="utf-8",timeout=10)
                if rejected.returncode==0 or "ARMR_NATIVE_FIXTURE_RETURN" in rejected.stdout:
                    raise RuntimeError("missing consent/unknown export reported as execution")
                count+=1
    print(f"PASS {count} owned guest/explicit-refusal checks; not Android lifecycle or gameplay")


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--exe",required=True,help="built armr-cpu native-jit fixture_call, or armr with --engine-cli")
    ap.add_argument("--engine-cli",action="store_true",help="test the opt-in main CLI entrypoint, not the standalone example")
    args=ap.parse_args();main(args.exe,args.engine_cli)
