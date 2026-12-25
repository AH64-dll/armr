"""Produce auditable Stage A4 per-slot inventory, not a conformance score.
The baseline is extracted from the preserved C++ runtime. Rust statuses and
fixture evidence are reviewed labels, not inferred from table pointer presence.
Run without arguments to compare committed JSON; --write to update it.
"""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
BASE=ROOT/"native-runtime/win/aarch64"
PIN="04f69c4"
FILES={"guest_jni.h":"74f48cf940eee9842ab6ce44cb9e32772a244e4159c8c3461e1650c013e0be3e","guest_jni.cpp":"2b6886902b825fd3d9e1c21834cba0b52b5c515b3109eec14cc463f303cf0b78"}
# Dispatched on the serial NativeActivity path, including a backed optional
# path, not merely a decline/trampoline. "implemented" remains subject to the
# supported JNI 1.6 subset, owned live VM, resource caps and per-call contract.
IMPLEMENTED={4,13,219,15,17,19,20,21,22,23,24,25,163,164,165,166,167,168,169,170,176,179,180,184,187,188,192,195,196,200,203,204,208,211,212,228}
PARTIAL={14:"Only explicitly modeled built-in Throwable classes and capped modified-UTF8 message, no guest constructors or stacktrace.",32:"Exact modeled classes, universal Object and enumerated exception hierarchy; no arbitrary class loader, interfaces or general nested array covariance.",6:"Only explicitly modeled classes, no general class loader.",31:"Only backed objects/classes, including backed primitive and flat reference arrays.",171:"Byte/int/long primitive and bounded leaf reference arrays; no other primitive arrays.",215:"Checked native registration; corresponding host-to-guest invocation currently only active Activity integer signatures.",216:"Tracked guest registry only; no arbitrary desktop JVM registration."}
PARTIAL.update({172:"Bounded object arrays of modeled leaf identities and primitive arrays; nested reference arrays unsupported.",173:"Read a local alias or null from a supported object array.",174:"Store backed leaf identities with checked type/index; unsupported nested reference bodies refuse."})
PARTIAL.update({34:"Only real zero-argument Activity.getAssets with live Activity owner",35:"Same inherited getAssets via va_list; no general Java invocation."})
PARTIAL.update({i:"Actual bounded owned InputStream integer methods (available/read/byte array and region), direct/V/A; no general Java dispatch." for i in (49,50,51)})
PARTIAL.update({i:"Actual bounded owned InputStream skip with signed jlong, direct/V/A; no general Java dispatch." for i in (52,53,54)})
PARTIAL.update({i:"Actual owned stream close, direct/V; no general Java dispatch." for i in (61,62)})
PROBE={33,36,63,113,116,143}
NATIVE={}
def native(slots,evidence):
    for slot in slots:NATIVE.setdefault(slot,[]).append(evidence)
