"""Owned synthetic module for dependency registry lifecycle; no host calls or app content."""
import argparse
from pathlib import Path
from struct import pack_into

from bare_guest import build as original


def build():
    b=original()
    # DT_INIT and DT_FINI are distinct leaf functions, both writing a
    # module-relative marker, independent of ASLR/base assigned by importer.
    dyn=0x300
    pack_into("<QQQQQQ", b,dyn+5*16,12,0x220,13,0x240,0,0)
    # Third program header's PT_DYNAMIC filesz/memsz expanded to include new tags.
    pack_into("<QQ",b,64+2*56+32,8*16,8*16)
    # ADRP x9, next 4KiB page ; MOVZ x10, immediate ; STR x10,[x9] ; RET.
    for where,marker in [(0x220,0x93),(0x240,0x71)]:
        pack_into("<4I",b,where,0xb0000009,0xd280000a | (marker<<5),0xf900012a,0xd65f03c0)
    return b


if __name__=="__main__":
    ap=argparse.ArgumentParser(__doc__)
    ap.add_argument("out",type=Path)
    a=ap.parse_args()
    with a.out.open("xb") as f:
        f.write(build())
    print("Original fixture: module-relative u64 marker after init=0x93, after fini=0x71.")
