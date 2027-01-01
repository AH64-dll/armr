#!/usr/bin/env python3
"""Actual D8 ordinary app-object layout, runtime identity, and update gates."""
import argparse
import hashlib
import os
from pathlib import Path
import struct
import sys
import tempfile
import zipfile
import zlib

from managed_range_app import ROOT, checked, combined, invoke
from reachable_activity_app import declarations
from static_fields_app import read_fields, read_strings, read_types

PREFIX = "Ldev/armr/paperlantern/"
ACTIVITY = PREFIX + "LanternActivity;"
COUNTER = PREFIX + "Counter;"
TOKEN = PREFIX + "Token;"


def scan(data, at):
    """Read actual instruction boundaries in the compiler-owned fixture."""
    count = struct.unpack_from("<I", data, at + 12)[0]
    words = struct.unpack_from("<" + "H" * count, data, at + 16)
    i = 0
    while i < count:
        word = words[i]
        op = word & 255
        if op == 0x18:
            width = 5
        elif op in (0x03, 0x06, 0x09, 0x14, 0x17, 0x26, 0x2a, 0x2b, 0x2c) or 0x6e <= op <= 0x71 or 0x74 <= op <= 0x77:
            width = 3
        elif op in (0x02, 0x05, 0x08, 0x13, 0x15, 0x16, 0x19, 0x1a, 0x1c, 0x1f, 0x20, 0x22, 0x23, 0x29, 0x31) or 0x32 <= op <= 0x3d or op in (0x46, 0x4d) or 0x52 <= op <= 0x6d or 0x90 <= op <= 0xa5 or 0xd0 <= op <= 0xe2:
            width = 2
        elif op in (0, 1, 4, 7, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x11, 0x12, 0x21, 0x27, 0x28, 0x81, 0x84, 0x8d, 0x8e, 0x8f) or 0x7b <= op <= 0x7e or 0xb0 <= op <= 0xc5:
            width = 1
        else:
            raise SystemExit(f"Unexpected actual object fixture opcode {op:#x}")
        if i+width > count:
            raise SystemExit("Truncated actual owned D8 instruction")
        yield at+16+2*i, words[i:i+width]
        i += width


def prove_classes(apk, reverse):
    expected = [ACTIVITY, COUNTER, TOKEN]
    if reverse:
        expected.reverse()
    with zipfile.ZipFile(apk) as archive:
        parts = {name: archive.read(name) for name in archive.namelist()}
    for member, owner in zip(("classes.dex", "classes2.dex", "classes3.dex"), expected):
        data = parts[member]
        classes, _ = declarations(data)
        if list(classes) != [owner]:
            raise SystemExit(f"Unexpected actual D8 owner in {member}: {list(classes)}")
        print(f"{member}: real declaration {owner}, {len(classes[owner])} methods")
    print(f"{apk.name} sha256={hashlib.sha256(apk.read_bytes()).hexdigest()}")
    return parts


def mutation(parts, member, offset, new_words, target):
    data = bytearray(parts[member])
    struct.pack_into("<" + "H"*len(new_words), data, offset, *new_words)
    data[12:32] = hashlib.sha1(data[32:]).digest()
    struct.pack_into("<I", data, 8, zlib.adler32(data[12:])&0xffffffff)
    with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, payload in parts.items():
            archive.writestr(name, data if name==member else payload)
    return target


