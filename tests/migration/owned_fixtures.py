"""Build only the pinned MIT fixture *generators* (never execute guest code or import game files).
Generate the entire baseline factory catalog and check its byte manifest independently.
"""
import argparse
import hashlib
import json
import os
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

from sys import path as py_path
ROOT = Path(__file__).resolve().parents[2]
py_path.insert(0, str(ROOT / "xtask"))
from baseline_inventory import BASE, TARGET, UP, at

SNAPSHOT = ROOT / "fixtures/migration/owned-elf.json"


def synthesize(temp):
    inventory = json.loads(TARGET.read_text(encoding="utf-8"))
    emit = []
    cpp = []
    headers = []
    for path, names in inventory["synthetic_fixture_factories"].items():
        assert path.startswith(UP)
        if path not in (UP+"elf64_fixture.h", UP+"bionic_jumps_fixture.h", UP+"candy_entry_fixture.h"):
            raise ValueError("unexpected fixture source path: " + path)
        header = Path(path).name
        headers.append('#include "' + header + '"')
        for src in (path, path[:-1]+"cpp"):
            (temp / Path(src).name).write_bytes(at(src).encode())
        cpp.append(header[:-1]+"cpp")
        for name in names:
            if not name.isidentifier():
                raise ValueError("invalid C++ identifier")
            emit.append('write("' + name + '", isomr::test::' + name + '());')
    emit.append('write("CandyWithoutTouch", isomr::test::MakeCandyEntryFixture(true));')
    contents = '\n'.join(headers) + """
#include <fstream>
#include <string>
#include <vector>
#include <cstdint>
static void write(const std::string& name, const std::vector<std::uint8_t>& data) {
    std::ofstream out(name + ".elf", std::ios::binary);
    out.exceptions(std::ios::badbit | std::ios::failbit);
    out.write(reinterpret_cast<const char*>(data.data()), data.size());
}
int main() {
""" + '\n'.join(emit) + "\n}\n"
    (temp / "factory.cpp").write_text(contents,encoding="utf-8")
    if os.name == 'nt' and shutil.which("cl"):
        cmd = ["cl", "/nologo", "/std:c++17", "/EHsc", "factory.cpp", *cpp, "/Fefactory.exe"]
    else:
        cmd = [os.environ.get("CXX", "c++"), "-std=c++17", "factory.cpp", *cpp, "-o", "factory.exe"]
    subprocess.run(cmd, check=True, cwd=temp)
    subprocess.run([str(temp / "factory.exe")], check=True, cwd=temp)
    return sorted(temp.glob("*.elf"))


def describe(p):
    b = p.read_bytes()
    if b[:7] != b"\x7fELF\x02\x01\x01" or struct.unpack_from("<H",b,18)[0] != 183:
        raise ValueError("not an owned LE AArch64 ELF: " + p.name)
    entry, phoff = struct.unpack_from("<QQ",b,24)
    phsize, phnum = struct.unpack_from("<HH", b,54)
    loads = []
    for i in range(phnum):
        ty,flags,offset,address,_,filesz,memsz,_ = struct.unpack_from("<IIQQQQQQ",b,phoff+i*phsize)
        if ty == 1:
            if filesz > memsz or offset+filesz > len(b):
                raise ValueError("invalid generated PT_LOAD: "+p.name)
            loads.append(dict(flags=flags,file_offset=offset,address=address,file_bytes=filesz,memory_bytes=memsz))
    return dict(case=p.stem, length=len(b), sha256=hashlib.sha256(b).hexdigest(), entry=entry, loads=loads)


def main():
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--record",action="store_true",help="maintainer: replace golden hashes, then review")
    args=ap.parse_args()
    with tempfile.TemporaryDirectory() as td:
        cases=[describe(p) for p in synthesize(Path(td))]
    if not cases:
        raise SystemExit("no fixtures generated")
    actual=dict(schema=1,baseline=BASE,kind="ARMR synthetic ELF bytes, not executed or relocated",cases=cases)
    if args.record:
        SNAPSHOT.write_bytes((json.dumps(actual,indent=2)+"\n").encode())
    elif json.loads(SNAPSHOT.read_text(encoding="utf-8")) != actual:
        raise SystemExit("generated ELF bytes or layouts differ from baseline snapshot")
    print(f"{len(cases)} owned ELF byte/layout identities; guest execution NOT tested")


if __name__ == "__main__":
    main()
