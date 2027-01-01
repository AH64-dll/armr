#!/usr/bin/env python3
"""Real D8 direct and Activity-family app-owned invoke-interface dispatch."""
import argparse
import hashlib
import os
from pathlib import Path
import runpy
import shutil
import tempfile
import xml.etree.ElementTree as ET
import zipfile

from managed_range_app import ROOT, checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from object_identity_app import scan, mutation
from reachable_activity_app import declarations
from static_fields_app import read_strings, read_types

APP = "dev.armr.interfaceid"
ROOT_OWNER = "sample/armr/dispatch"
ACT = f"L{ROOT_OWNER}/EntryActivity;"
GAUGE = "Lsample/armr/api/Gauge;"
BASE = "Lsample/armr/base/BaseActivity;"
WRONG = f"L{ROOT_OWNER}/Wrong;"
EDGE = f"L{ROOT_OWNER}/Edge;"
DIAL = f"L{ROOT_OWNER}/Dial;"
LATE = f"L{ROOT_OWNER}/Late;"
URI = "http://schemas.android.com/apk/res/android"
IFACE = '''package sample.armr.api;
public interface Gauge {
    int value(int n);
    void tune(int n);
    int sum(int a,int b,int c,int d);
    int bridge(int a,int b,int c,int d);
}
'''
METHODS = '''public void tune(int v){ n=v; }
    public int sum(int a,int b,int c,int d){return n+a+b+c+d;}
    public int bridge(int a,int b,int c,int d){Gauge self=this;return self.sum(a,b,c,d);}
'''
DIRECT = '''package sample.armr.dispatch;
import android.app.Activity; import android.os.Bundle; import android.util.Log;
import sample.armr.api.Gauge;
public final class EntryActivity extends Activity implements Gauge {
    private int n;
    public int value(int v){return n+v;}
    @METHODS@
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Gauge own=this;
        own.tune(@SEED@);
        int first=own.value(2); // selected call deliberately precedes allocations
        Gauge a=new Edge(17), b=new Dial(31);
        Wrong wrong=new Wrong(71);
        a.tune(20); b.tune(30);
        int edge=a.value(3), dial=b.value(4);
        int bridge=own.bridge(1,2,3,4);
        int proof=wrong.value(1); // exact live ordinary object not implementing Gauge
        if (first==@FIRST@ && edge==28 && dial==34 && bridge==@BRIDGE@ && proof==72) {
            Log.i("INTERFACE","@MARKER@");
        }
        Gauge absent=state==null?null:a;
        try {
            absent.value(2);
            Log.i("WRONG","null call returned");
        } catch (NullPointerException ex) {Log.i("INTERFACE","null receiver caught");}
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("INTERFACE","destroy");}
}
'''
FAMILY = '''package sample.armr.dispatch;
import android.os.Bundle; import android.util.Log; import sample.armr.api.Gauge;
import sample.armr.base.BaseActivity;
public final class EntryActivity extends BaseActivity {
    public EntryActivity(){super();}
    @Override public int value(int v){return super.value(v)+3;}
    @Override public int sum(int a,int b,int c,int d){return super.sum(a,b,c,d)+7;}
    @Override protected void onCreate(Bundle state){
        super.onCreate(state);
        Gauge g=this;
        g.tune(@SEED@);
        if(g.value(2)==@FIRST@ && g.bridge(1,2,3,4)==@BRIDGE@) Log.i("INTERFACE","@MARKER@");
        Gauge absent=state==null?null:g;
        try {absent.value(1);Log.i("WRONG","null family returned");}
        catch(NullPointerException ex){Log.i("INTERFACE","null receiver caught");}
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("INTERFACE","destroy");}
}
'''
BASE_JAVA = '''package sample.armr.base;
import android.app.Activity; import sample.armr.api.Gauge;
public class BaseActivity extends Activity implements Gauge {
    protected int n;
    public BaseActivity(){super();}
    public int value(int v){return n+v;}
    @METHODS@
}
'''.replace("@METHODS@",METHODS)

def source_for(name, value):
    return f'''package sample.armr.dispatch;
import sample.armr.api.Gauge;
final class {name} implements Gauge {{
    private int n;
    public {name}(int v){{n=v;}}
    public int value(int v){{{value}}}
    {METHODS}
}}
'''

