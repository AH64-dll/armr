#!/usr/bin/env python3
"""Actual D8: app ID != Java class package; scoped Class and Activity references."""
import argparse
import hashlib
import os
from pathlib import Path
import runpy
import shutil
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile

from managed_range_app import ROOT, checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from object_identity_app import scan, mutation
from reachable_activity_app import declarations
from static_fields_app import read_strings, read_types, read_fields

APP = "dev.armr.classidentity"
OWNER = "sample/armr/launcher"
CLASS = f"L{OWNER}/EntryActivity;"
BASE = "Lsample/armr/base/BaseActivity;"
MARKER = "Lsample/armr/literal/Marker;"
ALT = "Lsample/armr/literal/Alternate;"
NODE = f"L{OWNER}/Node;"
URI = "http://schemas.android.com/apk/res/android"
A = "{" + URI + "}"
DIRECT = '''package sample.armr.launcher;
import android.app.Activity; import android.os.Bundle; import android.util.Log;
import sample.armr.literal.Marker; import sample.armr.literal.Alternate;
public final class EntryActivity extends Activity {
    private Node retained;
    private Class<?> type;
    private String text;
    private Runnable notPresent;
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (retained != null || type != null || text != null || notPresent != null) { finish(); return; }
        Node a=new Node(@N@), b=new Node(31);
        retained=a; type=Marker.class; text="@MESSAGE@";
        if (retained==a && retained!=b && retained.value==@N@ && type==Marker.class && type!=Alternate.class) {
            Log.i("ACTIVITY_REFERENCE",text);
            Log.i("APPLICATION_ID",getPackageName());
        }
        retained=null; type=null; text=null;
        if (retained==null && type==null && text==null) Log.i("ACTIVITY_REFERENCE","cleared");
        finish();
    }
    @Override protected void onDestroy() {super.onDestroy(); Log.i("ACTIVITY_REFERENCE","destroy");}
}
'''
INHERITED = '''package sample.armr.launcher;
import android.os.Bundle; import android.util.Log; import sample.armr.base.BaseActivity;
import sample.armr.literal.Marker; import sample.armr.literal.Alternate;
public final class EntryActivity extends BaseActivity {
    private Class<?> type;
    public EntryActivity() { super(); }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (type!=null || inheritedType!=null) {finish();return;}
        seed();
        type=Marker.class;
        if (type==inheritedType && type!=Alternate.class) {
            Log.i("ACTIVITY_REFERENCE","@MESSAGE@");
            Log.i("APPLICATION_ID",getPackageName());
        }
        type=null; inheritedType=null;
        if (type==null && inheritedType==null) Log.i("ACTIVITY_REFERENCE","cleared");
        finish();
    }
    @Override protected void onDestroy() {super.onDestroy(); Log.i("ACTIVITY_REFERENCE","destroy");}
}
'''
BASE_JAVA = '''package sample.armr.base;
import android.app.Activity; import sample.armr.literal.Marker;
public class BaseActivity extends Activity {
    protected Class<?> inheritedType;
    public BaseActivity() {super();}
    protected void seed() { inheritedType=Marker.class; }
}
'''

def make_manifest(version=1, owner="sample.armr.launcher.EntryActivity",
                  mode="normal", package=APP):
    root=ET.fromstring(f'<manifest xmlns:android="{URI}" package="{package}" android:versionCode="{version}">'
        '<uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/>'
        f'<application android:hasCode="true"><activity android:name="{owner}" android:exported="true">'
        '<intent-filter><action android:name="android.intent.action.MAIN"/>'
        '<category android:name="android.intent.category.LAUNCHER"/></intent-filter>'
        '</activity></application></manifest>')
    app=root.find("application"); act=app.find("activity"); intent=act.find("intent-filter")
    if mode=="no-filter":act.remove(intent)
    if mode=="split-filter":
        category=intent.find("category")
        intent.remove(category); ET.SubElement(act,"intent-filter").append(category)
    if mode=="permission":act.set(A+"permission","sample.armr.BLOCKED")
    if mode=="disabled":act.set(A+"enabled","false")
    if mode=="unexported":act.set(A+"exported","false")
    if mode=="single-task":act.set(A+"launchMode","2")
    if mode=="extra-filter":
        f=ET.SubElement(act,"intent-filter")
        ET.SubElement(f,"action",{A+"name":"android.intent.action.VIEW"})
        ET.SubElement(f,"category",{A+"name":"android.intent.category.DEFAULT"})
    if mode=="other-exported":ET.SubElement(app,"activity",{A+"name":"sample.armr.launcher.Other",A+"exported":"true"})
    maker=runpy.run_path(str(ROOT/"fixtures/migration/native-activity/build_unsigned_fixture.py"))["make_manifest"]
    return maker(root=root, extra_integer_ids={"launchMode":0x0101001d} if mode=="single-task" else None)

