#!/usr/bin/env python3
"""Conservative disposition of each original baseline Git blob, not parity."""
import argparse
import collections
import json
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]
COVERAGE=ROOT/"docs/migration/coverage"
BASELINE="04f69c42d58ae35ebb3c7e4ce8acbda1dca6e7b5"
REVIEW="82fb108b5a783b3064f108e4bac924244086a0e6"
PARTIAL="partial_scoped_counterpart"
OPEN="retained_unported_or_unverified"
REFERENCE="reference_or_oracle"
DEPENDENCY="retained_external_dependency"

def info(status,scope,remaining):
    return {"status":status,"scope":scope,"remaining":remaining}
def row(path,lane,core):
    name=Path(path).stem
    if lane==2:
        a=core[path]
        return info(PARTIAL if a["status"] in ("partial","implemented-scoped","implemented_scoped") else OPEN,
                    "A2 exact per-file review: core-lane2.json; "+a["status"],
                    "See exact original-path open contracts in core-lane2.json; no full source substitution.")
    if lane==1:
        if path.endswith(".profile") or name=="game_profile":
            return info(PARTIAL,"Rust profile parser, bounded copy-edit and classification diagnostics","Full launcher/profile runtime semantics, compatibility routing and native device tests.")
        if path.endswith(".compat"):
            return info(REFERENCE,"Read-only structural inspection; no declarations activated","Real supported Android API behavior, never automatic fake historical identity/service values.")
        if path.endswith(".lua") or name=="game_script":
            return info(OPEN,"Legacy scripting retained unchanged","Actual safe Lua/script host compatibility, original native app lifecycle and script semantics.")
        if name=="aarch64_profile_runtime":
            return info(PARTIAL,"Owned NativeActivity startup/teardown, one shared Activity+guest worker+owned FD/assets+owner software EGL/input session and fixed stage/namespace canaries","General profile-directed loader, full guest/worker framework and OS isolation.")
        return info(OPEN,"Retained original title-specific probes/launch script; no game assets or titled app run","General reusable runtime replacing title-specific paths, native original behavior and legal corpus acceptance.")
    if lane==3:
        partial={
            "bionic_assets":"checked scoped immutable asset grants",
            "bionic_atexit":"24 exact original finalizer traces and scoped teardown",
            "bionic_format":"actual bounded typed ARM64 direct/va-list buffer formatting and compiler-generated stack-spill controls; 2126 exact oracle rows plus explicit refusals",
            "bionic_files":"private FD grants/mounts/stat/lock, MAP_PRIVATE and actual scoped directory operations",
            "bionic_locales":"ASCII C-locale string/number subset",
            "bionic_math":"52 checked scoped numeric imports through genuine typed guest register frames; 2785 independent LP64 math cases",
            "bionic_numbers":"bounded narrow/wide integer and 2286 differential rows",
            "bionic_process":"guest env, pid, auxv/page, private futex",
            "bionic_properties":"truthful bounded ABI/product only",
            "bionic_random":"OS entropy/grants and deterministic integer subset",
            "bionic_runtime":"Rust Services + actual named guest imports and worker dispatcher",
            "bionic_signals":"guest-only metadata/mask/altstack; 457 matched+8 corrected rows; no delivery",
            "bionic_stdio":"actual descriptor-backed scoped stream operations",
            "bionic_sync":"checked mutex/cond/sem/rwlock/once and native workers",
            "bionic_thread_state":"checked per-owner thread/stop/TLS mapping",
            "bionic_threads":"genuine guest pthread create/join/detach/exit and optional hooks",
            "bionic_time":"native clocks/calendar/UTC/local and checked ABI; scoped actual Windows C9.1 clock test passed",
            "bionic_tls":"actual static IE template/thread storage and cleanup",
        }
        if name in partial:
            return info(PARTIAL,partial[name],"See crates/armr-bionic/PORT-COVERAGE.md; original full behavior and native Windows/runtime remain open.")
        return info(OPEN,"Retained legacy file; no equivalent general Rust contract verified","Typed FP/varargs/nonlocal jumps/logging or host title-specific wrappers/inflate as appropriate; real source/ABI parity required.")
    if lane==4:
        if name=="native_gles":
            return info(PARTIAL,"Actual scoped GLES/EGL/input routes and real Mesa pbuffer; native/angle-ffi/COVERAGE.md","Remaining named registrations, real graphics/device/window and game compatibility.")
        if name=="native_opensles":
            return info(PARTIAL,"Actual guest OpenSL scoped PCM queue/object ABI timed-discard","Audible device output and full OpenSL/AAudio; current backend silent.")
        if name in ("game_window","game_window_messages","main"):
            return info(PARTIAL,"Optional native window shell and unified Rust headless exact stage/profile copy/owned supervisor; real shared owner software graphics canary, not GUI default","Real physical window/input, desktop launcher feature parity and OS isolation.")
        return info(OPEN,"Legacy chat-head overlay retained","Equivalent UI, focus/accessibility and native desktop test.")
    if lane==5:
        if path.endswith("Probe.java"):
            return info(REFERENCE,"Original fixed Java Probe oracle retained, separate controlled OpenJDK fixture","Not arbitrary Android class/ART/DEX or official service coverage.")
        if name=="desktop_jvm":
            return info(PARTIAL,"Linux opt-in fixed typed out-of-process Java Probe","General hosted desktop JVM/ART/DEX; no arbitrary class execution.")
        return info(PARTIAL,"Named JNI slot coverage in crates/armr-jni/coverage; serial and separate actual guest pthread routes","Unimplemented/partial slots, broader shared Activity+worker/media/loader integration and full Android framework/ART/DEX.")
    if path.endswith(".patch") or "third_party" in path:
        return info(DEPENDENCY,"Retain external pinned translator/native build adapter and credits","Verify pinned dependency licensing/ABI/native target behavior; do not call the translator entirely Rust.")
    if any(s in path for s in ("_smoke","_fixture","Test-Native","Test-Candy")):
        return info(REFERENCE,"Frozen original source/test oracle; separate Rust owned fixture/differential evidence","Original native Windows core/full launcher fixture suite still separate; no inherited pass.")
    if name in ("Armr","CMakeLists","Build-ArmrAarch64","Import-ArmrGame","Resolve-NativeJdk"):
        return info(PARTIAL,"Original default entry/build retained; separate Rust locked build and explicit owned import/worker","Full default replacement, native Windows/Linux installer, general admission and packaging parity.")
    if path == ".gitignore":
        return info(REFERENCE,"Original ignore rules retained; added Rust /target/ exclusion","Repository hygiene only; not migration or gameplay evidence.")
    return info(REFERENCE,"Original metadata/docs/reference screenshots/licenses retained unchanged","Update release instructions/credits only after scoped tested implementation; not migration or gameplay evidence.")

