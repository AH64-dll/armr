#!/usr/bin/env python3
"""Compile an owned, benign isolation probe; explicitly run only on an authorized native Linux host.

Checks a narrow candidate configuration, not ARMR guest isolation, complete
network denial, resource quotas, all descriptors, or process-tree containment.
No fallback to relaxed namespace/options. No real package or user data.
"""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile

SOURCE = Path(__file__).resolve().parents[1] / "tests/migration/refsrc/linux_isolation_probe.c"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run-native-host", action="store_true", help="explicitly exercise candidate isolation on this authorized host")
    parser.add_argument("--cc", default="cc", help="trusted native C compiler")
    args = parser.parse_args()
    if sys.platform != "linux":
        parser.error("native Linux host only")
    with tempfile.TemporaryDirectory(prefix="armr-isolation-owned-") as tmp:
        root = Path(tmp)
        probe = root / "probe"
        grant = root / "grant"
        grant.write_bytes(b"ARMR-OWNED\n")
        ambient = root / "ambient"
        ambient.write_bytes(b"ARMR-AMBIENT-SYNTHETIC\n")
        os.chmod(grant, 0o600)
        os.chmod(ambient, 0o600)
        subprocess.run([args.cc, "-static", "-O2", "-Wall", "-Wextra", "-Werror", str(SOURCE), "-o", str(probe)], check=True, timeout=120, stdin=subprocess.DEVNULL)
        print("owned_static_probe_sha256", hashlib.sha256(probe.read_bytes()).hexdigest(), flush=True)
        if not args.run_native_host:
            print("compiled only; isolation enforcement NOT RUN")
            return 0
        bwrap = shutil.which("bwrap")
        if not bwrap:
            print("UNAVAILABLE: Bubblewrap not on PATH; no weaker fallback", file=sys.stderr)
            return 2
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen(1)
            port = listener.getsockname()[1]
            cmd = [bwrap, "--unshare-all", "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL",
                   "--ro-bind", str(probe), "/probe", "--dir", "/owned", "--ro-bind", str(grant), "/owned/allowed.txt",
                   "--tmpfs", "/tmp", "--chdir", "/tmp", "/probe", str(ambient), str(port)]
            try:
                run = subprocess.run(cmd, capture_output=True, text=True, timeout=10, stdin=subprocess.DEVNULL, close_fds=True)
            except subprocess.TimeoutExpired:
                print("FAIL: isolation probe timed out; no fallback", file=sys.stderr)
                return 2
            print(run.stdout, end="")
            if run.returncode or "ARMR_BENIGN_LINUX_ISOLATION PASS" not in run.stdout:
                print(run.stderr, end="", file=sys.stderr)
                print("UNVERIFIED: native probe failed/refused; no fallback", file=sys.stderr)
                return 2
            if grant.read_bytes() != b"ARMR-OWNED\n" or ambient.read_bytes() != b"ARMR-AMBIENT-SYNTHETIC\n":
                print("FAIL: host synthetic sentinel modified", file=sys.stderr)
                return 2
            listener.setblocking(False)
            try:
                conn, _ = listener.accept()
            except BlockingIOError:
                return 0
            else:
                conn.close()
                print("FAIL: host loopback sentinel reached", file=sys.stderr)
                return 2


if __name__ == "__main__":
    raise SystemExit(main())
