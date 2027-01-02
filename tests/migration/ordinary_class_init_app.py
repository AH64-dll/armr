#!/usr/bin/env python3
"""Actual self-authored D8 ordinary direct-base primitive static initialization."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import struct
import tempfile
from managed_range_app import checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from interface_dispatch_app import ROOT_OWNER, ACT, apk, manifest
from ordinary_virtual_dispatch_app import verified_mutation
from ordinary_inherited_layout_app import owner_part
from delegated_constructor_arrays_app import scan

OWNER=ROOT_OWNER
BASE=f'L{OWNER}/RackBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
FRESH_BASE=f'L{OWNER}/FreshBase;'
FRESH=f'L{OWNER}/FreshLeaf;'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class RackBase {
    public static int seed=@SEED@, initialized, total, hidden;
    public static final int frozen;
    public static long wide=4294967298L;
    @BASE_EXTRA@
    static {initialized++;total=seed*3;frozen=total+1;hidden=seed+4;@BASE_INIT@}
    public final int id;
    protected RackBase(int n){super();id=n;}
    public int read(){return total+id;}
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends RackBase {
    public static int seen,hidden;
    static {seen=total+7;hidden=RackBase.hidden+10;@METER_INIT@}
    public Meter(int n){super(n);}
    public int marker(){return seen;}
}'''
GAUGE_JAVA='''package sample.armr.dispatch;
public final class Gauge extends RackBase {
    public static int seen;
    static {seen=RackBase.total+5;}
    public Gauge(int n){super(n);}
}'''
FRESH_BASE_JAVA='''package sample.armr.dispatch;
public abstract class FreshBase {
    public static int count,value;
    static {count++;value=41;}
    protected FreshBase(){super();}
}'''
FRESH_JAVA='''package sample.armr.dispatch;
public final class FreshLeaf extends FreshBase {
    public static int observed;
    static {observed=FreshBase.value+3;}
    public FreshLeaf(){super();}
}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        int inherited=Meter.total;
        if(inherited==@BASE_TOTAL@ && RackBase.initialized==1 && Gauge.total==inherited
            && RackBase.frozen==@FROZEN@ && RackBase.hidden==@BASE_HIDDEN@ && RackBase.wide==4294967298L){
            // Only the declaring base is initialized by Meter.total. Change
            // inherited state before Meter's first own-static active use.
            RackBase.total=100+RackBase.seed;
            if(Meter.seen==@METER_SEEN@ && Meter.hidden==@METER_HIDDEN@ && RackBase.hidden==@BASE_HIDDEN@){
                Meter.total=120+RackBase.seed;
                Gauge g=new Gauge(9);Meter m=new Meter(5);Meter second=new Meter(6);
                // FreshLeaf construction is the first active use of either
                // Fresh class, so its own initializer must see its parent.
                FreshLeaf f=new FreshLeaf();
                if(Gauge.seen==@GAUGE_SEEN@ && Meter.total==@TOTAL@ && RackBase.total==@TOTAL@
                    && m.read()==@READ@ && second.read()==@READ2@ && g.read()==@GREAD@
                    && m.id==5 && m.marker()==@METER_SEEN@ && RackBase.initialized==1
                    && FreshLeaf.observed==44 && FreshBase.count==1){
                    RackBase.total+=1;Meter.hidden+=1;
                    FreshLeaf another=new FreshLeaf();
                    if(m.read()==@READ2@ && Gauge.total==@TOTAL2@ && RackBase.hidden==@BASE_HIDDEN@
                        && Meter.hidden==@METER_HIDDEN2@ && FreshBase.count==1 && FreshLeaf.observed==44)
                        Log.i("ORDINARY_INIT","@MARKER@");
                }
            }
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("ORDINARY_INIT","destroy");}
}'''

def compile_parts(work,d8,updated=False,base_extra='',base_init='',meter_init=''):
    work.mkdir();seed=17 if updated else 11
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/RackBase.java']=BASE_JAVA.replace('@SEED@',str(seed)).replace('@BASE_EXTRA@',base_extra).replace('@BASE_INIT@',base_init)
    files[f'{OWNER}/Meter.java']=METER_JAVA.replace('@METER_INIT@',meter_init)
    files[f'{OWNER}/Gauge.java']=GAUGE_JAVA
    files[f'{OWNER}/FreshBase.java']=FRESH_BASE_JAVA
    files[f'{OWNER}/FreshLeaf.java']=FRESH_JAVA
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA
    vals={'BASE_TOTAL':seed*3,'FROZEN':seed*3+1,'BASE_HIDDEN':seed+4,'METER_SEEN':seed+107,'METER_HIDDEN':seed+14,'GAUGE_SEEN':seed+125,'TOTAL':seed+120,'READ':seed+125,'READ2':seed+126,'GREAD':seed+129,'TOTAL2':seed+121,'METER_HIDDEN2':seed+15,'MARKER':'updated ordinary initialization' if updated else 'exact ordinary initialization'}
    for key,val in vals.items():files[f'{OWNER}/EntryActivity.java']=files[f'{OWNER}/EntryActivity.java'].replace('@'+key+'@',str(val))
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary class init',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['RackBase','Gauge'],['Meter'],['FreshBase','FreshLeaf']]
    if updated:groups.reverse()
    parts={}
    for i,names in enumerate(groups,1):
        out=work/f'dex{i}';out.mkdir()
        checked('D8 exact class initializer parts',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),*(str(classes/OWNER/(name+'.class')) for name in names)]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts

def proof(parts):
    root=owner_part(parts,ACT);rn,r,rt,ri,rm,rf=root;rops=list(scan(r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    read=[rf[w[1]] for _,w in rops if w[0]&255==0x60];writes=[rf[w[1]] for _,w in rops if w[0]&255==0x67]
    assert read[0]==(METER,'total','I'),read
    assert {(BASE,'total','I'),(METER,'total','I'),(METER,'hidden','I')}<=set(writes),writes
    assert (BASE,'frozen','I') in read and (METER,'seen','I') in read and (GAUGE,'seen','I') in read
    first_fresh=next(at for at,w in rops if w[0]&255==0x22 and rt[w[1]]==FRESH)
    assert not any(at<first_fresh and w[0]&255 in range(0x60,0x6e) and rf[w[1]][0] in (FRESH,FRESH_BASE) for at,w in rops)
    for name in (BASE,METER,GAUGE,FRESH_BASE,FRESH):
        pn,d,types,refs,methods,fields=owner_part(parts,name)
        init=list(scan(d,methods[(name,'<clinit>','()V')]))
        static=[(w[0]&255,fields[w[1]]) for _,w in init if w[0]&255 in range(0x60,0x6e)]
        assert static and any(f[0]==name and op>=0x67 for op,f in static)
        if name==METER:assert any(op==0x60 and field[0] in (BASE,METER) and field[1]=='total' for op,field in static)
        if name==FRESH:assert any(op==0x60 and field==(FRESH_BASE,'value','I') for op,field in static)
        print('actual D8 initializer',name,static)
    print('actual root first inherited symbolic leaf read, exact base/leaf hidden writes, fresh construction before own static access',read,writes)
    return root,rops

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual ordinary class initialization launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated ordinary initialization' if updated else 'exact ordinary initialization'
    expected=[f'android_log_info tag="ORDINARY_INIT" message="{m}"' for m in (marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="ORDINARY_INIT"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:raise SystemExit('actual ordinary class initialization mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);args=p.parse_args()
    armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'ordinary-init.apk',parts);updated=apk(work/'ordinary-init-v2.apk',changed,2);assert original.read_bytes()!=updated.read_bytes()
        (rn,r,rt,ri,rm,rf),rops=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]))
            assert 'managed_pilot=not_admitted' in old,old;print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect ordinary init',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare ordinary init',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]));execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'ordinary-class-init\x00\xff';save.write_bytes(saved);env={**os.environ,'ARMR_HOME':str(lib)}
        reason='ordinary inherited base requires an exact abstract direct Object class'
        invalid=[('base-static-reference','public static Meter forbidden;','','',reason),('base-static-array','public static int[] forbidden;','','',reason),('base-volatile','public static volatile int forbidden;','','',reason),('base-wide-static-method','public static long bad(long n){return n;}','','',reason),('descendant-read','','total+=Meter.seen;','','class initializer may access only its own static fields or an ancestor symbol'),('sibling-symbol','','','seen+=Gauge.total;','class initializer may access only its own static fields or an ancestor symbol'),('ancestor-write','','','RackBase.total=3;','class initializer may only read a verified base static field'),('base-allocation','','new FreshLeaf();','','ordinary abstract base initializer cannot allocate or invoke constructors')]
        controls=[]
        for name,extra,base_init,meter_init,why in invalid:
            badparts=compile_parts(work/name,d8,base_extra=extra,base_init=base_init,meter_init=meter_init);controls.append((name,apk(work/(name+'.apk'),badparts),why))
        allparts={'AndroidManifest.xml':manifest(1),**parts}
        at,w=next((at,w) for at,w in rops if w[0]&255==0x67 and rf[w[1]]==(BASE,'total','I'))
        controls.append(('final-write',verified_mutation(allparts,rn,at+2,[rf.index((BASE,'frozen','I'))],work/'final-write.apk'),'final static field write outside its declaring class initializer'))
        controls.append(('opposite-staticness',verified_mutation(allparts,rn,at+2,[rf.index((METER,'id','I'))],work/'opposite-staticness.apk'),'selected static field lacks an exact static declaration'))
        for name,bad,why in controls:
            cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or why.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or why.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        badparts=compile_parts(work/'failing-init',d8,base_init='int zero=seed-seed;total=7/zero;')
        bad=apk(work/'failing-init.apk',badparts);isolated=work/'isolated-failing-init';checked('prepare ordinary runtime failure',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]))
        held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
        out=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
        if out.returncode==0 or 'ArithmeticException' not in combined(out) or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong isolated init failure:\n'+combined(out))
        print('failing-base-init isolated actual runtime refused; exact payload/save retained')
        checked('update reordered ordinary initialization',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved;execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_CLASS_INIT_PASS exact declaring-owner primitive static initialization, no symbolic leaf init, parent before leaf, per-launch reset, transactional refusals and update/save')
if __name__=='__main__':main()