def manifest(version):
    root=ET.fromstring(f'<manifest xmlns:android="{URI}" package="{APP}" android:versionCode="{version}">'
        '<uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/>'
        '<application android:hasCode="true"><activity android:name="sample.armr.dispatch.EntryActivity" android:exported="true">'
        '<intent-filter><action android:name="android.intent.action.MAIN"/>'
        '<category android:name="android.intent.category.LAUNCHER"/></intent-filter>'
        '</activity></application></manifest>')
    return runpy.run_path(str(ROOT/"fixtures/migration/native-activity/build_unsigned_fixture.py"))["make_manifest"](root=root)

def compile_parts(work,d8,family=False,updated=False,default=False,extra_abstract=False):
    work.mkdir()
    source=dict(JAVA_STUBS)
    source["android/app/Activity.java"]=('package android.app; public class Activity {public Activity(){} '
        'protected void onCreate(android.os.Bundle b){} protected void onDestroy(){} public void finish(){}}')
    seed=(20 if family else 10)+(100 if updated else 0)
    entry=(FAMILY if family else DIRECT).replace("@METHODS@",METHODS).replace("@SEED@",str(seed))
    entry=entry.replace("@FIRST@",str(seed+2+(3 if family else 0))).replace("@BRIDGE@",str(seed+10+(7 if family else 0))).replace(
        "@MARKER@","updated exact interface dispatch" if updated else "exact interface dispatch")
    source[f"{ROOT_OWNER}/EntryActivity.java"]=entry
    iface=IFACE
    if default:iface=iface.replace("int value(int n);","default int value(int n){return n;}")
    source["sample/armr/api/Gauge.java"]=iface
    if family:source["sample/armr/base/BaseActivity.java"]=BASE_JAVA
    else:
        source[f"{ROOT_OWNER}/Edge.java"]=source_for("Edge","Gauge late=new Late(5);return n+late.value(v);")
        source[f"{ROOT_OWNER}/Dial.java"]=source_for("Dial","return n+v;")
        source[f"{ROOT_OWNER}/Late.java"]=source_for("Late","return n+v;")
        source[f"{ROOT_OWNER}/Wrong.java"]=f"package sample.armr.dispatch; final class Wrong {{private int n; Wrong(int v){{n=v;}} int value(int v){{return n+v;}}}}"
    files=[]
    for name,text in source.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(text,encoding="utf-8");files.append(p)
    compiled=work/"class";compiled.mkdir()
    javac=["javac"] if shutil.which("javac") else ["java","-m","jdk.compiler/com.sun.tools.javac.Main"]
    checked("javac exact owned interface fixture",invoke([*javac,"-source","8","-target","8","-Xlint:-options","-g:none","-d",str(compiled),*map(str,files)]))
    groups=[[compiled/ROOT_OWNER/"EntryActivity.class"],[compiled/"sample/armr/api/Gauge.class"],
            [compiled/"sample/armr/base/BaseActivity.class"] if family else [compiled/ROOT_OWNER/(n+".class") for n in ("Edge","Dial","Late","Wrong")]]
    if updated:groups.reverse()
    result={}
    for i,g in enumerate(groups,1):
        out=work/f"dex{i}";out.mkdir()
        checked("D8 exact separate declaring members",invoke(["java","-cp",str(d8),"com.android.tools.r8.D8","--release","--min-api","26","--no-desugaring","--output",str(out),*map(str,g)]))
        result[f"classes{'' if i==1 else i}.dex"]=(out/"classes.dex").read_bytes()
    return result

