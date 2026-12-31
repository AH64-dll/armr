#!/usr/bin/env python3
"""Matched Linux launch timing for the source-generated owned managed APK.

Usage:
  python3 tests/migration/measure_managed_launch.py PATH/TO/built/armr

Every launch uses the real packaged Rust CLI. "fresh" prepares a new ARMR_HOME
immediately before the measured run; "reused" runs against one prepared
ARMR_HOME after warmups. This controls only staged ARMR_HOME reuse. It does not
drop OS page/file caches, and fresh must not be read as a cold-cache claim.
This measures subprocess wall time, not FPS, GPU work, or isolated DEX parsing.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from managed_range_app import BUILDER, EXPECTED, combined, invoke, observed_signals


def sha256(path: Path) -> str:
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def nearest_rank(values: list[float], fraction: float) -> float:
    ordered = sorted(values)
    return ordered[max(0, math.ceil(len(ordered) * fraction) - 1)]


def summarize(values: list[float]) -> dict:
    return {
        "raw_ms": values,
        "median_ms": statistics.median(values),
        "p95_ms": nearest_rank(values, 0.95),
        "min_ms": min(values),
        "max_ms": max(values),
    }


def timed_prepare(armr: Path, apk: Path, library: Path) -> float:
    if library.exists():
        raise RuntimeError(f"fresh library path already exists: {library}")
    started = time.perf_counter_ns()
    result = invoke([
        str(armr), "prepare-managed", "--trusted-owned-apk",
        str(apk), str(library),
    ])
    elapsed_ms = (time.perf_counter_ns() - started) / 1e6
    if result.returncode != 0 or not library.is_dir():
        raise RuntimeError(
            f"prepare-managed failed ({result.returncode})\n"
            + combined(result)[-1200:]
        )
    return elapsed_ms


def timed_launch(armr: Path, library: Path, label: str) -> float:
    env = os.environ.copy()
    env["ARMR_HOME"] = str(library.resolve())
    started = time.perf_counter_ns()
    result = invoke(
        [str(armr), "run", "app", "--wait", "--trusted-owned-apk"], env
    )
    elapsed_ms = (time.perf_counter_ns() - started) / 1e6
    if result.returncode != 0:
        raise RuntimeError(
            f"{label} run failed ({result.returncode})\n"
            + combined(result)[-1200:]
        )
    signals = observed_signals(combined(result))
    if signals != EXPECTED:
        raise RuntimeError(
            f"{label} semantic output differs: expected={sorted(EXPECTED)} "
            f"observed={sorted(signals)}"
        )
    return elapsed_ms


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path, help="Path to the built Rust armr CLI")
    parser.add_argument("--samples", type=int, default=8,
                        help="Measured samples per mode, 5..=10 (default 8)")
    parser.add_argument("--warmups", type=int, default=2,
                        help="Discarded alternating warmup pairs, 1..=3 (default 2)")
    args = parser.parse_args()
    if platform.system() != "Linux":
        parser.error("this launch experiment is Linux only")
    if not 5 <= args.samples <= 10:
        parser.error("samples must be 5..=10")
    if not 1 <= args.warmups <= 3:
        parser.error("warmups must be 1..=3")
    armr = args.armr.resolve(strict=True)
    if not armr.is_file() or not os.access(armr, os.X_OK):
        parser.error("armr must be an executable file")
    if not BUILDER.is_file():
        parser.error(f"missing owned fixture builder: {BUILDER}")

    with tempfile.TemporaryDirectory(prefix="armr-managed-launch-") as raw:
        tmp = Path(raw)
        apk_dir = tmp / "source-apk"
        built = invoke([sys.executable, str(BUILDER), "--out", str(apk_dir)])
        if built.returncode != 0:
            raise RuntimeError("owned fixture build failed\n" + combined(built)[-1200:])
        apk = apk_dir / "owned-dex.apk"
        if not apk.is_file():
            raise RuntimeError("owned fixture build produced no APK")
        apk_hash = sha256(apk)

        reused_library = tmp / "reused-library"
        reused_setup_ms = timed_prepare(armr, apk, reused_library)

        samples: list[dict] = []
        for run in range(args.warmups + args.samples):
            order = ["fresh", "reused"] if run % 2 == 0 else ["reused", "fresh"]
            for mode in order:
                prepare_ms = None
                if mode == "fresh":
                    library = tmp / f"fresh-library-{run}"
                    prepare_ms = timed_prepare(armr, apk, library)
                else:
                    library = reused_library
                run_ms = timed_launch(armr, library, f"{mode} run {run}")
                if run < args.warmups:
                    continue
                sample_index = run - args.warmups
                if sample_index == len(samples):
                    samples.append({"sample": sample_index, "order": list(order)})
                if mode == "fresh":
                    samples[sample_index]["fresh_prepare_ms"] = prepare_ms
                    samples[sample_index]["fresh_run_ms"] = run_ms
                else:
                    samples[sample_index]["reused_run_ms"] = run_ms

        if sha256(apk) != apk_hash:
            raise RuntimeError("source-generated APK changed during experiment")

    fresh_prepare = [row["fresh_prepare_ms"] for row in samples]
    fresh_run = [row["fresh_run_ms"] for row in samples]
    reused_run = [row["reused_run_ms"] for row in samples]
    report = {
        "scope": (
            "real packaged Linux Rust CLI launch of the unchanged source-generated "
            "owned managed-activity APK; subprocess wall time including CLI startup "
            "and exit; not FPS, GPU, or isolated parser timing"
        ),
        "cli_sha256": sha256(armr),
        "apk_sha256": apk_hash,
        "apk_unchanged": True,
        "cache_control": {
            "fresh": (
                "new empty ARMR_HOME; prepare-managed runs immediately before each "
                "measured launch, then run uses that freshly staged library"
            ),
            "reused": (
                "one ARMR_HOME prepared once before warmups; each measured launch "
                "reuses it, with alternating launch order against fresh"
            ),
            "not_controlled": (
                "OS page and filesystem caches are inherited and are not dropped "
                "or reported as cold; no cache-control command is faked"
            ),
        },
        "samples": args.samples,
        "warmups": args.warmups,
        "fresh": {
            "prepare_ms": summarize(fresh_prepare),
            "run_ms": summarize(fresh_run),
        },
        "reused": {
            "initial_prepare_ms": reused_setup_ms,
            "run_ms": summarize(reused_run),
        },
        "paired_samples": samples,
        "semantic_output": {
            "required": sorted(EXPECTED),
            "all_measured_runs_matched": True,
            "policy": (
                "abort unless every measured launch emits exactly one owned "
                "onCreate log marker and the destroyed_after_finish lifecycle line"
            ),
        },
        "reporting": (
            "fresh prepare and fresh run are separate; reused has no per-sample "
            "prepare; compare launch distributions only after checking order and load"
        ),
    }
    json.dump(report, sys.stdout, indent=2)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