def compile_dex(work, d8, inherited=False, updated=False, unresolved=False, missing_parent=False):
    work.mkdir()
    files=dict(JAVA_STUBS)
    files["android/app/Activity.java"] = ('package android.app; public class Activity {public Activity(){}'
        'protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){} '
        'public String getPackageName(){return null;}}')
    src=(INHERITED if inherited else DIRECT).replace("@N@","19" if updated else "7").replace(
        "@MESSAGE@", "updated exact Activity references" if updated else "exact Activity references")
    if unresolved:src=src.replace("Marker.class","Missing.class").replace("import sample.armr.literal.Marker;","import sample.armr.literal.Marker; import sample.armr.literal.Missing;")
    files[f"{OWNER}/EntryActivity.java"]=src
    if inherited:files["sample/armr/base/BaseActivity.java"]=BASE_JAVA
    else:files[f"{OWNER}/Node.java"]="package sample.armr.launcher; final class Node { final int value; Node(int n){value=n;} }"
    files["sample/armr/literal/Marker.java"]=('package sample.armr.literal; public final class Marker {'
        'static { android.util.Log.i("UNEXPECTED_COLD","class literal must not initialize"); }}')
    files["sample/armr/literal/Alternate.java"]="package sample.armr.literal; public final class Alternate {}"
    if unresolved:files["sample/armr/literal/Missing.java"]="package sample.armr.literal; public final class Missing {}"
    if missing_parent:
        files["sample/armr/literal/Marker.java"]=files["sample/armr/literal/Marker.java"].replace("class Marker {","class Marker extends MissingParent {")
        files["sample/armr/literal/MissingParent.java"]="package sample.armr.literal; public class MissingParent {}"

    paths=[]
    for name,text in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(text,encoding="utf-8");paths.append(p)
    classes=work/"classes";classes.mkdir()
    javac=["javac"] if shutil.which("javac") else ["java","-m","jdk.compiler/com.sun.tools.javac.Main"]
    checked("javac Class/Activity fields",invoke([*javac,"-source","8","-target","8","-Xlint:-options","-g:none","-d",str(classes),*map(str,paths)]))
    groups=[[classes/OWNER/"EntryActivity.class"]]
    groups.append([classes/"sample/armr/base/BaseActivity.class"] if inherited else [classes/OWNER/"Node.class"])
    groups.append([classes/"sample/armr/literal/Marker.class",classes/"sample/armr/literal/Alternate.class"])
    parts={}
    for i,group in enumerate(groups,1):
        out=work/f"dex{i}";out.mkdir()
        checked("D8 separate source members",invoke(["java","-cp",str(d8),"com.android.tools.r8.D8","--release","--min-api","21","--no-desugaring","--output",str(out),*map(str,group)]))
        parts[f"classes{'' if i==1 else i}.dex"]=(out/"classes.dex").read_bytes()
    return parts

