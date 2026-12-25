#!/usr/bin/env python3
"""Prepare a locally built, explicitly owned fixture bundle, not a game runtime."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile

REPO = Path(__file__).resolve().parents[1]
CPU_ELF_SHA = "dd513e735a8975283bc509d5552270977ca1d925ad71d1a598179908aef7dc61"
LIB_NAME = "libarmr_dynarmic_owned.so"

def fail(msg: str) -> None:
    raise SystemExit(msg)

def call(args: list[str], *, env: dict[str, str] | None = None) -> None:
    subprocess.run(args, cwd=REPO, env=env, check=True)

def bounded_copy(source: Path, destination: Path, limit: int, expected: str) -> str:
    """Copy exactly one caller-trusted regular file and hash the copied bytes."""
    metadata = source.lstat()
    if not stat.S_ISREG(metadata.st_mode) or metadata.st_size > limit:
        fail(f"not a bounded regular trusted input: {source.name}")
    digest = hashlib.sha256()
    size = 0
    with source.open("rb") as reader, destination.open("xb") as writer:
        while part := reader.read(65536):
            size += len(part)
            if size > limit:
                fail("input exceeds configured size limit")
            digest.update(part)
            writer.write(part)
    actual = digest.hexdigest()
    if actual != expected:
        fail(f"copied bytes SHA256 mismatch for {source.name}")
    return actual

def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--trusted-wrapper", required=True, type=Path)
    p.add_argument("--wrapper-sha256", required=True, help="Expected hash from your pinned build")
    p.add_argument("--trusted-owned-elf", required=True, type=Path)
    p.add_argument("--out", required=True, type=Path, help="Fresh private destination under trusted parent")
    p.add_argument("--verify", action="store_true", help="Explicitly run the original allowlisted fixture")
    args = p.parse_args()
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        fail("Only Linux x86_64 local bundle construction is supported")
    if len(args.wrapper_sha256) != 64 or any(c not in "0123456789abcdef" for c in args.wrapper_sha256):
        fail("expected lowercase SHA256")
    if os.environ.get("LD_PRELOAD"):
        fail("unset LD_PRELOAD before building this fixture")
    # No access to the network from cargo. User must separately provision exact
    # checked dependencies and compiler, read native bridge source and verify.
    env = dict(os.environ)
    env["CARGO_NET_OFFLINE"] = "true"
    git = ["git", "-C", str(REPO)]
    sha = subprocess.check_output(git + ["rev-parse", "HEAD"], text=True).strip()
    if subprocess.check_output(git + ["status", "--porcelain", "--untracked-files=normal"], text=True):
        fail("Commit local source changes before recording a bundle")
    out = args.out.absolute()
    if not out.parent.is_dir():
        fail("destination parent must exist and be trusted")
    try:
        out.mkdir(mode=0o700)  # no overwrite, including dangling symlink
    except FileExistsError:
        fail("destination already exists; no overwrite")
    marker = out / "INCOMPLETE"
    marker.write_text("Local fixture preparation not complete. Do not launch.\n", encoding="utf-8")
    (out / "lib").mkdir(mode=0o700)
    lib = out / "lib" / LIB_NAME
    bounded_copy(args.trusted_wrapper.absolute(), lib, 256 * 1024 * 1024, args.wrapper_sha256)
    with tempfile.TemporaryDirectory(prefix="armr-owned-build-") as scratch:
        temp = Path(scratch)
        elf = temp / "fixture.so"
        bounded_copy(args.trusted_owned_elf.absolute(), elf, 1024 * 1024, CPU_ELF_SHA)
        apk = temp / "owned.apk"
        call(["python3", str(REPO / "fixtures/migration/native-activity/build_unsigned_fixture.py"),
              "--trusted-owned-elf", str(elf), "--storage", "deflate", "--out", str(apk)])
        env["CARGO_TARGET_DIR"] = str(temp / "target")
        env.pop("RUSTFLAGS", None)
        env["CARGO_ENCODED_RUSTFLAGS"] = f"-Lnative={lib.parent}"
        env["LD_LIBRARY_PATH"] = str(lib.parent)
        call(["cargo", "+1.85.1", "build", "--release", "--locked", "--offline",
              "--target", "x86_64-unknown-linux-gnu",
              "-p", "armr-cli", "--features", "supervised-activity,import-apk"], env=env)
        built = temp / "target/x86_64-unknown-linux-gnu/release/armr"
        binary = out / "armr"
        shutil.copyfile(built, binary)
        binary.chmod(0o700)
        call([str(binary), "stage-apk", "--authorized-local-apk", str(apk),
              str(out / "owned-stage")], env=env)
        if args.verify:
            call([str(binary), "launch-owned-activity", "--trusted-owned-fixture",
                  str(out / "owned-stage")], env=env)
        hashes = {"armr_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                  "wrapper_sha256": args.wrapper_sha256,
                  "elf_sha256": CPU_ELF_SHA,
                  "source_commit": sha,
                  "scope": "first-party headless owned canary only",
                  "verification": "owned_cpu_lifecycle_passed" if args.verify else "not_run"}
        (out / "BUNDLE.json").write_text(json.dumps(hashes, indent=2) + "\n", encoding="utf-8")
    launcher = out / "Start-Owned-Activity.sh"
    launcher.write_text("""#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
[ -f "$root/BUNDLE.json" ] && [ ! -e "$root/INCOMPLETE" ] && [ ! -L "$root/INCOMPLETE" ] || exit 2
[ -z "${LD_PRELOAD:-}" ] || { echo 'unset LD_PRELOAD' >&2; exit 2; }
# Expected digests are embedded by this local builder. This checks accidental
# corruption, not a signature or a sandbox against same-user modifications.
cd "$root"
verify() {
    [ -f "$1" ] && [ ! -L "$1" ] || exit 2
    actual=$(sha256sum -- "$1") || exit 2
    [ "${actual%% *}" = "$2" ] || { echo "bundle file hash mismatch: $1" >&2; exit 2; }
}
verify armr @BINARY_SHA@
verify lib/libarmr_dynarmic_owned.so @WRAPPER_SHA@
LD_LIBRARY_PATH="$root/lib" "$root/armr" launch-owned-activity --trusted-owned-fixture "$root/owned-stage"
""".replace("@BINARY_SHA@", hashes["armr_sha256"]).replace("@WRAPPER_SHA@", hashes["wrapper_sha256"]), encoding="utf-8")
    launcher.chmod(0o700)
    marker.unlink()
    print(f"Prepared local owned-only canary bundle: {out}")
    print("System C/C++ runtime dependencies still required, not a signed release or generic APK launcher.")

if __name__ == "__main__":
    main()
