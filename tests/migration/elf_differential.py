"""Compare a commit's real, std-only Rust load plan against 24 original C++-generated ELF layouts.
Independent Python parsing computes expected fields and every mapped byte. Never runs guest instructions.
"""
import argparse
import io
import json
import os
import subprocess
import tarfile
import tempfile
from pathlib import Path

from owned_fixtures import ROOT, SNAPSHOT, describe, synthesize

BASE_ADDR=0x4800000000


def check(condition, message):
    if not condition:
        raise ValueError(message)


def build_probe(tmp,sha,driver):
    sources=tmp/"sources"
    sources.mkdir()
    # Limit the snapshot strictly to the pinned production crates; even
    # disabled optional path dependencies are resolved by Cargo. The earliest
    # ELF-only source checkpoint did not have armr-memory yet.
    paths=["crates/armr-elf"]
    if subprocess.run(["git","cat-file","-e",f"{sha}:crates/armr-memory/Cargo.toml"],
                      cwd=ROOT,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode==0:
        paths.append("crates/armr-memory")
    data=subprocess.check_output(["git","archive",sha,*paths],cwd=ROOT)
    with tarfile.open(fileobj=io.BytesIO(data)) as ar:
        for member in ar:
            if member.isdir():
                continue
            if not member.isfile() or not any(member.name.startswith(p+"/") for p in paths) or ".." in Path(member.name).parts:
                raise ValueError("unexpected crate archive entry")
            dst=sources/member.name
            dst.parent.mkdir(parents=True,exist_ok=True)
            dst.write_bytes(ar.extractfile(member).read())
    harness=tmp/"probe"; harness.mkdir()
    (harness/"Cargo.toml").write_text("""
[package]
name = "qa-elf-probe"
version = "0.0.0"
edition = "2021"
[dependencies]
armr-elf = {path="../sources/crates/armr-elf"}
[workspace]
""",encoding="utf-8")
    (harness/"src").mkdir()
    (harness/"src"/"main.rs").write_bytes(Path(__file__).with_name(driver).read_bytes())
    # Isolated temp target, no installed binaries and no network.
    env = dict(os.environ,CARGO_TARGET_DIR=str(tmp/"target"))
    subprocess.run(["cargo","generate-lockfile","--offline"],cwd=harness,env=env,check=True)
    subprocess.run(["cargo","build","--locked","--offline"],cwd=harness,env=env,check=True)
    exe=tmp/"target"/"debug"/("qa-elf-probe.exe" if os.name=="nt" else "qa-elf-probe")
    return exe


def verify(ref):
    sha=subprocess.check_output(["git","rev-parse","--verify",ref+"^{commit}"],cwd=ROOT,text=True).strip()
    with tempfile.TemporaryDirectory() as where:
        tmp=Path(where)
        exe=build_probe(tmp,sha,"read_load_plan.rs")
        factory=tmp/"factory";factory.mkdir()
        actual=synthesize(factory)
        expected={c["case"]:c for c in json.loads(SNAPSHOT.read_text(encoding="utf-8"))["cases"]}
        check(set(expected)=={p.stem for p in actual} and expected,"wrong fixture corpus")
        total_bytes=0; nseg=0
        for p in actual:
            case=describe(p)
            check(case==expected[p.stem],f"{p.stem}: fixture hash/layout drift")
            data=p.read_bytes()
            dest=tmp/p.stem;dest.mkdir()
            lines=subprocess.check_output([str(exe),str(p),str(dest)],text=True).splitlines()
            loads=sorted(case["loads"],key=lambda s:s["address"])
            bias=BASE_ADDR-min(s["address"] for s in loads)
            expected_lines=[f"entry {bias+case['entry'] if case['entry'] else 0}"]
            for i,s in enumerate(loads):
                addr,off,fsz,sz=(s[k] for k in ("address","file_offset","file_bytes","memory_bytes"))
                expected_lines.append(f"load {s['flags']} {off} {addr} {bias+addr} {fsz} {sz}")
                want=data[off:off+fsz]+bytes(sz-fsz)
                check(want==(dest/f"{i}.bin").read_bytes(),f"{p.stem} load {i}: mapped bytes differ")
                total_bytes+=sz;nseg+=1
            check(lines==expected_lines,f"{p.stem}: expected {expected_lines}, got {lines}")
        print(f"PASS ELF segment plan: Rust {sha}, {len(actual)} factory cases, {nseg} segments, {total_bytes} exact pre-relocation bytes; no execution/relocation claim.")


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--candidate",default="HEAD",help="exact Rust candidate commit (default HEAD)")
    verify(ap.parse_args().candidate)
