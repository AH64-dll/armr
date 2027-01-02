#!/usr/bin/env python3
"""Self-authored D8 ordinary class initializer read-only primitive helper composition."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import tempfile
from managed_range_app import checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from interface_dispatch_app import ROOT_OWNER, ACT, apk, manifest
from ordinary_inherited_layout_app import owner_part
from delegated_constructor_arrays_app import scan

OWNER=ROOT_OWNER
BASE=f'L{OWNER}/RackBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class RackBase {
    public static int seed=@SEED@, count,early,later,result;
    public static final int fixed;
    static {count++;early=peek();later=seed+1;result=compute(seed);fixed=result+1;@BASE_INIT@}
    public final int id;
    protected RackBase(int n){super();id=n;}
    public int read(){return result+id;}
    public static int peek(){return later;}
    public static int nested(int n){return n*2+seed;}
    public static int compute(int n){@COMPUTE@}
    @BASE_EXTRA@
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends RackBase {
    public static int start, seen, countMeter;
    static {start=3;countMeter++;seen=compose(4);@METER_INIT@}
    public Meter(int n){super(n);}
    public static int local(){return start;}
    public static int compose(int n){@METER_COMPOSE@}
}'''
GAUGE_JAVA='''package sample.armr.dispatch;
public final class Gauge extends RackBase {
    public static int seen;
    static {seen=own(9);}
    public Gauge(int n){super(n);}
    public static int own(int n){return result+n;}
}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Meter m=new Meter(5); // first active use of this hierarchy
        if(RackBase.count==1 && RackBase.early==0 && RackBase.later==@LATER@
            && RackBase.result==@RESULT@ && RackBase.fixed==@FIXED@ && Meter.seen==@METER_SEEN@
            && Meter.start==3 && Meter.countMeter==1 && m.read()==@READ1@){
            RackBase.result+=2;
            Gauge g=new Gauge(9);
            Meter second=new Meter(6);
            if(Gauge.seen==@GAUGE_SEEN@ && Meter.seen==@METER_SEEN@
                && RackBase.count==1 && Meter.countMeter==1 && RackBase.fixed==@FIXED@
                && RackBase.compute(RackBase.seed)==@RESULT@ && Gauge.own(1)==@OWN@
                && m.read()==@READ2@ && g.read()==@READG@ && second.read()==@READS@)
                Log.i("INIT_HELPERS","@MARKER@");
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("INIT_HELPERS","destroy");}
}'''

def compile_parts(work,d8,updated=False,base_init='',base_extra='',compute='return nested(n)+peek();',meter_init='',meter_compose='return RackBase.result+n+local();'):
    work.mkdir();seed=17 if updated else 11;result=4*seed+1
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/RackBase.java']=BASE_JAVA.replace('@SEED@',str(seed)).replace('@BASE_INIT@',base_init).replace('@BASE_EXTRA@',base_extra).replace('@COMPUTE@',compute)
    files[f'{OWNER}/Meter.java']=METER_JAVA.replace('@METER_INIT@',meter_init).replace('@METER_COMPOSE@',meter_compose)
    files[f'{OWNER}/Gauge.java']=GAUGE_JAVA
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA
    vals={'LATER':seed+1,'RESULT':result,'FIXED':result+1,'METER_SEEN':result+7,'READ1':result+5,'GAUGE_SEEN':result+11,'OWN':result+3,'READ2':result+7,'READG':result+11,'READS':result+8,'MARKER':'updated initializer helpers' if updated else 'exact initializer helpers'}
    for key,val in vals.items():files[f'{OWNER}/EntryActivity.java']=files[f'{OWNER}/EntryActivity.java'].replace('@'+key+'@',str(val))
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac initializer helper fixture',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['RackBase'],['Meter'],['Gauge']]
    if updated:groups.reverse()
    parts={}
    for i,names in enumerate(groups,1):
        out=work/f'dex{i}';out.mkdir()
        checked('D8 exact initializer helper parts',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),*(str(classes/OWNER/(name+'.class')) for name in names)]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts

def proof(parts):
    for owner,wanted in [(BASE,[(BASE,'peek','()I'),(BASE,'compute','(I)I')]),(METER,[(METER,'compose','(I)I')]),(GAUGE,[(GAUGE,'own','(I)I')])]:
        pn,d,types,refs,methods,fields=owner_part(parts,owner)
        ops=list(scan(d,methods[(owner,'<clinit>','()V')]))
        calls=[refs[w[1]] for _,w in ops if w[0]&255 in (0x71,0x77)];assert calls==wanted,(owner,calls)
        assert sum(w[0]&255==0x0a for _,w in ops)==len(wanted)
        print('actual D8 initializer',owner,'same-class int invocations',calls)
    bn,bd,bt,bi,bm,bf=owner_part(parts,BASE)
    nested=[bi[w[1]] for _,w in scan(bd,bm[(BASE,'compute','(I)I')]) if w[0]&255 in (0x71,0x77)];assert nested==[(BASE,'nested','(I)I'),(BASE,'peek','()I')],nested
    assert (BASE,'later','I') in [bf[w[1]] for _,w in scan(bd,bm[(BASE,'peek','()I')]) if w[0]&255==0x60]
    mn,md,mt,mi,mm,mf=owner_part(parts,METER)
    assert (BASE,'result','I') in [mf[w[1]] for _,w in scan(md,mm[(METER,'compose','(I)I')]) if w[0]&255==0x60]
    gn,gd,gt,gi,gm,gf=owner_part(parts,GAUGE)
    assert any(f[1:] == ('result','I') for f in [gf[w[1]] for _,w in scan(gd,gm[(GAUGE,'own','(I)I')]) if w[0]&255==0x60])
    print('actual nested compute and default/Ready parent static reads; helper bodies read-only',nested)

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual ordinary initializer helper launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated initializer helpers' if updated else 'exact initializer helpers'
    expected=[f'android_log_info tag="INIT_HELPERS" message="{m}"' for m in (marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="INIT_HELPERS"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:raise SystemExit('actual ordinary initializer helper mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);args=p.parse_args()
    armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'init-helpers.apk',parts);updated=apk(work/'init-helpers-v2.apk',changed,2);assert original.read_bytes()!=updated.read_bytes();proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old;print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect initializer helpers',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare initializer helpers',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]));execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'ordinary-init-helpers\x00\xff';save.write_bytes(saved);env={**os.environ,'ARMR_HOME':str(lib)}
        wanted='ordinary initializer requires exact same-class primitive'
        invalid=[
            ('foreign-initializer',{'base_init':'result=Gauge.own(seed);'},wanted),
            ('inherited-initializer-alias',{'meter_init':'seen=Meter.compute(start);'},wanted),
            ('foreign-nested',{'compute':'return Gauge.own(n);'},wanted),
            ('foreign-static-read',{'compute':'return Meter.seen+n;'},'ordinary initializer helper may only read own or exact Ready direct-base primitive static fields'),
            ('helper-write',{'compute':'result++;return n;'},'ordinary initializer composition unsupported opcode'),
            ('ancestor-write',{'meter_compose':'RackBase.result=7;return n;'},'ordinary initializer composition unsupported opcode'),
            ('helper-allocation',{'compute':'new Meter(n);return n;'},'ordinary initializer composition unsupported opcode'),
            ('helper-cycle',{'compute':'return n==0?0:compute(n-1);'},'ordinary initializer helper graph has a recursive cycle'),
            ('helper-handlers',{'compute':'try{return seed/n;}catch(ArithmeticException e){return 0;}'},'ordinary initializer composition requires exact same-owner static code without handlers'),
            ('void-helper',{'base_extra':'public static void nothing(){}','base_init':'nothing();'},wanted),
            ('host-helper',{'compute':'android.util.Log.i("BAD","unmodeled effect");return n;'},'ordinary initializer composition unsupported opcode'),
        ]
        for name,kwargs,why in invalid:
            bad=apk(work/(name+'.apk'),compile_parts(work/name,d8,**kwargs));cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or why.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or why.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        bad=apk(work/'failing-helper.apk',compile_parts(work/'failing-helper',d8,compute='int zero=seed-seed;return n/zero;'))
        isolated=work/'isolated-failing-helper';checked('prepare initializer helper arithmetic failure',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]));held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
        out=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
        if out.returncode==0 or 'ArithmeticException' not in combined(out) or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong isolated helper arithmetic failure:\n'+combined(out))
        print('failing-initializer-helper isolated actual runtime refused; exact payload/save retained')
        checked('update reordered initializer helpers',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved;execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_INIT_HELPERS_PASS exact same-class read-only primitive initializer helpers, nested computation, default/Ready parent reads, class state and transactional refusals/update/save')
if __name__=='__main__':main()
