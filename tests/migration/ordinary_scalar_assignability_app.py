#!/usr/bin/env python3
"""Actual self-authored D8 scalar references to an admitted abstract app base."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import tempfile
from managed_range_app import checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from object_identity_app import mutation
from interface_dispatch_app import ROOT_OWNER, ACT, apk, manifest
from static_fields_app import read_fields, read_strings, read_types
from delegated_constructor_arrays_app import parsed, scan

OWNER=ROOT_OWNER
BASE=f'L{OWNER}/GaugeBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
HOLDER=f'L{OWNER}/Holder;'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class GaugeBase {
    public final int id;
    public int touches;
    protected GaugeBase(int n){super();id=n;touches=1;}
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends GaugeBase {
    public Meter(int n){super(n);} public int read(){return id+10;}
}'''
GAUGE_JAVA='''package sample.armr.dispatch;
public final class Gauge extends GaugeBase {
    public Gauge(int n){super(n);} public int read(){return id+20;}
}'''
HOLDER_JAVA='''package sample.armr.dispatch;
public final class Holder {
    public GaugeBase value;
    public Holder(){super();}
    public GaugeBase get(){return value;}
    public GaugeBase echo(GaugeBase x){return x;}
    public void set(GaugeBase x){value=x;}
    public void setMeter(Meter x){value=x;}
}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    private GaugeBase current;
    private static GaugeBase echo(GaugeBase x){return x;}
    private static GaugeBase[] unusedArray(GaugeBase[] x){return x;}
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Meter a=new Meter(@SEED@);Gauge g=new Gauge(31);Holder h=new Holder();
        Meter[] exact=new Meter[(a.id%2)+1];exact[0]=a;
        if(h.value!=null || current!=null){finish();return;}
        h.value=a;current=h.echo(h.get());
        GaugeBase base=echo(current);
        if(base==a && base instanceof GaugeBase && base instanceof Meter && !(base instanceof Gauge)
            && ((Meter)base).read()==@READ@ && base.id==@SEED@) {
            base.touches+=3;
            h.setMeter(a);h.set(g);GaugeBase b=h.get();current=b;
            if(b==g && current==g && b instanceof GaugeBase && b instanceof Gauge && !(b instanceof Meter)
                && ((Gauge)b).read()==51 && b.id==31 && b.touches==1 && a.touches==4){
                try {((Meter)b).read();Log.i("WRONG","sibling cast returned");}
                catch(ClassCastException expected){Log.i("SCALAR_ASSIGN","sibling cast caught");}
                h.set(null);current=h.get();GaugeBase none=current;
                if(none==null && !(none instanceof GaugeBase) && (Meter)none==null
                    && h.value==null && exact[0]==a && a.id==@SEED@ && a.touches==4)
                    Log.i("SCALAR_ASSIGN","@MARKER@");
            }
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("SCALAR_ASSIGN","destroy");}
}'''

def compile_parts(work,d8,update=False,static_base=False):
    work.mkdir();seed=17 if update else 11
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/GaugeBase.java']=BASE_JAVA
    files[f'{OWNER}/Meter.java']=METER_JAVA
    files[f'{OWNER}/Gauge.java']=GAUGE_JAVA
    files[f'{OWNER}/Holder.java']=HOLDER_JAVA
    entry=ENTRY_JAVA.replace('@SEED@',str(seed)).replace('@READ@',str(seed+10)).replace('@MARKER@','updated scalar assignability' if update else 'exact scalar assignability')
    if static_base:entry=entry.replace('private GaugeBase current;','private GaugeBase current;private static GaugeBase forbidden;')
    files[f'{OWNER}/EntryActivity.java']=entry
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir()
    javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary base references',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['GaugeBase','Gauge'],['Meter'],['Holder']]
    if update:groups.reverse()
    parts={}
    for i,names in enumerate(groups,1):
        out=work/f'dex{i}';out.mkdir()
        checked('D8 exact class part',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),*map(str,[classes/OWNER/(name+'.class') for name in names])]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts

def owner_part(parts,owner):
    for name,data in parts.items():
        types,ids,methods=parsed(data)
        if any(k[0]==owner for k in methods):
            return name,data,types,ids,methods,read_fields(data,read_strings(data),types)
    raise AssertionError(owner)
def proof(parts):
    root=owner_part(parts,ACT);rn,data,types,ids,m,fields=root
    ops=list(scan(data,m[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    casts=[types[w[1]] for _,w in ops if w[0]&255==0x1f]
    tests=[types[w[1]] for _,w in ops if w[0]&255==0x20]
    assert {METER,GAUGE}<=set(casts) and {BASE,METER,GAUGE}<=set(tests),(casts,tests)
    assert (HOLDER,'value',BASE) in fields and (ACT,'current',BASE) in fields
    assert { (HOLDER,'set',f'({BASE})V'),(HOLDER,'echo',f'({BASE}){BASE}'),(HOLDER,'get',f'(){BASE}'),(ACT,'echo',f'({BASE}){BASE}') }<=set(ids)
    assert ['['+METER]==[types[w[1]] for _,w in ops if w[0]&255==0x23]
    print('actual D8 scalar base field/argument/return identities, independent concrete array; instanceof',tests,'casts',casts)
    return root,ops
def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual scalar base assignment launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated scalar assignability' if updated else 'exact scalar assignability'
    expected=[f'android_log_info tag="SCALAR_ASSIGN" message="{m}"' for m in ('sibling cast caught',marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="SCALAR_ASSIGN"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:
        raise SystemExit('Actual scalar assignability mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))
def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path)
    args=p.parse_args();armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'scalar.apk',parts);updated=apk(work/'scalar-v2.apk',changed,2)
        (rn,r,rt,ri,rm,rf),rops=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old
            print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect scalar base assignment',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare scalar base assignment',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]))
        execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'قيمة-🌱.bin';saved=b'base-scalar-refs\x00\xff';save.write_bytes(saved)
        env={**os.environ,'ARMR_HOME':str(lib)};allparts={'AndroidManifest.xml':manifest(1),**parts}
        abstract_at,_=next((a,w) for a,w in rops if w[0]&255==0x22 and rt[w[1]]==METER)
        array_at,_=next((a,w) for a,w in rops if w[0]&255==0x23 and rt[w[1]]=='['+METER)
        structural=[('abstract-allocation',abstract_at+2,[rt.index(BASE)],'ordinary app object requires a final concrete'),
                    ('base-array',array_at+2,[rt.index('['+BASE)],'unmodeled DEX array component type')]
        structural_files=[(name,mutation(allparts,rn,offset,words,work/(name+'.apk')),reason) for name,offset,words,reason in structural]
        static_parts=compile_parts(work/'static-base',d8,static_base=True)
        _,_,_,_,_,static_fields=owner_part(static_parts,ACT)
        assert (ACT,'forbidden',BASE) in static_fields
        structural_files.append(('base-static',apk(work/'base-static.apk',static_parts),'ordinary abstract base reference storage is not modeled'))
        for name,bad,reason in structural_files:
            cold=work/('refused-'+name)
            result=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if result.returncode==0 or cold.exists() or reason.lower() not in combined(result).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(result))
            result=invoke([armr,'import','app',str(bad),'--force'],env)
            if result.returncode==0 or reason.lower() not in combined(result).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(result))
            print(name,'cold and forced refused; exact payload/save retained')
        field_id=rf.index((HOLDER,'value',BASE))
        store_at,w=next((a,w) for a,w in rops if w[0]&255==0x5b and w[1]==field_id)
        wrong_field=mutation(allparts,rn,store_at,[(w[0]&0xf0ff)|((w[0]>>12)<<8)],work/'unrelated-field.apk')
        set_id=ri.index((HOLDER,'set',f'({BASE})V'));narrow_id=ri.index((HOLDER,'setMeter',f'({METER})V'))
        calls=[(a,w) for a,w in rops if w[0]&255 in (0x6e,0x74) and w[1]==set_id];assert len(calls)==2
        call_at,call_words=calls[0]
        wrong_narrow=mutation(allparts,rn,call_at+2,[narrow_id],work/'wrong-narrow-argument.apk')
        if call_words[0]&255==0x6e:
            assert call_words[0]>>12==2
            bad_words=[call_words[0],call_words[1],(call_words[2]&0xff0f)|((call_words[2]&15)<<4)]
            wrong_arg=mutation(allparts,rn,call_at,bad_words,work/'unrelated-argument.apk')
        else:
            # Range receiver and argument are distinct consecutive registers;
            # retarget the operand to an actual Holder exact receiver with a
            # matching count only when D8 emits the simpler 35c above.
            raise AssertionError('expected 35c for two-register exact fixture')
        current_id=rf.index((ACT,'current',BASE))
        activity_at,aw=next((a,w) for a,w in rops if w[0]&255==0x5b and w[1]==current_id)
        wrong_activity=mutation(allparts,rn,activity_at,[(aw[0]&0xf0ff)|((aw[0]>>12)<<8)],work/'activity-as-base.apk')
        controls=[('unrelated-field',wrong_field,'wrong exact class or identity'),
                  ('wrong-narrow-argument',wrong_narrow,'wrong exact class or identity'),
                  ('unrelated-argument',wrong_arg,'wrong exact class or identity'),
                  ('activity-as-base',wrong_activity,'incompatible exact Activity reference field value')]
        for name,file,reason in controls:
            isolated=work/('isolated-'+name);checked('prepare isolated scalar assignment control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(file),str(isolated)]))
            held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            result=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if result.returncode==0 or reason.lower() not in combined(result).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong dynamic scalar refusal '+name+':\n'+combined(result))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered scalar reference graph',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved
        execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_SCALAR_ASSIGNABILITY_PASS exact ready base scalar fields/args/results, cast/instanceof/null, sibling/array refusal controls and update/save')
if __name__=='__main__':main()