def apk(path,parts,version=1):
    with zipfile.ZipFile(path,"x",compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("AndroidManifest.xml",manifest(version))
        for n,d in parts.items():z.writestr(n,d)
    return path

def find(parts,owner):
    matches=[(n,d,defs,ids) for n,d in parts.items() if n.endswith(".dex") for defs,ids in [declarations(d)] if owner in defs]
    if len(matches)!=1:raise SystemExit("Missing or duplicate actual D8 declaration "+owner)
    return matches[0]

def slots(w):
    if w[0]&255==0x78:return list(range(w[2],w[2]+(w[0]>>8)))
    return [w[2]&15,(w[2]>>4)&15,(w[2]>>8)&15,w[2]>>12,(w[0]>>8)&15][:w[0]>>12]

def prove(parts,family):
    root_name,root,defs,ids=find(parts,ACT)
    interface_name,interface,idefs,_=find(parts,GAUGE)
    assert set(idefs[GAUGE])=={"value","tune","sum","bridge"}
    assert all(flags&0x400 and code==0 for flags,code in idefs[GAUGE].values())
    ops=list(scan(root,defs[ACT]["onCreate"][1]))
    calls=[(off,w,ids[w[1]]) for off,w in ops if w[0]&255 in (0x72,0x78)]
    assert len(calls)>=4 and all(r[0]==GAUGE for _,_,r in calls),calls
    print(f"Actual {root_name} interface calls to separate {interface_name}:",
          [(hex(w[0]&255),r[1],slots(w)) for _,w,r in calls])
    # An actual bridge body, with five consecutive incoming words. If D8
    # selects 35c we can convert that real instruction to equivalent 3rc.
    owner=BASE if family else ACT
    bn,b,bd,bi=find(parts,owner)
    bridges=[(off,w) for off,w in scan(b,bd[owner]["bridge"][1])
             if w[0]&255 in (0x72,0x78) and bi[w[1]]==(GAUGE,"sum")]
    assert len(bridges)==1
    off,w=bridges[0];regs=slots(w)
    if w[0]&255==0x72 and (len(regs)!=5 or regs!=list(range(regs[0],regs[0]+5))):
        raise SystemExit("Cannot prove equivalent range from actual bridge: "+repr(regs))
    print(f"Actual bridge {owner} at {off} opcode={w[0]&255:#x} words={regs}")
    if not family:
        _,edge,ed,ei=find(parts,EDGE)
        edge_ops=list(scan(edge,ed[EDGE]["value"][1]))
        et=read_types(edge,read_strings(edge))
        assert any(w[0]&255==0x22 and et[w[1]]==LATE for _,w in edge_ops)
        assert any(w[0]&255 in (0x72,0x78) and ei[w[1]]==(GAUGE,"value") for _,w in edge_ops)
        print("Actual selected Edge interface body allocates late concrete receiver and invokes again")
    return root_name,root,ops,ids,calls,(bn,off,w,regs)

def run_app(launcher,library,updated=False):
    output=combined(checked("actual interface dispatch",invoke([launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(library)})))
    marker='android_log_info tag="INTERFACE" message="'+("updated exact interface dispatch" if updated else "exact interface dispatch")+'"'
    required=[marker,'android_log_info tag="INTERFACE" message="null receiver caught"','android_log_info tag="INTERFACE" message="destroy"']
    if any(output.splitlines().count(m)!=1 for m in required) or "phase=destroyed_after_finish" not in output or 'tag="WRONG"' in output:
        raise SystemExit("Actual interface dispatch/receiver/lifecycle mismatch:\n"+output)
    print(marker+"; null caught, exact destroy; actual application launch")

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("armr",type=Path);p.add_argument("--d8-classpath",required=True,type=Path);p.add_argument("--legacy-armr",type=Path)
    args=p.parse_args();launcher=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp)
        for family in (False,True):
            name="family" if family else "direct"
            original=compile_parts(work/(name+"-code"),d8,family)
            updated=compile_parts(work/(name+"-v2-code"),d8,family,True)
            rn,root,ops,ids,calls,bridge=prove(original,family);prove(updated,family)
            a=apk(work/(name+".apk"),original);v2=apk(work/(name+"-v2.apk"),updated,2)
            if args.legacy_armr:
                before=combined(invoke([str(args.legacy_armr.resolve(strict=True)),"inspect-routes",str(a)]))
                if "managed_pilot=not_admitted" not in before:raise SystemExit("Prior package did not refuse actual interface APK:\n"+before)
                print("Previous exact package",next(l for l in before.splitlines() if l.startswith("managed_pilot=")))
            lib=work/(name+"-library")
            checked("prepare actual owned interface APK",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(a),str(lib)]))
            run_app(launcher,lib)
            save=lib/"saves"/"واجهة-🐟.bin";save.write_bytes(b"interface\0\xff")
            payload=lib/"payload"/"base.apk";held=payload.read_bytes();saved=save.read_bytes();env={**os.environ,"ARMR_HOME":str(lib)}
            actual_parts={"AndroidManifest.xml":manifest(1),**original}
            bn,off,w,regs=bridge
            if w[0]&255==0x72:
                converted=mutation(actual_parts,bn,off,(0x0578,w[1],regs[0]),work/(name+"-range.apk"))
                range_lib=work/(name+"-range-library")
                checked("prepare equivalent actual 3rc bridge",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(converted),str(range_lib)]))
                run_app(launcher,range_lib)
                print("Actual owned bridge converted from verified contiguous 35c to equivalent invoke-interface/range; executed exact result")
            else:print("Actual D8 emitted invoke-interface/range and executed it")
            if not family:
                off,w,r=next((off,w,r) for off,w,r in calls if w[0]&255==0x72 and r[1]=="value")
                assert w[0]>>12==2
                wrong_id=ids.index((WRONG,"value"))
                bad=[
                    (mutation(actual_parts,rn,off,((w[0]&0xff00)|0x6e,w[1],w[2]),work/"wrong-opcode.apk"),"interface declaration requires exact invoke-interface"),
                    (mutation(actual_parts,rn,off,(w[0],wrong_id,w[2]),work/"concrete-as-interface.apk"),"interface requires a public apk-owned"),
                    (mutation(actual_parts,rn,off,((w[0]&0xfff)|0x1000,w[1],w[2]),work/"wrong-count.apk"),"interface invoke requires exact declaration and argument count"),
                    (mutation(actual_parts,rn,off,(0x0278,w[1],0xfffe),work/"bad-range.apk"),"invoke references a register outside its frame"),
                ]
                iname,_,_,_=find(original,GAUGE)
                without=[v for k,v in original.items() if k!=iname]
                bad.append((apk(work/"missing-interface.apk",{f"classes{'' if i==1 else i}.dex":v for i,v in enumerate(without,1)}),"interface has no exact apk-owned declaration"))
                default=compile_parts(work/"default-code",d8,False,False,True)
                _,default_member,_,_=find(default,GAUGE)
                bad.append((apk(work/"default-interface.apk",{n:(default_member if n==iname else d) for n,d in original.items()}),"interface requires exact public abstract"))
                for badapk,reason in bad:
                    cold=work/("refused-"+badapk.stem)
                    r=invoke([launcher,"prepare-managed","--trusted-owned-apk",str(badapk),str(cold)])
                    if r.returncode==0 or cold.exists() or reason not in combined(r).lower():
                        raise SystemExit("Unexpected cold interface control "+badapk.name+":\n"+combined(r))
                    r=invoke([launcher,"import","app",str(badapk),"--force"],env)
                    if r.returncode==0 or reason not in combined(r).lower() or payload.read_bytes()!=held or save.read_bytes()!=saved:
                        raise SystemExit("Unexpected interface replacement "+badapk.name+":\n"+combined(r))
                    print(badapk.name,"cold and forced refused, exact payload/save preserved")
                # Mutate a real interface receiver to the live Wrong object:
                # it has the same public signature but declares no interface.
                wrong_call=next((o,w) for o,w in ops if w[0]&255==0x6e and ids[w[1]]==(WRONG,"value"))
                t=read_types(root,read_strings(root))
                new_wrong=next((o,w) for o,w in ops if w[0]&255==0x22 and t[w[1]]==WRONG)
                reg=slots(wrong_call[1])[0]
                edge_call=next((o,w,r) for o,w,r in calls if r[1]=="value" and w[0]&255==0x72 and new_wrong[0]<o<wrong_call[0])
                if reg>=16 or new_wrong[1][0]>>8!=reg:raise SystemExit("Wrong receiver register not proved live")
                o,word,_=edge_call
                badapk=mutation(actual_parts,rn,o,(word[0],word[1],(word[2]&0xfff0)|reg),work/"wrong-receiver.apk")
                faultlib=work/"wrong-receiver-library"
                checked("prepare structurally exact wrong receiver control",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(badapk),str(faultlib)]))
                faultsave=faultlib/"saves"/"واجهة-🐟.bin";faultsave.write_bytes(saved)
                before=(faultlib/"payload"/"base.apk").read_bytes()
                r=invoke([launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(faultlib)})
                if r.returncode==0 or "does not implement exact selected interface" not in combined(r) or (faultlib/"payload"/"base.apk").read_bytes()!=before or faultsave.read_bytes()!=saved:
                    raise SystemExit("Wrong concrete receiver did not fail closed:\n"+combined(r))
                print("Actual unrelated receiver with same method signature refused; isolated payload/save unchanged")
            checked("force exact updated APK",invoke([launcher,"import","app",str(v2),"--force"],env))
            if payload.read_bytes()!=v2.read_bytes() or save.read_bytes()!=saved:raise SystemExit("Wrong exact replacement or save")
            run_app(launcher,lib,True);run_app(launcher,lib,True)
            print(name,"v2 exact archive SHA256",hashlib.sha256(v2.read_bytes()).hexdigest())
        print("ARMR_INTERFACE_DISPATCH_PASS exact ordinary and Activity-family interface dispatch, late allocation, null and wrong receiver, exact 35c/3rc semantics, cold/forced refusals and v2 Unicode saves")

if __name__=="__main__":main()