def write_apk(path, parts, manifest):
    with zipfile.ZipFile(path,"x",compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("AndroidManifest.xml",manifest)
        for n,d in parts.items():z.writestr(n,d)
    return path

def prove(parts, inherited):
    root=parts["classes.dex"];defs,_=declarations(root)
    strings=read_strings(root);types=read_types(root,strings)
    fields=read_fields(root,strings,types)
    ops=list(scan(root,defs[CLASS]["onCreate"][1]))
    literals=[(off,words,types[words[1]]) for off,words in ops if words[0]&255==0x1c]
    if {MARKER,ALT} - {x[2] for x in literals}:raise SystemExit("D8 failed to emit actual class literals: "+repr(literals))
    used=[(words[0]&255,fields[words[1]]) for off,words in ops if words[0]&255 in (0x54,0x5b)]
    if not all(any(op==wanted for op,_ in used) for wanted in (0x54,0x5b)):
        raise SystemExit("D8 failed to emit actual Activity object get/put")
    if inherited:
        base=parts["classes2.dex"];bdefs,_=declarations(base)
        bt=read_types(base,read_strings(base))
        bl=[(off,words,bt[words[1]]) for off,words in scan(base,bdefs[BASE]["seed"][1]) if words[0]&255==0x1c]
        if len(bl)!=1 or bl[0][2]!=MARKER:raise SystemExit("Actual base class literal missing")
        print(f"Actual same Class descriptor in DEX-local indices root={next(w[1] for _,w,t in literals if t==MARKER)} base={bl[0][1][1]}; both actual instructions")
    cold,_=declarations(parts["classes3.dex"])
    if MARKER not in cold or cold[MARKER]["<clinit>"][1]==0:
        raise SystemExit("Dormant class initializer absent")
    print("Actual D8 const-class operands",[(off,t) for off,_,t in literals],"and exact Activity reference field opcodes",used)
    return literals[0]

def run_app(launcher, lib, updated=False):
    env={**os.environ,"ARMR_HOME":str(lib)}
    output=combined(checked("actual foreign class Activity",invoke([launcher,"run","app","--wait","--trusted-owned-apk"],env)))
    marker='android_log_info tag="ACTIVITY_REFERENCE" message="'+("updated exact Activity references" if updated else "exact Activity references")+'"'
    required=[marker,'android_log_info tag="APPLICATION_ID" message="'+APP+'"',
              'android_log_info tag="ACTIVITY_REFERENCE" message="cleared"',
              'android_log_info tag="ACTIVITY_REFERENCE" message="destroy"']
    if any(output.splitlines().count(m)!=1 for m in required) or "UNEXPECTED_COLD" in output or "phase=destroyed_after_finish" not in output:
        raise SystemExit("Actual Class/reference or application ID mismatch:\n"+output)
    print(marker+"; exact application ID "+APP+", cold initializer did not run, cleared refs and destroyed")

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("armr",type=Path);p.add_argument("--d8-classpath",required=True,type=Path)
    p.add_argument("--legacy-armr",type=Path)
    args=p.parse_args();launcher=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as temp:
        work=Path(temp)
        pairs=[]
        for inherited in (False,True):
            name="family" if inherited else "direct"
            parts=compile_dex(work/(name+"-code"),d8,inherited)
            upd=compile_dex(work/(name+"-update-code"),d8,inherited,True)
            first=prove(parts,inherited);prove(upd,inherited)
            apk=write_apk(work/(name+".apk"),parts,make_manifest())
            v2=write_apk(work/(name+"-v2.apk"),upd,make_manifest(2))
            if args.legacy_armr:
                old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),"inspect-routes",str(apk)]))
                if "managed_pilot=not_admitted" not in old or "supplied application package" not in old:
                    raise SystemExit("Expected prior exact manifest refusal:\n"+old)
            lib=work/(name+"-library")
            checked("prepare exact foreign class from same APK",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(apk),str(lib)]))
            run_app(launcher,lib)
            save=lib/"saves"/"هوية-🐟.bin";save.write_bytes(b"ClassIdentity\0\xff")
            payload=lib/"payload"/"base.apk";before=payload.read_bytes();saved=save.read_bytes()
            env={**os.environ,"ARMR_HOME":str(lib)}
            if not inherited:
                bad=[]
                for mode,reason in (("no-filter","exact explicit"),("split-filter","exact explicit"),
                                    ("permission","exact explicit"),("unexported","exact explicit"),
                                    ("single-task","exact explicit"),("extra-filter","exact explicit"),
                                    ("disabled","component and provider"),("other-exported","component and provider")):
                    bad.append((write_apk(work/(mode+".apk"),parts,make_manifest(mode=mode)),reason))
                bad.append((write_apk(work/"missing-owner.apk",parts,make_manifest(owner="sample.armr.launcher.Absent")),"not declared by dex"))
                bad.append((write_apk(work/"wrong-package.apk",parts,make_manifest(package="dev.armr.other")),"package"))
                bad.append((write_apk(work/"reserved-root.apk",parts,make_manifest(owner="android.app.Activity")),"literal managed activity"))
                unresolved=compile_dex(work/"unresolved-code",d8,False,False,True)
                bad.append((write_apk(work/"unresolved-class.apk",unresolved,make_manifest()),"const-class has no exact"))
                broken_parent=compile_dex(work/"missing-parent-code",d8,False,False,False,True)
                bad.append((write_apk(work/"missing-parent.apk",broken_parent,make_manifest()),"const-class has no exact"))

                off,words,_=first
                bad.append((mutation({"AndroidManifest.xml":make_manifest(),**parts},"classes.dex",off,(words[0],0xffff),work/"bad-index.apk"),"dex type operand outside declaring file"))
                bad.append((mutation({"AndroidManifest.xml":make_manifest(),**parts},"classes.dex",off,((words[0]&255)|0xff00,words[1]),work/"bad-register.apk"),"invalid const-class register"))
                for b,reason in bad:
                    target=work/("refused-"+b.stem)
                    cold=invoke([launcher,"prepare-managed","--trusted-owned-apk",str(b),str(target)])
                    # Android's package ID is an independent install identity;
                    # cold may legitimately admit that APK, forced replacement must not.
                    if b.stem!="wrong-package" and (cold.returncode==0 or target.exists() or reason not in combined(cold).lower()):
                        raise SystemExit(f"Unexpected cold admission {b.name}:\n"+combined(cold))
                    forced=invoke([launcher,"import","app",str(b),"--force"],env)
                    if forced.returncode==0 or reason not in combined(forced).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:
                        raise SystemExit(f"Unexpected forced admission {b.name}:\n"+combined(forced))
                    print(b.name,"refused as expected; exact installed archive and Unicode save unchanged")
                # Exact two reference kinds both use iput-object; structural
                # validation may admit them, but actual value assignment must
                # fail closed without corrupting the original model or saves.
                root=parts["classes.dex"];defs,_=declarations(root)
                strings=read_strings(root);fields=read_fields(root,strings,read_types(root,strings))
                ops=list(scan(root,defs[CLASS]["onCreate"][1]))
                for source_name,target_name in (("retained","type"),("type","retained")):
                    src=next((off,w) for off,w in ops if w[0]&255==0x5b and fields[w[1]][1]==source_name)
                    target_id=next(i for i,f in enumerate(fields) if f[0]==CLASS and f[1]==target_name)
                    badapk=mutation({"AndroidManifest.xml":make_manifest(),**parts},"classes.dex",src[0],(src[1][0],target_id),work/(source_name+"-as-"+target_name+".apk"))
                    faultlib=work/(source_name+"-fault")
                    checked("prepare isolated valid reference-form mutation",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(badapk),str(faultlib)]))
                    faultsave=faultlib/"saves"/"هوية-🐟.bin";faultsave.write_bytes(saved)
                    before_fault=(faultlib/"payload"/"base.apk").read_bytes()
                    fault=invoke([launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(faultlib)})
                    out=combined(fault)
                    if fault.returncode==0 or "incompatible exact Activity reference field value".lower() not in out.lower() or "exact Activity references" in out or (faultlib/"payload"/"base.apk").read_bytes()!=before_fault or faultsave.read_bytes()!=saved:
                        raise SystemExit("Typed reference mismatch did not fail closed:\n"+out)
                    print(source_name+"-as-"+target_name,"actual wrong reference identity refused, isolated payload/save unchanged")
            checked("exact v2 replacement",invoke([launcher,"import","app",str(v2),"--force"],env))
            if payload.read_bytes()!=v2.read_bytes() or save.read_bytes()!=saved:raise SystemExit("v2 or Unicode save changed")
            run_app(launcher,lib,True);run_app(launcher,lib,True)
            print(name,"v2 SHA256",hashlib.sha256(v2.read_bytes()).hexdigest())
        print("ARMR_ACTIVITY_CLASS_IDENTITY_PASS exact foreign Activity and application ID, actual Class identity, reference slots and cold initializer isolation on 6 launches; v2 exact update/save, cold/forced controls")

if __name__=="__main__":main()
