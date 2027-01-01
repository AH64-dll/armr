#!/usr/bin/env python3
"""Actual D8 + NDK: one authoritative managed/JNI object field heap."""
import argparse
import hashlib
from pathlib import Path
import runpy
import shutil
import tempfile
import zipfile
import xml.etree.ElementTree as ET
from auto_mixed_library import (ROOT, checked, combined, invoke, summary_fields,
    guest_log_lines, library_env, installed_paths, tree_digest, prepare_mixed, import_installed)
from managed_primitive_jni_app import cold_refusal, force_refusal, verify_symbols
from managed_multi_native_app import JAVA_STUBS
from reachable_activity_app import declarations
from object_identity_app import scan, mutation
from static_fields_app import read_strings,read_types,read_fields

PACKAGE="dev.armr.sharedfields"
OWNER=PACKAGE.replace(".","/")
ACT="L"+OWNER+"/FieldActivity;"
NODE="L"+OWNER+"/Node;"
TOKEN="L"+OWNER+"/Token;"
LIBRARY="armr_sharedfields";SONAME="lib"+LIBRARY+".so"
PREFIX="Java_"+OWNER.replace("/","_")+"_Node_"

JAVA='''package dev.armr.sharedfields;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class FieldActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        System.loadLibrary("armr_sharedfields");
        Node a=new Node(17); Node b=new Node(31); Node c=new Node(47);
        Token token=new Token(59);
        a.next=b; b.next=a; a.alias=c; a.token=token; token.owner=b;
        a.count=10+@BIAS@; a.wide=0x8000000100000002L;
        a.enabled=true; a.small=(byte)-7; a.letter=(char)0x03a9; a.shorty=(short)-1234;
@EXTRA_SET@
        int first=a.probe(b,1);
        Node output=a.mutate(b,2);
        if (first==1000+@BIAS@ && output==c && output!=a && output!=b
            && a.next==c && a.alias==null && b.next==a && c.next==a && a.token==token
            && token.owner==c && token.score==800+@BIAS@
            && a.count==200+@BIAS@ && a.wide==0x1234567887654321L
            && !a.enabled && a.small==(byte)-12 && a.letter==(char)0x4e2d && a.shorty==(short)-2345
            && a.id==17 @EXTRA_CHECK@) {
            a.count=300+@BIAS@;
            int finalCheck=a.probe(a,3);
            if(finalCheck==2000+@BIAS@) Log.i("SHAREDFIELDS","@MARKER@");
        }
        finish();
    }
}
'''
NODE_JAVA='''package dev.armr.sharedfields;
public final class Node {
    @EXTRA@
    public int count;
    public long wide;
    public boolean enabled;
    public byte small;
    public char letter;
    public short shorty;
    public Node next;
    public Node alias;
    public Token token;
    public final int id;
    public static int staticCount;
    public Node(int value) { id=value; }
    public native int probe(Node other,int selector);
    public native Node mutate(Node other,int selector);
}
'''
TOKEN_JAVA='''package dev.armr.sharedfields;
public final class Token {
    public int score;
    public Node owner;
    public Token(int value) {score=value;}
}
'''
NATIVE='''#include <jni.h>
#ifndef BIAS
#define BIAS 1
#endif
static jfieldID rememberedCount = nullptr;
extern "C" JNIEXPORT jint JNICALL @PROBE@(JNIEnv* env,jobject self,jobject other,jint selector) {
    jclass cls=env->GetObjectClass(self);
    jfieldID count=env->GetFieldID(cls,"count","I");
    if(selector==3) {
        if(!rememberedCount || rememberedCount!=count || !env->IsSameObject(self,other)
            || env->GetIntField(self,rememberedCount)!=300+BIAS) return -1;
        return 2000+BIAS;
    }
    if(selector!=1 || rememberedCount) return -2;
    rememberedCount=count;
    jfieldID next=env->GetFieldID(cls,"next","Ldev/armr/sharedfields/Node;");
    jfieldID alias=env->GetFieldID(cls,"alias","Ldev/armr/sharedfields/Node;");
    jfieldID token=env->GetFieldID(cls,"token","Ldev/armr/sharedfields/Token;");
    jobject b=env->GetObjectField(self,next);
    jobject c=env->GetObjectField(self,alias);
    jobject t=env->GetObjectField(self,token);
    jclass tc=env->GetObjectClass(t);
    if(!env->IsSameObject(b,other) || env->IsSameObject(c,b) || env->IsSameObject(c,self)
       || !env->IsSameObject(env->GetObjectField(b,next),self)
       || !env->IsSameObject(env->GetObjectField(c,next),nullptr)
       || !env->IsSameObject(env->GetObjectField(t,env->GetFieldID(tc,"owner","Ldev/armr/sharedfields/Node;")),b)
       || env->GetIntField(t,env->GetFieldID(tc,"score","I"))!=59
       || env->GetIntField(self,count)!=10+BIAS
       || env->GetLongField(self,env->GetFieldID(cls,"wide","J"))!=static_cast<jlong>(0x8000000100000002ULL)
       || env->GetBooleanField(self,env->GetFieldID(cls,"enabled","Z"))!=JNI_TRUE
       || env->GetByteField(self,env->GetFieldID(cls,"small","B"))!=-7
       || env->GetCharField(self,env->GetFieldID(cls,"letter","C"))!=0x03a9
       || env->GetShortField(self,env->GetFieldID(cls,"shorty","S"))!=-1234
       || env->GetIntField(self,env->GetFieldID(cls,"id","I"))!=17) return -3;
    return 1000+BIAS;
}
#ifndef OMIT_MUTATE
extern "C" JNIEXPORT jobject JNICALL @MUTATE@(JNIEnv* env,jobject self,jobject other,jint selector) {
    (void)other;
    if(selector!=2) return nullptr;
    jclass cls=env->GetObjectClass(self);
    [[maybe_unused]] jfieldID count=env->GetFieldID(cls,"count","I");
    [[maybe_unused]] jfieldID next=env->GetFieldID(cls,"next","Ldev/armr/sharedfields/Node;");
    [[maybe_unused]] jfieldID alias=env->GetFieldID(cls,"alias","Ldev/armr/sharedfields/Node;");
    [[maybe_unused]] jobject c=env->GetObjectField(self,alias);
    [[maybe_unused]] jobject t=env->GetObjectField(self,env->GetFieldID(cls,"token","Ldev/armr/sharedfields/Token;"));
    [[maybe_unused]] jclass tc=env->GetObjectClass(t);
#if defined(WRONG_GET)
    (void)env->GetLongField(self,count); return nullptr;
#elif defined(WRONG_SET)
    env->SetObjectField(self,count,c); return nullptr;
#elif defined(WRONG_RECEIVER)
    (void)env->GetIntField(t,count); return nullptr;
#elif defined(WRONG_TARGET)
    env->SetObjectField(self,next,t); return nullptr;
#elif defined(FINAL_WRITE)
    env->SetIntField(self,env->GetFieldID(cls,"id","I"),99); return nullptr;
#elif defined(FORGED_FIELD)
    (void)env->GetIntField(self,reinterpret_cast<jfieldID>(0x12345678)); return nullptr;
#elif defined(WRONG_DESC)
    (void)env->GetFieldID(cls,"count","J"); return nullptr;
#elif defined(STATIC_FIELD)
    (void)env->GetFieldID(cls,"staticCount","I"); return nullptr;
#elif defined(WRONG_RETURN)
    return t;
#elif defined(NULL_RECEIVER)
    (void)env->GetIntField(nullptr,count); return nullptr;
#elif defined(WRONG_BOOL)
    env->SetBooleanField(self,env->GetFieldID(cls,"enabled","Z"),2);return nullptr;
#else
    env->SetIntField(self,count,200+BIAS);
    env->SetLongField(self,env->GetFieldID(cls,"wide","J"),static_cast<jlong>(0x1234567887654321ULL));
    env->SetBooleanField(self,env->GetFieldID(cls,"enabled","Z"),JNI_FALSE);
    env->SetByteField(self,env->GetFieldID(cls,"small","B"),static_cast<jbyte>(-12));
    env->SetCharField(self,env->GetFieldID(cls,"letter","C"),static_cast<jchar>(0x4e2d));
    env->SetShortField(self,env->GetFieldID(cls,"shorty","S"),static_cast<jshort>(-2345));
    env->SetObjectField(self,next,c); env->SetObjectField(self,alias,nullptr);
    env->SetObjectField(c,next,self);
    env->SetIntField(t,env->GetFieldID(tc,"score","I"),800+BIAS);
    env->SetObjectField(t,env->GetFieldID(tc,"owner","Ldev/armr/sharedfields/Node;"),c);
    return env->NewLocalRef(c);
#endif
}
#endif
'''.replace("@PROBE@",PREFIX+"probe").replace("@MUTATE@",PREFIX+"mutate")

