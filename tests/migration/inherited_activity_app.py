#!/usr/bin/env python3
"""Exercise a source-built D8 Activity through ordinary managed prepare and run."""
import argparse
import hashlib
import os
from pathlib import Path
import sys
import struct
import zipfile
import zlib
import tempfile
from managed_range_app import ROOT, checked, combined, invoke
from static_fields_app import read_strings, read_types, read_uleb


def prove_dex_placement(apk, reverse):
    expected = ["Ldev/armr/paperlantern/LanternActivity;", "Ldev/armr/sharedbase/BaseActivity;"]
    if reverse:
        expected.reverse()
    with zipfile.ZipFile(apk) as archive:
        for member, owner in zip(("classes.dex", "classes2.dex"), expected):
            data = archive.read(member)
            types = read_types(data, read_strings(data))
            count, offset = struct.unpack_from("<II", data, 0x60)
            classes = [types[struct.unpack_from("<I", data, offset + i * 32)[0]] for i in range(count)]
            if classes != [owner]:
                raise SystemExit(f"Wrong actual D8 class placement in {member}: {classes}")
            print(f"Actual {member} declaration: {owner}")


def helper_calls(dex):
    """Walk actual D8 code item boundaries, not incidental operand bytes."""
    strings=read_strings(dex)
    types=read_types(dex,strings)
    count,off=struct.unpack_from("<II",dex,0x58)
    methods=[]
    for i in range(count):
        owner,proto,name=struct.unpack_from("<HHI",dex,off+i*8)
        methods.append((types[owner],strings[name]))
    cc,co=struct.unpack_from("<II",dex,0x60)
    calls=[]
    for i in range(cc):
        item=struct.unpack_from("<8I",dex,co+i*32)
        at=item[6]
        if not at: continue
        counts=[]
        for _ in range(4):
            n,at=read_uleb(dex,at)
            counts.append(n)
        for _ in range(counts[0]+counts[1]):
            for _ in range(2): _,at=read_uleb(dex,at)
        for n in counts[2:]:
            idx=0
            for _ in range(n):
                diff,at=read_uleb(dex,at)
                idx+=diff
                _,at=read_uleb(dex,at)
                code,at=read_uleb(dex,at)
                if not code: continue
                length=struct.unpack_from("<I",dex,code+12)[0]
                pos=0
                while pos<length:
                    where=code+16+2*pos
                    word=struct.unpack_from("<H",dex,where)[0]
                    op=word&255
                    if 0x6e<=op<=0x71 or 0x74<=op<=0x77:
                        target=struct.unpack_from("<H",dex,where+2)[0]
                        calls.append((methods[idx],op,methods[target],where))
                        width=3
                    elif op==0x18: width=5
                    elif op in (3,6,9,0x14,0x17,0x2a): width=3
                    elif op in (0,1,4,7,0x0a,0x0b,0x0e,0x0f,0x12,0x28,0x81,0x84) or 0x7b<=op<=0x7e or 0x8d<=op<=0x8f or 0xb0<=op<=0xc5: width=1
                    elif op in (2,5,8,0x13,0x15,0x16,0x19,0x1a,0x29,0x31) or 0x32<=op<=0x3d or 0x52<=op<=0x6d or 0x90<=op<=0xa5 or 0xd0<=op<=0xe2: width=2
                    else: raise SystemExit(f"Unexpected opcode {op:#x} in owned helper fixture")
                    pos+=width
                if pos!=length: raise SystemExit("Misaligned owned DEX helper code item")
    return calls


