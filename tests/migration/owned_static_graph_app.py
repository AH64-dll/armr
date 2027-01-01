#!/usr/bin/env python3
"""D8 + real NDK: bounded typed object arrays and shared reference statics."""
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
# Use the same owned package and native library manifest helper; fixtures are
# independent disposable homes. No publisher package is involved.
from owned_shared_fields_app import (PACKAGE, OWNER, ACT, NODE, TOKEN, PREFIX,
    LIBRARY, compile_elf, apk)

JAVA = '''package dev.armr.sharedfields;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class FieldActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        System.loadLibrary("armr_sharedfields");
        Node a = new Node(17), b = new Node(31), c = new Node(47);
        Token t = new Token(59);
        a.token = t;
        Node[] items = new Node[Node.seed];
        Node[] other = new Node[1];
        Node[] selected = state == null ? items : other;
        if (Node.pending != null || Node.fixed.id != 71 ||
                items[0] != null || other[0] != null || selected.length != 3 || items == other) {
            finish(); return;
        }
        items[0] = a;
        items[1] = b;
        items[2] = c;
        Node[] alias = items;
        alias[1] = null;
        if (items[1] != null || alias != items || items[0] != a || items[2] != c) {
            finish(); return;
        }
        @FAULT@
        @EXTRA_SET@
        Node.pending = items[2];
        int probe = a.probe(b,1);
        Node result = a.mutate(b,2);
        if (probe == 100+@BIAS@ && result == items[2] && Node.pending == b
            && result != a && result != b && result.id == 47
            && items[2].count == 800+@BIAS@ && Node.fixed.id == 71 @EXTRA_CHECK@) {
            items[1] = Node.pending; Node.pending = null;
            if (a.probe(b,3) == 200+@BIAS@ && items[1] == b && Node.pending == null) {
                Log.i("STATICGRAPH","@MARKER@");
            }
        }
        finish();
    }
}
'''
NODE_JAVA = '''package dev.armr.sharedfields;
public final class Node {
    @EXTRA@
    public final int id;
    public int count;
    public Token token;
    public static Node pending;
    public static final Node fixed = new Node(71);
    public static int seed = 3;
    public Node(int n) { id=n; }
    public native int probe(Node other,int selector);
    public native Node mutate(Node other,int selector);
}
'''
TOKEN_JAVA='''package dev.armr.sharedfields;
public final class Token {
    public int score;
    public Token(int n) { score=n; }
}
'''
NATIVE='''#include <jni.h>
#ifndef BIAS
#define BIAS 1
#endif
static jfieldID remembered = nullptr;
extern "C" JNIEXPORT jint JNICALL @PROBE@(JNIEnv* e,jobject self,jobject other,jint sel) {
    jclass c=e->GetObjectClass(self);
    jfieldID pending=e->GetStaticFieldID(c,"pending","Ldev/armr/sharedfields/Node;");
    if (sel==3) {
        if (pending!=remembered || !e->IsSameObject(e->GetStaticObjectField(c,pending),nullptr)) return -3;
        return 200+BIAS;
    }
    if (sel!=1 || remembered) return -1;
    remembered=pending;
    jobject third=e->GetStaticObjectField(c,pending);
    jobject fixed=e->GetStaticObjectField(c,e->GetStaticFieldID(c,"fixed","Ldev/armr/sharedfields/Node;"));
    jfieldID id=e->GetFieldID(c,"id","I");
    if (e->IsSameObject(third,self) || e->IsSameObject(third,other)
        || e->GetIntField(third,id)!=47 || e->GetIntField(fixed,id)!=71) return -2;
    return 100+BIAS;
}
#ifndef OMIT_MUTATE
extern "C" JNIEXPORT jobject JNICALL @MUTATE@(JNIEnv* e,jobject self,jobject other,jint sel) {
    jclass c=e->GetObjectClass(self);
    jfieldID pending=e->GetStaticFieldID(c,"pending","Ldev/armr/sharedfields/Node;");
    (void)other;
    if (sel!=2 || pending!=remembered) return nullptr;
    jobject third=e->GetStaticObjectField(c,pending);
#if defined(FINAL_STATIC)
    e->SetStaticObjectField(c,e->GetStaticFieldID(c,"fixed","Ldev/armr/sharedfields/Node;"),other);
#elif defined(WRONG_CLASS)
    jobject t=e->GetObjectField(self,e->GetFieldID(c,"token","Ldev/armr/sharedfields/Token;"));
    (void)e->GetStaticObjectField(e->GetObjectClass(t),pending);
#elif defined(WRONG_TARGET)
    jobject t=e->GetObjectField(self,e->GetFieldID(c,"token","Ldev/armr/sharedfields/Token;"));
    e->SetStaticObjectField(c,pending,t);
#elif defined(FORGED_STATIC)
    (void)e->GetStaticObjectField(c,reinterpret_cast<jfieldID>(1234));
#elif defined(INSTANCE_TOKEN)
    (void)e->GetStaticObjectField(c,e->GetFieldID(c,"id","I"));
#elif defined(STATIC_TOKEN)
    (void)e->GetObjectField(self,pending);
#elif defined(WRONG_KIND)
    (void)e->GetStaticIntField(c,pending);
#elif defined(NULL_CLASS)
    (void)e->GetStaticObjectField(nullptr,pending);
#elif defined(WRONG_DESCRIPTOR)
    (void)e->GetStaticFieldID(c,"pending","I");
#else
    e->SetIntField(third,e->GetFieldID(c,"count","I"),800+BIAS);
    e->SetStaticObjectField(c,pending,other);
#endif
    return e->NewLocalRef(third);
}
#endif
'''.replace("@PROBE@",PREFIX+"probe").replace("@MUTATE@",PREFIX+"mutate")