def compile_dex(work,d8,v2=False,extra=""):
    work.mkdir()
    files=dict(JAVA_STUBS)
    files[OWNER+"/FieldActivity.java"]=JAVA.replace("@BIAS@","2" if v2 else "1").replace(
        "@EXTRA_SET@","a.added=777;" if v2 else "").replace("@EXTRA_CHECK@","&& a.added==777" if v2 else "").replace(
        "@MARKER@","updated authoritative shared fields" if v2 else "authoritative shared fields")
    files[OWNER+"/Node.java"]=NODE_JAVA.replace("@EXTRA@",("public int added;" if v2 else "")+extra)
    files[OWNER+"/Token.java"]=TOKEN_JAVA
    paths=[]
    for name,source in files.items():
        f=work/name;f.parent.mkdir(parents=True,exist_ok=True);f.write_text(source,encoding="utf-8");paths.append(f)
    classes=work/"class";classes.mkdir()
    javac=["javac"] if shutil.which("javac") else ["java","-m","jdk.compiler/com.sun.tools.javac.Main"]
    checked("javac shared fields",invoke([*javac,"-source","8","-target","8","-Xlint:-options","-g:none","-d",str(classes),*map(str,paths)]))
    dexdir=work/"dex";dexdir.mkdir()
    checked("D8 shared fields",invoke(["java","-cp",str(d8),"com.android.tools.r8.D8","--release","--min-api","21","--no-desugaring",
        "--output",str(dexdir),*map(str,sorted((classes/OWNER).glob("*.class")))]))
    dex=(dexdir/"classes.dex").read_bytes()
    defs,refs=declarations(dex)
    assert set(defs)=={ACT,NODE,TOKEN},defs
    assert all(defs[NODE][m][0]&0x100 and defs[NODE][m][1]==0 for m in ("probe","mutate"))
    ops=list(scan(dex,defs[ACT]["onCreate"][1]))
    fieldrefs=read_fields(dex,read_strings(dex),read_types(dex,read_strings(dex)))
    writes={fieldrefs[w[1]][2]:w[0]&255 for _,w in ops if 0x59<=w[0]&255<=0x5f and fieldrefs[w[1]][0]==NODE}
    expected={"I":0x59,"J":0x5a,"Z":0x5c,"B":0x5d,"C":0x5e,"S":0x5f,NODE:0x5b,TOKEN:0x5b}
    assert writes==expected,(writes,expected)
    native=[(at,w) for at,w in ops if 0x6e<=w[0]&255<=0x71 and refs[w[1]] in [(NODE,"probe"),(NODE,"mutate")]]
    assert len(native)==3 and all(w[0]&255==0x6e and w[0]>>12==3 for _,w in native),native
    ref_put=next((at,w) for at,w in ops if w[0]&255==0x5b and fieldrefs[w[1]][0]==NODE)
    print("Actual D8 3 classes, 3 exact native invoke-virtual, all 6 primitive and 2 exact reference put opcodes")
    return dex,ref_put

