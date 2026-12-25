"""Compare actual baseline C++ and actual candidate Rust dynamic linker results on owned ELFs.
On Linux, ONLY the frozen C++ loader's Win32 file-read wrapper is replaced. No guest runs.
"""
import argparse
import os
import subprocess
import tempfile
from pathlib import Path
from elf_differential import ROOT, build_probe, check
from owned_fixtures import UP, at, describe, synthesize
import hashlib
import struct
import json


def cpp_probe(tmp):
    dest=tmp/"cpp"; dest.mkdir()
    impl=at(UP+"elf64_loader.cpp")
    if os.name != "nt":
        start=impl.index("std::string WindowsError("); end=impl.index("}  // namespace",start)
        replacement=r'''
bool ReadWindowsFile(const std::wstring& path, std::vector<std::uint8_t>* bytes,
                     std::string* error) {
    std::ifstream in(std::filesystem::path(path), std::ios::binary | std::ios::ate);
    if (!in) { *error = "QA file unavailable"; return false; }
    const auto end = in.tellg();
    if (end < 64 || end > (2<<20)) { *error = "QA fixture outside limit"; return false; }
    bytes->resize(static_cast<std::size_t>(end)); in.seekg(0);
    return static_cast<bool>(in.read(reinterpret_cast<char*>(bytes->data()),end));
}
'''
        impl=(impl[:start]+replacement+impl[end:]).replace("#include <windows.h>","#include <filesystem>\n#include <fstream>")
    (dest/"elf64_loader.cpp").write_text(impl,encoding="utf-8")
    (dest/"elf64_loader.h").write_text(at(UP+"elf64_loader.h"),encoding="utf-8")
    (dest/"qa.cpp").write_bytes(Path(__file__).with_name("reference_link.cpp").read_bytes())
    import shutil
    cmd=(["cl","/nologo","/std:c++17","/EHsc","qa.cpp","elf64_loader.cpp","/Feqa.exe"] if os.name=="nt" and shutil.which("cl")
         else [os.environ.get("CXX","c++"),"-std=c++17","qa.cpp","elf64_loader.cpp","-o","qa.exe"])
    subprocess.run(cmd,cwd=dest,check=True)
    return dest/"qa.exe"


def positive_aps2_fixture(factory):
    """One self-authored, ordinary relative relocation on the original ELF provider."""
    data=bytearray((factory/"MakeElf64ProviderFixture.elf").read_bytes())
    def sleb(x):
        out=bytearray()
        while True:
            b=x & 127
            x >>= 7
            if (x==0 and not b&64) or (x==-1 and b&64):
                out.append(b); return out
            out.append(b|128)
    packed=bytearray(b"APS2")
    # count, initial offset, group size, HAS_ADDEND, offset delta, RELATIVE, addend.
    for x in (1,0,1,8,0x3030,1027,0x1234):
        packed.extend(sleb(x))
    data[0x900:0x900+len(packed)]=packed
    # Baseline fixture program header #2 is PT_DYNAMIC. Extend its terminating
    # record by two tags in existing read-only mapped space, no binary patch ships.
    ph=64+2*56
    ty=struct.unpack_from("<I",data,ph)[0]
    off=struct.unpack_from("<Q",data,ph+8)[0]
    size=struct.unpack_from("<Q",data,ph+32)[0]
    check(ty==2 and struct.unpack_from("<QQ",data,off+size-16)==(0,0),"factory layout changed")
    struct.pack_into("<QQQQQQ",data,off+size-16,0x60000011,0x900,0x60000012,len(packed),0,0)
    struct.pack_into("<QQ",data,ph+32,size+32,size+32)
    out=factory/"QaPackedRelative.elf"
    out.write_bytes(data)
    return out


def main(ref):
    sha=subprocess.check_output(["git","rev-parse","--verify",ref+"^{commit}"],cwd=ROOT,text=True).strip()
    with tempfile.TemporaryDirectory() as where:
        tmp=Path(where); rs=build_probe(tmp,sha,"read_linked_image.rs"); cpp=cpp_probe(tmp)
        factory=tmp/"factory";factory.mkdir()
        paths=synthesize(factory)
        from owned_fixtures import SNAPSHOT
        expected={c["case"]:c for c in json.loads(SNAPSHOT.read_text(encoding="utf-8"))["cases"]}
        check(len(expected)==len(paths) and len(paths)>0,"missing fixture case")
        aps2=positive_aps2_fixture(factory); expected[aps2.stem]=describe(aps2); paths.append(aps2)
        fails=[]; tally={"linked":0,"reject":0};total_bytes=0
        for p in paths:
            check(describe(p)==expected[p.stem],f"{p.name}: fixture identity")
            for mode in ("bind","missing"):
                pairs=[]
                for exe,tag in ((cpp,"cpp"),(rs,"rust")):
                    d=tmp/f"{p.stem}-{mode}-{tag}";d.mkdir()
                    out=subprocess.check_output([str(exe),str(p),str(d),mode],text=True).splitlines()
                    files={f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted(d.glob("*.bin"))}
                    if p==aps2:
                        check(out[0]=="linked","positive packed-relocation case unexpectedly refused")
                        check(struct.unpack_from("<Q",(d/"1.bin").read_bytes(),0x30)[0]==0x4800001234,
                              f"{tag}: authored APS2 slot incorrect")
                    pairs.append((out,files))
                if pairs[0]!=pairs[1]:
                    fails.append(f"{p.stem}/{mode}: C++ {pairs[0][0]} Rust {pairs[1][0]}; identical segment digests={pairs[0][1]==pairs[1][1]}")
                else:
                    tally[pairs[0][0][0]]+=1
                    if pairs[0][0][0]=="linked":
                        check(bool(pairs[0][1]),"no mapped segments")
                        total_bytes+=sum(s["memory_bytes"] for s in expected[p.stem]["loads"])
        print(f"candidate={sha}; linked={tally['linked']} rejected={tally['reject']} matched_post_relocation_bytes={total_bytes}; differences={len(fails)}")
        for f in fails:print(f)
        if fails:raise SystemExit(1)


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--candidate",default="HEAD")
    main(ap.parse_args().candidate)
