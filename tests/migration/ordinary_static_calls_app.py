#!/usr/bin/env python3
"""Actual self-authored D8 ordinary primitive static calls and class initialization."""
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
from ordinary_virtual_dispatch_app import verified_mutation, access_offset
from ordinary_inherited_layout_app import owner_part
from delegated_constructor_arrays_app import scan

OWNER=ROOT_OWNER
BASE=f'L{OWNER}/RackBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class RackBase {
    public static int seed=@SEED@, count,total;
    static {count++;total=seed*3;@INIT@}
    public final int id;
    protected RackBase(int n){super();id=n;}
    public int read(){return total+id;}
    public static int delta(int n){return n*2;}
    public static int score(int n){return total+RackBase.delta(n);}
    public static final int fixed(int n){return total+n;}
    public static void plus(int n){total+=n;}
    public static int hidden(int n){return total-n;}
    public static int sum5(int a,int b,int c,int d,int e){return total+a+b+c+d+e;}
    @EXTRA@
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends RackBase {
    public static int seen;
    static {seen=RackBase.total+7;}
    public Meter(int n){super(n);}
    public static int hidden(int n){return seen+n;}
}'''
GAUGE_JAVA='''package sample.armr.dispatch;
public final class Gauge extends RackBase {
    public static int seen;
    static {seen=RackBase.total+5;}
    public Gauge(int n){super(n);}
    public static int own(int n){return seen+n;}
}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        int a=Meter.score(3);
        if(a==@FIRST@ && RackBase.count==1 && RackBase.total==@START@){
            // All these calls resolve to the declaring base. Neither leaf
            // should be initialized (their later own methods observe mutations).
            RackBase.plus(4);Gauge.plus(2);
            if(Gauge.score(2)==@SECOND@ && RackBase.score(1)==@THIRD@
                && RackBase.hidden(1)==@BASE_HIDDEN@ && Meter.fixed(2)==@FIXED@
                && Gauge.sum5(1,2,3,4,5)==@SUM@){
                // This exact hiding declaration initializes Meter only now.
                if(Meter.hidden(5)==@METER_HIDDEN@ && Meter.seen==@METER_SEEN@){
                    Meter.plus(4);
                    // Ordinary leaf-only legacy exact static helper initializes Gauge.
                    if(Gauge.own(1)==@GAUGE_OWN@ && Gauge.seen==@GAUGE_SEEN@
                        && Gauge.hidden(2)==@GAUGE_HIDDEN@ && Meter.fixed(0)==@FINAL_TOTAL@){
                        Meter m=new Meter(5);Gauge g=new Gauge(9);
                        if(m.read()==@READ_M@ && g.read()==@READ_G@ && RackBase.count==1
                            && Meter.seen==@METER_SEEN@ && Gauge.seen==@GAUGE_SEEN@
                            && RackBase.total==@FINAL_TOTAL@)
                            Log.i("STATIC_CALLS","@MARKER@");
                    }
                }
            }
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("STATIC_CALLS","destroy");}
}'''

def compile_parts(work,d8,updated=False,extra='',init=''):
    work.mkdir();seed=17 if updated else 11;start=seed*3
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/RackBase.java']=BASE_JAVA.replace('@SEED@',str(seed)).replace('@EXTRA@',extra).replace('@INIT@',init)
    files[f'{OWNER}/Meter.java']=METER_JAVA
    files[f'{OWNER}/Gauge.java']=GAUGE_JAVA
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA
    vals={'START':start,'FIRST':start+6,'SECOND':start+10,'THIRD':start+8,'BASE_HIDDEN':start+5,'FIXED':start+8,'SUM':start+21,'METER_HIDDEN':start+18,'METER_SEEN':start+13,'GAUGE_OWN':start+16,'GAUGE_SEEN':start+15,'GAUGE_HIDDEN':start+8,'FINAL_TOTAL':start+10,'READ_M':start+15,'READ_G':start+19,'MARKER':'updated static calls' if updated else 'exact static calls'}
    for key,val in vals.items():files[f'{OWNER}/EntryActivity.java']=files[f'{OWNER}/EntryActivity.java'].replace('@'+key+'@',str(val))
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary static calls',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['RackBase'],['Meter'],['Gauge']]
    if updated:groups.reverse()
    parts={}
    for i,names in enumerate(groups,1):
        out=work/f'dex{i}';out.mkdir()
        checked('D8 exact static method parts',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),*(str(classes/OWNER/(name+'.class')) for name in names)]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts

def proof(parts):
    root=owner_part(parts,ACT);rn,r,rt,ri,rm,rf=root
    rops=list(scan(r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    calls=[ri[w[1]] for _,w in rops if w[0]&255 in (0x71,0x77)]
    ordinary=[c for c in calls if c[0] in (BASE,METER,GAUGE)]
    assert ordinary[0]==(METER,'score','(I)I'),ordinary
    assert {(BASE,'plus','(I)V'),(GAUGE,'plus','(I)V'),(GAUGE,'score','(I)I'),(BASE,'score','(I)I'),(BASE,'hidden','(I)I'),(METER,'hidden','(I)I'),(GAUGE,'hidden','(I)I'),(METER,'fixed','(I)I'),(GAUGE,'sum5','(IIIII)I'),(METER,'plus','(I)V'),(GAUGE,'own','(I)I')}<=set(ordinary),ordinary
    bn,bd,bt,bi,bm,bf=owner_part(parts,BASE)
    static_nested=[bi[w[1]] for _,w in scan(bd,bm[(BASE,'score','(I)I')]) if w[0]&255 in (0x71,0x77)]
    assert static_nested==[(BASE,'delta','(I)I')],static_nested
    assert (BASE,'hidden','(I)I') in bm and (METER,'hidden','(I)I') in owner_part(parts,METER)[4]
    assert (GAUGE,'hidden','(I)I') not in owner_part(parts,GAUGE)[4] and (METER,'score','(I)I') not in owner_part(parts,METER)[4]
    print('actual D8 ordinary static aliases, declaring body, exact hidden and final methods, nested helper, five input words',ordinary,static_nested)
    return root,rops

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual ordinary static method launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated static calls' if updated else 'exact static calls'
    expected=[f'android_log_info tag="STATIC_CALLS" message="{m}"' for m in (marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="STATIC_CALLS"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:raise SystemExit('actual ordinary static calls mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);args=p.parse_args()
    armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'ordinary-static.apk',parts);updated=apk(work/'ordinary-static-v2.apk',changed,2);assert original.read_bytes()!=updated.read_bytes()
        (rn,r,rt,ri,rm,rf),rops=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old
            print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect ordinary static calls',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare ordinary static calls',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]));execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'ordinary-static-calls\x00\xff';save.write_bytes(saved);env={**os.environ,'ARMR_HOME':str(lib)}
        reason='ordinary inherited base requires an exact abstract direct Object class'
        invalid=[('wide-static','public static long bad(long n){return n;}','',reason),('reference-static','public static Meter bad(Meter m){return m;}','',reason),('array-static','public static Meter[] bad(Meter[] m){return m;}','',reason),('synchronized-static','public static synchronized int bad(){return 1;}','',reason),('private-static','private static int bad(){return 1;}','',reason),('initializer-foreign-invoke','','total=Gauge.own(seed);','ordinary initializer requires exact same-class primitive int static helper')]
        controls=[]
        for name,extra,init,why in invalid:
            badparts=compile_parts(work/name,d8,extra=extra,init=init);controls.append((name,apk(work/(name+'.apk'),badparts),why))
        allparts={'AndroidManifest.xml':manifest(1),**parts}
        call_at,w=next((at,w) for at,w in rops if w[0]&255 in (0x71,0x77) and ri[w[1]]==(METER,'score','(I)I'))
        badopcode=(w[0]&0xff00)|(0x6e if w[0]&255==0x71 else 0x74)
        controls.append(('wrong-static-opcode',verified_mutation(allparts,rn,call_at,[badopcode],work/'wrong-static-opcode.apk'),'ordinary inherited virtual requires public concrete exact typed ordinary declaration'))
        controls.append(('wrong-static-count',verified_mutation(allparts,rn,call_at+2,[ri.index((GAUGE,'sum5','(IIIII)I'))],work/'wrong-static-count.apk'),'helper argument count does not match declaration'))
        bn,bd,bt,bi,bm,bf=owner_part(parts,BASE);fa=access_offset(bd,bi,BASE,(BASE,'hidden','(I)I'),expected_flags=9);even=fa&~1;word=struct.unpack_from('<H',bd,even)[0]
        controls.append(('illegal-final-hide',verified_mutation(allparts,bn,even,[word|(0x10<<((fa-even)*8))],work/'illegal-final-hide.apk'),'ordinary inherited static has illegal final or inexact hiding declaration'))
        # DEX method_id proto_idx is separate from its name. Use the actual
        # Meter constructor's existing (I)V proto to form a malformed return-
        # only hiding declaration; all other bytes remain compiler output.
        mn,md,mt,mi,mm,mf=owner_part(parts,METER)
        _,moff=struct.unpack_from('<II',md,0x58)
        hide_ix=mi.index((METER,'hidden','(I)I'));ctor_ix=mi.index((METER,'<init>','(I)V'))
        proto=struct.unpack_from('<H',md,moff+8*ctor_ix+2)[0]
        assert proto!=struct.unpack_from('<H',md,moff+8*hide_ix+2)[0]
        controls.append(('return-only-hide',verified_mutation(allparts,mn,moff+8*hide_ix+2,[proto],work/'return-only-hide.apk'),'ordinary inherited static has illegal final or inexact hiding declaration'))
        for name,bad,why in controls:
            cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or why.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or why.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        # Exact compiler argument register is replaced with the Activity token,
        # leaving original method reference/opcode/input words unchanged.
        regs,inputs=struct.unpack_from('<HH',r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]);this=regs-inputs
        if w[0]&255==0x71:
            assert w[0]>>12==1 and this<16 and w[2]&15!=this
            new=(w[2]&0xfff0)|this
        else:
            assert w[0]>>8==1 and w[2]!=this
            new=this
        bad=verified_mutation(allparts,rn,call_at+4,[new],work/'wrong-static-argument.apk')
        isolated=work/'isolated-wrong-static-argument';checked('prepare static runtime refusal',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]))
        held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
        out=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
        if out.returncode==0 or 'wrong exact declared type' not in combined(out) or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong isolated static argument refusal:\n'+combined(out))
        print('wrong-static-argument isolated actual runtime refused; exact payload/save retained')
        checked('update reordered static methods',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved;execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_STATIC_CALLS_PASS exact declaring primitive helper, inherited aliases and static hiding, class initialization timing, transactional refusals and update/save')
if __name__=='__main__':main()
