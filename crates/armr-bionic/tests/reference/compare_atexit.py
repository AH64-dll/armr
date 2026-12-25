"""Differential, synthetic only. Run from any tracked worktree with C++20 and Cargo.
The frozen finalizer source is compiled unchanged, with only the Windows import
registry transport replaced. This is not a Windows compiler/JIT/runtime test."""
from pathlib import Path
import os
import subprocess
import tempfile

BASE = "04f69c42d58ae35ebb3c7e4ce8acbda1dca6e7b5"
HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
SEQUENCE = """n
c
r 0 10 2
r 4368 11 1
r 8736 22 2
n
n
c
r 13104 33 3
n
c
n
c
n
r 17472 44 4
r 21840 55 5
r 26208 66 6
r 30576 77 7
n
c
r 34944 88 8
d
n
d
""".encode()

def run(command, **kwargs):
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, **kwargs).stdout

with tempfile.TemporaryDirectory(prefix="armr-atexit-") as tmp:
    out = Path(tmp)
    for name in ("bionic_atexit.cpp", "bionic_atexit.h", "import_registry.h"):
        (out / name).write_bytes(run(["git", "-C", str(REPO), "show", f"{BASE}:native-runtime/win/aarch64/{name}"]))
    exe = out / "oracle"
    run([os.environ.get("CXX", "c++"), "-std=c++20", "-pthread", "-I", str(out),
         str(HERE / "atexit_oracle.cpp"), str(out / "bionic_atexit.cpp"), "-o", str(exe)])
    original = run([str(exe)], input=SEQUENCE)
    reviewed = run(["cargo", "run", "--quiet", "--offline", "--manifest-path",
                    str(HERE.parents[1] / "Cargo.toml"), "--example", "atexit_trace"], input=SEQUENCE)
    if original != reviewed:
        raise SystemExit(f"finalizer trace mismatch:\nC++ {original!r}\nRust {reviewed!r}")
    print(f"Matched {len(original.splitlines())} original/Rust finalizer results on synthetic operations.")
