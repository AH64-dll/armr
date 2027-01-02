#!/usr/bin/env python3
"""Actual self-authored D8 one-level ordinary base layout and leaf composition."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import struct
import tempfile
from managed_range_app import checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from object_identity_app import mutation
from interface_dispatch_app import ROOT_OWNER, ACT, apk, manifest
from static_fields_app import read_fields, read_strings, read_types
from delegated_constructor_arrays_app import parsed, scan

OWNER=ROOT_OWNER
BASE=f'L{OWNER}/MeterBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
NODE=f'L{OWNER}/Node;'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class MeterBase {
    public final int basis;
    public int count,hidden;
    protected MeterBase(int seed){super();basis=seed;count=seed+1;hidden=101;}
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends MeterBase {
    public int hidden;
    public final Node child;
    public final Node[] items;
    public Meter(){this(@SEED@);}
    public Meter(int n){super(n);hidden=basis+100;child=new Node(n);items=new Node[1];items[0]=child;}
    public int parentHidden(){return super.hidden;}
    public void bump(int x){count+=x;}
}'''
GAUGE_JAVA='''package sample.armr.dispatch;
public final class Gauge extends MeterBase {
    public int hidden;
    public Gauge(int n){super(n);hidden=basis+200;}
    public int parentHidden(){return super.hidden;}
}'''
NODE_JAVA='''package sample.armr.dispatch;
public final class Node {public int value;public Node(int n){value=n;}public void bump(int n){value+=n;}}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    // Source-only declaration supplies a real D8 base type operand for
    // the abstract allocation refusal; no base-valued method executes.
    private static MeterBase unusedBase(MeterBase x){return x;}
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Gauge g=new Gauge(31);Meter a=new Meter(),b=new Meter(23);
        Meter[] same=new Meter[(a.basis % 2)+1];same[0]=a;same[1]=b;
        if(a!=b && same[0]==a && same[1]==b
            && a.basis==@SEED@ && a.count==@COUNT@ && a.hidden==@HIDDEN@
            && g.basis==31 && g.count==32 && g.hidden==231
            && b.basis==23 && b.count==24 && b.hidden==123
            && a.parentHidden()==101 && b.parentHidden()==101 && g.parentHidden()==101
            && a.child==a.items[0] && a.child!=b.child && a.items!=b.items) {
            a.bump(3);a.child.bump(7);a.hidden=113;
            g.count=44;
            if(same[0].count==@BUMP@ && same[0].child.value==@CHILD@
                && a.hidden==113 && a.parentHidden()==101
                && b.count==24 && b.child.value==23 && b.hidden==123
                && g.count==44 && g.parentHidden()==101)
                Log.i("ORDINARY_INHERITED","@MARKER@");
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("ORDINARY_INHERITED","destroy");}
}'''

def compile_parts(work,d8,update=False):
    work.mkdir();seed=17 if update else 11
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/MeterBase.java']=BASE_JAVA
    files[f'{OWNER}/Meter.java']=METER_JAVA.replace('@SEED@',str(seed))
    files[f'{OWNER}/Gauge.java']=GAUGE_JAVA
    files[f'{OWNER}/Node.java']=NODE_JAVA
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA.replace('@SEED@',str(seed)).replace('@COUNT@',str(seed+1)).replace('@HIDDEN@',str(seed+100)).replace('@BUMP@',str(seed+4)).replace('@CHILD@',str(seed+7)).replace('@MARKER@','updated inherited layout' if update else 'exact inherited layout')
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir()
    javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac inherited ordinary layout',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['MeterBase','Gauge'],['Meter'],['Node']]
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
    for owner,parent,flags in [(BASE,'Ljava/lang/Object;',0x400),(METER,BASE,0x10),(GAUGE,BASE,0x10)]:
        name,data,types,ids,m,fields=owner_part(parts,owner)
        n,off=struct.unpack_from('<II',data,0x60)
        offset=next(off+32*i for i in range(n) if types[struct.unpack_from('<I',data,off+32*i)[0]]==owner)
        cls,access,superclass=struct.unpack_from('<III',data,offset)
        assert types[cls]==owner and types[superclass]==parent and access&flags
        ops=list(scan(data,m[(owner,'<init>','(I)V')]))
        calls=[(a,w,ids[w[1]]) for a,w in ops if w[0]&255 in (0x70,0x76)]
        expected=(parent,'<init>','()V' if owner==BASE else '(I)V')
        assert calls[0][2]==expected,(owner,calls)
        print('actual D8 ordinary class',owner,'access',hex(access),'exact super',expected)
        if owner==METER:
            assert [types[w[1]] for _,w in ops if w[0]&255==0x22]==[NODE]
            assert [types[w[1]] for _,w in ops if w[0]&255==0x23]==['['+NODE]
            assert any(f[1]=='basis' for _,w in ops if w[0]&255==0x52 for f in [fields[w[1]]])
            parents=[fields[w[1]] for _,w in scan(data,m[(owner,'parentHidden','()I')]) if w[0]&255==0x52]
            assert parents==[(BASE,'hidden','I')],parents
            print('actual D8 hidden base field, leaf-owned exact child and Node[]')
    root=owner_part(parts,ACT)
    fields=root[-1]
    print('actual D8 root field identities:',[(f[0],f[1]) for f in fields if f[1] in ('basis','count','hidden')])
    return root

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual inherited ordinary Activity launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated inherited layout' if updated else 'exact inherited layout'
    expected=[f'android_log_info tag="ORDINARY_INHERITED" message="{m}"' for m in (marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="ORDINARY_INHERITED"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:
        raise SystemExit('Actual inherited ordinary layout mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path)
    args=p.parse_args();armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'inherited.apk',parts);updated=apk(work/'inherited-v2.apk',changed,2)
        rn,r,rt,ri,rm,rf=proof(parts);proof(changed)
        mn,md,mt,mi,mm,mf=owner_part(parts,METER)
        bn,bd,bt,bi,bm,bf=owner_part(parts,BASE)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old
            print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect ordinary inherited layout',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare ordinary inherited layout',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]))
        execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'مقياس-🌱.bin';saved=b'ordinary-inherited\x00\xff';save.write_bytes(saved)
        env={**os.environ,'ARMR_HOME':str(lib)};allparts={'AndroidManifest.xml':manifest(1),**parts}
        ops=list(scan(md,mm[(METER,'<init>','(I)V')]))
        at,w=next((a,w) for a,w in ops if w[0]&255 in (0x70,0x76) and mi[w[1]]==(BASE,'<init>','(I)V'))
        if w[0]&255==0x70:
            wrong=[w[0],w[1],(w[2]&0xfff0)|((w[2]>>4)&15)];opcode=(w[0]&0xff00)|0x6e
        else:
            assert w[0]&255==0x76
            wrong=[w[0],w[1],w[2]+1];opcode=(w[0]&0xff00)|0x74
        basis_at,basis_w=next((a,w) for a,w in ops if w[0]&255==0x52 and mf[w[1]][1]=='basis')
        n,off=struct.unpack_from('<II',bd,0x60)
        base_off=next(off+32*i for i in range(n) if bt[struct.unpack_from('<I',bd,off+32*i)[0]]==BASE)
        flags=struct.unpack_from('<I',bd,base_off+4)[0]
        rops=list(scan(r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
        abstract_at,_=next((a,w) for a,w in rops if w[0]&255==0x22 and rt[w[1]]==METER)
        controls=[
            ('abstract-allocation',rn,abstract_at+2,[rt.index(BASE)],'ordinary app object requires a final concrete'),
            ('wrong-super-receiver',mn,at,wrong,'must first invoke exact Object'),
            ('wrong-super-opcode',mn,at,[opcode],'must first invoke exact Object'),
            ('final-base-write',mn,basis_at,[(basis_w[0]&0xff00)|0x59],'final ordinary object field write outside constructor'),
            ('nonabstract-base',bn,base_off+4,[flags&~0x400,0],'ordinary inherited base requires'),
        ]
        for name,member,offset,words,reason in controls:
            file=mutation(allparts,member,offset,words,work/(name+'.apk'));cold=work/('refused-'+name)
            result=invoke([armr,'prepare-managed','--trusted-owned-apk',str(file),str(cold)])
            if result.returncode==0 or cold.exists() or reason.lower() not in combined(result).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(result))
            result=invoke([armr,'import','app',str(file),'--force'],env)
            if result.returncode==0 or reason.lower() not in combined(result).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(result))
            print(name,'cold and forced refused; exact payload/save retained')
        # Same inherited field, different symbolic sibling. Both symbolic
        # owner references must genuinely exist in the compiler-produced DEX.
        gauge_field=next(i for i,f in enumerate(rf) if f==(GAUGE,'count','I'))
        meter_field=next(i for i,f in enumerate(rf) if f==(METER,'count','I'))
        ga,_=next((a,w) for a,w in rops if w[0]&255==0x52 and w[1]==gauge_field)
        bad=mutation(allparts,rn,ga+2,[meter_field],work/'wrong-symbolic-leaf.apk')
        # The real grouped Base/Gauge DEX contains both hidden field IDs.
        # Base constructor executes on Gauge first, so the symbolic owner
        # and concrete identity match while the leaf initialization is not done.
        bops=list(scan(bd,bm[(BASE,'<init>','(I)V')]))
        base_hidden=next(i for i,f in enumerate(bf) if f==(BASE,'hidden','I'))
        gauge_hidden=next(i for i,f in enumerate(bf) if f==(GAUGE,'hidden','I'))
        ba,_=next((a,w) for a,w in bops if w[0]&255==0x59 and w[1]==base_hidden)
        early=mutation(allparts,bn,ba+2,[gauge_hidden],work/'unfinished-leaf-field.apk')
        for name,file,reason in [('wrong-symbolic-leaf',bad,'wrong exact class or identity'),('unfinished-leaf-field',early,'ordinary abstract base constructor cannot access an unfinished leaf field')]:
            isolated=work/('isolated-'+name);checked('prepare isolated inherited field control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(file),str(isolated)]))
            held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            result=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if result.returncode==0 or reason.lower() not in combined(result).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong dynamic inherited field refusal '+name+':\n'+combined(result))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered ordinary inheritance graph',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved
        execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_INHERITED_LAYOUT_PASS actual one-layer superclass constructor and separate declaring slots, sibling identity, hidden fields, composition and exact array/update/refusal controls')
if __name__=='__main__':main()