def controls(parts, work):
    root=parts["classes.dex"]
    counter=parts["classes2.dex"]
    defs, ids=declarations(root)
    strings=read_strings(root)
    types=read_types(root,strings)
    fields=read_fields(root,strings,types)
    ops=list(scan(root,defs[ACTIVITY]["onCreate"][1]))
    new=[(where, words, types[words[1]]) for where, words in ops if words[0]&255==0x22]
    allocations=[n[2] for n in new]
    if allocations != [COUNTER,COUNTER,TOKEN]:
        raise SystemExit(f"actual root does not allocate two Counters and a Token: {allocations}")
    token_reg=new[2][1][0]>>8
    if token_reg>15:
        raise SystemExit("fixture Token register is not in 35c encoding")
    def calls(owner,name):
        result=[(where,words) for where,words in ops
                if (0x6e<=words[0]&255<=0x71 or 0x74<=words[0]&255<=0x77)
                and ids[words[1]]==(owner,name)]
        if not result:
            raise SystemExit(f"Missing actual D8 call {owner}.{name}")
        return result
    first_ctor,ctor_words=calls(COUNTER,"<init>")[0]
    first_bump,bump_words=calls(COUNTER,"bump")[0]
    first_alias,alias_words=calls(COUNTER,"alias")[0]
    token_read=calls(TOKEN,"read")[0][1]
    if bump_words[0]&255 != 0x6e or alias_words[0]&255 != 0x6e or token_read[0]&255!=0x6e or token_read[2]&15!=token_reg:
        raise SystemExit("Unexpected actual 35c object call/receiver layout")
    if any((x[0]>>12)!=2 for x in (ctor_words,bump_words,alias_words)):
        raise SystemExit("Unexpected actual two-word instance call argument count")
    # Real private and public instance calls / return-object boundaries.
    cdefs,cids=declarations(counter)
    constructor_ops=list(scan(counter,cdefs[COUNTER]["<init>"][1]))
    parent_at,parent_words=constructor_ops[0]
    if parent_words[0]&255!=0x70 or cids[parent_words[1]]!=("Ljava/lang/Object;","<init>"):
        raise SystemExit("Actual Counter constructor has no exact Object.<init> first call")
    alias_ops=list(scan(counter,cdefs[COUNTER]["alias"][1]))
    if len(alias_ops)!=1 or alias_ops[0][1][0]&255!=0x11:
        raise SystemExit("Actual typed reference alias return-object not observed")
    private=[(where,words) for where,words in scan(counter,cdefs[COUNTER]["bump"][1])
             if words[0]&255 in (0x70,0x76) and cids[words[1]]==(COUNTER,"increment")]
    if len(private)!=1:
        raise SystemExit("Actual private invoke-direct missing")
    # Real primitive descriptors and their exact field opcodes in root and constructors.
    cstrings=read_strings(counter)
    cfields=read_fields(counter,cstrings,read_types(counter,cstrings))
    observed={cfields[words[1]][2]:words[0]&255 for _,words in constructor_ops
              if 0x59<=words[0]&255<=0x5f}
    if observed!={"I":0x59,"J":0x5a,"Z":0x5c,"B":0x5d,"C":0x5e,"S":0x5f}:
        raise SystemExit(f"actual primitive field opcode set mismatch: {observed}")
    print("Actual D8 three allocations, exact first Object.<init>, private invoke-direct, public invoke-virtual, typed return-object, all six primitive field opcodes I/J/Z/B/C/S")
    put=[(where,words) for where,words in ops if words[0]&255==0x59 and fields[words[1]]==(COUNTER,"value","I")]
    if len(put)!=1:
        raise SystemExit("Actual root primitive field assignment not found")
    put_at,put_words=put[0]
    basis_id=fields.index((COUNTER,"basis","I"))
    private_at,private_words=private[0]
    structural=[
        ("object-malformed-parent-opcode","classes2.dex",parent_at,[(parent_words[0]&0xff00)|0x6e],"ordinary object constructor must first invoke exact object.<init>"),
        ("object-malformed-public-direct","classes.dex",first_bump,[(bump_words[0]&0xff00)|0x70],"ordinary object call requires exact owner, opcode, access and argument count"),
        ("object-malformed-private-virtual","classes2.dex",private_at,[(private_words[0]&0xff00)|0x6e],"ordinary object call requires exact owner, opcode, access and argument count"),
        ("object-malformed-final-write","classes.dex",put_at+2,[basis_id],"final ordinary object field write outside constructor"),
    ]
    # Runtime-only negatives have valid layout but fail exact dynamic class/
    # state checks. Never import them over the prior working library.
    token_ctor=ids.index((TOKEN,"<init>"))
    runtime=[
        ("object-runtime-double-init","classes.dex",first_bump,[(bump_words[0]&0xff00)|0x70,ctor_words[1]],"constructor may execute once"),
        ("object-runtime-wrong-ctor-class","classes.dex",first_ctor+2,[token_ctor],"wrong exact class or identity"),
        ("object-runtime-wrong-receiver","classes.dex",first_bump+4,[(bump_words[2]&0xfff0)|token_reg],"wrong exact class or identity"),
        ("object-runtime-wrong-ref-arg","classes.dex",first_alias+4,[(alias_words[2]&0xff0f)|(token_reg<<4)],"wrong exact class or identity"),
        ("object-runtime-uninitialized","classes.dex",first_ctor,[0,0,0],"receiver is not initialized"),
    ]
    maybe_at=cdefs[COUNTER]["maybe"][1]
    regs,ins=struct.unpack_from("<HH",counter,maybe_at)
    this_reg=regs-ins
    ret_this=[(where,words) for where,words in scan(counter,maybe_at) if words[0]&255==0x11 and words[0]>>8==this_reg]
    if len(ret_this)!=1:
        raise SystemExit("Actual maybe(int) return-this not found")
    runtime.append(("object-runtime-wrong-ref-result","classes2.dex",ret_this[0][0],[(this_reg+1)<<8|0x11],"wrong exact declared type"))
    def write(rows):
        result=[]
        for name,member,offset,words,reason in rows:
            result.append((name,mutation(parts,member,offset,words,work/(name+".apk")),reason))
        return result
    return write(structural),write(runtime)


