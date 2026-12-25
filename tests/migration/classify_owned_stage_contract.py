"""Exercise the actual CLI stage classifier. No launch/guest invocation.

The four required inputs and optional fifth shared-worker input are cooperative
private stages generated from the original
owned fixtures. Mutations, link controls and extra-file probes use fresh copies.
Classification does not authenticate unrelated payloads, signer, or arbitrary
APK eligibility. This script does not execute any guest file.
"""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT_ELF = Path("payload/lib/arm64-v8a/libarmrfixture.so")
HELPER_ELF = Path("payload/lib/arm64-v8a/libarmrprocess.so")
MANIFEST = Path("payload/AndroidManifest.xml")
MARKER = Path("payload/assets/marker.bin")
NOTE = Path("payload/assets/notes/scene.txt")
EXPECTED = {
    "cpu": "exact_elf_manifest_selection",
    "egl": "exact_elf_manifest_selection",
    "assets": "exact_elf_two_assets_manifest_selection",
    "java_assets": "exact_elf_two_assets_manifest_selection",
    "java_streams": "exact_elf_two_assets_manifest_selection",
    "graph": "exact_two_elf_two_assets_manifest",
    "worker_activity": "exact_elf_manifest_unused_assets_unverified",
}
LAUNCH = {
    "cpu": "run-owned-activity", "egl": "optional_desktop_or_offscreen",
    "assets": "run-owned-assets", "java_assets": "run-owned-java-assets", "java_streams": "run-owned-java-streams", "graph": "run-owned-graph",
    "worker_activity": "run-owned-worker-activity",
}


def snapshot(root):
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in root.rglob("*") if p.is_file()}


def run(exe, stages):
    before = {k: snapshot(v) for k, v in stages.items()}
    n = good_n = 0
    with tempfile.TemporaryDirectory(prefix="armr-classify-owned-") as td:
        out = Path(td)

        def attempt(path, kind=None, trust=True):
            nonlocal n, good_n
            args = [str(exe), "classify-owned-stage"]
            if trust:
                args.append("--trusted-private-stage")
            p = subprocess.run([*args, str(path)], capture_output=True, text=True, encoding="utf-8", timeout=10)
            assert (p.returncode == 0) == (kind is not None), (args, path, p.stdout, p.stderr)
            if kind is not None:
                expect = (f"owned_stage_kind={kind} admission_checked={EXPECTED[kind]} "
                          f"optional_launch={LAUNCH[kind]} signer=unverified "
                          "execution=not_attempted general_apk=unsupported")
                assert p.stdout.strip() == expect, p.stdout
                good_n += 1
            else:
                assert "owned_stage_kind=" not in p.stdout
            n += 1

        def copy(kind, label):
            return Path(shutil.copytree(stages[kind], out / f"{kind}-{label}"))

        def tamper(path):
            raw = bytearray(path.read_bytes())
            assert len(raw) > 0
            raw[-1] ^= 1
            path.write_bytes(raw)

        attempt(out / "missing")
        for kind, stage in stages.items():
            attempt(stage, kind)
            attempt(stage, trust=False)
            p = copy(kind, "incomplete")
            (p/"INCOMPLETE").write_text("incomplete")
            attempt(p)
            p = copy(kind, "receipt")
            (p/"COMPLETE").write_text("files_crc_verified=6\n")
            attempt(p)
            p = copy(kind, "missing-receipt")
            (p/"COMPLETE").unlink()
            attempt(p)
            p = copy(kind, "elf-tamper")
            tamper(p/ROOT_ELF)
            attempt(p)
            p = copy(kind, "manifest")
            (p/MANIFEST).write_bytes(b"inert malformed XML")
            attempt(p)
            p = copy(kind, "link")
            (p/ROOT_ELF).unlink()
            (p/ROOT_ELF).symlink_to(stage/ROOT_ELF)
            attempt(p)
            p = out / f"linked-{kind}"
            p.symlink_to(stage, target_is_directory=True)
            attempt(p)
            if kind in ("assets", "java_assets", "java_streams", "graph"):
                for file in (MARKER, NOTE):
                    p = copy(kind, f"tamper-{file.name}")
                    tamper(p/file)
                    attempt(p)
            else:
                # Other routes check selection and exact ELF; they do NOT
                # consume these unrelated assets. Verify scope, not all files.
                p = copy(kind, "unrelated-asset")
                tamper(p/MARKER)
                attempt(p, kind)
            if kind == "graph":
                p = copy(kind, "helper-tamper")
                tamper(p/HELPER_ELF)
                attempt(p)
                p = copy(kind, "helper-link")
                (p/HELPER_ELF).unlink()
                (p/HELPER_ELF).symlink_to(stage/HELPER_ELF)
                attempt(p)
            attempt(stage, kind)
    assert all(snapshot(v) == before[k] for k, v in stages.items()), "original private stage changed"
    print(f"PASS {n} actual classification checks ({good_n} scoped classifications, "
          f"{n-good_n} explicit refusals), inputs unchanged; no launch, signer or general APK claim.")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--exe", type=Path, required=True)
    for kind in EXPECTED:
        p.add_argument(f"--{kind.replace('_','-')}", type=Path, required=kind not in ("worker_activity", "java_assets", "java_streams"))
    a = p.parse_args()
    run(a.exe.resolve(strict=True), {k: getattr(a, k).resolve(strict=True)
                                    for k in EXPECTED if getattr(a,k) is not None})
