#!/usr/bin/env python3
"""Actual D8 inherited interface graph and exact String/app-reference calls."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import struct
import tempfile

from managed_range_app import checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from object_identity_app import scan, mutation
from interface_dispatch_app import ROOT_OWNER, ACT, BASE, manifest, apk, find, slots
from reachable_activity_app import declarations
from static_fields_app import read_strings, read_types

PREFIX="Lsample/armr/api/"
PARENT=PREFIX+"Parent;"
LEFT=PREFIX+"Left;"
RIGHT=PREFIX+"Right;"
CHILD=PREFIX+"Child;"
WIDE=PREFIX+"Wide;"
NODE=f"L{ROOT_OWNER}/Node;"
WORKER=f"L{ROOT_OWNER}/Worker;"
PARENT_ONLY=f"L{ROOT_OWNER}/ParentOnly;"

COMMON='''public String label(String s){return s;}
    public String pick(String a,String b,String c,String d){return d;}
    public String bridge(String a,String b,String c,String d){Child self=this;return self.pick(a,b,c,d);}
'''
DIRECT='''package sample.armr.dispatch;
import android.app.Activity; import android.os.Bundle; import android.util.Log; import sample.armr.api.*;
public final class EntryActivity extends Activity implements Child {
    private String exact(String value){return value;}
    private Node exactNode(Node value){return value;}
    public String label(String s){return exact(s);}
    public Node pass(Node value){return exactNode(value);}
    public Node choose(Node a,Node b,int which){return which==1?a:b;}
    public String pick(String a,String b,String c,String d){return d;}
    public String bridge(String a,String b,String c,String d){Child self=this;return self.pick(a,b,c,d);}
    @Override protected void onCreate(Bundle state){
        super.onCreate(state);
        Child self=this, worker=new Worker();
        Parent parent=new ParentOnly();
        Node one=new Node(13), two=new Node(29);
        Log.i("TYPED",self.label("@MARKER@"));
        Log.i("TYPED",worker.label("ordinary exact String"));
        Log.i("TYPED",parent.label("parent-only exact String"));
        Node a=worker.choose(one,two,1), b=self.choose(one,two,0);
        if(a==one && b==two && self.pass(a)==one && worker.pass(b)==two && a.read()==13 && b.read()==29
            && self.pass(null)==null && worker.label(null)==null && ((Wide)worker).probe0()==80)
            Log.i("TYPED","exact object aliases, nulls and wide declaration");
        Log.i("TYPED",self.bridge("a","b","c","range exact String"));
        Child absent=state==null?null:self;
        try {absent.label("no");Log.i("WRONG","null call returned");}
        catch(NullPointerException e){Log.i("TYPED","null receiver caught");}
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("TYPED","destroy");}
}
'''
# Cast to Wide would require general interface check-cast: use a real separately
# typed Worker local instead, assigned to Child and Wide without a cast.
DIRECT=DIRECT.replace("Child self=this, worker=new Worker();","Worker concrete=new Worker(); Child self=this, worker=concrete; Wide wide=concrete;").replace("((Wide)worker).probe0()","wide.probe0()")
FAMILY='''package sample.armr.dispatch;
import android.os.Bundle; import android.util.Log; import sample.armr.api.*;
import sample.armr.base.BaseActivity;
public final class EntryActivity extends BaseActivity {
    public EntryActivity(){super();}
    @Override public String label(String s){return super.label(s);}
    @Override public String pick(String a,String b,String c,String d){return d;}
    @Override protected void onCreate(Bundle state){
        super.onCreate(state);
        Child self=this; Parent parent=this;
        Log.i("TYPED",self.label("@MARKER@"));
        Log.i("TYPED",parent.label("family parent exact String"));
        Log.i("TYPED",self.bridge("a","b","c","range exact String"));
        if(self.label(null)==null)Log.i("TYPED","family exact null");
        Child absent=state==null?null:self;
        try {absent.label("no");Log.i("WRONG","null call returned");}
        catch(NullPointerException e){Log.i("TYPED","null receiver caught");}
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("TYPED","destroy");}
}
'''
BASE_CODE='''package sample.armr.base;
import android.app.Activity; import sample.armr.api.*;
public class BaseActivity extends Activity implements Child {
    public BaseActivity(){super();}
    public String label(String s){return s;}
    public String pick(String a,String b,String c,String d){return a;}
    public String bridge(String a,String b,String c,String d){Child self=this;return self.pick(a,b,c,d);}
}
'''

def compile_parts(work,d8,family=False,updated=False,parent_default=False):
    work.mkdir()
    source=dict(JAVA_STUBS)
    source["android/app/Activity.java"]=('package android.app; public class Activity {public Activity(){} '
        'protected void onCreate(android.os.Bundle b){} protected void onDestroy(){} public void finish(){}}')
    marker="updated typed interface dispatch" if updated else "exact typed interface dispatch"
    source[f"{ROOT_OWNER}/EntryActivity.java"]=(FAMILY if family else DIRECT).replace("@MARKER@",marker)
    common=("default String label(String value){return value;}" if parent_default else "String label(String value);")
    if not family:common+="sample.armr.dispatch.Node pass(sample.armr.dispatch.Node value);"
    source["sample/armr/api/Parent.java"]="package sample.armr.api; public interface Parent {"+common+"}"
    source["sample/armr/api/Left.java"]="package sample.armr.api; public interface Left extends Parent {}"
    source["sample/armr/api/Right.java"]="package sample.armr.api; public interface Right extends Parent {}"
    child="String pick(String a,String b,String c,String d); String bridge(String a,String b,String c,String d);"
    if not family:child+="sample.armr.dispatch.Node choose(sample.armr.dispatch.Node a,sample.armr.dispatch.Node b,int which);"
    source["sample/armr/api/Child.java"]="package sample.armr.api; public interface Child extends Left,Right {"+child+"}"
    if family:source["sample/armr/base/BaseActivity.java"]=BASE_CODE
    else:
        source[f"{ROOT_OWNER}/Node.java"]="package sample.armr.dispatch; public final class Node {private int n; public Node(int v){n=v;} public int read(){return n;}}"
        source[f"{ROOT_OWNER}/Worker.java"]="package sample.armr.dispatch; import sample.armr.api.*; final class Worker implements Child,Wide {"+COMMON+"public Node pass(Node value){return value;} public Node choose(Node a,Node b,int which){return which==1?a:b;} "+" ".join(f"public int probe{i}(){{return {80+i};}}" for i in range(20))+"}"
        source[f"{ROOT_OWNER}/ParentOnly.java"]="package sample.armr.dispatch; import sample.armr.api.Parent; final class ParentOnly implements Parent {public String label(String s){return s;} public Node pass(Node value){return value;}}"
        source["sample/armr/api/Wide.java"]="package sample.armr.api; public interface Wide {"+" ".join(f"int probe{i}();" for i in range(20))+"}"
    files=[]
    for n,body in source.items():
        p=work/n;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(body,encoding="utf-8");files.append(p)
    compiled=work/"class";compiled.mkdir()
    javac=["javac"] if shutil.which("javac") else ["java","-m","jdk.compiler/com.sun.tools.javac.Main"]
    checked("javac inherited reference interface",invoke([*javac,"-source","8","-target","8","-Xlint:-options","-g:none","-d",str(compiled),*map(str,files)]))
    groups=[[compiled/ROOT_OWNER/"EntryActivity.class"],
            [compiled/"sample/armr/api"/(n+".class") for n in ("Left","Right","Child")],
            [compiled/"sample/armr/api/Parent.class"],
            [compiled/"sample/armr/base/BaseActivity.class"] if family else [compiled/ROOT_OWNER/(n+".class") for n in ("Node","Worker","ParentOnly")]+[compiled/"sample/armr/api/Wide.class"]]
    if updated:groups.reverse()
    result={}
    for i,g in enumerate(groups,1):
        out=work/f"dex{i}";out.mkdir()
        checked("D8 reference interface group",invoke(["java","-cp",str(d8),"com.android.tools.r8.D8","--release","--min-api","26","--no-desugaring","--output",str(out),*map(str,g)]))
        result[f"classes{'' if i==1 else i}.dex"]=(out/"classes.dex").read_bytes()
    return result

def run_app(launcher,library,family,updated=False):
    out=combined(checked("real typed interface app",invoke([launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(library)})))
    expected=["updated typed interface dispatch" if updated else "exact typed interface dispatch"]
    expected += (["family parent exact String","range exact String","family exact null"] if family else
                 ["ordinary exact String","parent-only exact String","exact object aliases, nulls and wide declaration","range exact String"])
    expected += ["null receiver caught","destroy"]
    actual=[l for l in out.splitlines() if l.startswith('android_log_info tag="TYPED"')]
    if actual != [f'android_log_info tag="TYPED" message="{m}"' for m in expected] or 'tag="WRONG"' in out or "phase=destroyed_after_finish" not in out:
        raise SystemExit("Exact inherited interface runtime mismatch:\n"+out)
    print(" | ".join(expected)+"; actual destroyed lifecycle")

def class_interface_offset(data,owner):
    types=read_types(data,read_strings(data));size,off=struct.unpack_from("<II",data,0x60)
    for i in range(size):
        item=struct.unpack_from("<8I",data,off+32*i)
        if types[item[0]]==owner:
            assert item[3] and struct.unpack_from("<I",data,item[3])[0]==1
            return item[3]+4,types
    raise SystemExit("No exact interface declaration "+owner)

def assert_actual(parts,family):
    rn,r,defs,ids=find(parts,ACT)
    pn,p,pdefs,_=find(parts,PARENT)
    cn,c,cdefs,_=find(parts,CHILD)
    assert all(f&0x400 and not code for f,code in pdefs[PARENT].values())
    assert all(f&0x400 and not code for f,code in cdefs[CHILD].values())
    ops=list(scan(r,defs[ACT]["onCreate"][1]))
    calls=[(off,w,ids[w[1]]) for off,w in ops if w[0]&255 in (0x72,0x78)]
    print(f"Actual four DEX graph: {rn} Activity, {pn} Parent, {cn} Child diamond calls",[(hex(w[0]&255),t,slots(w)) for _,w,t in calls])
    inherited=[(o,w,t) for o,w,t in calls if t==(CHILD,"label")]
    assert inherited,"D8 did not preserve actual symbolic child inherited call"
    assert any(t==(PARENT,"label") for _,_,t in calls)
    if not family:
        _,wide,wd,_=find(parts,WIDE);assert len(wd[WIDE])==20
        assert all(flags&0x400 and code==0 for flags,code in wd[WIDE].values())
        print("Actual Wide 20 abstract declarations, one selected invoked body; no executable class/body ceiling raised")
    owner=BASE if family else ACT
    bn,b,bd,bi=find(parts,owner)
    bridge=[(o,w) for o,w in scan(b,bd[owner]["bridge"][1]) if w[0]&255 in (0x72,0x78) and bi[w[1]]==(CHILD,"pick")]
    assert len(bridge)==1
    bo,bw=bridge[0];regs=slots(bw)
    assert len(regs)==5 and (bw[0]&255==0x78 or regs==list(range(regs[0],regs[0]+5)))
    return rn,r,defs,ids,ops,calls,inherited[0],(bn,bo,bw,regs)

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("armr",type=Path);p.add_argument("--d8-classpath",required=True,type=Path);p.add_argument("--legacy-armr",type=Path)
    args=p.parse_args();launcher=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp)
        for family in (False,True):
            name="family" if family else "direct"
            parts=compile_parts(work/(name+"-source"),d8,family)
            updated=compile_parts(work/(name+"-v2-source"),d8,family,True)
            rn,r,defs,ids,ops,calls,inherited,bridge=assert_actual(parts,family);assert_actual(updated,family)
            original=apk(work/(name+".apk"),parts);v2=apk(work/(name+"-v2.apk"),updated,2)
            if args.legacy_armr:
                before=combined(invoke([str(args.legacy_armr.resolve(strict=True)),"inspect-routes",str(original)]))
                assert "managed_pilot=not_admitted" in before,before
                print("Previous exact package",next(l for l in before.splitlines() if l.startswith("managed_pilot=")))
            lib=work/(name+"-lib");checked("prepare typed interface original",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(original),str(lib)]));run_app(launcher,lib,family)
            save=lib/"saves"/"وراثة-🌿.bin";save.write_bytes(b"typed-ref\x00\xff");saved=save.read_bytes()
            payload=lib/"payload"/"base.apk";held=payload.read_bytes();env={**os.environ,"ARMR_HOME":str(lib)}
            full={"AndroidManifest.xml":manifest(1),**parts}
            bn,bo,bw,regs=bridge
            if bw[0]&255==0x72:
                converted=mutation(full,bn,bo,(0x0578,bw[1],regs[0]),work/(name+"-range.apk"))
                rlib=work/(name+"-range-lib");checked("prepare typed equivalent range",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(converted),str(rlib)]));run_app(launcher,rlib,family)
                print("Actual 35c reference operands converted to verified contiguous equivalent 3rc and executed")
            # A missing parent is structurally invalid even if child declaration exists.
            pn,_,_,_=find(parts,PARENT);without=[v for k,v in parts.items() if k!=pn]
            missing=apk(work/(name+"-missing-parent.apk"),{f"classes{'' if i==1 else i}.dex":v for i,v in enumerate(without,1)})
            ln,l,_,_=find(parts,LEFT);at,types=class_interface_offset(l,LEFT)
            cycle=mutation(full,ln,at,[types.index(CHILD)],work/(name+"-cycle.apk"))
            default_parts=compile_parts(work/(name+"-parent-default-source"),d8,family,parent_default=True)
            _,default_dex,default_defs,_=find(default_parts,PARENT)
            flags,code=default_defs[PARENT]["label"]
            assert not flags&0x400 and code,"D8 desugared actual inherited Parent.label default"
            default=apk(work/(name+"-parent-default.apk"),{n:default_dex if n==pn else v for n,v in parts.items()})
            for bad,reason in ((missing,"interface has no exact apk-owned declaration"),(cycle,"cyclic dex class/interface hierarchy"),(default,"interface requires exact public abstract")):
                cold=work/("refused-"+bad.stem)
                res=invoke([launcher,"prepare-managed","--trusted-owned-apk",str(bad),str(cold)])
                if res.returncode==0 or cold.exists() or reason not in combined(res).lower():raise SystemExit("Wrong cold parent graph refusal:\n"+combined(res))
                res=invoke([launcher,"import","app",str(bad),"--force"],env)
                if res.returncode==0 or reason not in combined(res).lower() or payload.read_bytes()!=held or save.read_bytes()!=saved:raise SystemExit("Wrong graph replacement refusal:\n"+combined(res))
                print(bad.name,"cold and forced refused; exact payload/save held")
            off,w,symbol=inherited
            assert w[0]&255==0x72 and len(slots(w))==2
            receiver=slots(w)[0];bad_args=mutation(full,rn,off+4,[(w[2]&0xff0f)|(receiver<<4)],work/(name+"-wrong-string.apk"))
            faults=[(bad_args,"managed argument is not a String")]
            # A typed String return must not accept the real non-String this.
            owner=BASE if family else ACT
            mn,m,mdefs,mids=find(parts,owner)
            method="label" if family else "exact"
            code=mdefs[owner][method][1]
            registers,inputs=struct.unpack_from("<HH",m,code);this=registers-inputs
            returns=[(o,w) for o,w in scan(m,code) if w[0]&255==0x11]
            assert len(returns)==1 and this>=0
            faults.append((mutation(full,mn,returns[0][0],[(this<<8)|0x11],work/(name+"-wrong-result.apk")),"managed argument is not a String"))
            if not family:
                # Exact ordinary app reference parameter/result are distinct
                # from Activity and String domains, even on interface dispatch.
                no,nw=next((o,word) for o,word,t in calls if t==(CHILD,"pass") and word[0]&255==0x72)
                assert len(slots(nw))==2
                faults.append((mutation(full,rn,no+4,[(nw[2]&0xff0f)|(slots(nw)[0]<<4)],work/"wrong-node-arg.apk"),"wrong exact declared type"))
                method_code=defs[ACT]["exactNode"][1]
                nr,ni=struct.unpack_from("<HH",r,method_code)
                return_node=[(o,word) for o,word in scan(r,method_code) if word[0]&255==0x11]
                assert len(return_node)==1
                faults.append((mutation(full,rn,return_node[0][0],[(nr-ni)<<8|0x11],work/"wrong-node-result.apk"),"wrong exact declared type"))
                # Real parent-only object receiver is used again later via
                # Parent.label. Prove the actual creation register and reuse.
                t=read_types(r,read_strings(r))
                new=next((o,ww) for o,ww in ops if ww[0]&255==0x22 and t[ww[1]]==PARENT_ONLY)
                parent_call=next((o,ww) for o,ww,t in calls if t==(PARENT,"label") and o>off)
                parent_reg=slots(parent_call[1])[0]
                assert new[0]<off<parent_call[0] and parent_reg<16 and new[1][0]>>8==parent_reg
                faults.append((mutation(full,rn,off+4,[(w[2]&0xfff0)|parent_reg],work/"parent-not-child.apk"),"does not implement exact selected interface"))
            for bad,reason in faults:
                flaw=work/("fault-"+bad.stem)
                checked("prepare structurally typed fault",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(bad),str(flaw)]))
                fs=flaw/"saves"/save.name;fs.write_bytes(saved);before=(flaw/"payload"/"base.apk").read_bytes()
                res=invoke([launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(flaw)})
                if res.returncode==0 or reason.lower() not in combined(res).lower() or fs.read_bytes()!=saved or (flaw/"payload"/"base.apk").read_bytes()!=before:
                    raise SystemExit("Exact typed failure missing:\n"+combined(res))
                print(bad.name,"actual typed runtime refused; exact isolated payload/save retained")
            checked("force exact typed update",invoke([launcher,"import","app",str(v2),"--force"],env))
            if payload.read_bytes()!=v2.read_bytes() or save.read_bytes()!=saved:raise SystemExit("Exact typed update/save mismatch")
            run_app(launcher,lib,family,True);run_app(launcher,lib,family,True)
            print(name,"v2 SHA256",hashlib.sha256(v2.read_bytes()).hexdigest())
    print("ARMR_INTERFACE_REFERENCE_PASS actual diamond graph, inherited symbolic owner, String and exact object references, 20 source-only declarations, 35c/3rc, structural and runtime refusals, precise update/save")
if __name__=="__main__":main()
