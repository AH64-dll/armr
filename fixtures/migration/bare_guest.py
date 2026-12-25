"""Write an original self-contained Android/AArch64 ELF *synthetic input*, never execute it on the host.
Entry: add x0,x0,x1; add x0,x0,#7; ret. Secondary export: store/load a caller-provided u64.
No guest syscalls, constructors, imports, jumps outside the fixture, package assets or dependencies.
"""
import argparse
import struct
from pathlib import Path

SIZE=0x1010


def build():
    ident=b"\x7fELF"+bytes([2,1,1])+bytes(9)
    b=bytearray(SIZE)
    struct.pack_into("<16sHHIQQQIHHHHHH",b,0,ident,3,183,1,0x200,64,0,0,64,56,3,0,0,0)
    strings=b"\0armr_qa_add7\0armr_qa_store\0"
    tags=[(5,0x380),(10,len(strings)),(6,0x3c0),(11,24),(4,0x420),(0,0)]
    for i,row in enumerate([
        (1,5,0,0,0,0x1000,0x1000,4096),(1,6,0x1000,0x1000,0,16,4096,4096),
        (2,4,0x300,0x300,0,len(tags)*16,len(tags)*16,8)]):
        struct.pack_into("<II6Q",b,64+i*56,*row)
    # AAPCS64: both input parameters and result are ordinary x0/x1 values.
    struct.pack_into("<3I",b,0x200,0x8b010000,0x91001c00,0xd65f03c0)
    struct.pack_into("<3I",b,0x210,0xf9000001,0xf9400000,0xd65f03c0)
    for i,(key,value) in enumerate(tags):
        struct.pack_into("<QQ",b,0x300+i*16,key,value)
    b[0x380:0x380+len(strings)]=strings
    for i,(name,addr) in enumerate([(b"armr_qa_add7",0x200),(b"armr_qa_store",0x210)],1):
        struct.pack_into("<IBBHQQ",b,0x3c0+i*24,strings.index(name),0x12,0,1,addr,12)
    struct.pack_into("<6I",b,0x420,1,3,1,0,2,0)  # HASH: one bucket; symbol 1→2.
    struct.pack_into("<Q",b,0x1000,0x1122334455667788)
    return b


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("out",type=Path,help="new output file in your temporary test directory")
    out=ap.parse_args().out
    with out.open("xb") as stream: stream.write(build())
    print(f"wrote {SIZE} bytes, entry add7(19,31)=57; not executed")
