#!/usr/bin/env python3
"""Inventory hosted JNI 1.6 slots from production Rust table and native registry.
Not a test suite. No inference of framework/API support from a bound symbol.
"""
import argparse
import re
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TABLE = ROOT / "crates/armr-runtime/src/jni/table.rs"
CPP = ROOT / "native-runtime/win/aarch64/guest_jni.cpp"
NAMES = Path(__file__).with_name("jni_1_6_names.txt")

def family(vm, n):
    if vm:
        return ("host policy", "vm_destroy", "guest DestroyJavaVM deliberately returns JNI_ERR") if n == 3 else (
            "Rust state + native thread glue", "jni/attachment.rs", "real JVM attach/detach when present; daemon shares guest handler")
    if n == 4: return "C++ policy", "get_version", "advertises Android JNI 1.6; checks desktop JVM when present"
    if n in (7,9): return "mixed", "desktop_reflection.rs + guest_jni.cpp", "actual proven desktop Method/Constructor; separate bounded compatibility member metadata"
    if n == 18: return "C++ policy", "fatal_error", "reports failing guest, never kills host"
    if n in (10,11,32): return "Rust state + native glue", "jni/hierarchy.rs + desktop_abi.rs", "known hierarchy or actual desktop JVM; unknown guest metadata refused"
    if n in (6,31): return "mixed", "jni/reference.rs + guest_jni.cpp", "guest compatibility types or real desktop JVM"
    if n in (33,94,113,144): return "mixed", "jni/members.rs + guest_jni.cpp", "Rust token store; compatibility lookup or real JVM"
    if n in (8,12): return "Rust state + native glue","desktop_reflection.rs","actual proven desktop field reflection round-trip only; no arbitrary managed field authority"
    if n in (13,14,15,16,17,228): return "mixed", "jni/locals.rs + guest_jni.cpp", "per-thread Rust pending state; native projection/desktop bridge"
    if n == 26: return "Rust state + native glue", "jni/locals.rs", "bounded local-ref reservation, not arbitrary VM memory"
    if n in (19,20,21,22,23,24,25,226,227,232): return "mixed", "jni/alias.rs + jni/locals.rs", "Rust guest ownership; native teardown; real JVM alias handling where supported"
    if n == 27:
        return "Rust state + native glue","jni/value_geometry.rs","actual Object and zero-initialized known geometry only; no arbitrary managed allocation"
    if 64 <= n <= 93:
        return "Rust state + native glue","jni/nonvirtual_call.rs + jni/frame.rs","typed direct/A/V; exact declaring identity and modeled class implementation, no arbitrary DEX/desktop/native callback"
    if 34 <= n <= 36:
        return "Rust state + native glue", "jni/object_call.rs", "typed instance object A/V/direct, actual reference identity, exact host callbacks and independent desktop forwarding; unknown methods refused"
    if 37 <= n <= 39:
        return "Rust state + native glue", "jni/boolean_call.rs", "typed instance A/V/direct contract; genuine native Runnable queue; explicit unsupported desktop/unknown targets"
    if 40 <= n <= 51:
        return "Rust state + native glue", "jni/integer_call.rs", "typed instance I/B/C/S A/V/direct; real resources and explicit unavailable providers; unknown targets refused"
    if 52 <= n <= 60:
        return "Rust state + native glue", "jni/wide_call.rs", "typed instance J/F/D A/V/direct; real scalar resources, default-big-endian bounded buffers, exact host callbacks; unknown refused"
    if 61 <= n <= 63:
        return "Rust state + native glue", "jni/void_call.rs", "typed instance void A/V/direct, real Java mutations and exact native effects/owned callback arguments; unknown calls refused"
    if 114 <= n <= 116:
        return "Rust state + native glue", "jni/static_object_call.rs", "typed static class/ref/result A/V/direct, actual local factories and mounted metadata; exact callback and independent JVM path"
    if 117 <= n <= 140:
        return "Rust state + native glue", "jni/static_scalar.rs", "typed static primitive A/V/direct, exact platform clocks and scoped local primitive methods; provider absence and unsupported calls explicit"
    if 141 <= n <= 143:
        return "Rust state + native glue", "jni/static_void.rs", "typed static void A/V/direct; actual local host requests, no simulated SDK success or cloud result"
    if 28 <= n <= 63 or 114 <= n <= 143:
        return "mixed dispatch", "jni/dispatch.rs + jni/frame.rs + guest_jni.cpp", "A/direct argument adapters in Rust; declaring class, signature and selected VM determine support"
    if 145 <= n <= 162: return "Rust state + native glue","jni/static_field.rs + desktop_field.rs","immutable modeled constants; actual desktop public declared app fields, mutable only when not final; no general Android managed field"
    if 95 <= n <= 112: return "Rust state + native glue","jni/instance_field.rs + desktop_field.rs","typed modeled package/geometry or actual desktop public declared app field; arbitrary compatibility fields unavailable"
    if 163 <= n <= 170 or n in (220,221,224,225): return "Rust state + native glue","jni/strings.rs","guest-owned strings; real-VM behavior must be verified separately"
    if 171 <= n <= 214 or n in (222,223): return "Rust state + native glue","jni/arrays.rs + jni/objects.rs","only listed array types/forms; registration does not imply other element widths"
    if n in (217,218): return "Rust state + native glue","jni/monitors.rs","live compatibility object monitor identity, reentrancy, contention, detach; desktop bridge unavailable"
    if n in (215,216): return "Rust state + native glue","jni/natives.rs","Rust registry; active desktop backend restricts native management"
    if 229 <= n <= 231: return "Rust state + native glue","jni/direct.rs","only checked live guest allocations; desktop JVM never receives a guest VA"
    if n == 219: return "mixed","jni/attachment.rs + guest_jni.cpp","native output write, VM table/address owned in Rust"
    return "UNCLASSIFIED","inspect handler","new production slot; requires review"

