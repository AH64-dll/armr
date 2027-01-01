#!/usr/bin/env python3
"""Actual D8 + NDK: JNI reference-array fields/identity/elements share managed cells."""
import argparse
import hashlib
import runpy
from pathlib import Path
import shutil
import tempfile
import zipfile
from auto_mixed_library import (ROOT, checked, combined, invoke, summary_fields,
    guest_log_lines, library_env, installed_paths, tree_digest, prepare_mixed, import_installed)
from managed_primitive_jni_app import cold_refusal, force_refusal, verify_symbols
from managed_multi_native_app import JAVA_STUBS
from reachable_activity_app import declarations
from object_identity_app import scan, mutation
from static_fields_app import read_strings, read_types, read_fields
from owned_shared_fields_app import (PACKAGE, OWNER, ACT, NODE, TOKEN, PREFIX, LIBRARY, compile_elf, apk)

JAVA='''package dev.armr.sharedfields;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class FieldActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        System.loadLibrary("armr_sharedfields");
        Node a=new Node(17), b=new Node(31), c=new Node(47);
        Token t=new Token(59);
        Node[] primary=new Node[3];
        Node[] alternate=new Node[2];
        Token[] tokens=new Token[1];
        if (a.items!=null || a.alias!=null || a.fixed!=null || b.items!=null || a.tokens!=null) {finish();return;}
        primary[0]=a; primary[1]=b; primary[2]=c; alternate[0]=b; tokens[0]=t;
        a.items=primary; a.alias=primary; a.other=alternate; a.tokens=tokens;
        @EXTRA_SET@
        int probe=a.probe(b,1);
        Node result=a.mutate(b,2);
        if(probe==100+@BIAS@ && result==c && result!=a && result!=b
            && a.items==primary && b.items==primary && a.alias==alternate
            && a.items[0]==c && primary[1]==null && primary[2]==c
            && a.items[0].count==800+@BIAS@ && a.tokens==tokens && tokens[0]==null && a.fixed==null
            @EXTRA_CHECK@) {
            primary[1]=b; a.alias=primary; tokens[0]=t;
            if(a.probe(b,3)==200+@BIAS@ && b.items[1]==b && a.alias==a.items && tokens[0]==t) {
                Log.i("ARRAYJNI","@MARKER@");
            }
        }
        finish();
    }
}
'''
NODE_JAVA='''package dev.armr.sharedfields;
public final class Node {
    @EXTRA@
    public final int id;
    public int count;
    public Node[] items;
    public Node[] alias;
    public Node[] other;
    public Token[] tokens;
    public final Node[] fixed=null;
    public Node(int n) { id=n; }
    public native int probe(Node other,int selector);
    public native Node mutate(Node other,int selector);
}
'''
TOKEN_JAVA='''package dev.armr.sharedfields;
public final class Token {
    public int score;
    public Token(int n) {score=n;}
}
'''
NATIVE='''#include <jni.h>
#ifndef BIAS
#define BIAS 1
#endif
static jfieldID savedField=nullptr;
#if defined(STALE_ARRAY)
static jobjectArray previousArray=nullptr;
#endif
extern "C" JNIEXPORT jint JNICALL @PROBE@(JNIEnv* e,jobject self,jobject other,jint sel) {
    jclass cl=e->GetObjectClass(self);
    jfieldID f=e->GetFieldID(cl,"items","[Ldev/armr/sharedfields/Node;");
    jfieldID af=e->GetFieldID(cl,"alias","[Ldev/armr/sharedfields/Node;");
    jfieldID tf=e->GetFieldID(cl,"tokens","[Ldev/armr/sharedfields/Token;");
    auto arr=static_cast<jobjectArray>(e->GetObjectField(self,f));
    auto alias=static_cast<jobjectArray>(e->GetObjectField(self,af));
    auto tokens=static_cast<jobjectArray>(e->GetObjectField(self,tf));
    if (!arr || !alias || !tokens || !e->IsSameObject(arr,alias) || e->GetArrayLength(arr)!=3
        || e->GetArrayLength(tokens)!=1 || !e->IsSameObject(e->GetObjectClass(arr),e->GetObjectClass(alias))
        || e->IsSameObject(e->GetObjectClass(arr),e->GetObjectClass(tokens))
        || e->IsSameObject(arr,self)) return -1;
    auto local=static_cast<jobjectArray>(e->NewLocalRef(arr));
    if (!e->IsSameObject(arr,local)) return -2;
    e->DeleteLocalRef(local);
    jobject third=e->GetObjectArrayElement(arr,2);
    jobject tok=e->GetObjectArrayElement(tokens,0);
    jclass tc=e->GetObjectClass(tok);
    if (e->GetIntField(tok,e->GetFieldID(tc,"score","I"))!=59
        || e->GetIntField(third,e->GetFieldID(cl,"id","I"))!=47
        || e->IsSameObject(third,self) || e->IsSameObject(third,other)
        || !e->IsSameObject(e->GetObjectArrayElement(arr,1),other)) return -3;
    if(sel==1) {
        if(savedField || !e->IsSameObject(e->GetObjectArrayElement(arr,0),self)) return -4;
        savedField=f;
#if defined(STALE_ARRAY)
        previousArray=arr;
#endif
        return 100+BIAS;
    }
    if(sel==3 && savedField==f && e->IsSameObject(e->GetObjectField(other,f),arr)
        && e->IsSameObject(e->GetObjectArrayElement(arr,0),third)) return 200+BIAS;
    return -5;
}
#ifndef OMIT_MUTATE
extern "C" JNIEXPORT jobject JNICALL @MUTATE@(JNIEnv* e,jobject self,jobject other,jint sel) {
    jclass cl=e->GetObjectClass(self);
    jfieldID f=e->GetFieldID(cl,"items","[Ldev/armr/sharedfields/Node;");
    auto arr=static_cast<jobjectArray>(e->GetObjectField(self,f));
    auto alt=static_cast<jobjectArray>(e->GetObjectField(self,e->GetFieldID(cl,"other","[Ldev/armr/sharedfields/Node;")));
    auto tokens=static_cast<jobjectArray>(e->GetObjectField(self,e->GetFieldID(cl,"tokens","[Ldev/armr/sharedfields/Token;")));
    if(sel!=2 || savedField!=f || e->GetArrayLength(alt)!=2 || e->IsSameObject(arr,alt)
        || !e->IsSameObject(e->GetObjectArrayElement(alt,0),other)) return nullptr;
    jobject third=e->GetObjectArrayElement(arr,2);
    (void)third;
    (void)tokens;
#if defined(BOUND_NEG)
    (void)e->GetObjectArrayElement(arr,-1);
#elif defined(BOUND_END)
    e->SetObjectArrayElement(arr,3,other);
#elif defined(COMPONENT_VALUE)
    e->SetObjectArrayElement(arr,0,e->GetObjectArrayElement(tokens,0));
#elif defined(COMPONENT_FIELD)
    e->SetObjectField(self,f,tokens);
#elif defined(ARRAY_AS_OBJECT)
    (void)e->GetIntField(arr,e->GetFieldID(cl,"id","I"));
#elif defined(OBJECT_AS_ARRAY)
    (void)e->GetArrayLength(reinterpret_cast<jarray>(self));
#elif defined(NULL_ARRAY)
    (void)e->GetObjectArrayElement(nullptr,0);
#elif defined(FORGED_ARRAY)
    (void)e->GetArrayLength(reinterpret_cast<jobjectArray>(1234));
#elif defined(STALE_ARRAY)
    (void)e->GetArrayLength(previousArray);
#elif defined(FINAL_ARRAY)
    e->SetObjectField(self,e->GetFieldID(cl,"fixed","[Ldev/armr/sharedfields/Node;"),arr);
#elif defined(NEW_ARRAY)
    (void)e->NewObjectArray(1,cl,nullptr);
#elif defined(GLOBAL_ARRAY)
    (void)e->NewGlobalRef(arr);
#elif defined(OBJECT_IN_ARRAY_FIELD)
    e->SetObjectField(self,f,other);
#elif defined(WRONG_GET_KIND)
    (void)e->GetLongField(self,f);
#elif defined(ARRAY_ELEMENT)
    e->SetObjectArrayElement(arr,0,alt);
#elif defined(RETURN_ARRAY)
    return arr;
#else
    e->SetIntField(third,e->GetFieldID(cl,"count","I"),800+BIAS);
    e->SetObjectArrayElement(arr,0,third);
    e->SetObjectArrayElement(arr,1,nullptr);
    e->SetObjectField(other,f,arr);
    e->SetObjectField(self,e->GetFieldID(cl,"alias","[Ldev/armr/sharedfields/Node;"),alt);
    e->SetObjectArrayElement(tokens,0,nullptr);
#endif
    (void)tokens;
    return e->NewLocalRef(third);
}
#endif
'''.replace("@PROBE@",PREFIX+"probe").replace("@MUTATE@",PREFIX+"mutate")

