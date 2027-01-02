#!/usr/bin/env python3
"""Real large-source Activity family: exact source-selected method/callback bodies."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import struct
import tempfile
from managed_range_app import checked,combined,invoke
from managed_multi_native_app import JAVA_STUBS
from object_identity_app import scan,mutation
from interface_dispatch_app import ROOT_OWNER,ACT,apk,manifest,find
from static_fields_app import read_strings,read_types

TOP="Lsample/armr/base/GrandBase;"
MID="Lsample/armr/mid/Middle;"
PLATFORM="Landroid/app/Activity;"
TOP_JAVA='''package sample.armr.base;
import android.app.Activity; import android.os.Bundle; import android.util.Log;
public class GrandBase extends Activity {
    protected int g;
    protected static int seed;
    static {seed=@SEED@;}
    protected GrandBase(){super();g=4;}
    public static int adjust(int x){return times(x)+seed;}
    private static int times(int x){return x*2;}
    public static String label(String s){return s;}
    public int calc(int n){return g+n;}
    public int stable(int n){return g+n;}
    public int hiddenVirtual(int n){System.loadLibrary("armr_never_load_owned_test");return -1;}
    public static void deadLoad(){System.loadLibrary("armr_never_load_owned_test");}
    public static native void deadNative();
    @Override protected void onCreate(Bundle state){super.onCreate(state);Log.i("FAMILY","base-create");}
    @Override protected void onStart(){super.onStart();Log.i("FAMILY","base-start");}
    @Override protected void onResume(){super.onResume();Log.i("FAMILY","base-resume");}
    @Override protected void onPause(){super.onPause();Log.i("FAMILY","base-pause");}
    @Override protected void onStop(){super.onStop();Log.i("FAMILY","base-stop");}
    @Override protected void onDestroy(){super.onDestroy();Log.i("FAMILY","base-destroy");}
    @DEAD@
}
'''
MID_JAVA='''package sample.armr.mid;
import sample.armr.base.GrandBase; import android.os.Bundle; import android.util.Log;
public class Middle extends GrandBase {
    protected int m;
    protected static int mid;
    static {mid=seed+2;}
    protected Middle(){super();m=5;}
    @Override public int calc(int n){return super.calc(n)+m;}
    public int fromSuper(int n){return super.calc(n);}
    @Override protected void onCreate(Bundle state){super.onCreate(state);Log.i("FAMILY","middle-create");}
    @Override protected void onStart(){super.onStart();Log.i("FAMILY","middle-start");}
    @Override protected void onResume(){@MID_RESUME@ Log.i("FAMILY","middle-resume");}
    @Override protected void onStop(){super.onStop();Log.i("FAMILY","middle-stop");}
    @Override protected void onDestroy(){super.onDestroy();Log.i("FAMILY","middle-destroy");}
}
'''
ROOT_JAVA='''package sample.armr.dispatch;
import sample.armr.mid.Middle; import sample.armr.base.GrandBase;
import android.os.Bundle; import android.util.Log;
public final class EntryActivity extends Middle {
    private int r;
    private static int leaf;
    static {leaf=mid+3;}
    public EntryActivity(){super();r=3;}
    @Override public int calc(int n){return super.calc(n)+r;}
    @Override public int hiddenVirtual(int n){return 100+n;}
    @Override protected void onCreate(Bundle state){
        super.onCreate(state);
        @EXTRA@
        GrandBase symbol=this;
        if (symbol.hiddenVirtual(5)==105 && symbol.calc(3)==15 && super.calc(3)==12
                && fromSuper(3)==7 && stable(2)==6 && adjust(5)==@ADJUST@
                && leaf==@LEAF@ && r==3 && g==4 && m==5) {
            Log.i("FAMILY",label("@MARKER@"));
        }
        Log.i("FAMILY","leaf-create");
    }
    @Override protected void onResume(){super.onResume();Log.i("FAMILY","leaf-resume");finish();}
    @Override protected void onDestroy(){super.onDestroy();Log.i("FAMILY","leaf-destroy");}
    @EXTERNAL@
}
'''
def compile_parts(work,d8,variant="base"):
    work.mkdir()
    files=dict(JAVA_STUBS)
    files["android/app/Activity.java"]="package android.app; public class Activity {public Activity(){} protected void onCreate(android.os.Bundle b){} protected void onStart(){} protected void onResume(){} protected void onPause(){} protected void onStop(){} protected void onDestroy(){} protected void onActivityResult(int r,int c,android.content.Intent i){} public void finish(){}}"
    files["android/content/Intent.java"]="package android.content;public class Intent {}"
    updated=variant=="update";seed=11 if updated else 7
    files["sample/armr/base/GrandBase.java"]=TOP_JAVA.replace("@SEED@",str(seed)).replace("@DEAD@"," ".join(f"public static int dormant{i}(int n){{return n+{i};}}" for i in range(52)))
    files["sample/armr/mid/Middle.java"]=MID_JAVA.replace("@MID_RESUME@","" if variant=="missing-super" else "super.onResume();")
    extra={"dead-load":"if(state!=null) deadLoad();","dead-native":"if(state!=null) deadNative();","dead-virtual-super":"if(state!=null) super.hiddenVirtual(1);","double-super":"super.onCreate(state);"}.get(variant,"")
    files[f"{ROOT_OWNER}/EntryActivity.java"]=ROOT_JAVA.replace("@EXTRA@",extra).replace("@ADJUST@",str(10+seed)).replace("@LEAF@",str(seed+5)).replace("@MARKER@","updated selective family result" if updated else "exact selective family result").replace("@EXTERNAL@","@Override protected void onActivityResult(int r,int c,android.content.Intent i){super.onActivityResult(r,c,i);}" if variant=="unmodeled-callback" else "")
    sources=[]
    for n,body in files.items():
        p=work/n;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(body,encoding="utf-8");sources.append(p)
    compiled=work/"class";compiled.mkdir()
    javac=["javac"] if shutil.which("javac") else ["java","-m","jdk.compiler/com.sun.tools.javac.Main"]
    checked("javac selective superclass fixture",invoke([*javac,"-source","8","-target","8","-Xlint:-options","-g:none","-d",str(compiled),*map(str,sources)]))
    groups=[[compiled/ROOT_OWNER/"EntryActivity.class"],[compiled/"sample/armr/mid/Middle.class"],[compiled/"sample/armr/base/GrandBase.class"]]
    if updated:groups.reverse()
    parts={}
    for i,g in enumerate(groups,1):
        out=work/f"dex{i}";out.mkdir()
        checked("D8 separate superclass declaration",invoke(["java","-cp",str(d8),"com.android.tools.r8.D8","--release","--min-api","26","--no-desugaring","--output",str(out),*map(str,g)]))
        parts[f"classes{'' if i==1 else i}.dex"]=(out/"classes.dex").read_bytes()
    return parts

def proof(parts):
    rn,r,rd,ri=find(parts,ACT);mn,m,md,mi=find(parts,MID);tn,t,td,ti=find(parts,TOP)
    top=td[TOP]
    assert len(top)>51 and len([n for n in top if n.startswith("dormant")])==52
    for name in ("deadLoad","hiddenVirtual"):
        assert any(w[0]&255==0x71 and ti[w[1]]==("Ljava/lang/System;","loadLibrary") for _,w in scan(t,top[name][1]))
    assert top["deadNative"][0]&0x100 and top["deadNative"][1]==0
    calls=[(o,w,ri[w[1]]) for o,w in scan(r,rd[ACT]["onCreate"][1]) if w[0]&255 in (0x6e,0x6f,0x70,0x71,0x74,0x75,0x76,0x77)]
    assert any(w[0]&255 in (0x6e,0x74) and symbol==(TOP,"hiddenVirtual") for _,w,symbol in calls),calls
    inherited=[(o,w,symbol) for o,w,symbol in calls if symbol[1] in ("adjust","label")]
    assert len(inherited)==2 and all(w[0]&255 in (0x71,0x77) for _,w,_ in inherited)
    assert any(symbol[0] in (ACT,MID) for _,_,symbol in inherited),"D8 did not retain a symbolic inherited static reference"
    assert "onStart" not in rd[ACT] and "onPause" not in rd[ACT] and "onStart" in md[MID] and "onPause" in td[TOP]
    print(f"Actual {tn} GrandBase source declarations={len(top)}, 52 dormant static bodies, original dead native and unsupported load/symbolic-override declarations; inherited static references {[(symbol,hex(w[0]&255)) for _,w,symbol in inherited]}; {rn}/{mn} actual inherited callback roots")
    return rn,rd,ri,calls

ORDER=["base-create","middle-create",None,"leaf-create","base-start","middle-start","base-resume","middle-resume","leaf-resume","base-pause","base-stop","middle-stop","base-destroy","middle-destroy","leaf-destroy"]
def execute(launcher,lib,updated=False):
    out=combined(checked("real selected family launch",invoke([launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(lib)})))
    expected=[f'android_log_info tag="FAMILY" message="{n if n is not None else ("updated selective family result" if updated else "exact selective family result")}"' for n in ORDER]
    actual=[line for line in out.splitlines() if line.startswith('android_log_info tag="FAMILY"')]
    if actual!=expected or "phase=destroyed_after_finish" not in out:
        raise SystemExit("Actual family execution/ordered lifecycle mismatch:\n"+out)
    print(" | ".join(n if n is not None else ("updated exact typed result" if updated else "exact selected typed result") for n in ORDER)+"; actual destroyed lifecycle")

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("armr",type=Path);p.add_argument("--d8-classpath",required=True,type=Path);p.add_argument("--legacy-armr",type=Path)
    args=p.parse_args();launcher=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp)
        variants={}
        for kind in ("base","update","dead-load","dead-native","dead-virtual-super","unmodeled-callback","double-super","missing-super"):
            variants[kind]=compile_parts(work/(kind+"-code"),d8,kind)
        original=apk(work/"family.apk",variants["base"]);updated=apk(work/"family-v2.apk",variants["update"],2)
        rn,rd,ri,calls=proof(variants["base"]);proof(variants["update"])
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),"inspect-routes",str(original)]))
            assert "managed_pilot=not_admitted" in old,old
            print("Previous exact package",next(l for l in old.splitlines() if l.startswith("managed_pilot=")))
        inspected=combined(checked("inspect actual selected family",invoke([launcher,"inspect-routes",str(original)])))
        line=next(l for l in inspected.splitlines() if l.startswith("managed_pilot="))
        assert "layout_candidate" in line and "checked_method_bodies=" in line,line
        checked_bodies=int(line.split("checked_method_bodies=",1)[1].split()[0])
        assert 0<checked_bodies<=64 and checked_bodies<68,line
        print("Actual bounded checked executable body receipt:",line)
        lib=work/"library";checked("prepare actual large-source selected family",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(original),str(lib)]))
        execute(launcher,lib);execute(launcher,lib)
        payload=lib/"payload"/"base.apk";held=payload.read_bytes();save=lib/"saves"/"العائلة-🌿.bin";save.write_bytes(b"selected-family\x00\xff");saved=save.read_bytes()
        env={**os.environ,"ARMR_HOME":str(lib)}
        bad=[]
        for kind,reason in (("dead-load","base body cannot call native provider"),("dead-native","selected activity family body is outside bounded exact abi: sample/armr/base/grandbase.deadnative()v"),("dead-virtual-super","base body cannot call native provider"),("unmodeled-callback","unsupported activity task/component lifecycle callback")):
            bad.append((apk(work/(kind+".apk"),variants[kind]),reason))
        so,sw,ss=next((o,w,symbol) for o,w,symbol in calls if symbol[1]=="adjust")
        assert sw[0]&255==0x71
        corrupted=mutation({"AndroidManifest.xml":manifest(1),**variants["base"]},rn,so,[(sw[0]&0xff00)|0x6e],work/"static-as-virtual.apk")
        bad.append((corrupted,"private virtual helper"))
        for f,reason in bad:
            cold=work/("refused-"+f.stem)
            res=invoke([launcher,"prepare-managed","--trusted-owned-apk",str(f),str(cold)])
            if res.returncode==0 or cold.exists() or reason not in combined(res).lower():
                raise SystemExit("Wrong actual selected family refusal "+f.name+":\n"+combined(res))
            res=invoke([launcher,"import","app",str(f),"--force"],env)
            if res.returncode==0 or reason not in combined(res).lower() or payload.read_bytes()!=held or save.read_bytes()!=saved:
                raise SystemExit("Selected family replacement changed exact original payload/save:\n"+combined(res))
            print(f.name,"cold and forced refused; exact original payload/save retained")
        for kind,reason in (("double-super","once-only super call"),("missing-super","SuperNotCalledException")):
            f=apk(work/(kind+".apk"),variants[kind]);fault=work/(kind+"-library")
            checked("prepare exact dynamic lifecycle control",invoke([launcher,"prepare-managed","--trusted-owned-apk",str(f),str(fault)]))
            fs=fault/"saves"/save.name;fs.write_bytes(saved);prior=(fault/"payload"/"base.apk").read_bytes()
            res=invoke([launcher,"run","app","--wait","--trusted-owned-apk"],{**os.environ,"ARMR_HOME":str(fault)})
            if res.returncode==0 or reason.lower() not in combined(res).lower() or fs.read_bytes()!=saved or (fault/"payload"/"base.apk").read_bytes()!=prior:
                raise SystemExit("Selected family lifecycle fault not refused:\n"+combined(res))
            print(f.name,"isolated actual lifecycle failure; exact payload/save retained")
        checked("force exact family update",invoke([launcher,"import","app",str(updated),"--force"],env))
        assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved
        execute(launcher,lib,True);execute(launcher,lib,True)
        print("v2 exact archive SHA256",hashlib.sha256(updated.read_bytes()).hexdigest())
    print("ARMR_SELECTIVE_ACTIVITY_FAMILY_PASS actual large base source declarations, dead unsupported symbolic ancestor, inherited static and real virtual/super selection, constructors/init/callbacks, exact refusals and updated Unicode save")
if __name__=="__main__":main()