def run(launcher,library,updated=False):
    result=checked("run actual typed ordinary object Activity",invoke(
        [launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(library)}))
    output=combined(result)
    marker="updated exact object identity" if updated else "distinct typed object identities and aliases"
    events=[f'android_log_info tag="OBJECTS" message="{m}"' for m in
            (marker,"null receiver caught","wrong class cast caught","destroy")]
    found=[line for line in output.splitlines() if line.startswith('android_log_info tag="OBJECTS"')]
    states=[line for line in output.splitlines() if line.startswith("managed_class=")]
    if found!=events or "WRONG" in output or len(states)!=1 or "phase=destroyed_after_finish" not in states[0]:
        raise SystemExit("Ordinary object identity or lifecycle did not match:\n"+output)
    print(" | ".join(events)+" "+states[0])


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr",type=Path)
    parser.add_argument("--d8-classpath",required=True,type=Path)
    args=parser.parse_args()
    launcher=str(args.armr.resolve(strict=True));compiler=str(args.d8_classpath.resolve(strict=True))
    bad_sources=(
        ("object-nonfinal","ordinary app object requires a final"),
        ("object-interface","ordinary app object requires a final"),
        ("object-reference-field","ordinary app object fields must be primitive"),
        ("object-constructor-effect","ordinary object constructor has unsupported non-primitive side effect"),
        ("object-clinit-effect","unsupported class initializer opcode"),
    )
    with tempfile.TemporaryDirectory() as temp:
        work=Path(temp)
        variants={}
        original_parts=None
        for name in ("object-identity","object-identity-reverse","object-identity-update",
                     *(v for v,_ in bad_sources),"object-heap-exhaustion"):
            apk=work/(name+".apk")
            checked("compile actual D8 "+name,invoke([sys.executable,
                str(ROOT/"fixtures/migration/dex-activity/build_d8_app.py"),"--d8-classpath",compiler,
                "--variant",name,"--output",str(apk)]))
            variants[name]=apk
            if name.startswith("object-identity"):
                parts=prove_classes(apk,name.endswith("-reverse"))
                if name=="object-identity":
                    original_parts=parts
                report=checked("actual typed object layout",invoke([launcher,"inspect-routes",str(apk)]))
                lines=[l for l in combined(report).splitlines() if l.startswith("managed_pilot=")]
                if len(lines)!=1 or "managed_pilot=layout_candidate " not in lines[0] or "checked_method_bodies=14 " not in lines[0]:
                    raise SystemExit("Expected 14 actual checked method bodies: "+combined(report))
                print(lines[0])
        structural,runtime=controls(original_parts,work)
        structural=[(name,variants[name],reason) for name,reason in bad_sources]+structural
        runtime.append(("object-heap-exhaustion",variants["object-heap-exhaustion"],"ordinary app object heap budget exhausted"))
        first=work/"library";reverse=work/"reverse"
        for name,library in (("object-identity",first),("object-identity-reverse",reverse)):
            checked("prepare exact typed object D8",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(variants[name]),str(library)]))
            run(launcher,library);run(launcher,library)
        payload=first/"payload"/"base.apk";save=first/"saves"/"مسار-🐟.bin"
        save.write_bytes(b"typed-object-save\x00\xff")
        before,held=payload.read_bytes(),save.read_bytes();env={**os.environ,"ARMR_HOME":str(first)}
        for label,apk,reason in structural:
            rejected=work/("refused-"+label)
            result=invoke([launcher,"prepare-managed","--trusted-owned-apk",str(apk),str(rejected)])
            if result.returncode==0 or rejected.exists() or reason not in combined(result).lower():
                raise SystemExit(f"{label} not precisely refused:\n{combined(result)}")
            forced=invoke([launcher,"import","app",str(apk),"--force"],env)
            if forced.returncode==0 or reason not in combined(forced).lower() or payload.read_bytes()!=before or save.read_bytes()!=held:
                raise SystemExit(f"{label} forced refusal changed payload/save:\n{combined(forced)}")
            print(f"{label}: cold and forced refusal retained payload/save; reason={reason}")
        for label,apk,reason in runtime:
            library=work/("runtime-"+label)
            checked("separate runtime-only negative preparation "+label,invoke([launcher,"prepare-managed","--trusted-owned-apk",str(apk),str(library)]))
            failed=invoke([launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(library)})
            output=combined(failed)
            if failed.returncode==0 or reason not in output.lower() or 'message="distinct typed object identities and aliases"' in output:
                raise SystemExit(f"{label} did not refuse runtime precisely:\n{output}")
            print(f"{label}: isolated actual runtime refusal, reason={reason}")
        if payload.read_bytes()!=before or save.read_bytes()!=held:
            raise SystemExit("Isolated runtime controls modified the working library")
        run(launcher,first)
        updated=variants["object-identity-update"]
        checked("force updated exact ordinary object constructor",invoke([launcher,"import","app",str(updated),"--force"],env))
        if payload.read_bytes()!=updated.read_bytes() or save.read_bytes()!=held:
            raise SystemExit("Updated exact ordinary object APK or save mismatch")
        run(launcher,first,True);run(launcher,first,True)
        print("Typed ordinary object update: exact changed constructor, per-launch reset, distinct identity and Unicode save retained.")


if __name__=="__main__":
    main()