def compile_dex(work,d8,v2=False,extra=""):
    work.mkdir()
    files=dict(JAVA_STUBS)
    files[OWNER+"/FieldActivity.java"]=JAVA.replace("@BIAS@","2" if v2 else "1").replace(
      "@EXTRA_SET@","a.added=777;" if v2 else "").replace("@EXTRA_CHECK@","&& a.added==777" if v2 else "").replace(
      "@MARKER@","updated authoritative JNI array" if v2 else "authoritative JNI array")
    files[OWNER+"/Node.java"]=NODE_JAVA.replace("@EXTRA@",("public int added;" if v2 else "")+extra)
    files[OWNER+"/Token.java"]=TOKEN_JAVA
    paths=[]
    for name,source in files.items():
        f=work/name;f.parent.mkdir(parents=True,exist_ok=True);f.write_text(source,encoding="utf-8");paths.append(f)
    classes=work/"class";classes.mkdir();javac=["javac"] if shutil.which("javac") else ["java","-m","jdk.compiler/com.sun.tools.javac.Main"]
    checked("javac array JNI",invoke([*javac,"-source","8","-target","8","-Xlint:-options","-g:none","-d",str(classes),*map(str,paths)]))
    dexdir=work/"dex";dexdir.mkdir()
    checked("D8 array JNI",invoke(["java","-cp",str(d8),"com.android.tools.r8.D8","--release","--min-api","21","--no-desugaring",
      "--output",str(dexdir),*map(str,sorted((classes/OWNER).glob("*.class")))]))
    dex=(dexdir/"classes.dex").read_bytes();defs,refs=declarations(dex);assert set(defs)=={ACT,NODE,TOKEN}
    ops=list(scan(dex,defs[ACT]["onCreate"][1]))
    strings=read_strings(dex);types=read_types(dex,strings);fields=read_fields(dex,strings,types)
    assert {"["+NODE,"["+TOKEN}.issubset({types[w[1]] for _,w in ops if w[0]&255==0x23})
    assert {0x46,0x4d,0x54,0x5b}.issubset({w[0]&255 for _,w in ops})
    assert all(any(fields[w[1]][1]==f and fields[w[1]][2]==ty and w[0]&255==0x5b
                   for _,w in ops if w[0]&255==0x5b) for f,ty in [("items","["+NODE),("tokens","["+TOKEN)])
    assert len([(a,w) for a,w in ops if 0x6e<=w[0]&255<=0x71 and refs[w[1]] in [(NODE,"probe"),(NODE,"mutate")]])==3
    print("Actual D8 typed Node[]/Token[] allocation, array and field reference ops, 3 actual native invokes")
    return dex,ops,fields

