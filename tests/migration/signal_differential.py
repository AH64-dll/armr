"""Frozen C++ signal metadata hooks versus checked Rust Bionic, no delivery.

The C++ implementation and its real headers are extracted unchanged from the
baseline Git object. Only registry, owned guest memory, and attached thread/errno
transport are replaced. Each trace response is separately checked against a
hand-calculated expectation for both implementations. Four intentional Rust
semantic corrections are explicitly enumerated, not hidden by normalization.
"""
import argparse
from pathlib import Path
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
BASE = "04f69c42d58ae35ebb3c7e4ce8acbda1dca6e7b5"
U64 = (1 << 64) - 1
RW = 0x2000
OTHER = 0x2008
ACTION = 0x2040
OLD_ACTION = 0x2060
STACK = 0x2080
OLD_STACK = 0x20A0
SHORT = 0x3000
RO = 0x5000
FULL = (1 << 64) - 1
UNMASKABLE = (1 << (9 - 1)) | (1 << (19 - 1))
ZERO_ACTION = bytes(32)
DISABLED = struct.pack("<QiIQ", 0, 2, 0, 0)


class Trace:
    def __init__(self):
        self.lines = []
        self.expected = []

    def write(self, addr, data):
        self.lines.append(f"w {addr} {data.hex()}")

    def call(self, label, name, a=0, b=0, c=0, *, thread=1,
             result=(0, 77), rust=None):
        self.lines.append(f"c {thread} {name} {a} {b} {c}")
        def output(v):
            return "c " + " ".join(str(x) for x in v)
        self.expected.append((label, output(result), output(result if rust is None else rust)))

    def read(self, label, addr, data, rust=None):
        self.lines.append(f"r {addr} {len(data)}")
        self.expected.append((label, "r " + data.hex(), "r " + (data if rust is None else rust).hex()))

    def word(self, label, addr, value, rust=None):
        self.read(label, addr, struct.pack("<Q", value),
                  None if rust is None else struct.pack("<Q", rust))