native([4,6,24,31,167,164],"jni-lifecycle")
native([6,13,14,15,17,24,32,219,228],"throwable-lifecycle")
native([23,164,167,168],"jit-table")
native([17,25,163,165,166,169,170,228],"string-lifecycle")
native([6,17,24,25,31,176,179,180,184,187,188,192,195,196,200,203,204,208,211,212,228],"array-lifecycle")
native([21],"shutdown-lifecycle")
native([6,15,17,21,22,23,24,31,32,164,167,171,172,173,174],"reference-arrays (serial + guest pthread)")
native([6,15,17,21,23,24,31,32,33,34,35,36],"java-assets (exact staged Java/NDK bridge)")
native([6,15,17,21,22,24,32,33,34,35,36,49,50,51,52,53,54,61,62,63,163,167,176,200,208],"java-streams (exact staged owned input streams)")
native([215,216],"registered-lifecycle")
native(PROBE,"desktop-lifecycle (opt-in Linux OpenJDK)")
def make():
    raw={k:(BASE/k).read_bytes() for k in FILES}
    if any(sha256(v).hexdigest()!=FILES[k] for k,v in raw.items()):raise SystemExit("C++ baseline changed: review inventory against new version")
    head=raw["guest_jni.h"].decode()
    names=dict((k,int(i)) for k,i in re.findall(r"constexpr\s+std::size_t\s+(k\w+Slot)\s*=\s*(\d+)\s*;",head))
    body=re.search(r"bool IsImplementedEnvironmentSlot\(std::size_t slot\)\s*\{([^}]+)\}",raw["guest_jni.cpp"].decode()).group(1)
    declared=re.findall(r"GuestJni::(k\w+Slot)",body)
    baseline={names[k]:k[1:-4] for k in declared}
    if len(baseline)!=len(declared) or not (IMPLEMENTED|PARTIAL.keys()|PROBE)<=baseline.keys():raise SystemExit("inventory/slot mismatch")
    rows=[]
    for no,name in sorted(baseline.items()):
        status="not-dispatched";scope="No matching guest entry on serial Rust NativeActivity path."
        if no in IMPLEMENTED:status="implemented-scoped";scope="Capped serial JNI object/reference/array contract; not device conformance."
        if no in PARTIAL:status="partial";scope=PARTIAL[no]
        if no in PROBE:status="partial";scope="Five fixed original Probe methods only; opt-in Linux OpenJDK subprocess, not general Java invocation."
        if no in (33,34,35,36):scope+=" Serial Activity also resolves/invokes exact owned getAssets and AssetManager.open."
        if no==63:scope+=" Serial Activity also implements exact owned InputStream.close."
        evidence=NATIVE.get(no,[])
        rows.append(dict(slot=no,cpp_name=name,rust=status,scope=scope,actual_guest_fixtures=evidence))
    android=[
      ("onStart","dispatched","portable callback host test; controlled native scene has no registered start callback"),
      ("onResume","dispatched","original CPU/EGL activity"),
      ("onSaveInstanceState","dispatched","actual guest data copied from checked malloc storage"),
      ("onPause","dispatched","original CPU/EGL activity and native registered-method case"),
      ("onStop","dispatched","state transition; original CPU fixture has no registered stop callback"),
      ("onDestroy","dispatched","actual CPU/EGL and two-DSO process closure"),
      ("onWindowFocusChanged","dispatched","controlled host input focus gate; original native CPU fixture has no registered focus callback"),
      ("onNativeWindowCreated","dispatched","original CPU/EGL activity"),
      ("onNativeWindowResized","dispatched","original native registers handler; physical window resize not established"),
      ("onNativeWindowRedrawNeeded","dispatched","original CPU/EGL activity; no new output during pause"),
      ("onNativeWindowDestroyed","dispatched","original CPU/EGL activity"),
      ("onInputQueueCreated","dispatched","genuine native queue registration"),
      ("onInputQueueDestroyed","dispatched","genuine guest callback + host queue lifetime retirement"),
      ("onContentRectChanged","dispatched","temporary read-only guest ARect; inverted geometry rejected without a guest call"),
      ("onConfigurationChanged","dispatched","dispatch path; no Android resource reconfiguration claim"),
      ("onLowMemory","dispatched","dispatch path; no Android low-memory policy claim"),
    ]
    return {"schema":1,"baseline":PIN,"baseline_source_sha256":FILES,"basis":"C++ IsImplementedEnvironmentSlot and slot names; Rust serial native Driver plus optional fixed Probe; absence of an actual_guest_fixtures entry means this inventory does not claim an individually verified guest call. Count is not game or JNI conformance.","cpp_declared_JNIEnv":len(rows),"rust_JNIEnv_status_counts":dict(sorted(Counter(x["rust"] for x in rows).items())),"individually_exercised_via_original_guest":sum(bool(x["actual_guest_fixtures"]) for x in rows),"JNIEnv":rows,"JavaVM":[{"slot":4,"cpp_name":"AttachCurrentThread","rust":"implemented-scoped-worker-route","detail":"Genuine source-owned pthreads attach to optional shared worker VM; existing serial NativeActivity route does not use this scheduler. Null name/group only; fresh non-reused guest-env address on reattach."},{"slot":5,"cpp_name":"DetachCurrentThread","rust":"implemented-scoped-worker-route","detail":"Actual guest worker detaches on shared scheduler; local refs/exception die, deliberate omitted detach explicitly counted and recovered on exit. No ART or managed-Java frames."},{"slot":6,"cpp_name":"GetEnv","rust":"implemented-scoped","detail":"Actual original ARM64 attached and detached cases, current-owner JNIEnv; unsupported versions and stale pointers refuse."}],"NativeActivity_callbacks":[dict(slot=i,name=n,status=s,scope=d,actual_original_ARM64_fixture="callbacks-lifecycle") for i,(n,s,d) in enumerate(android)],"other_lifecycle":["ANativeActivity_onCreate: real export and session on AArch64, not one of the 16 callback table entries.","Optional JNI_OnLoad before activity and JNI_OnUnload only on healthy explicit finish after destroy; genuine original ELF constructors/finalizers and serial static startup TLS on two-DSO fixture.","ANativeActivity_finish: on the serial NativeActivity path, coalesced owner-validated guest request; host explicitly drains pause, queue/window release, stop and destroy after the caller returns. Other-thread finish is not yet supported."]}
def main():
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument("--write",action="store_true");args=ap.parse_args()
    data=make();text=json.dumps(data,indent=2,ensure_ascii=True)+"\n";path=HERE/"a4-jni-parity.json"
    if args.write:path.write_text(text)
    elif path.read_text()!=text:raise SystemExit("A4 slot inventory differs")
    print("baseline",data["cpp_declared_JNIEnv"],"rust",data["rust_JNIEnv_status_counts"],"confirmed guest fixture slots",data["individually_exercised_via_original_guest"],"activity callbacks",len(data["NativeActivity_callbacks"]))
if __name__=="__main__":main()