def report():
    base=json.loads((COVERAGE/"baseline.json").read_text())
    core={r["original_path"]:r for r in json.loads((COVERAGE/"core-lane2.json").read_text())["rows"]}
    assert base["baseline_commit"]==BASELINE
    rows=[]
    for a in base["all_blobs"]:
        d=row(a["path"],a["lane"],core)
        rows.append({"original_path":a["path"],"original_blob":a["blob"],"lane":a["lane"],**d})
    assert len(rows)==len({r["original_path"] for r in rows})==158
    counts=collections.Counter(r["status"] for r in rows)
    return {"schema":1,"baseline":BASELINE,"code_scope_snapshot":REVIEW,
            "scope":"Each original blob dispositioned by responsibility; no complete-Rust-file or compatibility percentage; all actual checkpoints independently scoped and native devices external.",
            "statuses":{
                PARTIAL:"Some source counterpart exists with scoped evidence; NOT equivalent full file.",
                OPEN:"Legacy retained or no reviewed equivalent; substantive code gap.",
                REFERENCE:"Original metadata/fixture/oracle/reference, not a code-port or pass.",
                DEPENDENCY:"External pinned dependency deliberately retained and reviewed separately."},
            "counts":dict(sorted(counts.items())),"rows":rows}

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("--check",action="store_true")
    a=ap.parse_args()
    target=COVERAGE/"source-disposition.json"
    text=json.dumps(report(),indent=2,ensure_ascii=True)+"\n"
    if a.check:
        assert target.read_text()==text,"disposition snapshot mismatch"
    else:
        target.write_text(text)
    print(json.dumps(report()["counts"],sort_keys=True))
if __name__=="__main__":
    main()
