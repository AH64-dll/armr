#!/usr/bin/env python3
"""Actual D8 source-selected ordinary inherited virtual dispatch on Ready leaves."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import struct
import tempfile
import zipfile
from managed_range_app import checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from object_identity_app import mutation
from interface_dispatch_app import ROOT_OWNER, ACT, apk, manifest
from static_fields_app import read_uleb
from delegated_constructor_arrays_app import parsed, scan

OWNER=ROOT_OWNER
BASE=f'L{OWNER}/DialBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class DialBase {
    public final int id;
    public int total;
    protected DialBase(int n){super();id=n;total=1;}
    public int score(int n){return id+n;}
    public void tune(int n){total+=n;}
    public final int readTotal(){return total;}
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends DialBase {
    public Meter(int n){super(n);}
    @Override public int score(int n){return id+n+@BIAS@;}
    @Override public void tune(int n){total+=2*n;}
}'''
GAUGE_JAVA='''package sample.armr.dispatch;
public final class Gauge extends DialBase {public Gauge(int n){super(n);}}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    private static DialBase makeGauge(int n){return new Gauge(n);}
    private static int via(DialBase v,int n){return v.score(n);}
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Meter m=new Meter(@SEED@);DialBase a=m;
        int early=a.score(2);
        Gauge g=(Gauge)makeGauge(31);DialBase b=g;
        if(early==@EARLY@ && b.score(3)==34 && m.score(1)==@METER@
            && g.score(4)==35 && via(a,5)==@VIA@ && via(b,6)==37
            && a==m && b==g) {
            a.tune(3);b.tune(4);m.tune(1);g.tune(2);
            if(a.readTotal()==9 && b.readTotal()==7 && m.total==9 && g.total==7) {
                DialBase none=null;
                try {via(none,1);Log.i("WRONG","null virtual returned");}
                catch(NullPointerException expected){Log.i("ORDINARY_VIRTUAL","null virtual caught");}
                Log.i("ORDINARY_VIRTUAL","@MARKER@");
            }
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("ORDINARY_VIRTUAL","destroy");}
}'''

def compile_parts(work,d8,update=False,platform_collision=False):
    work.mkdir();seed=17 if update else 11;bias=120 if update else 100
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/DialBase.java']=BASE_JAVA[:-1]+'public int hashCode(){return id;}}' if platform_collision else BASE_JAVA
    files[f'{OWNER}/Meter.java']=METER_JAVA.replace('@BIAS@',str(bias))
    files[f'{OWNER}/Gauge.java']=GAUGE_JAVA
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA.replace('@SEED@',str(seed)).replace('@EARLY@',str(seed+bias+2)).replace('@METER@',str(seed+bias+1)).replace('@VIA@',str(seed+bias+5)).replace('@MARKER@','updated virtual dispatch' if update else 'exact virtual dispatch')
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir()
    javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary virtual dispatch',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    names=['EntryActivity','DialBase','Meter','Gauge']
    if update:names.reverse()
    parts={}
    for i,name in enumerate(names,1):
        out=work/f'dex{i}';out.mkdir()
        checked('D8 exact class part',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),str(classes/OWNER/(name+'.class'))]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts
def owner_part(parts,owner):
    for name,data in parts.items():
        types,ids,methods=parsed(data)
        if any(k[0]==owner for k in methods):
            return name,data,types,ids,methods
    raise AssertionError(owner)
def proof(parts):
    root=owner_part(parts,ACT);rn,data,types,ids,m=root
    ops=list(scan(data,m[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    selected=[ids[w[1]] for _,w in ops if w[0]&255 in (0x6e,0x74)]
    assert {(BASE,'score','(I)I'),(METER,'score','(I)I'),(GAUGE,'score','(I)I'),
            (BASE,'tune','(I)V'),(METER,'tune','(I)V'),(GAUGE,'tune','(I)V'),(BASE,'readTotal','()I')}<=set(selected),selected
    via=list(scan(data,m[(ACT,'via',f'({BASE}I)I')]))
    assert [(BASE,'score','(I)I')]==[ids[w[1]] for _,w in via if w[0]&255 in (0x6e,0x74)]
    make=list(scan(data,m[(ACT,'makeGauge',f'(I){BASE}')]))
    assert [types[w[1]] for _,w in make if w[0]&255==0x22]==[GAUGE]
    assert [types[w[1]] for _,w in ops if w[0]&255==0x22]==[METER]
    for owner in (BASE,METER,GAUGE):
        _,_,_,_,methods=owner_part(parts,owner)
        assert ((owner,'score','(I)I') in methods)==(owner!=GAUGE)
        assert ((owner,'tune','(I)V') in methods)==(owner!=GAUGE)
    print('actual D8 virtual calls exact base and symbolic leaf owners',selected,'late Gauge allocation in exact helper; only Meter owns override')
    return root,ops
def access_offset(data,ids,owner,key,expected_flags=1):
    types,_,_=parsed(data)
    n,off=struct.unpack_from('<II',data,0x60)
    cls=next(off+32*i for i in range(n) if types[struct.unpack_from('<I',data,off+32*i)[0]]==owner)
    at=struct.unpack_from('<I',data,cls+24)[0];counts=[]
    for _ in range(4):v,at=read_uleb(data,at);counts.append(v)
    for _ in range(counts[0]+counts[1]):_,at=read_uleb(data,at);_,at=read_uleb(data,at)
    for count in counts[2:]:
        idx=0
        for _ in range(count):
            diff,at=read_uleb(data,at);idx+=diff
            offset=at;flags,at=read_uleb(data,at);_,at=read_uleb(data,at)
            if ids[idx]==key:
                assert flags==expected_flags and data[offset]==expected_flags
                return offset
    raise AssertionError(key)
def verified_mutation(parts,member,offset,words,target):
    # The original positive DEX and every unrelated bytecode/member remain
    # actual compiler output; only the explicit negative word(s) and DEX
    # integrity header differ.
    original=parts[member];changed=struct.pack('<'+'H'*len(words),*words)
    assert offset>=32 and original[offset:offset+len(changed)]!=changed
    target=mutation(parts,member,offset,words,target)
    with zipfile.ZipFile(target) as z:
        assert set(z.namelist())==set(parts)
        for name,payload in parts.items():
            v=z.read(name)
            if name==member:
                assert v[:8]==payload[:8] and v[32:offset]==payload[32:offset]
                assert v[offset:offset+len(changed)]==changed and v[offset+len(changed):]==payload[offset+len(changed):]
            else:assert v==payload
    return target

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual ordinary virtual dispatch launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated virtual dispatch' if updated else 'exact virtual dispatch'
    expected=[f'android_log_info tag="ORDINARY_VIRTUAL" message="{m}"' for m in ('null virtual caught',marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="ORDINARY_VIRTUAL"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:
        raise SystemExit('actual ordinary inherited virtual mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))
def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path)
    args=p.parse_args();armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'virtual.apk',parts);updated=apk(work/'virtual-v2.apk',changed,2)
        assert original.read_bytes()!=updated.read_bytes()
        (rn,r,rt,ri,rm),rops=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old
            print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect ordinary inherited virtual',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare ordinary inherited virtual',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]))
        execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'ordinary-virtual\x00\xff';save.write_bytes(saved)
        env={**os.environ,'ARMR_HOME':str(lib)};allparts={'AndroidManifest.xml':manifest(1),**parts}
        base_id=ri.index((BASE,'score','(I)I'));gauge_id=ri.index((GAUGE,'score','(I)I'))
        read_id=ri.index((BASE,'readTotal','()I'))
        call_at,w=next((a,w) for a,w in rops if w[0]&255 in (0x6e,0x74) and w[1]==base_id)
        opcode=(w[0]&0xff00)|(0x70 if w[0]&255==0x6e else 0x76)
        bn,bd,bt,bi,bm=owner_part(parts,BASE)
        fa=access_offset(bd,bi,BASE,(BASE,'score','(I)I'))
        even=fa&~1;word=struct.unpack_from('<H',bd,even)[0];new=word|(0x10<<((fa-even)*8))
        structural=[
            ('wrong-virtual-opcode',rn,call_at,[opcode],'ordinary inherited virtual requires exact opcode'),
            ('wrong-virtual-count',rn,call_at+2,[read_id],'ordinary inherited virtual requires exact opcode'),
            ('illegal-final-override',bn,even,[new],'ordinary inherited virtual has illegal final or inexact override'),
        ]
        controls=[(name,verified_mutation(allparts,member,offset,words,work/(name+'.apk')),reason) for name,member,offset,words,reason in structural]
        platform=compile_parts(work/'platform-collision',d8,platform_collision=True)
        assert (BASE,'hashCode','()I') in owner_part(platform,BASE)[4]
        controls.append(('platform-object-override',apk(work/'platform-collision.apk',platform),'ordinary inherited base requires an exact abstract direct Object class'))
        for name,bad,reason in controls:
            cold=work/('refused-'+name)
            result=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if result.returncode==0 or cold.exists() or reason.lower() not in combined(result).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(result))
            result=invoke([armr,'import','app',str(bad),'--force'],env)
            if result.returncode==0 or reason.lower() not in combined(result).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(result))
            print(name,'cold and forced refused; exact payload/save retained')
        wrong=verified_mutation(allparts,rn,call_at+2,[gauge_id],work/'wrong-symbolic-sibling.apk')
        controls=[('wrong-symbolic-sibling',wrong,'ordinary virtual receiver has wrong exact symbolic leaf or identity')]
        # A real compiler 35c call has an independently identifiable input
        # Activity register, never reinterpret that token as an app object.
        registers,inputs=struct.unpack_from('<HH',r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')])
        this=registers-inputs
        assert w[0]&255==0x6e and w[0]>>12==2 and this<16 and w[2]&15!=this
        bad=verified_mutation(allparts,rn,call_at+4,[(w[2]&0xfff0)|this],work/'activity-receiver.apk')
        controls.append(('activity-receiver',bad,'ordinary virtual requires exact ready ordinary receiver'))
        for name,bad,reason in controls:
            isolated=work/('isolated-'+name);checked('prepare exact virtual receiver control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]))
            held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            result=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if result.returncode==0 or reason.lower() not in combined(result).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong dynamic virtual refusal '+name+':\n'+combined(result))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered ordinary virtual graph',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved
        execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_VIRTUAL_DISPATCH_PASS exact declaring/override methods by ready leaf, symbolic owners, null and refusal controls with update/save')
if __name__=='__main__':main()
