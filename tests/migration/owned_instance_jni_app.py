#!/usr/bin/env python3
"""Real D8 + NDK owned instance JNI: typed identity, local frame, exact updates."""
import argparse
import hashlib
from pathlib import Path
import runpy
import tempfile
import zipfile
import xml.etree.ElementTree as ET
import shutil

from auto_mixed_library import (ROOT, checked, combined, invoke, summary_fields,
                                guest_log_lines, library_env, installed_paths,
                                tree_digest, prepare_mixed, import_installed)
from managed_primitive_jni_app import cold_refusal, force_refusal, verify_symbols
from managed_multi_native_app import JAVA_STUBS
from reachable_activity_app import declarations
from object_identity_app import scan, mutation

PACKAGE = "dev.armr.identityjni"
OWNER = PACKAGE.replace(".", "/")
ACTIVITY = "L" + OWNER + "/IdentityActivity;"
PARCEL = "L" + OWNER + "/Parcel;"
LIBRARY = "armr_identity"
SONAME = "lib" + LIBRARY + ".so"
PREFIX = "Java_" + OWNER.replace("/", "_") + "_Parcel_"
CALLS = 7

JAVA = '''package dev.armr.identityjni;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class IdentityActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        System.loadLibrary("armr_identity");
        Parcel a = new Parcel(17);
        Parcel b = new Parcel(31);
        int check1 = a.audit(a, 10);
        int check2 = a.audit(b, 20);
        Parcel alias = a.pick(a, 1);
        Parcel other = a.pick(b, 2);
        Parcel nil = a.pick(null, 3);
        Parcel same = b.pick(a, 1);
        int check3 = other.audit(a, 30);
        if (check1 == @BIAS@+11 && check2 == @BIAS@+20 && check3 == @BIAS@+30
            && alias == a && other == b && nil == null && same == b
            && a != b && alias.value == 17 && other.value == 31) {
            Log.i("IDENTITYJNI", "@MARKER@");
        }
        finish();
    }
}
'''
PARCEL_JAVA = '''package dev.armr.identityjni;
public final class Parcel {
    public final int value;
    public Parcel(int value) { this.value = value; }
    public native int audit(Parcel arg, int selector);
    public native Parcel pick(Parcel arg, int selector);
}
'''
NATIVE = '''#include <jni.h>
#ifndef BIAS
#define BIAS 900
#endif
extern "C" JNIEXPORT jint JNICALL @AUDIT@(JNIEnv* env, jobject self, jobject arg, jint selector) {
    jclass cls = env->GetObjectClass(self);
    if (!cls || !env->IsInstanceOf(self, cls) || !env->IsInstanceOf(arg, cls))
        return -1;
    jboolean same = env->IsSameObject(self, arg);
    env->DeleteLocalRef(cls);
    return BIAS + selector + (same ? 1 : 0);
}
#ifndef OMIT_PICK
extern "C" JNIEXPORT jobject JNICALL @PICK@(JNIEnv* env, jobject self, jobject arg, jint selector) {
    if (selector < 1 || selector > 3) return nullptr;
    if (!env->IsSameObject(self, self)) return nullptr;
    if (selector == 3) {
        if (!env->IsSameObject(arg, nullptr)) return self;
        return nullptr;
    }
    [[maybe_unused]] jobject chosen = selector == 1 ? self : arg;
#ifdef RETURN_CLASS
    return env->GetObjectClass(chosen);
#elif defined(RETURN_RAW)
    return reinterpret_cast<jobject>(0x12345678);
#elif defined(RETURN_GLOBAL)
    return env->NewGlobalRef(chosen);
#elif defined(RETURN_STALE)
    static jobject saved = nullptr;
    if (saved) return saved;
    saved = env->NewLocalRef(chosen);
    return saved;
#elif defined(RETURN_DELETED)
    jobject doomed = env->NewLocalRef(chosen);
    env->DeleteLocalRef(doomed);
    return doomed;
#elif defined(POP_FLOOR)
    return env->PopLocalFrame(chosen);
#elif defined(GET_FIELD)
    jclass cls = env->GetObjectClass(chosen);
    jfieldID field = env->GetFieldID(cls, "missingValue", "I");
    return field ? chosen : nullptr;
#else
    if (env->PushLocalFrame(4) != 0) return nullptr;
    jobject alias = env->NewLocalRef(chosen);
    if (!alias || !env->IsSameObject(alias, chosen)) {
        env->PopLocalFrame(nullptr);
        return nullptr;
    }
    // Explicit nested-frame promotion yields a fresh local in native floor.
    return env->PopLocalFrame(alias);
#endif
}
#endif
'''.replace("@AUDIT@", PREFIX+"audit").replace("@PICK@", PREFIX+"pick")

