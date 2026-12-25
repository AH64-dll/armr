"""Freeze all Git blobs at the C++ baseline. No working-tree glob or runtime inference."""
import argparse
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = "04f69c42d58ae35ebb3c7e4ce8acbda1dca6e7b5"
UP = "native-runtime/win/aarch64/"
TARGET = ROOT / "docs/migration/coverage/baseline.json"
GATE = "windows/Test-NativeAarch64.ps1"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def at(path):
    return git("show", BASE + ":" + path).decode("utf-8-sig")


# Conservative links: these identify the contracts to preserve, not tests that have passed.
def owner(path):
    name = Path(path).stem
    if path.startswith("docs/media/"):
        return 6, "reference only; do not redistribute as fixtures", "not a test"
    if path.startswith("games/") or name in ("game_profile", "game_script", "aarch64_profile_runtime",
            "ctr_entry_bridge", "ctr_entry_probe", "candy_entry_bridge", "candy_entry_probe", "profile_probe",
            "Start-ArmrGame", "Invoke-CandyNativeEntryProbe", "CandyEntryProbeProvenance"):
        return 1, "session + profile compatibility", "profile/host; actual game unverified"
    if path.startswith(UP):
        if name.endswith(("_fixture", "_smoke")) or name == "CMakeLists":
            if name == "chat_head_smoke":
                return 6, "chat head overlay", "ArmrChatHeadSmoke --selftest; separate interactive check"
            return 6, "zero-payload fixtures/build definitions", GATE
        if name.startswith(("guest_jni", "desktop_jvm")):
            return 5, "JNI and JVM adapter", "ArmrGuestJniDesktopSmoke and ArmrElf64Smoke"
        if name.startswith(("native_gles", "native_opensles")):
            return 4, "GLES, input, null OpenSL ES", "ArmrNativeGlesSmoke and ArmrElf64Smoke; not audible output"
        if name.startswith(("elf64_", "guest_", "aarch64_guest_session", "armr_call_view",
                "import_registry", "worker_execution_telemetry", "bionic_dynamic_loader", "bionic_memory", "bionic_mappings")):
            return 2, "ELF, ABI, memory, CPU and imports", "ArmrElf64Smoke / ArmrAarch64Smoke / ArmrThreadSmoke"
        if name.startswith(("bionic_", "host_inflate", "pvz_inflate_", "candy_")):
            return 3, "host ABI, OS service, media shims", "ArmrElf64Smoke / core suite; service-specific parity pending"
        raise ValueError("unmapped first-party path: " + path)
    if path.startswith(("native-runtime/win/ui/", "launcher/")):
        return 4, "host UI/launcher and input", "full native build + interactive desktop"
    if path.startswith("java-stubs/"):
        return 5, "Java fixture", "ArmrGuestJniDesktopSmoke"
    return 6, "build, packaging, verification or repository support", "repository/build evidence; not execution"


def inventory():
    records = []
    for item in git("ls-tree", "-rz", BASE).split(b"\0"):
        if not item:
            continue
        header, raw = item.split(b"\t", 1)
        mode, typ, blob = header.decode().split()
        path = raw.decode()
        if typ != "blob":
            raise ValueError("unhandled baseline entry " + path)
        lane, contract, gate = owner(path)
        records.append(dict(path=path, blob=blob, mode=mode, lane=lane, contract=contract, gate=gate))
    functions = {}
    for path in [r["path"] for r in records if r["path"].endswith("_fixture.h")]:
        functions[path] = re.findall(r"std::vector<std::uint8_t>\s+(Make\w+)\s*\(", at(path))
    return {
        "schema": 1, "baseline_commit": BASE, "baseline_tree": git("rev-parse", BASE+"^{tree}").decode().strip(),
        "row_defaults": {"status": "baseline-only", "new_path": None, "evidence_commit": None},
        "scope": "Complete historical Git tree; these are assigned contracts, not present Rust coverage.",
        "all_blobs": records, "synthetic_fixture_factories": functions,
    }


def main():
    ap = argparse.ArgumentParser(__doc__)
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    data = inventory()
    expected = json.dumps(data, indent=2, ensure_ascii=False) + "\n"
    if args.check:
        if not TARGET.is_file() or TARGET.read_text(encoding="utf-8") != expected:
            raise SystemExit("inventory differs from the pinned Git tree")
    else:
        TARGET.write_bytes(expected.encode())
    print("baseline inventory:", len(data["all_blobs"]), "blobs /",
          sum(map(len, data["synthetic_fixture_factories"].values())), "synthetic factories")


if __name__ == "__main__":
    main()