def trace():
    t = Trace()
    fault = (U64, 14)
    invalid = (U64, 22)

    # Complete deterministic bit-position sweep of the 64-bit guest signal set.
    t.call("zero", "sigemptyset", RW)
    t.word("zero word", RW, 0)
    for sig in range(1, 65):
        bit = 1 << (sig - 1)
        t.call(f"add {sig}", "sigaddset", RW, sig)
        t.word(f"added bit {sig}", RW, bit)
        t.call(f"member {sig}", "sigismember", RW, sig, result=(1, 77))
        t.call(f"delete {sig}", "sigdelset", RW, sig)
        t.word(f"deleted bit {sig}", RW, 0)
        t.call(f"not member {sig}", "sigismember", RW, sig)
    t.call("full", "sigfillset", RW)
    t.word("full word", RW, FULL)
    for name in ("sigaddset", "sigdelset", "sigismember"):
        for n in (0, 65, U64):
            t.call(f"invalid {name}:{n}", name, RW, n, result=invalid)
        t.call(f"bad address {name}", name, 7, 2, result=fault)
    t.call("read-only write", "sigemptyset", RO, result=fault)
    t.call("short write", "sigfillset", SHORT + 4, result=fault)
    t.word("original set unchanged", RW, FULL)

    # Ordinary mask operations, aliasing and per-thread state.
    t.write(RW, struct.pack("<Q", 1))
    t.call("mask initial", "sigprocmask", 2, RW, OTHER)
    t.word("old mask zero", OTHER, 0)
    t.call("second mask", "pthread_sigmask", 2, 0, OTHER, thread=2)
    t.word("second independent", OTHER, 0)
    t.write(RW, struct.pack("<Q", 1 << 63))
    t.call("block 64", "sigprocmask", 0, RW, OTHER)
    t.word("previous mask 1", OTHER, 1)
    t.write(RW, struct.pack("<Q", 1))
    t.call("unblock 1", "sigprocmask", 1, RW, RW)
    t.word("aliased prior mask", RW, 1 | (1 << 63))
    t.call("bad prior output", "sigprocmask", 0, RW, SHORT + 4, result=fault)
    t.call("query after bad output", "sigprocmask", 2, 0, OTHER)
    t.word("no partial update", OTHER, 1 << 63)
    t.call("bad set input", "sigprocmask", 2, 5, OTHER, result=fault)
    t.word("no old output on invalid input", OTHER, 1 << 63)

    # Deliberately improved behavior in Rust, verified separately.
    t.call("pthread error convention", "pthread_sigmask", 5, RW, 0,
           result=invalid, rust=(22, 77))
    t.call("pthread bad address convention", "pthread_sigmask", 0, 5, 0,
           result=fault, rust=(14, 77))
    t.call("null query ignores how", "sigprocmask", 99, 0, OTHER,
           result=invalid, rust=(0, 77))
    t.word("null query preserved same prior", OTHER, 1 << 63)
    t.write(RW, struct.pack("<Q", FULL))
    t.call("unmaskable bits", "sigprocmask", 2, RW, OTHER)
    t.call("read corrected mask", "sigprocmask", 2, 0, OTHER)
    t.word("kill stop ignored", OTHER, FULL, FULL & ~UNMASKABLE)
    t.write(RW, bytes(8))
    t.call("reset mask", "sigprocmask", 2, RW, 0)
    t.call("mask cleared", "sigprocmask", 2, 0, OTHER)
    t.word("mask reset zero", OTHER, 0)

    # Opaque guest-only signal actions, never invoke a handler.
    act = struct.pack("<iIQQQ", 1, 0, 0x2468, 7, 0)
    t.write(ACTION, act)
    t.call("set action", "sigaction", 10, ACTION, OLD_ACTION)
    t.read("initial action", OLD_ACTION, ZERO_ACTION)
    t.call("query process action from second thread", "sigaction", 10, 0, OLD_ACTION, thread=2)
    t.read("shared action", OLD_ACTION, act)
    t.write(ACTION, bytes([0x55]) * 32)
    t.call("fault old action", "sigaction", 10, ACTION, SHORT, result=fault)
    t.call("fault input action", "sigaction", 10, 2, OLD_ACTION, result=fault)
    t.call("query persistent", "sigaction", 10, 0, OLD_ACTION)
    t.read("stored action preserved", OLD_ACTION, act)
    for sig in (0, 65, 9, 19):
        t.call(f"invalid disposition {sig}", "sigaction", sig, ACTION, 0, result=invalid)
    t.call("query uncatchable", "sigaction", 9, 0, OLD_ACTION)
    t.read("default disposition", OLD_ACTION, ZERO_ACTION)

    # Guest alternate stack metadata: thread-local, never use actual host stack.
    stack = struct.pack("<QiIQ", 0x4000, 0, 0, 16)
    t.write(STACK, stack)
    t.call("enable valid stack", "sigaltstack", STACK, OLD_STACK)
    t.read("initial disabled", OLD_STACK, DISABLED)
    t.call("thread 2 has own stack", "sigaltstack", 0, OLD_STACK, thread=2)
    t.read("other disabled", OLD_STACK, DISABLED)
    t.call("fault previous output", "sigaltstack", STACK, SHORT, result=fault)
    t.write(STACK, struct.pack("<QiIQ", 0x4000, 3, 0, 16))
    t.call("bad flags", "sigaltstack", STACK, OLD_STACK, result=invalid)
    t.write(STACK, struct.pack("<QiIQ", 0x4000, 0, 1, 16))
    t.call("nonzero padding", "sigaltstack", STACK, OLD_STACK, result=invalid)
    t.call("stack unchanged", "sigaltstack", 0, OLD_STACK)
    t.read("retained valid stack", OLD_STACK, stack)
    # Original only checked endpoints; Rust intentionally requires full RW span.
    hole = struct.pack("<QiIQ", 0x4000, 0, 0, 40)
    t.write(STACK, hole)
    t.call("reject stack hole", "sigaltstack", STACK, 0, rust=fault)
    t.call("query after hole", "sigaltstack", 0, OLD_STACK)
    t.read("hole not registered in Rust", OLD_STACK, hole, stack)
    ro_stack = struct.pack("<QiIQ", RO, 0, 0, 8)
    t.write(STACK, ro_stack)
    t.call("reject read-only stack", "sigaltstack", STACK, 0, rust=fault)
    t.call("query after read-only stack", "sigaltstack", 0, OLD_STACK)
    t.read("read-only stack not registered in Rust", OLD_STACK, ro_stack, stack)
    t.write(STACK, DISABLED)
    t.call("disable stack", "sigaltstack", STACK, 0)
    t.call("query disabled", "sigaltstack", 0, OLD_STACK)
    t.read("exact disable", OLD_STACK, DISABLED)

    # Existence-only signal zero. Nonzero never delivered, including SIGKILL.
    t.call("thread presence", "pthread_kill", 0x1040, 0)
    t.call("no thread", "pthread_kill", 0x1080, 0, result=(3, 77))
    for sig in (1, 9, 19, 64):
        t.call(f"delivery unsupported {sig}", "pthread_kill", 0x1040, sig, result=(95, 77))
    t.call("invalid signal", "pthread_kill", 0x1040, 65, result=(22, 77))
    return t


