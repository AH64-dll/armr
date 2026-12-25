"""Real CLI routing controls for exactly the original source-owned private stages.
No arbitrary APK or physical-device execution; EGL must refuse the headless CLI.
"""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile

KINDS = {"cpu":"ACTIVITY", "assets":"ASSETS", "graph":"GRAPH", "worker":"WORKER_ACTIVITY", "java_assets":"JAVA_ASSETS", "java_streams":"JAVA_STREAMS"}


def hashes(root):
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in root.rglob("*") if p.is_file()}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exe", required=True, type=Path)
    for kind in [*KINDS, "egl"]:
        ap.add_argument(f"--{kind.replace('_','-')}", required=kind != "java_streams", type=Path)
    a = ap.parse_args()
    exe = a.exe.resolve(strict=True)
    stages = {k:getattr(a,k).resolve(strict=True) for k in [*KINDS,"egl"] if getattr(a,k) is not None}
    before = {k:hashes(v) for k,v in stages.items()}
    positive = negative = 0

    def action(command, stage, expect=None, flag=True, extras=()):
        nonlocal positive, negative
        args = [str(exe), command] + (["--trusted-owned-fixture"] if flag else []) + [str(stage), *extras]
        r = subprocess.run(args, capture_output=True, text=True, encoding="utf-8", timeout=30, stdin=subprocess.DEVNULL)
        if expect is None:
            assert r.returncode != 0 and " PASS " not in r.stdout, (args,r.stdout,r.stderr)
            negative += 1
        else:
            assert r.returncode == 0 and expect in r.stdout, (args,r.stdout,r.stderr)
            positive += 1

    with tempfile.TemporaryDirectory(prefix="armr-unified-owned-") as td:
        temp = Path(td)
        for kind, stage in stages.items():
            if kind != "egl":
                want = KINDS[kind]
                action("run-owned-stage", stage, f"ARMR_OWNED_STAGED_{want} PASS")
                action("launch-owned-stage", stage, f"ARMR_SUPERVISED_OWNED_{want} PASS", extras=("20000",))
            else:
                # The exact EGL fixture is known but never silently routed to
                # a CPU implementation not equivalent to its media workload.
                action("run-owned-stage", stage)
                action("launch-owned-stage", stage)
            action("run-owned-stage", stage, flag=False)
            action("launch-owned-stage", stage, extras=("0",))
            action("run-owned-stage", stage, extras=("1",))
            bad = Path(shutil.copytree(stage, temp / kind))
            elf = bad / "payload/lib/arm64-v8a/libarmrfixture.so"
            elf.write_bytes(elf.read_bytes()+b"changed")
            action("run-owned-stage", bad)
            action("launch-owned-stage", bad)
        action("run-owned-stage", temp / "missing")
    assert all(hashes(v) == before[k] for k,v in stages.items()), "input stage bytes changed"
    print(f"PASS {positive} genuine exact owned direct/supervised, {negative} explicit refusals; input bytes unchanged; EGL optional adapter required")


if __name__ == "__main__":
    main()
