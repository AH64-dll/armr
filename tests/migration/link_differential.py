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


def corrected_gnu_fixture(factory):
    """Derive one valid GNU hash fixture from the pinned malformed factory bytes.

    The original remains unchanged. Recompute the one-symbol hash and bloom
    from the name in the fixture's string table, not from Rust's implementation.
    """
    original=factory/"MakeElf64GnuHashFixture.elf"
    data=bytearray(original.read_bytes())
    case=describe(original)
    phoff=struct.unpack_from("<Q",data,32)[0]
    phsize,phnum=struct.unpack_from("<HH",data,54)
    dynamic=[]
    for i in range(phnum):
        ph=phoff+i*phsize
        ty,_,off,_,_,size,_,_=struct.unpack_from("<IIQQQQQQ",data,ph)
        if ty==2:
            dynamic.append(dict(struct.iter_unpack("<QQ",data[off:off+size])))
    check(len(dynamic)==1,"unexpected dynamic segment count")
    tags=dynamic[0]
    def offset(va,n):
        matches=[s["file_offset"]+va-s["address"] for s in case["loads"]
                 if s["address"]<=va and va+n<=s["address"]+s["file_bytes"]]
        check(len(matches)==1,"expected exactly one file-backed mapping")
        return matches[0]
    hdr=offset(tags[0x6ffffef5],32)
    check(struct.unpack_from("<IIIIQII",data,hdr)==(1,1,1,0,0,1,1),
          "historical synthetic hash layout changed")
    sym=offset(tags[6]+tags[11],tags[11])
    check(tags[11]==24,"unexpected symbol size")
    no=struct.unpack_from("<I",data,sym)[0]
    st=offset(tags[5],tags[10])
    check(no<tags[10],"name outside string table")
    start=st+no; end=data.find(0,start,st+tags[10])
    check(end>=start and data[start:end]==b"isomr_host_double",
          "historical synthetic symbol changed")
    h=5381
    for byte in data[start:end]:
        h=(h*33+byte)&0xffffffff
    # bloom_shift=0; the same bit must be set twice, so one set bit.
    struct.pack_into("<QII",data,hdr+16,1<<(h%64),1,h|1)
    out=factory/"QaValidGnuHash.elf"; out.write_bytes(data)
    return out


def main(ref,strict_gnu_hash=False):
    sha=subprocess.check_output(["git","rev-parse","--verify",ref+"^{commit}"],cwd=ROOT,text=True).strip()
    with tempfile.TemporaryDirectory() as where:
        tmp=Path(where); rs=build_probe(tmp,sha,"read_linked_image.rs"); cpp=cpp_probe(tmp)
        factory=tmp/"factory";factory.mkdir()
        paths=synthesize(factory)
        from owned_fixtures import SNAPSHOT
        expected={c["case"]:c for c in json.loads(SNAPSHOT.read_text(encoding="utf-8"))["cases"]}
        check(len(expected)==len(paths) and len(paths)>0,"missing fixture case")
        aps2=positive_aps2_fixture(factory); expected[aps2.stem]=describe(aps2); paths.append(aps2)
        if strict_gnu_hash:
            corrected=corrected_gnu_fixture(factory)
            expected[corrected.stem]=describe(corrected)
            paths.append(corrected)
        fails=[]; tally={"linked":0,"reject":0};total_bytes=0
        corrected_refusals=0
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
                if strict_gnu_hash and p.stem=="MakeElf64GnuHashFixture":
                    check(pairs[1]==(["reject"],{}),
                          f"{p.stem}/{mode}: malformed GNU hash must fail before output")
                    if mode=="bind":
                        check(pairs[0][0][0]=="linked" and bool(pairs[0][1]),
                              "expected frozen C++ acceptance of malformed GNU hash")
                        corrected_refusals+=1
                        continue
                if pairs[0]!=pairs[1]:
                    fails.append(f"{p.stem}/{mode}: C++ {pairs[0][0]} Rust {pairs[1][0]}; identical segment digests={pairs[0][1]==pairs[1][1]}")
                else:
                    tally[pairs[0][0][0]]+=1
                    if pairs[0][0][0]=="linked":
                        check(bool(pairs[0][1]),"no mapped segments")
                        total_bytes+=sum(s["memory_bytes"] for s in expected[p.stem]["loads"])
        print(f"candidate={sha}; linked={tally['linked']} rejected={tally['reject']} matched_post_relocation_bytes={total_bytes}; differences={len(fails)}; deliberate_invalid_gnu_refusals={corrected_refusals}")
        for f in fails:print(f)
        if fails:raise SystemExit(1)


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("--candidate",default="HEAD")
    ap.add_argument("--strict-gnu-hash",action="store_true",
                    help="require malformed historical GNU hash refusal and compare corrected control")
    args=ap.parse_args()
    main(args.candidate,args.strict_gnu_hash)
