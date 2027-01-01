"""Build a source-only Android guest and verify its rendered frame on a host runner."""
import argparse
import os
from pathlib import Path
import shutil
import re
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "examples" / "signal_garden"

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-dir", required=True, type=Path)
    parser.add_argument("--generated-profile", action="store_true", help="exercise the real app without a supplied profile")
    parser.add_argument("--callback-trace", action="store_true", help="validate the optional native callback stage timing")
    parser.add_argument("--legacy-memory-callback", action="store_true", help="exercise original two-call checked memory callback route")
    parser.add_argument("--pcm-ex-refusal", action="store_true", help="run the actual OpenSL malformed descriptor guest probe")
    parser.add_argument("--heap-cache-ways", type=int, choices=(1,2),
                        help="verified experimental range cache on forced checked legacy callbacks")
    args = parser.parse_args()
    if args.heap_cache_ways and not args.legacy_memory_callback:
        parser.error("--heap-cache-ways requires --legacy-memory-callback")
    build = args.build_dir.resolve(strict=True)
    cli = build / ("armr.exe" if os.name == "nt" else "armr")
    flags = ["--pcm-ex-refusal"] if args.pcm_ex_refusal else []
    subprocess.run([sys.executable, str(SRC / "build.py"), *flags], cwd=ROOT, check=True, timeout=180)
    with tempfile.TemporaryDirectory() as tmp:
        exercise(cli, build, Path(tmp), args.generated_profile, args.callback_trace, args.legacy_memory_callback, args.pcm_ex_refusal, args.heap_cache_ways)