def rows():
    table = TABLE.read_text()
    native = CPP.read_text()
    cpp_names = dict(re.findall(r'constexpr\s+std::string_view\s+(\w+)\s*=\s*"(__isomr_j(?:ni|vm)_\w+)"', native))
    # Parse the real Register expression, preserving adapter factories' arguments.
    reg = re.findall(r'imports->Register\(std::string\((k\w+)\),\s*(.*?),\s*error\)', native, re.S)
    handlers = {cpp_names[k]: " ".join(expr.split()) for k,expr in reg if k in cpp_names}
    literals = re.findall(r'imports->Register\("(__isomr_j(?:ni|vm)_\w+)",\s*([\w]+(?:\([^)]*\))?),\s*error\)',native)
    handlers.update(literals)
    env = {int(i): val for i,val in re.findall(r'^\s*(\d+)\s*=>\s*"(__isomr_jni_\w+)"', table, re.M)}
    vm = {int(i): val for i,val in re.findall(r'^\s*(\d+)\s*=>\s*Slot::Implemented\("(__isomr_jvm_\w+)"\)', table, re.M)}
    for row in NAMES.read_text().splitlines():
        if not row or row.startswith("#"): continue
        t,i,name = row.split()
        n = int(i); isvm = t == "JavaVM"
        sym = (vm if isvm else env).get(n)
        if sym:
            if sym not in handlers: raise ValueError(f"slot {t} {n}: missing native import {sym}")
            owner,path,notes=family(isvm,n)
            if owner=="UNCLASSIFIED": raise ValueError(f"unclassified {t} {n} {name}")
            yield t,n,name,"dedicated",sym,handlers[sym],owner,path,notes
        elif name.startswith("reserved"):
            yield t,n,name,"reserved","","","","","not callable"
        else:
            yield t,n,name,"unsupported","","generic refusal","none","jni/table.rs","no dedicated implementation, not merely untested"

def main():
    args=argparse.ArgumentParser()
    args.add_argument("--tsv",action="store_true",help="one line per slot, including explicit unsupported and reserved")
    opts=args.parse_args()
    result=list(rows())
    if opts.tsv:
        print("table\tslot\tJNI name\tregistration\tsymbol\tnative handler\tcompatibility owner\timplementation anchor\tlimits")
        for row in result:print("\t".join(map(str,row)))
    else:
        for table in ("JavaVM","JNIEnv"):
            group=[r for r in result if r[0]==table]
            print(table,dict(Counter(r[3] for r in group)),"owners",dict(Counter(r[6] for r in group if r[3]=="dedicated")))
        print("Dedicated means a handler is registered, not that every Android method or hosted-JVM behavior works.")
        print("Use --tsv for unsupported JNI functions, confirmed source anchors and native handler names.")
if __name__=="__main__":main()