def compile_dex(work, d8, updated, wrong_signature=False, missing_load=False):
    work.mkdir()
    files = dict(JAVA_STUBS)
    files[OWNER+"/IdentityActivity.java"] = JAVA.replace("@BIAS@", "1900" if updated else "900").replace(
        "@MARKER@", "updated typed JNI aliases" if updated else "typed JNI aliases")
    if missing_load:
        files[OWNER+"/IdentityActivity.java"] = files[OWNER+"/IdentityActivity.java"].replace(
            '        System.loadLibrary("armr_identity");\n', '')
    files[OWNER+"/Parcel.java"] = (PARCEL_JAVA.replace("pick(Parcel arg", "pick(Object arg")
                                  if wrong_signature else PARCEL_JAVA)
    paths=[]
    for name,source in files.items():
        path=work/name
        path.parent.mkdir(parents=True,exist_ok=True)
        path.write_text(source, encoding="utf-8")
        paths.append(path)
    classes=work/"class";classes.mkdir()
    javac=["javac"] if shutil.which("javac") else ["java","-m","jdk.compiler/com.sun.tools.javac.Main"]
    checked("compile owned instance Java",invoke([*javac,"-source","8","-target","8","-Xlint:-options","-g:none","-d",str(classes),*map(str,paths)]))
    dexdir=work/"dex";dexdir.mkdir()
    checked("D8 owned instance Java",invoke(["java","-cp",str(d8),"com.android.tools.r8.D8","--release","--min-api","21","--no-desugaring",
                                            "--output",str(dexdir),*map(str,sorted((classes/OWNER).glob("*.class")))]))
    dex=(dexdir/"classes.dex").read_bytes()
    definitions, refs=declarations(dex)
    assert list(sorted(definitions)) == list(sorted([ACTIVITY,PARCEL])), definitions
    assert all(definitions[PARCEL][m][0]&0x100 and definitions[PARCEL][m][1]==0
               for m in ("audit","pick")),definitions[PARCEL]
    actual=list(scan(dex,definitions[ACTIVITY]["onCreate"][1]))
    natives=[(at,w) for at,w in actual if 0x6e<=w[0]&255<=0x71 and refs[w[1]] in [(PARCEL,"audit"),(PARCEL,"pick")]]
    if len(natives)!=CALLS or any(w[0]&255!=0x6e or w[0]>>12!=3 for _,w in natives):
        raise SystemExit(f"Unexpected actual D8 typed native invoke layouts: {natives}")
    print(f"Actual D8: two classes, exact native no-body declarations, {len(natives)} invoke-virtual receiver/ref/int calls")
    return dex,natives[0]

def make_manifest(version):
    ns="http://schemas.android.com/apk/res/android"
    root=ET.fromstring(f'<manifest xmlns:android="{ns}" package="{PACKAGE}" android:versionCode="{version}" android:versionName="{version}.0">'
        '<uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/>'
        '<application android:hasCode="true"><activity android:name=".IdentityActivity" android:exported="true">'
        '<intent-filter><action android:name="android.intent.action.MAIN"/><category android:name="android.intent.category.LAUNCHER"/>'
        '</intent-filter></activity></application></manifest>')
    return runpy.run_path(str(ROOT/"fixtures/migration/native-activity/build_unsigned_fixture.py"))["make_manifest"](root=root)

def compile_elf(tool, source, path, defines=()):
    checked("NDK ARM64 "+path.name,invoke([str(tool),"--target=aarch64-linux-android24","-std=c++17","-O2","-Wall","-Wextra","-Werror",
            "-fno-exceptions","-fno-rtti","-nostdlib","-shared","-fPIC","-fno-stack-protector","-fno-unwind-tables","-fno-asynchronous-unwind-tables",
            "-Wl,--hash-style=sysv","-Wl,--no-undefined",f"-Wl,-soname,{SONAME}",*defines,str(source),"-o",str(path)]))
    return path