def compile_dex(work,d8,v2=False,extra="",fault=""):
    work.mkdir()
    files=dict(JAVA_STUBS)
    files[OWNER+"/FieldActivity.java"]=JAVA.replace("@BIAS@","2" if v2 else "1").replace(
        "@EXTRA_SET@","a.added=777;" if v2 else "").replace("@EXTRA_CHECK@","&& a.added==777" if v2 else "").replace(
        "@FAULT@",fault).replace("@MARKER@","updated static array graph" if v2 else "authoritative static array graph")
    files[OWNER+"/Node.java"]=NODE_JAVA.replace("@EXTRA@",("public int added;" if v2 else "")+extra)
    files[OWNER+"/Token.java"]=TOKEN_JAVA
    paths=[]
    for name,source in files.items():
        f=work/name;f.parent.mkdir(parents=True,exist_ok=True);f.write_text(source,encoding="utf-8");paths.append(f)
    classes=work/"class";classes.mkdir()
    javac=["javac"] if shutil.which("javac") else ["java","-m","jdk.compiler/com.sun.tools.javac.Main"]
    checked("javac static graph",invoke([*javac,"-source","8","-target","8","-Xlint:-options","-g:none","-d",str(classes),*map(str,paths)]))
    dexdir=work/"dex";dexdir.mkdir()
    checked("D8 static graph",invoke(["java","-cp",str(d8),"com.android.tools.r8.D8","--release","--min-api","21","--no-desugaring",
        "--output",str(dexdir),*map(str,sorted((classes/OWNER).glob("*.class")))]))
    dex=(dexdir/"classes.dex").read_bytes()
    defs,refs=declarations(dex);assert set(defs)=={ACT,NODE,TOKEN}
    ops=list(scan(dex,defs[ACT]["onCreate"][1]));init=list(scan(dex,defs[NODE]["<clinit>"][1]))
    assert {0x21,0x23,0x46,0x4d,0x62,0x69}.issubset({w[0]&255 for _,w in ops}), [hex(w[0]&255) for _,w in ops]
    assert {0x22,0x70,0x69}.issubset({w[0]&255 for _,w in init})
    assert len([(a,w) for a,w in ops if 0x6e<=w[0]&255<=0x71 and refs[w[1]] in [(NODE,"probe"),(NODE,"mutate")]])==3
    print("Actual D8 typed object array get/put/length, static get/put, and static initializer new-instance/exact ctor")
    return dex,ops,init