def exercise(cli, build, tmp, automated, callback_trace=False, legacy_memory_callback=False, pcm_ex_refusal=False, heap_cache_ways=None):
    home = tmp / "library"
    apk = SRC / ("build/signal_garden-pcm-ex.apk" if pcm_ex_refusal else "build/signal_garden.apk")
    if automated:
        # No prewritten profile or application-version workaround.
        subprocess.run([str(cli), "inspect-routes", str(apk), "--imports"],
                       check=True, timeout=55, cwd=tmp)
        subprocess.run([str(cli), "prepare-native", "--trusted-local-apk",
                        str(apk), str(home)], check=True, timeout=55, cwd=tmp)
        game = "app"
    else:
        (home / "games").mkdir(parents=True)
        shutil.copyfile(SRC / "games/signal_garden.profile", home / "games/signal_garden.profile")
        game = "signal_garden"
    frame = home / "frame.bmp"
    env = dict(os.environ, ARMR_HOME=str(home), ARMR_BUILD_DIR=str(build),
               ISOMR_PRESENT_CAPTURE_INDEX="18", ISOMR_PRESENT_CAPTURE_BMP=str(frame),
               ISOMR_ALLOW_SOFTWARE_GLES="1",
               ARMR_NATIVE_CALLBACK_TRACE="1" if callback_trace else "0",
               ARMR_REPORT_MEMORY_PATH="1",
               ARMR_ENABLE_FUSED_CALLBACK="0" if legacy_memory_callback else "1",
               ARMR_DISABLE_FUSED_CALLBACK="1" if legacy_memory_callback else "0")
    if heap_cache_ways:
        env.update(ARMR_HEAP_CACHE_WAYS=str(heap_cache_ways), ARMR_REPORT_HEAP_CACHE_STATS="1",
                   ARMR_NO_DIRECT_TABLE="1")
    else:
        env.pop("ARMR_HEAP_CACHE_WAYS",None)
        env.pop("ARMR_REPORT_HEAP_CACHE_STATS",None)
    if os.name != "nt":
        env.update(LIBGL_ALWAYS_SOFTWARE="1")
    def run(*argv, timeout):
        subprocess.run([str(cli), *argv], check=True, timeout=timeout, cwd=home, env=env)
    if not automated:
        run("import", game, str(apk), timeout=55)
    options = ("native-render-timeout=2",) if automated else ()
    result = subprocess.run([str(cli), "run", game, "--wait", *options],
                            timeout=90, cwd=home, env=env, capture_output=True,
                            text=True, encoding="utf-8", errors="replace")
    print(result.stdout, end="", flush=True)
    print(result.stderr, end="", file=sys.stderr, flush=True)
    result.check_returncode()
    trace_text = result.stdout + "\n" + result.stderr
    if pcm_ex_refusal and ("ARMR_PCM_EX result=ok zero_channels_refused=1 over_cap_refused=1" not in trace_text or "ARMR_PCM_EX result=fail" in trace_text):
        raise RuntimeError("Actual guest OpenSL PCM_EX refusal receipt missing or failed")
    memory_callbacks = re.findall(r"(?m)^ARMR_MEMORY_CALLBACK path=(fused|legacy)$", trace_text)
    expected_callback = "legacy" if legacy_memory_callback else "fused"
    if not memory_callbacks or any(path != expected_callback for path in memory_callbacks):
        raise RuntimeError(f"Missing actual {expected_callback} memory callback path receipts")
    print(f"Actual worker/owner memory callback route: {expected_callback}, {len(memory_callbacks)} session receipts")
    if heap_cache_ways:
        ways=re.findall(r"(?m)^ARMR_HEAP_CACHE_PATH ways=(\d+)$",trace_text)
        paths=re.findall(r"(?m)^ARMR_MEMORY_PATH mode=([\w-]+)",trace_text)
        if not ways or any(int(v)!=heap_cache_ways for v in ways) or not paths or any(p!="checked-requested" for p in paths):
            raise RuntimeError("Actual checked heap pair route not selected on every session")
        stats=re.findall(r"(?m)^ARMR_HEAP_CACHE_STATS ways=(\d+) direction=(read|write) primary_hits=(\d+) secondary_hits=(\d+) capacity_fills=(\d+) empty_fills=(\d+) stale_fills=(\d+) noninstalls=(\d+) refused=(\d+)$",trace_text)
        if not stats or any(int(x[0])!=heap_cache_ways for x in stats):
            raise RuntimeError("Missing exact per-session heap pair statistics")
        primary=sum(int(x[2]) for x in stats)
        secondary=sum(int(x[3]) for x in stats)
        if not primary or (heap_cache_ways==2 and not secondary) or (heap_cache_ways==1 and secondary):
            raise RuntimeError(f"Actual cache way unexercised or inconsistent: {primary}/{secondary}")
        print(f"Actual forced checked heap cache: ways={heap_cache_ways}, primary_hits={primary}, secondary_hits={secondary}, validated capacity fills={sum(int(x[4]) for x in stats)}")

    begins = re.findall(r"(?m)^ARMR_NATIVE_CALLBACK event=begin gen=(\d+) module_offset=(0x[0-9a-f]+)", trace_text)
    ends = re.findall(r"(?m)^ARMR_NATIVE_CALLBACK event=end gen=(\d+) module_offset=(0x[0-9a-f]+) elapsed_ms=(\d+) result=(\w+) imports_seen=(\d+)$", trace_text)
    if callback_trace:
        if not begins or begins != [(gen, offset) for gen, offset, _, _, _ in ends] or any(
                outcome != "ok" for _, _, _, outcome, _ in ends):
            raise RuntimeError("Expected matched real native callback begin/end receipts on the successful game")
        if sum(int(seen) for _, _, _, _, seen in ends) == 0:
            raise RuntimeError("Native callback trace observed no real import dispatch")
        if "ARMR_NATIVE_CALLBACK event=watchdog" in trace_text:
            raise RuntimeError("Native callback trace observed unexpected watchdog")
        from callback_timing_receipts import validate
        validate(trace_text, [(gen, ms) for gen, _, ms, _, _ in ends], [], True, require_owner_ready=True)
        print(f"Actual native callback trace verified {len(begins)} matched successful callbacks and ordered shared-clock timings")
    elif "ARMR_NATIVE_CALLBACK event=" in trace_text or "ARMR_NATIVE_CALLBACK_TIMING event=" in trace_text:
        raise RuntimeError("Disabled native callback tracing unexpectedly emitted diagnostics")
    raw = frame.read_bytes()
    if len(raw) < 54 or raw[:2] != b"BM":
        raise RuntimeError("No complete BMP captured from the Android guest")
    offset = struct.unpack_from("<I",raw,10)[0]
    w,h = struct.unpack_from("<ii",raw,18)
    bpp = struct.unpack_from("<H",raw,28)[0]
    if not (128 <= w <= 8192 and 128 <= abs(h) <= 8192 and bpp in (24,32)):
        raise RuntimeError(f"Bad capture metadata: {w} x {h} / {bpp}")
    stride = ((w*bpp+31)//32)*4
    if offset < 54 or offset+abs(h)*stride > len(raw):
        raise RuntimeError("Truncated BMP surface")
    colors = {raw[offset+y*stride+x*(bpp//8):offset+y*stride+x*(bpp//8)+3]
              for y in range(0,abs(h),max(1,abs(h)//40)) for x in range(0,w,max(1,w//60))}
    if len(colors)<3:
        raise RuntimeError("Guest capture appears blank or uniform")
    route = "generated profile" if automated else "existing profile"
    print(f"Actual ARM64 Signal Garden ({route}) frame 18: {w} x {abs(h)}, {len(colors)} sampled colors; app exited.")
if __name__=="__main__":
    main()