def apk(path,dex,elf,version=1):
    with zipfile.ZipFile(path,"x",compression=zipfile.ZIP_DEFLATED,allowZip64=False) as z:
        for name,payload in [("AndroidManifest.xml",make_manifest(version)),("classes.dex",dex),("lib/arm64-v8a/"+SONAME,elf.read_bytes())]:
            info=zipfile.ZipInfo(name,(2000,1,1,0,0,0));info.create_system=3;info.external_attr=0o100644<<16
            info.compress_type=zipfile.ZIP_DEFLATED;z.writestr(info,payload)
    print(path.name,hashlib.sha256(path.read_bytes()).hexdigest())
    return path

def run(launcher,home,marker):
    result=checked("actual owned instance JNI run",invoke([str(launcher),"run","app","--wait","--trusted-owned-mixed-apk"], env=library_env(home)))
    text=combined(result); fields,line=summary_fields(text)
    expected={"package":PACKAGE,"logical":LIBRARY,"native_calls":str(CALLS),"finished":"true",
              "sessions_opened":"1","load_requests_ok":"1","guest_logs":"1","native_roots":"1","instance_jni_calls":"32"}
    for k,v in expected.items():
        if fields.get(k)!=v:raise SystemExit(f"{k}: expected {v}, got {fields.get(k)}\n{text}")
    assert guest_log_lines(text)==[f'guest_log tag="IDENTITYJNI" message="{marker}"'],text
    print(line,guest_log_lines(text))

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("armr",type=Path)
    p.add_argument("--d8-classpath",required=True,type=Path)
    p.add_argument("--baseline-armr",type=Path,help="Optional older exact package for actual pre-change refusal")
    p.add_argument("--dex-only",action="store_true",help="Only prove generated D8 layout, no native claim")
    args=p.parse_args()
    launcher=args.armr.resolve(strict=True);d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as temp:
        work=Path(temp);dex,first=compile_dex(work/"original",d8,False)
        updated,_=compile_dex(work/"updated",d8,True)
        wrong_signature,_=compile_dex(work/"wrong-signature",d8,False,wrong_signature=True)
        missing_load,_=compile_dex(work/"missing-load",d8,False,missing_load=True)
        assert len({dex,updated,wrong_signature,missing_load}) == 4
        if args.dex_only:return
        tool=runpy.run_path(str(ROOT/"tests/game/build.py"))["compiler"]()
        source=work/"instance.cpp";source.write_text(NATIVE,encoding="utf-8")
        good_elf=compile_elf(tool,source,work/"good.so")
        new_elf=compile_elf(tool,source,work/"changed.so",["-DBIAS=1900"])
        missing_elf=compile_elf(tool,source,work/"missing.so",["-DOMIT_PICK"])
        sibling=PREFIX.replace("_Parcel_", "_Sibling_")+"pick"
        wrong_owner_elf=compile_elf(tool,source,work/"wrong-owner.so",
                                   ["-D"+PREFIX+"pick="+sibling])
        verify_symbols(tool,wrong_owner_elf,[PREFIX+"audit",sibling],"NDK wrong-owner exact export")
        verify_symbols(tool,good_elf,[PREFIX+"audit",PREFIX+"pick"],"NDK original exact instance exports")
        verify_symbols(tool,new_elf,[PREFIX+"audit",PREFIX+"pick"],"NDK updated exact instance exports")
        good=apk(work/"good.apk",dex,good_elf)
        if args.baseline_armr:
            baseline=prepare_mixed(args.baseline_armr.resolve(strict=True),good,work/"old-baseline")
            if baseline.returncode==0 or (work/"old-baseline").exists():
                raise SystemExit("baseline did not refuse the new native instance route before staging")
            print("Exact prior package non-executing refusal:",combined(baseline).strip())
        changed=apk(work/"changed.apk",updated,new_elf,2)
        missing=apk(work/"missing.apk",dex,missing_elf)
        wrong_sig=apk(work/"wrong-signature.apk",wrong_signature,good_elf)
        wrong_owner=apk(work/"wrong-owner.apk",dex,wrong_owner_elf)
        no_load=apk(work/"missing-load.apk",missing_load,good_elf)
        with zipfile.ZipFile(good) as z:parts={name:z.read(name) for name in z.namelist()}
        at,words=first
        bad_opcode=mutation(parts,"classes.dex",at,[(words[0]&0xff00)|0x71],work/"wrong-opcode.apk")
        # Cold and forced layout refusal are transactional. Dynamic failures
        # cannot be proven at admission; use disposable separate libraries only.
        controls=[(missing,"missing export",("no exact instance JNI export",)),
                  (bad_opcode,"wrong native opcode",("native instance invocation requires exact",)),
                  (wrong_sig,"wrong native reference declaration",("active class has an abstract or native method",)),
                  (wrong_owner,"wrong native owner export",("no exact instance JNI export",))]
        for bad,label,reason in controls:cold_refusal(launcher,bad,work/("cold-"+bad.stem),label,reason)
        home=work/"library"
        prepared=checked("prepare owned JNI Activity",prepare_mixed(launcher,good,home))
        paths=installed_paths(combined(prepared),home)
        assert (paths["payload"]/"base.apk").read_bytes()==good.read_bytes()
        run(launcher,home,"typed JNI aliases")
        sentinel=paths["save"]/"حفظ-🌊.bin";saved=b"identity save\x00\xff";sentinel.write_bytes(saved)
        payload_before=tree_digest(paths["payload"]);save_before=tree_digest(paths["save"]);base_before=good.read_bytes()
        for bad,label,reason in controls:
            force_refusal(launcher,bad,home,paths,sentinel,saved,payload_before,save_before,base_before,label,reason)
        run(launcher,home,"typed JNI aliases")
        checked("install exact v2 update",import_installed(launcher,changed,home,True))
        assert (paths["payload"]/"base.apk").read_bytes()==changed.read_bytes()
        assert sentinel.read_bytes()==saved and tree_digest(paths["save"])==save_before
        run(launcher,home,"updated typed JNI aliases");run(launcher,home,"updated typed JNI aliases")
        updated_payload=tree_digest(paths["payload"])
        for bad,label,reason in controls:
            force_refusal(launcher,bad,home,paths,sentinel,saved,updated_payload,save_before,changed.read_bytes(),
                          "v2 "+label,reason)
        def refuse_runtime(bad, reason):
            macro=bad.stem
            h=work/("dynamic-"+macro)
            prepared=checked("prepare isolated dynamic control",prepare_mixed(launcher,bad,h))
            pths=installed_paths(combined(prepared),h)
            assert (pths["payload"]/"base.apk").read_bytes()==bad.read_bytes()
            sent=pths["save"]/"حفظ-🌊.bin";sent.write_bytes(saved)
            pb=tree_digest(pths["payload"]);sb=tree_digest(pths["save"])
            result=invoke([str(launcher),"run","app","--wait","--trusted-owned-mixed-apk"],env=library_env(h))
            text=combined(result)
            if result.returncode==0 or reason not in text or "typed JNI aliases" in text:
                raise SystemExit(f"{macro}: expected concrete runtime rejection {reason!r}\n{text}")
            assert pb==tree_digest(pths["payload"]) and sb==tree_digest(pths["save"]) and sent.read_bytes()==saved
            print(macro,"rejected actual bad guest JNI return/operation; isolated payload/save unchanged")
        refuse_runtime(no_load,"instance JNI call before declared library loaded")
        for macro,reason in [
            ("RETURN_CLASS","JNI instance return is not an exact input identity"),
            ("RETURN_RAW","invalid or non-current JNI instance return reference"),
            ("RETURN_GLOBAL","unsupported JNI slot in owned instance scope"),
            ("RETURN_STALE","invalid or non-current JNI instance return reference"),
            ("RETURN_DELETED","invalid or non-current JNI instance return reference"),
            ("POP_FLOOR","JNI contract or unsupported slot"),
            ("GET_FIELD","JNI exact instance field declaration not found"),
        ]:
            elf=compile_elf(tool,source,work/(macro+".so"),["-D"+macro])
            bad=apk(work/(macro+".apk"),dex,elf)
            refuse_runtime(bad,reason)
        run(launcher,home,"updated typed JNI aliases")
        print("ARMR_INSTANCE_JNI_PASS exact D8+NDK 5 launches, each 7 native calls and 32 JNI dispatches; 4 cold + 8 forced structural refusals; 8 isolated dynamic JNI refusals; input aliases and null; v2 preserved Unicode save")

if __name__=="__main__":main()
