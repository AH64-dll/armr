"""Frozen C++ vs exact Rust single-image linker on original compiled packed ELF fixtures.

This uses inert synthetic provider addresses, not loaded libraries or native guest
execution. It recognizes exactly one standard DT_RELR compatibility correction,
and independently enumerates RELR target slots and expected relocated bytes.
"""
import argparse
import struct
import subprocess
import tempfile
from pathlib import Path

from elf_differential import BASE_ADDR, ROOT, build_probe, check
from link_differential import cpp_probe
from owned_fixtures import describe

NAMES = ("provider.so", "root-rela.so", "root-aps2.so",
         "root-relr.so", "root-android-relr.so")


def standard_relr_oracle(path, cpp, rust):
    """Every changed byte must be one known raw qword plus load bias."""
    data = path.read_bytes()
    loads = sorted(describe(path)["loads"], key=lambda x: x["address"])
    bias = BASE_ADDR - loads[0]["address"]
    phoff = struct.unpack_from("<Q", data, 32)[0]
    phsize, phnum = struct.unpack_from("<HH", data, 54)
    dyn = []
    for i in range(phnum):
        ty, _, off, _, _, n, _, _ = struct.unpack_from("<IIQQQQQQ", data, phoff+i*phsize)
        if ty == 2:
            dyn.append(dict(struct.iter_unpack("<QQ", data[off:off+n])))
    check(len(dyn) == 1, "one expected PT_DYNAMIC")
    tags = dyn[0]
    check(all(t in tags for t in (35, 36, 37)), "expected standard DT_RELRSZ/RELR/RELRENT")
    check(tags[37] == 8 and 0 < tags[35] <= 4096 and tags[35] % 8 == 0,
          "unexpected RELR table width/size")

    def locate(va, width, raw=False):
        result = [(i, va-s["address"]) for i, s in enumerate(loads)
                  if s["address"] <= va and va+width <= s["address"] +
                  s["file_bytes" if raw else "memory_bytes"]]
        check(len(result) == 1, f"unmapped or ambiguous relocation {va:#x}")
        return result[0]

    i, off = locate(tags[36], tags[35], True)
    file_off = loads[i]["file_offset"] + off
    cursor = None
    targets = []
    for (entry,) in struct.iter_unpack("<Q", data[file_off:file_off+tags[35]]):
        if entry & 1 == 0:
            check(entry % 8 == 0, "unaligned literal RELR")
            targets.append(entry)
            cursor = entry + 8
        else:
            check(cursor is not None, "bitmap before initial RELR literal")
            targets.extend(cursor + 8*bit for bit in range(63) if entry & (1 << (bit+1)))
            cursor += 63*8
    check(len(targets) == len(set(targets)) == 5, f"unexpected RELR targets {targets}")
    expected = {name: bytearray(v) for name, v in cpp.items()}
    for va in targets:
        i, pos = locate(va, 8, True)
        raw = struct.unpack_from("<Q", data, loads[i]["file_offset"]+pos)[0]
        seg = f"{i}.bin"
        check(struct.unpack_from("<Q", expected[seg], pos)[0] == raw,
              f"reference did not preserve raw RELR slot {va:#x}")
        check(raw+bias < 2**64, "unexpected fixture overflow")
        struct.pack_into("<Q", expected[seg], pos, raw+bias)
    check(expected == rust, "difference outside exact standard RELR correction")
    return targets


def main(ref, fixtures):
    sha = subprocess.check_output(["git", "rev-parse", "--verify", ref+"^{commit}"],
                                  cwd=ROOT, text=True).strip()
    with tempfile.TemporaryDirectory() as where:
        tmp = Path(where)
        rs, cpp = build_probe(tmp, sha, "read_linked_image.rs"), cpp_probe(tmp)
        exact = corrected = nbytes = 0
        for name in NAMES:
            p = fixtures/name
            info = describe(p)
            check(info["length"] <= 2 << 20, "fixture too large")
            print(name, info["sha256"])
            for mode in ("bind", "missing"):
                results = []
                for kind, exe in (("cpp", cpp), ("rust", rs)):
                    dest = tmp/(name+"-"+mode+"-"+kind)
                    dest.mkdir()
                    out = subprocess.check_output([str(exe), str(p), str(dest), mode],
                                                  text=True, timeout=10).splitlines()
                    data = {d.name: d.read_bytes() for d in dest.glob("*.bin")}
                    check(bool(data) == (out[0] == "linked"), "unexpected output files")
                    results.append((out, data))
                old, new = results
                check(old[0] == new[0], f"{name}/{mode}: metadata or outcome changed")
                if name == "root-relr.so" and mode == "bind":
                    check(old[0][0] == "linked", "positive RELR case rejected")
                    print("standard DT_RELR correction:", ", ".join(hex(x) for x in
                          standard_relr_oracle(p, old[1], new[1])))
                    corrected += 1
                else:
                    check(old[1] == new[1], f"{name}/{mode}: unexpected byte difference")
                    exact += 1
                    nbytes += sum(map(len, old[1].values()))
                check(new[0][0] == ("linked" if mode == "bind" or name == "provider.so"
                                   else "reject"), f"{name}/{mode}: wrong admission")
        check((exact, corrected) == (9, 1), "incomplete comparisons")
        print(f"candidate={sha} exact={exact} intentional_standard_relr={corrected} "
              f"matched_bytes={nbytes}; no guest execution")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument("--candidate", default="HEAD")
    parser.add_argument("--fixtures", type=Path, required=True,
                        help="private output of native/dynarmic-ffi/fixtures/packed_reloc/build.py")
    args = parser.parse_args()
    main(args.candidate, args.fixtures.resolve())
