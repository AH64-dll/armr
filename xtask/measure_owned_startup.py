#!/usr/bin/env python3
"""Matched, bounded end-to-end measurements of ARMR's exact owned canary only."""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import shutil
import subprocess
import tempfile
import time
import sys

REPO = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO / "fixtures" / "migration"))
from bare_guest import build  # original repository-owned synthetic ELF

EXPECTED_ELF = "ce43604adeda6a77d388a41820280626da0d049632bbcb359630a183cc5d5ab8"
EXPECTED_ACTIVITY = "ARMR_OWNED_STAGED_ACTIVITY PASS posts=3 pixels=192 handled=2"

def sha(path: Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

def describe(path: Path, revision: str) -> dict:
    return {"binary_sha256": sha(path), "source_revision_declared": revision}

def checked_time(command: list, expected: str, env: dict) -> float:
    start = time.perf_counter_ns()
    result = subprocess.run(command, capture_output=True, text=True, timeout=20, env=env)
    end = time.perf_counter_ns()
    if result.returncode != 0 or expected not in result.stdout:
        raise RuntimeError("fixture did not return expected genuine receipt; measurement refused")
    return (end - start) / 1e6

def quantile(values: list[float], frac: float) -> float:
    return sorted(values)[max(0, math.ceil(len(values) * frac) - 1)]

def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--trusted-reference", type=Path, required=True, help="Owned ARMR executable built with the same features")
    p.add_argument("--trusted-candidate", type=Path, required=True)
    p.add_argument("--reference-revision", required=True)
    p.add_argument("--candidate-revision", required=True)
    p.add_argument("--trusted-wrapper", type=Path, required=True)
    p.add_argument("--wrapper-sha256", required=True)
    p.add_argument("--owned-cpu-stage", type=Path, required=True, help="Exact first-party allowlisted headless fixture")
    p.add_argument("--samples", type=int, default=10)
    p.add_argument("--out", type=Path, required=True, help="New result file; never overwritten")
    a = p.parse_args()
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        p.error("This comparative measurement recipe is Linux x86_64 only.")
    if not 5 <= a.samples <= 30:
        p.error("samples must be 5..=30")
    if os.environ.get("LD_PRELOAD"):
        p.error("unset LD_PRELOAD for matched fixture measurements")
    if a.out.exists() or a.out.is_symlink():
        p.error("choose a new result path")
    executables = {"reference": a.trusted_reference.resolve(strict=True),
                   "candidate": a.trusted_candidate.resolve(strict=True)}
    stage = a.owned_cpu_stage.resolve(strict=True)
    payload = stage / "payload/lib/arm64-v8a/libarmrfixture.so"
    if sha(payload) != "dd513e735a8975283bc509d5552270977ca1d925ad71d1a598179908aef7dc61":
        p.error("not the exact owned CPU payload")
    image = build()
    if hashlib.sha256(image).hexdigest() != EXPECTED_ELF:
        p.error("original owned ELF changed; update protocol and review before measuring")
    report = {
        "scope": "headless owned synthetic subprocess latency; warm OS cache, new process per sample; not FPS, device timing, general games or speedup claims",
        "host": {"system": platform.system(), "release": platform.release(), "machine": platform.machine(), "logical_cpus": os.cpu_count()},
        "protocol": "two warmups per case; alternate order per sample; same copied native translator and staged bytes; wall-clock includes CLI startup and subprocess exit",
        "samples_per_case": a.samples,
        "reference": describe(executables["reference"], a.reference_revision),
        "candidate": describe(executables["candidate"], a.candidate_revision),
        "synthetic_elf_sha256": EXPECTED_ELF,
        "owned_cpu_elf_sha256": sha(payload),
        "wrapper_sha256": a.wrapper_sha256,
        "cases": {},
    }
    if (a.reference_revision != a.candidate_revision
            and report["reference"]["binary_sha256"] == report["candidate"]["binary_sha256"]):
        p.error("different source revisions produced identical binaries; use independently clean target directories and verify provenance before comparison")
    with tempfile.TemporaryDirectory(prefix="armr-owned-measure-") as temp:
        d = Path(temp)
        copies = {}
        for key, original in executables.items():
            if original.stat().st_size > 128 * 1024 * 1024:
                p.error("executable exceeds bounded copy limit")
            copied = d / key
            shutil.copyfile(original, copied)
            if copied.stat().st_size > 128 * 1024 * 1024 or sha(copied) != report[key]["binary_sha256"]:
                p.error("copied executable changed; refusing timing")
            copied.chmod(0o700)
            copies[key] = copied
        executables = copies
        lib = d / "libarmr_dynarmic_owned.so"
        source = a.trusted_wrapper.resolve(strict=True)
        if source.stat().st_size > 256 * 1024 * 1024:
            p.error("wrapper exceeds bounded copy limit")
        lib.write_bytes(source.read_bytes())
        if sha(lib) != a.wrapper_sha256:
            p.error("native wrapper hash mismatch")
        elf = d / "owned.elf"
        elf.write_bytes(image)
        env = dict(os.environ, LD_LIBRARY_PATH=str(d), MESA_SHADER_CACHE_DISABLE="true")
        cases = {
            "arithmetic": (["fixture-run", "--trusted-owned-fixture", str(elf), "armr_qa_add7", "19", "31"], "ARMR_NATIVE_FIXTURE_RETURN x0=57 state=Stopped"),
            "cpu_lifecycle": (["run-owned-activity", "--trusted-owned-fixture", str(stage)], EXPECTED_ACTIVITY),
            "supervised_lifecycle": (["launch-owned-activity", "--trusted-owned-fixture", str(stage)], "ARMR_SUPERVISED_OWNED_ACTIVITY PASS"),
        }
        for name, (argv, expected) in cases.items():
            samples = {key: [] for key in executables}
            for run in range(a.samples + 2):
                order = ("reference", "candidate") if run % 2 == 0 else ("candidate", "reference")
                for key in order:
                    elapsed = checked_time([str(executables[key]), *argv], expected, env)
                    if run >= 2:
                        samples[key].append(elapsed)
            summary = {}
            for key, values in samples.items():
                summary[key] = {"raw_ms": values, "median_ms": statistics.median(values),
                                "p95_ms": quantile(values, 0.95), "max_ms": max(values)}
            report["cases"][name] = summary
    with a.out.open("x", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
        f.write("\n")
    for name, outcomes in report["cases"].items():
        print(name, {key: round(value["median_ms"], 3) for key, value in outcomes.items()})
    print("Synthetic warm subprocess wall time only; no game or physical hardware benchmark.")

if __name__ == "__main__":
    main()