def run(launcher,home,marker):
    output=combined(checked("actual JNI array graph",invoke([str(launcher),"run","app","--wait","--trusted-owned-mixed-apk"],env=library_env(home))))
    fields,line=summary_fields(output)
    for k,v in {"package":PACKAGE,"logical":LIBRARY,"native_calls":"3","finished":"true","sessions_opened":"1","load_requests_ok":"1","guest_logs":"1","native_roots":"1"}.items():
        if fields.get(k)!=v:raise SystemExit(f"{k}: expected {v}, got {fields.get(k)}\n{output}")
    assert guest_log_lines(output)==[f'guest_log tag="ARRAYJNI" message="{marker}"'],output
    n=int(fields["instance_jni_calls"]);assert n==89,output
    print(line,guest_log_lines(output));return n

def main():
    parser=argparse.ArgumentParser();parser.add_argument("armr",type=Path);parser.add_argument("--d8-classpath",type=Path,required=True)
    parser.add_argument("--baseline-armr",type=Path)
    args=parser.parse_args();launcher=args.armr.resolve(strict=True);d8=args.d8_classpath.resolve(strict=True)
    tool=runpy.run_path(str(ROOT/"tests/game/build.py"))["compiler"]()
    with tempfile.TemporaryDirectory() as temp:
        work=Path(temp);dex,ops,fields=compile_dex(work/"v1",d8);v2,_,_=compile_dex(work/"v2",d8,True)
        src=work/"array.cpp";src.write_text(NATIVE,encoding="utf-8")
        elf=compile_elf(tool,src,work/"good.so");new_elf=compile_elf(tool,src,work/"new.so",["-DBIAS=2"])
        verify_symbols(tool,elf,[PREFIX+"probe",PREFIX+"mutate"],"NDK array JNI exports")
        good=apk(work/"v1.apk",dex,elf);changed=apk(work/"v2.apk",v2,new_elf,2)
        assert dex!=v2 and elf.read_bytes()!=new_elf.read_bytes()
        if args.baseline_armr:
            refused=prepare_mixed(args.baseline_armr.resolve(strict=True),good,work/"old")
            assert refused.returncode!=0 and not (work/"old").exists(),combined(refused)
            print("prior exact package refused before staging:",combined(refused).strip())
        with zipfile.ZipFile(good) as z:parts={n:z.read(n) for n in z.namelist()}
        at,words=next((a,w) for a,w in ops if w[0]&255==0x5b and fields[w[1]][1]=="items")
        bad_opcode=mutation(parts,"classes.dex",at,[(words[0]&0xff00)|0x59],work/"wrong-field-op.apk")
        at,words=next((a,w) for a,w in ops if w[0]&255==0x54 and fields[w[1]][1]=="fixed")
        bad_final=mutation(parts,"classes.dex",at,[(words[0]&0xff00)|0x5b],work/"final-field.apk")
        bad_nested,_,_=compile_dex(work/"nested",d8,extra="public Node[][] invalid;")
        bad_platform,_,_=compile_dex(work/"platform",d8,extra="public Object[] invalid;")
        bad_missing=apk(work/"missing.apk",dex,compile_elf(tool,src,work/"missing.so",["-DOMIT_MUTATE"]))
        controls=[(bad_opcode,"wrong array field opcode",("ordinary object field opcode does not match exact descriptor",)),
                  (bad_final,"final array field put",("final ordinary object field write outside",)),
                  (apk(work/"nested.apk",bad_nested,elf),"unsupported nested array field",("active class has an abstract or native method",)),
                  (apk(work/"platform.apk",bad_platform,elf),"unsupported platform array field",("active class has an abstract or native method",)),
                  (bad_missing,"missing native export",("no exact instance JNI export",))]
        for bad,label,reason in controls:cold_refusal(launcher,bad,work/("cold-"+bad.stem),label,reason)
        home=work/"library";prepared=checked("prepare JNI array graph",prepare_mixed(launcher,good,home))
        paths=installed_paths(combined(prepared),home);assert (paths["payload"]/"base.apk").read_bytes()==good.read_bytes()
        first=run(launcher,home,"authoritative JNI array")
        sentinel=paths["save"]/"حفظ-🌊.bin";saved=b"JNI array graph\x00\xff";sentinel.write_bytes(saved)
        pb=tree_digest(paths["payload"]);sb=tree_digest(paths["save"])
        for bad,label,reason in controls:force_refusal(launcher,bad,home,paths,sentinel,saved,pb,sb,good.read_bytes(),label,reason)
        assert run(launcher,home,"authoritative JNI array")==first
        checked("install updated JNI array graph",import_installed(launcher,changed,home,True))
        assert (paths["payload"]/"base.apk").read_bytes()==changed.read_bytes()
        assert sentinel.read_bytes()==saved and tree_digest(paths["save"])==sb
        assert run(launcher,home,"updated authoritative JNI array")==first
        pb=tree_digest(paths["payload"])
        for bad,label,reason in controls:force_refusal(launcher,bad,home,paths,sentinel,saved,pb,sb,changed.read_bytes(),"v2 "+label,reason)
        dynamic=[
           ("BOUND_NEG","JNI managed array: java/lang/ArrayIndexOutOfBoundsException"),
           ("BOUND_END","JNI managed array: java/lang/ArrayIndexOutOfBoundsException"),
           ("COMPONENT_VALUE","JNI managed array: java/lang/ArrayStoreException"),
           ("COMPONENT_FIELD","incompatible ordinary object field value or exact reference type"),
           ("ARRAY_AS_OBJECT","JNI instance return is not an exact input identity or admitted field identity"),
           ("OBJECT_AS_ARRAY","JNI reference is not an exposed managed array identity"),
           ("NULL_ARRAY","JNI managed array receiver is null"),
           ("FORGED_ARRAY","invalid or non-current JNI array reference"),
           ("STALE_ARRAY","invalid or non-current JNI array reference"),
           ("FINAL_ARRAY","final ordinary object field write outside"),
           ("NEW_ARRAY","unsupported JNI slot in owned instance scope"),
           ("GLOBAL_ARRAY","unsupported JNI slot in owned instance scope"),
           ("OBJECT_IN_ARRAY_FIELD","JNI reference is not an exposed managed array identity"),
           ("WRONG_GET_KIND","JNI field opcode does not match exact descriptor"),
           ("ARRAY_ELEMENT","JNI instance return is not an exact input identity or admitted field identity"),
           ("RETURN_ARRAY","JNI instance return is not an exact input identity or admitted field identity")]
        for macro,reason in dynamic:
            broken=apk(work/(macro+".apk"),dex,compile_elf(tool,src,work/(macro+".so"),["-D"+macro]))
            isolated=work/("bad-"+macro);prepared=checked("prepare isolated dynamic array JNI control",prepare_mixed(launcher,broken,isolated))
            path=installed_paths(combined(prepared),isolated);assert (path["payload"]/"base.apk").read_bytes()==broken.read_bytes()
            sv=path["save"]/"حفظ-🌊.bin";sv.write_bytes(saved);pd=tree_digest(path["payload"]);sd=tree_digest(path["save"])
            result=invoke([str(launcher),"run","app","--wait","--trusted-owned-mixed-apk"],env=library_env(isolated));txt=combined(result)
            if result.returncode==0 or reason not in txt or "authoritative JNI array" in txt:
                raise SystemExit(f"{macro}: expected actual fault {reason!r}\n{txt}")
            assert pd==tree_digest(path["payload"]) and sd==tree_digest(path["save"]) and sv.read_bytes()==saved
            print(macro,"actual JNI refusal; installed payload/save unchanged",txt.strip().splitlines()[-1])
        assert run(launcher,home,"updated authoritative JNI array")==first
        print(f"ARMR_ARRAY_JNI_PASS 4 real launches, 3 native calls and {first} actual JNI dispatches each; typed array fields, exact identity/class/local aliases, shared native/managed elements and ref return; 5 cold+10 forced structural and {len(dynamic)} isolated dynamic refusals; v2 preserves Unicode save")
if __name__=="__main__":main()