def run(launcher,home,marker):
    output=combined(checked("actual static array graph",invoke([str(launcher),"run","app","--wait","--trusted-owned-mixed-apk"],env=library_env(home))))
    fields,line=summary_fields(output)
    for k,v in {"package":PACKAGE,"logical":LIBRARY,"native_calls":"3","finished":"true","sessions_opened":"1","load_requests_ok":"1","guest_logs":"1","native_roots":"1"}.items():
        if fields.get(k)!=v:raise SystemExit(f"{k}: expected {v}, got {fields.get(k)}\n{output}")
    assert guest_log_lines(output)==[f'guest_log tag="STATICGRAPH" message="{marker}"'],output
    n=int(fields["instance_jni_calls"]);assert n==21,output
    print(line,guest_log_lines(output));return n

def main():
    parser=argparse.ArgumentParser();parser.add_argument("armr",type=Path);parser.add_argument("--d8-classpath",type=Path,required=True)
    parser.add_argument("--baseline-armr",type=Path)
    args=parser.parse_args();launcher=args.armr.resolve(strict=True);d8=args.d8_classpath.resolve(strict=True)
    tool=runpy.run_path(str(ROOT/"tests/game/build.py"))["compiler"]()
    with tempfile.TemporaryDirectory() as temp:
        work=Path(temp);dex,ops,init=compile_dex(work/"v1",d8);v2,_,_=compile_dex(work/"v2",d8,True)
        src=work/"static.cpp";src.write_text(NATIVE,encoding="utf-8")
        elf=compile_elf(tool,src,work/"good.so");new_elf=compile_elf(tool,src,work/"new.so",["-DBIAS=2"])
        verify_symbols(tool,elf,[PREFIX+"probe",PREFIX+"mutate"],"NDK static graph exports")
        good=apk(work/"v1.apk",dex,elf);changed=apk(work/"v2.apk",v2,new_elf,2)
        assert dex!=v2 and elf.read_bytes()!=new_elf.read_bytes()
        if args.baseline_armr:
            refused=prepare_mixed(args.baseline_armr.resolve(strict=True),good,work/"old")
            assert refused.returncode!=0 and not (work/"old").exists(),combined(refused)
            print("prior exact package refused before staging:",combined(refused).strip())
        with zipfile.ZipFile(good) as z:parts={n:z.read(n) for n in z.namelist()}
        strings=read_strings(dex);types=read_types(dex,strings);fieldrefs=read_fields(dex,strings,types)
        # Mutate real instruction operands, recompute DEX header checks.
        static_at,static_words=next((a,w) for a,w in ops if w[0]&255==0x62 and fieldrefs[w[1]][1]=="pending")
        final_at,final_words=next((a,w) for a,w in ops if w[0]&255==0x62 and fieldrefs[w[1]][1]=="fixed")
        array_at,array_words=next((a,w) for a,w in ops if w[0]&255==0x23)
        bad_static=mutation(parts,"classes.dex",static_at,[(static_words[0]&0xff00)|0x60],work/"wrong-static-op.apk")
        bad_final=mutation(parts,"classes.dex",final_at,[(final_words[0]&0xff00)|0x69],work/"final-static-put.apk")
        bad_array=mutation(parts,"classes.dex",array_at+2,[types.index("Ljava/lang/Object;")],work/"wrong-array-component.apk")
        bad_missing=apk(work/"missing.apk",dex,compile_elf(tool,src,work/"missing.so",["-DOMIT_MUTATE"]))
        controls=[
            (bad_static,"wrong static field opcode",("field opcode does not match declared descriptor",)),
            (bad_final,"final static put",("final static field write outside",)),
            (bad_array,"wrong array component",("unmodeled DEX array component type",)),
            (bad_missing,"missing native export",("no exact instance JNI export",)),
        ]
        for bad,label,reason in controls:cold_refusal(launcher,bad,work/("cold-"+bad.stem),label,reason)
        home=work/"library";prepared=checked("prepare static graph",prepare_mixed(launcher,good,home))
        paths=installed_paths(combined(prepared),home);assert (paths["payload"]/"base.apk").read_bytes()==good.read_bytes()
        first=run(launcher,home,"authoritative static array graph")
        sentinel=paths["save"]/"حفظ-🌊.bin";saved=b"static graph save\x00\xff";sentinel.write_bytes(saved)
        pb=tree_digest(paths["payload"]);sb=tree_digest(paths["save"])
        for bad,label,reason in controls:force_refusal(launcher,bad,home,paths,sentinel,saved,pb,sb,good.read_bytes(),label,reason)
        assert run(launcher,home,"authoritative static array graph")==first
        checked("install updated static graph",import_installed(launcher,changed,home,True))
        assert (paths["payload"]/"base.apk").read_bytes()==changed.read_bytes()
        assert sentinel.read_bytes()==saved and tree_digest(paths["save"])==sb
        assert run(launcher,home,"updated static array graph")==first
        pb=tree_digest(paths["payload"])
        for bad,label,reason in controls:force_refusal(launcher,bad,home,paths,sentinel,saved,pb,sb,changed.read_bytes(),"v2 "+label,reason)
        dynamic=[("FINAL_STATIC","final static field write outside"),("WRONG_CLASS","static field class or launch identity mismatch"),
            ("WRONG_TARGET","wrong exact class or identity"),("FORGED_STATIC","invalid or foreign JNI static field ID"),
            ("INSTANCE_TOKEN","invalid or foreign JNI static field ID"),("STATIC_TOKEN","invalid or foreign JNI field ID"),
            ("WRONG_KIND","unsupported JNI slot in owned instance scope"),("NULL_CLASS","JNI field lookup requires current exact class local"),
            ("WRONG_DESCRIPTOR","JNI exact static reference declaration not found")]
        def dynamic_failure(label,broken,reason):
            isolated=work/("bad-"+label);prepared=checked("prepare isolated dynamic graph control",prepare_mixed(launcher,broken,isolated))
            path=installed_paths(combined(prepared),isolated);assert (path["payload"]/"base.apk").read_bytes()==broken.read_bytes()
            sv=path["save"]/"حفظ-🌊.bin";sv.write_bytes(saved);pd=tree_digest(path["payload"]);sd=tree_digest(path["save"])
            result=invoke([str(launcher),"run","app","--wait","--trusted-owned-mixed-apk"],env=library_env(isolated));txt=combined(result)
            if result.returncode==0 or reason not in txt or "authoritative static array graph" in txt:
                raise SystemExit(f"{label}: expected actual fault {reason!r}\n{txt}")
            assert pd==tree_digest(path["payload"]) and sd==tree_digest(path["save"]) and sv.read_bytes()==saved
            print(label,"actual refusal; installed payload/save unchanged",txt.strip().splitlines()[-1])
        for macro,reason in dynamic:
            broken=apk(work/(macro+".apk"),dex,compile_elf(tool,src,work/(macro+".so"),["-D"+macro]))
            dynamic_failure(macro,broken,reason)
        negative=[("negative-length","Node[] impossible = new Node[-1]; if(impossible.length==0) finish();","NegativeArraySizeException"),
                  ("array-bounds","items[3]=a;","ArrayIndexOutOfBoundsException"),
                  ("array-store","Object[] widened=items; widened[0]=t;","ArrayStoreException"),
                  ("null-array","Node[] nil=state==null?null:items; nil[0]=a;","NullPointerException"),
                  ("array-budget","items=new Node[Node.seed+1025]; items[2]=c;","ordinary app object/array heap budget exhausted")]
        for name,fault,reason in negative:
            bad_dex,_,_=compile_dex(work/name,d8,fault=fault)
            dynamic_failure(name,apk(work/(name+".apk"),bad_dex,elf),reason)
        assert run(launcher,home,"updated static array graph")==first
        print(f"ARMR_STATIC_GRAPH_PASS 4 real launches, 3 native calls and {first} actual JNI dispatches each; object array identity/null/length/shared cell, actual static initializer exact object, native reference get/set and token reuse; 4 cold + 8 forced refusal, {len(dynamic)+len(negative)} isolated runtime failures; v2 preserves Unicode save")
if __name__=="__main__":main()