def main(checkout, baseline_repo):
    test = trace()
    query = ("\n".join(test.lines) + "\n").encode()
    src = ROOT / "tests/migration/refsrc"
    with tempfile.TemporaryDirectory(prefix="armr-signals-qa-") as folder:
        p = Path(folder)
        for name in ("bionic_signals.cpp", "bionic_signals.h", "bionic_thread_state.h",
                     "guest_address_space.h", "import_registry.h"):
            (p / name).write_bytes(subprocess.check_output([
                "git", "-C", str(baseline_repo), "show",
                f"{BASE}:native-runtime/win/aarch64/{name}"]))
        cpp = p / "reference"
        subprocess.run(["c++", "-std=c++20", "-pthread", "-I", str(p),
                        str(src/"signals_oracle.cpp"), str(p/"bionic_signals.cpp"),
                        "-o", str(cpp)], check=True, timeout=120)
        actual_cpp = subprocess.check_output([str(cpp)], input=query, timeout=60).decode().splitlines()
        manifest = '[package]\nname="signal-qa-oracle"\nversion="0.0.0"\nedition="2021"\npublish=false\n[workspace]\n[dependencies]\n'
        for dep in ("armr-bionic", "armr-memory", "armr-platform"):
            manifest += dep + '={path="' + (checkout / "crates" / dep).as_posix() + '"}\n'
        (p/"Cargo.toml").write_text(manifest)
        (p/"src").mkdir()
        (p/"src/main.rs").write_bytes((src/"signals_oracle.rs").read_bytes())
        actual_rust = subprocess.check_output(["cargo", "run", "--quiet", "--offline",
                     "--manifest-path", str(p/"Cargo.toml")], input=query, timeout=120).decode().splitlines()
    assert len(test.expected) == len(actual_cpp) == len(actual_rust), (len(test.expected), len(actual_cpp), len(actual_rust))
    matched = corrected = 0
    for (label, cpp, rust), got_cpp, got_rust in zip(test.expected, actual_cpp, actual_rust):
        assert got_cpp == cpp, (label, "C++", cpp, got_cpp)
        assert got_rust == rust, (label, "Rust", rust, got_rust)
        matched += cpp == rust
        corrected += cpp != rust
    print(f"PASS {matched} matching original/Rust trace rows and {corrected} explicitly expected corrected rows; no signals delivered.")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--checkout", type=Path, default=ROOT)
    cli.add_argument("--baseline-repo", type=Path, default=ROOT)
    args = cli.parse_args()
    main(args.checkout.resolve(), args.baseline_repo.resolve())