def prove_and_mutate_helpers(apk, output_dir):
    base="Ldev/armr/sharedbase/BaseActivity;"
    root="Ldev/armr/paperlantern/LanternActivity;"
    with zipfile.ZipFile(apk) as ar:
        parts={name:ar.read(name) for name in ar.namelist()}
    calls={name:helper_calls(data) for name,data in parts.items() if name.endswith(".dex")}
    def select(owner,method,kind,target,target_method):
        found=[(name,where,op) for name,rows in calls.items() for caller,op,callee,where in rows
                if caller==(owner,method) and (op-6 if op>=0x74 else op)==kind
                and callee==(target,target_method)]
        if len(found)!=1: raise SystemExit(f"Missing exact real D8 call {owner}.{method}->{target}.{target_method} opcode {kind:#x}: {found}")
        print(f"Actual D8 call {owner}.{method} opcode={found[0][2]:#x} {target}.{target_method}")
        return found[0]
    private=select(base,"adjust",0x70,base,"bump")
    select(base,"viaBase",0x6e,base,"adjust")
    select(root,"adjust",0x6f,base,"adjust")
    ctor=select(base,"<init>",0x70,"Landroid/app/Activity;","<init>")
    variants=[]
    for label,(name,where,op) in [("private-as-virtual",private),("base-init-as-virtual",ctor)]:
        changed=bytearray(parts[name])
        changed[where]=op-2 # invoke-direct (/range) -> invoke-virtual (/range)
        changed[12:32]=hashlib.sha1(changed[32:]).digest()
        struct.pack_into("<I",changed,8,zlib.adler32(changed[12:])&0xffffffff)
        dst=output_dir/(label+".apk")
        with zipfile.ZipFile(dst,"x",compression=zipfile.ZIP_DEFLATED) as ar:
            for member,data in parts.items(): ar.writestr(member,changed if member==name else data)
        variants.append((label,dst))
    return variants


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    args = parser.parse_args()
    launcher = str(args.armr.resolve(strict=True))
    compiler = str(args.d8_classpath.resolve(strict=True))
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        for variant, transparent in (("inherited-activity", True),
                                     ("inherited-activity-unmodeled", False),
                                     ("inherited-activity-cross-package", True),
                                     ("inherited-activity-cross-package-unmodeled", False),
                                     ("inherited-activity-cross-package-fields", True),
                                     ("inherited-activity-cross-package-fields-side-effect", False),
                                     ("inherited-activity-cross-package-fields-unsupported", False),
                                     ("inherited-activity-cross-package-statics", True),
                                     ("inherited-activity-cross-package-statics-reverse", True),
                                     ("inherited-activity-cross-package-statics-host-effect", False),
                                     ("inherited-activity-cross-package-statics-foreign-write", False)):
            apk = work / (variant + ".apk")
            library = work / (variant + "-library")
            checked("D8 compile " + variant, invoke([
                sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", compiler, "--variant", variant, "--output", str(apk)]))
            static_variant = variant.startswith("inherited-activity-cross-package-statics")
            if static_variant:
                prove_dex_placement(apk, variant.endswith("-reverse"))
            prep = invoke([launcher, "prepare-managed", "--trusted-owned-apk", str(apk), str(library)])
            if not transparent:
                details = combined(prep)
                if variant.endswith("-unsupported"):
                    reason = "unsupported activity base field descriptor"
                elif variant.endswith("-host-effect"):
                    reason = "unsupported class initializer opcode"
                elif variant.endswith("-foreign-write"):
                    reason = "class initializer may only read a verified base static field"
                else:
                    reason = "activity base constructor"
                if prep.returncode == 0 or library.exists() or reason not in details.lower():
                    raise SystemExit(f"Side-effecting parent or unsupported field was not explicitly refused before execution:\n{details}")
                print("Refused an unmodeled parent or unsupported inherited field before staging or executing the child.")
                continue
            checked("prepare Activity with verified forwarding superclass", prep)
            for launch in range(1, 3 if static_variant else 2):
                run = checked("run Activity with forwarding superclass", invoke(
                    [launcher, "run", "app", "--wait", "--trusted-owned-apk"],
                    {**os.environ, "ARMR_HOME": str(library)}))
                output = combined(run)
                if static_variant:
                    marker = 'android_log_info tag="INHERITED_STATIC" message="base ran before root; static and instance shadows distinct"'
                elif variant == "inherited-activity-cross-package-fields":
                    marker = 'android_log_info tag="INHERITED_FIELDS" message="shadow and inherited fields distinct"'
                else:
                    marker = 'android_log_info tag="INHERITED_CHILD" message="child activity reached"'
                if output.splitlines().count(marker) != 1 or "phase=destroyed_after_finish" not in output:
                    raise SystemExit("Expected original child code and orderly lifecycle:\n" + output)
                if static_variant:
                    print(f"Actual cross-package {variant} launch {launch}: verified base before root, static/instance shadow and fresh reset.")
                else:
                    print("Actual two-class D8 Activity logged its original marker and finished normally.")

        # Nontrivial primitive initialization and real helper dispatch, in both
        # DEX orders. The changed APK exercises an ordinary forced update, not
        # a differently prepared library or fake execution report.
        helper_variants={}
        for suffix in ("", "-reverse", "-update", "-host-override"):
            variant="inherited-activity-cross-package-helpers"+suffix
            apk=work/(variant+".apk")
            checked("D8 compile "+variant, invoke([
                sys.executable, str(ROOT / "fixtures/migration/dex-activity/build_d8_app.py"),
                "--d8-classpath", compiler, "--variant", variant, "--output", str(apk)]))
            prove_dex_placement(apk, suffix == "-reverse")
            helper_variants[suffix]=apk
            print(f"Actual {variant} sha256={hashlib.sha256(apk.read_bytes()).hexdigest()}")

        mutations = prove_and_mutate_helpers(helper_variants[""],work)

        def run_helper(library, updated=False):
            run=checked("run actual base constructor and inherited helpers", invoke(
                [launcher,"run","app","--wait","--trusted-owned-apk"],
                {**os.environ,"ARMR_HOME":str(library)}))
            output=combined(run)
            msg="updated base constructor and dispatch matched" if updated else "base constructor and private/virtual/super helpers matched"
            marker=f'android_log_info tag="INHERITED_HELPERS" message="{msg}"'
            if output.splitlines().count(marker)!=1 or "phase=destroyed_after_finish" not in output:
                raise SystemExit("Actual inherited helper dispatch did not match:\n"+output)
            print(marker+" phase=destroyed_after_finish")
        first=work/"helper-library"
        checked("prepare nontrivial base",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(helper_variants[""]),str(first)]))
        run_helper(first)
        run_helper(first) # fresh instance fields and private state must reset
        reversed_library=work/"helper-reverse-library"
        checked("prepare reverse two-DEX inheritance",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(helper_variants["-reverse"]),str(reversed_library)]))
        run_helper(reversed_library)
        payload=first/"payload"/"base.apk"
        save=first/"saves"/"مسار-🐟.bin"
        save.write_bytes(b"base-owner-save\x00\xff")
        before=payload.read_bytes()
        held=save.read_bytes()
        env={**os.environ,"ARMR_HOME":str(first)}
        negatives=[("host-override",helper_variants["-host-override"],"activity base may contain"),
                   *[(label,apk,("private virtual helper" if label=="private-as-virtual" else "activity base constructor"))
                    for label,apk in mutations]]
        for label,bad,reason in negatives:
            rejected=work/("helper-refused-"+label)
            refused=invoke([launcher,"prepare-managed","--trusted-owned-apk",str(bad),str(rejected)])
            if refused.returncode==0 or rejected.exists() or reason not in combined(refused).lower():
                raise SystemExit(f"{label} was not precisely refused:\n"+combined(refused))
            bad_update=invoke([launcher,"import","app",str(bad),"--force"],env)
            if bad_update.returncode==0 or payload.read_bytes()!=before or save.read_bytes()!=held:
                raise SystemExit(f"{label} forced update changed installed payload/save")
            print(f"{label}: cold and forced refusal retained payload/save")
        run_helper(first)
        updated=helper_variants["-update"]
        checked("force valid updated base constructor",invoke([launcher,"import","app",str(updated),"--force"],env))
        if payload.read_bytes()!=updated.read_bytes() or save.read_bytes()!=held:
            raise SystemExit("Updated payload or saved data mismatch")
        run_helper(first,True)
        run_helper(first,True)
        print("Nontrivial base and inherited helper update: refusal preserved payload/save; changed dependency executed; fresh state and Unicode save retained")


if __name__ == "__main__":
    main()