def manifest(v):
    ns="http://schemas.android.com/apk/res/android"
    root=ET.fromstring(f'<manifest xmlns:android="{ns}" package="{PACKAGE}" android:versionCode="{v}" android:versionName="{v}.0">'
       '<uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/><application android:hasCode="true">'
       '<activity android:name=".FieldActivity" android:exported="true"><intent-filter><action android:name="android.intent.action.MAIN"/>'
       '<category android:name="android.intent.category.LAUNCHER"/></intent-filter></activity></application></manifest>')
    return runpy.run_path(str(ROOT/"fixtures/migration/native-activity/build_unsigned_fixture.py"))["make_manifest"](root=root)

def compile_elf(tool,src,dst,defines=()):
    checked("NDK shared fields "+dst.name,invoke([str(tool),"--target=aarch64-linux-android24","-std=c++17","-O2","-Wall","-Wextra","-Werror",
        "-fno-exceptions","-fno-rtti","-nostdlib","-shared","-fPIC","-fno-stack-protector","-fno-unwind-tables","-fno-asynchronous-unwind-tables",
        "-Wl,--hash-style=sysv","-Wl,--no-undefined",f"-Wl,-soname,{SONAME}",*defines,str(src),"-o",str(dst)]))
    return dst

def apk(path,dex,elf,version=1):
    with zipfile.ZipFile(path,"x",compression=zipfile.ZIP_DEFLATED,allowZip64=False) as z:
        for n,data in [("AndroidManifest.xml",manifest(version)),("classes.dex",dex),("lib/arm64-v8a/"+SONAME,elf.read_bytes())]:
            i=zipfile.ZipInfo(n,(2000,1,1,0,0,0));i.create_system=3;i.external_attr=0o100644<<16;i.compress_type=zipfile.ZIP_DEFLATED;z.writestr(i,data)
    print(path.name,hashlib.sha256(path.read_bytes()).hexdigest());return path

