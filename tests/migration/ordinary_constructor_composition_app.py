#!/usr/bin/env python3
"""Actual D8 ordinary constructor composition, distinct identity and typed state."""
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
DESK=f'L{OWNER}/Desk;'
TRAY=f'L{OWNER}/Tray;'
NODE=f'L{OWNER}/Node;'
DESK_JAVA='''package sample.armr.dispatch;
public final class Desk {
    public final Tray first,second;
    public int stamp;
    public Node extra;
    public Desk(){this(@SEED@);extra=new Node(53);stamp+=100;}
    public Desk(int seed){super();first=new Tray(seed);second=new Tray(23);stamp=seed;}
}'''
TRAY_JAVA='''package sample.armr.dispatch;
public final class Tray {
    public final Node first,second;
    public final Node[] items;
    public Tray(int seed){super();first=new Node(seed);second=new Node(31);
        items=new Node[2];items[0]=first;items[1]=second;}
}'''
NODE_JAVA='''package sample.armr.dispatch;
public final class Node {public int count;public Node(int value){count=value;}
    public Node alias(){return this;}public void bump(int by){count+=by;}}'''
ROOT_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    private final Desk desk;
    public EntryActivity(){super();desk=new Desk();}
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Tray a=desk.first,b=desk.second;
        Node chosen=a.first;
        if(a!=b && a.items!=b.items && a.first!=a.second && a.first!=b.first
            && a.second!=b.second && a.items[0]==chosen && a.items[1]==a.second
            && b.items[0]==b.first && b.items[1]==b.second
            && chosen.alias()==chosen && chosen.count==@SEED@
            && desk.stamp==@STAMP@ && desk.extra.count==53 && desk.extra!=a.first
            && desk.extra!=a.second && desk.extra!=b.first && desk.extra!=b.second
            && b.first.count==23 && a.second.count==31 && b.second.count==31){
            chosen.bump(4);a.items[1]=chosen;
            if(a.first.count==@BUMP@ && a.items[1]==a.first && a.second.count==31
                && b.items[0].count==23 && b.items[1].count==31)
                Log.i("CONSTRUCTOR_COMPOSE","@MARKER@");
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("CONSTRUCTOR_COMPOSE","destroy");}
}'''

def compile_parts(work,d8,update=False):
    work.mkdir()
    seed=17 if update else 11
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/Desk.java']=DESK_JAVA.replace('@SEED@',str(seed))
    files[f'{OWNER}/Tray.java']=TRAY_JAVA
    files[f'{OWNER}/Node.java']=NODE_JAVA
    files[f'{OWNER}/EntryActivity.java']=ROOT_JAVA.replace('@SEED@',str(seed)).replace('@STAMP@',str(seed+100)).replace('@BUMP@',str(seed+4)).replace('@MARKER@','updated composed objects' if update else 'exact composed objects')
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir()
    javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary child constructors',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    names=['EntryActivity','Desk','Tray','Node']
    if update:names.reverse()
    parts={}
    for i,name in enumerate(names,1):
        dest=work/f'dex{i}';dest.mkdir()
        checked('D8 exact class part',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(dest),str(classes/OWNER/(name+'.class'))]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(dest/'classes.dex').read_bytes()
    return parts

def proof(parts,owner,child):
    for member,data in parts.items():
        types,ids,methods=parsed(data)
        key=(owner,'<init>','(I)V')
        if key not in methods:continue
        ops=list(scan(data,methods[key]))
        allocations=[(at,w,types[w[1]]) for at,w in ops if w[0]&255==0x22]
        assert [a[2] for a in allocations]==[child,child],allocations
        calls=[(at,w,ids[w[1]]) for at,w in ops if w[0]&255 in (0x70,0x76)]
        assert [c[2] for c in calls]==[('Ljava/lang/Object;','<init>','()V'),(child,'<init>','(I)V'),(child,'<init>','(I)V')],calls
        fields=read_fields(data,read_strings(data),types)
        stores=[(at,w,fields[w[1]]) for at,w in ops if w[0]&255==0x5b]
        assert {'first','second'}<={f[1] for _,_,f in stores},stores
        print('actual D8',owner,'parent and two distinct',child,'allocations; exact stores',[f[1:] for _,_,f in stores])
        if owner==DESK:
            outer=list(scan(data,methods[(DESK,'<init>','()V')]))
            outer_calls=[ids[w[1]] for _,w in outer if w[0]&255 in (0x70,0x76)]
            outer_alloc=[types[w[1]] for _,w in outer if w[0]&255==0x22]
            assert outer_calls==[(DESK,'<init>','(I)V'),(NODE,'<init>','(I)V')] and outer_alloc==[NODE]
            print('actual D8 same-class delegation then distinct child construction in outer constructor')
        return member,types,ids,allocations,calls,stores,fields
    raise AssertionError('missing exact constructor '+owner)

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual composed objects launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated composed objects' if updated else 'exact composed objects'
    expected=[f'android_log_info tag="CONSTRUCTOR_COMPOSE" message="{m}"' for m in (marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="CONSTRUCTOR_COMPOSE"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:
        raise SystemExit('Actual composed identity mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path)
    args=p.parse_args();armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'desk.apk',parts);updated=apk(work/'desk-v2.apk',changed,2)
        dn,types,ids,allocations,calls,stores,_=proof(parts,DESK,TRAY)
        tn,_,_,_,_,tstores,tfields=proof(parts,TRAY,NODE)
        proof(changed,DESK,TRAY);proof(changed,TRAY,NODE)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old
            print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect composed constructors',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line
        print('bounded source selection',line)
        lib=work/'library';checked('prepare actual composed constructors',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]))
        execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'مكتب-🌱.bin';saved=b'composed-objects\x00\xff';save.write_bytes(saved)
        env={**os.environ,'ARMR_HOME':str(lib)};allparts={'AndroidManifest.xml':manifest(1),**parts}
        at,w,_=calls[1];alloc,aw,_=allocations[0];self_id=ids.index((DESK,'<init>','(I)V'))
        assert w[0]&255 in (0x70,0x76)
        if w[0]&255==0x70:
            assert w[0]>>12==2
            # Exact allocation register must be first, not the integer argument.
            wrong=[w[0],w[1],(w[2]&0xfff0)|((w[2]>>4)&15)]
            wrong_args=[w[0],w[1],(w[2]&0xff0f)|((w[2]&15)<<4)]
            opcode=(w[0]&0xff00)|0x6e
        else:
            assert w[0]>>8==2
            wrong=[w[0],w[1],w[2]+1];wrong_args=[0x0376,w[1],w[2]]
            opcode=(w[0]&0xff00)|0x74
        controls=[
            ('wrong-child-receiver',dn,at,wrong,'must pair with exact constructor receiver'),
            ('wrong-child-target',dn,at+2,[self_id],'must pair with exact class constructor'),
            ('wrong-child-opcode',dn,at,[opcode],'must pair with exact constructor receiver'),
            ('wrong-child-arguments',dn,at,wrong_args,'must pair with exact constructor receiver'),
        ]
        # Make both symbolic operands refer to the exact Desk(int) constructor
        # while retaining valid instruction boundaries and child receiver.
        data=bytearray(parts[dn]);import struct
        struct.pack_into('<H',data,alloc+2,types.index(DESK))
        cycle_parts=dict(allparts);cycle_parts[dn]=bytes(data)
        for name,member,offset,words,reason in controls+[('child-cycle',dn,at+2,[self_id],'child composition cycle')]:
            source=cycle_parts if name=='child-cycle' else allparts
            file=mutation(source,member,offset,words,work/(name+'.apk'));cold=work/('refused-'+name)
            result=invoke([armr,'prepare-managed','--trusted-owned-apk',str(file),str(cold)])
            if result.returncode==0 or cold.exists() or reason.lower() not in combined(result).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(result))
            result=invoke([armr,'import','app',str(file),'--force'],env)
            if result.returncode==0 or reason.lower() not in combined(result).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(result))
            print(name,'cold and forced refused; exact payload/save retained')
        field_at,_,_=next(x for x in tstores if x[2][1]=='first')
        items_id=next(i for i,f in enumerate(tfields) if f[0]==TRAY and f[1]=='items')
        wrong_field=mutation(allparts,tn,field_at+2,[items_id],work/'wrong-child-field.apk')
        isolated=work/'isolated-child-field';checked('prepare isolated typed reference control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(wrong_field),str(isolated)]))
        held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
        result=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
        if result.returncode==0 or 'incompatible ordinary object field value or exact reference type' not in combined(result).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong dynamic child field refusal:\n'+combined(result))
        print('wrong-child-field isolated actual runtime refused; exact payload/save retained')
        checked('update reordered composition graph',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved
        execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_CONSTRUCTOR_COMPOSITION_PASS exact paired child allocation and constructors, distinct multilevel identity, typed fields/arrays, update and refusal controls')
if __name__=='__main__':main()