def run(launcher,home,marker):
    result=checked("actual shared field JNI run",invoke([str(launcher),"run","app","--wait","--trusted-owned-mixed-apk"],env=library_env(home)))
    text=combined(result);fields,line=summary_fields(text)
    for k,v in {"package":PACKAGE,"logical":LIBRARY,"native_calls":"3","finished":"true","sessions_opened":"1","load_requests_ok":"1","guest_logs":"1","native_roots":"1"}.items():
        if fields.get(k)!=v:raise SystemExit(f"{k}: expected {v}, got {fields.get(k)}\n{text}")
    if fields.get("instance_jni_calls")!="65":raise SystemExit("Expected exact 65 real native JNI dispatches\n"+text)
    assert guest_log_lines(text)==[f'guest_log tag="SHAREDFIELDS" message="{marker}"'],text
    print(line,guest_log_lines(text));return int(fields["instance_jni_calls"])

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("armr",type=Path);p.add_argument("--d8-classpath",type=Path,required=True)
    p.add_argument("--baseline-armr",type=Path);args=p.parse_args()
    launcher=args.armr.resolve(strict=True);d8=args.d8_classpath.resolve(strict=True)
    tool=runpy.run_path(str(ROOT/"tests/game/build.py"))["compiler"]()
    with tempfile.TemporaryDirectory() as temp:
        work=Path(temp);dex,ref_put=compile_dex(work/"v1",d8)
        updated,_=compile_dex(work/"v2",d8,v2=True)
        platform_ref,_=compile_dex(work/"platform-ref",d8,extra="public Object platformReference;")
        static_ref,_=compile_dex(work/"static-ref",d8,extra="public static Object staticReference;")
        src=work/"shared.cpp";src.write_text(NATIVE,encoding="utf-8")
        elf=compile_elf(tool,src,work/"good.so");new_elf=compile_elf(tool,src,work/"changed.so",["-DBIAS=2"])
        missing_elf=compile_elf(tool,src,work/"missing.so",["-DOMIT_MUTATE"])
        verify_symbols(tool,elf,[PREFIX+"probe",PREFIX+"mutate"],"real NDK shared-field exports")
        good=apk(work/"good.apk",dex,elf);changed=apk(work/"changed.apk",updated,new_elf,2)
        assert dex!=updated and elf.read_bytes()!=new_elf.read_bytes()
        if args.baseline_armr:
            old=prepare_mixed(args.baseline_armr.resolve(strict=True),good,work/"old")
            assert old.returncode!=0 and not (work/"old").exists(),combined(old)
            print("Prior exact package refusal before staging:",combined(old).strip())
        bad_missing=apk(work/"missing.apk",dex,missing_elf)
        bad_platform=apk(work/"platform-ref.apk",platform_ref,elf)
        bad_static=apk(work/"static-ref.apk",static_ref,elf)
        with zipfile.ZipFile(good) as z:parts={n:z.read(n) for n in z.namelist()}
        at,w=ref_put;bad_opcode=mutation(parts,"classes.dex",at,[(w[0]&0xff00)|0x59],work/"wrong-field-opcode.apk")
        controls=[(bad_missing,"missing native export",("no exact instance JNI export",)),
                  (bad_opcode,"wrong DEX field opcode",("ordinary object field opcode does not match exact descriptor",)),
                  (bad_platform,"unadmitted platform ref",("active class has an abstract or native method",)),
                  (bad_static,"unadmitted static ref",("active class has an abstract or native method",))]
        for bad,label,reason in controls:cold_refusal(launcher,bad,work/("cold-"+bad.stem),label,reason)
        home=work/"library";prepared=checked("prepare shared-field owned app",prepare_mixed(launcher,good,home))
        paths=installed_paths(combined(prepared),home);assert (paths["payload"]/"base.apk").read_bytes()==good.read_bytes()
        first=run(launcher,home,"authoritative shared fields")
        sentinel=paths["save"]/"حفظ-🌊.bin";saved=b"shared field save\x00\xff";sentinel.write_bytes(saved)
        pb=tree_digest(paths["payload"]);sb=tree_digest(paths["save"])
        for bad,label,reason in controls:force_refusal(launcher,bad,home,paths,sentinel,saved,pb,sb,good.read_bytes(),label,reason)
        assert run(launcher,home,"authoritative shared fields")==first
        checked("install updated source+native",import_installed(launcher,changed,home,True))
        assert (paths["payload"]/"base.apk").read_bytes()==changed.read_bytes()
        assert sentinel.read_bytes()==saved and tree_digest(paths["save"])==sb
        second=run(launcher,home,"updated authoritative shared fields");assert second==first
        pb=tree_digest(paths["payload"])
        for bad,label,reason in controls:force_refusal(launcher,bad,home,paths,sentinel,saved,pb,sb,changed.read_bytes(),"v2 "+label,reason)
        for macro,reason in [
          ("WRONG_GET","JNI field opcode does not match exact descriptor"),
          ("WRONG_SET","JNI field opcode does not match exact descriptor"),
          ("WRONG_RECEIVER","wrong exact class or identity"),
          ("WRONG_TARGET","wrong exact class or identity"),
          ("FINAL_WRITE","final ordinary object field write outside"),
          ("FORGED_FIELD","invalid or foreign JNI field ID"),
          ("WRONG_DESC","JNI exact instance field declaration not found"),
          ("STATIC_FIELD","JNI exact instance field declaration not found"),
          ("WRONG_RETURN","JNI instance return is not exact declared object class"),
          ("NULL_RECEIVER","JNI instance field receiver is null"),
          ("WRONG_BOOL","incompatible ordinary object field value"),
        ]:
            broken=apk(work/(macro+".apk"),dex,compile_elf(tool,src,work/(macro+".so"),["-D"+macro]))
            isolated=work/("bad-"+macro);prepared=checked("prepare isolated dynamic field control",prepare_mixed(launcher,broken,isolated))
            path=installed_paths(combined(prepared),isolated);assert (path["payload"]/"base.apk").read_bytes()==broken.read_bytes()
            sv=path["save"]/"حفظ-🌊.bin";sv.write_bytes(saved);pd=tree_digest(path["payload"]);sd=tree_digest(path["save"])
            run_bad=invoke([str(launcher),"run","app","--wait","--trusted-owned-mixed-apk"],env=library_env(isolated));txt=combined(run_bad)
            if run_bad.returncode==0 or reason not in txt or "authoritative shared fields" in txt:
                raise SystemExit(f"{macro}: expected actual JNI field failure {reason!r}\n{txt}")
            assert pd==tree_digest(path["payload"]) and sd==tree_digest(path["save"]) and sv.read_bytes()==saved
            print(macro,"actual JNI refusal; installed payload/save unchanged")
        assert run(launcher,home,"updated authoritative shared fields")==second
        print(f"ARMR_SHARED_FIELDS_PASS 4 real launches, 3 native calls and {first} actual JNI dispatches each; typed I/J/Z/B/C/S + same/cross-class refs/cycles/null/field-derived return; 4 cold + 8 forced refusal, 11 isolated dynamic failures; v2 preserves Unicode save")
if __name__=="__main__":main()
