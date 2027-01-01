#!/usr/bin/env python3
"""Actual D8 Activity constructor graph: final reference slots and shared ready heap."""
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
from interface_dispatch_app import ROOT_OWNER, ACT, apk, manifest, find
from static_fields_app import read_fields, read_strings, read_types

BASE = 'Lsample/armr/base/ObjectBase;'
NODE = 'Lsample/armr/objects/Node;'
TOKEN = 'Lsample/armr/objects/Token;'
BASE_JAVA = '''package sample.armr.base;
import android.app.Activity; import sample.armr.objects.Node; import sample.armr.objects.Token;
public class ObjectBase extends Activity {
    protected final Node first;
    private final Node second, third;
    private final Token event;
    protected final int basis;
    protected ObjectBase(){super(); first=new Node(@VALUE@); second=new Node(23);
        third=new Node(37); event=new Token(41); basis=7;}
    protected int check(){
        Node a=first, b=second, c=third;
        if(a==b || a==c || b==c || a.alias()!=a || b.alias()!=b || c.alias()!=c) return -1;
        a.bump(2);
        if(first.value!=@BUMP@ || b.value!=23 || c.value!=37 || event.read()!=41) return -2;
        return first.value+b.value+c.value+event.read()+basis;
    }
    protected Node share(){return first;}
}'''
ROOT_JAVA = '''package sample.armr.dispatch;
import sample.armr.base.ObjectBase; import sample.armr.objects.Node;
import android.os.Bundle; import android.util.Log;
public final class EntryActivity extends ObjectBase {
    public EntryActivity(){super();}
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Node a=first; if(a!=null && check()==@SUM@ && share()==a && a.value==@BUMP@)
            Log.i("FAMILY_OBJECTS","@MARKER@"); finish();}
    @Override protected void onDestroy(){super.onDestroy();Log.i("FAMILY_OBJECTS","destroy");}
}'''
NODE_JAVA = '''package sample.armr.objects;
public final class Node { public int value; public Node(int v){value=v;}
    public Node alias(){return this;} public void bump(int v){value+=v;} }'''
TOKEN_JAVA = '''package sample.armr.objects;
public final class Token { private final int value; public Token(int n){value=n;}
    public int read(){return value;} }'''

def compile_parts(work, d8, update=False):
    work.mkdir()
    v=17 if update else 11
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files['sample/armr/base/ObjectBase.java']=BASE_JAVA.replace('@VALUE@',str(v)).replace('@BUMP@',str(v+2))
    files[f'{ROOT_OWNER}/EntryActivity.java']=ROOT_JAVA.replace('@SUM@',str(v+2+23+37+41+7)).replace('@BUMP@',str(v+2)).replace('@MARKER@','updated final constructor identity' if update else 'exact final constructor identity')
    files['sample/armr/objects/Node.java']=NODE_JAVA
    files['sample/armr/objects/Token.java']=TOKEN_JAVA
    sources=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');sources.append(p)
    classes=work/'class';classes.mkdir()
    javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac final Activity graph',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,sources)]))
    groups=[classes/ROOT_OWNER/'EntryActivity.class', classes/'sample/armr/base/ObjectBase.class',classes/'sample/armr/objects/Node.class', classes/'sample/armr/objects/Token.class']
    if update:groups.reverse()
    parts={}
    for i,c in enumerate(groups,1):
        dest=work/f'dex{i}';dest.mkdir()
        checked('D8 exact class part',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(dest),str(c)]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(dest/'classes.dex').read_bytes()
    return parts

def proof(parts):
    bn,b,bd,bi=find(parts,BASE); rn,r,rd,ri=find(parts,ACT)
    strings=read_strings(b);types=read_types(b,strings);fields=read_fields(b,strings,types)
    ops=list(scan(b,bd[BASE]['<init>'][1])); allocations=[types[w[1]] for _,w in ops if w[0]&255==0x22]
    assert allocations==[NODE,NODE,NODE,TOKEN],allocations
    calls=[(a,w,bi[w[1]]) for a,w in ops if w[0]&255 in (0x70,0x76)]
    assert [x[2] for x in calls]==[('Landroid/app/Activity;','<init>'),(NODE,'<init>'),(NODE,'<init>'),(NODE,'<init>'),(TOKEN,'<init>')],calls
    stores=[(a,w,fields[w[1]]) for a,w in ops if w[0]&255==0x5b]
    assert {f[1] for _,_,f in stores}=={'first','second','third','event'},stores
    print('actual D8 parent call, three Node and one Token allocations, four declared typed reference stores',[(f[1],f[2]) for _,_,f in stores])
    rf=read_fields(r,read_strings(r),read_types(r,read_strings(r)))
    base_get=next((a,w) for a,w in scan(b,bd[BASE]['share'][1]) if w[0]&255==0x54 and fields[w[1]][1]=='first')
    root_get=next((a,w) for a,w in scan(r,rd[ACT]['onCreate'][1]) if w[0]&255==0x54 and rf[w[1]][1]=='first')
    return bn,b,rn,r,fields,ops,calls,stores,base_get,root_get

def execute(armr, library, updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual final constructor objects launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated final constructor identity' if updated else 'exact final constructor identity'
    expected=[f'android_log_info tag="FAMILY_OBJECTS" message="{m}"' for m in (marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="FAMILY_OBJECTS"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:
        raise SystemExit('Actual final Activity graph mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path)
    a=p.parse_args();armr=str(a.armr.resolve(strict=True));d8=a.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'family-objects.apk',parts);updated=apk(work/'family-objects-v2.apk',changed,2)
        bn,b,rn,r,fields,ops,calls,stores,bget,rget=proof(parts);proof(changed)
        if a.legacy_armr:
            old=combined(invoke([str(a.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old
            print('Previous exact engine refuses:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect exact Activity object graph',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line
        print('bounded source selection',line)
        lib=work/'library';checked('prepare actual final Activity graph',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]))
        execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'كائنات-🌱.bin';saved=b'final-object-save\x00\xff';save.write_bytes(saved)
        env={**os.environ,'ARMR_HOME':str(lib)};allparts={'AndroidManifest.xml':manifest(1),**parts}
        # DEX stays valid structurally, but a helper/subclass cannot mutate the exact final base slot.
        structural=[('final-helper',bn,bget[0],[(bget[1][0]&0xff00)|0x5b],'final inherited Activity field write outside exact declaring constructor'),('final-child',rn,rget[0],[(rget[1][0]&0xff00)|0x5b],'final inherited Activity field write outside exact declaring constructor')]
        # A real D8 public class stripped of public access cannot be allocated
        # by the base in a different package, even with a public constructor.
        nn,nd,_,_=find(parts,NODE); count,off=struct.unpack_from('<II',nd,0x60)
        ntypes=read_types(nd,read_strings(nd)); noff=next(off+32*i for i in range(count) if ntypes[struct.unpack_from('<I',nd,off+32*i)[0]]==NODE)
        flags=struct.unpack_from('<I',nd,noff+4)[0];assert flags&1
        structural.append(('inaccessible-class',nn,noff+4,[flags&0xfffe,(flags>>16)&0xffff],'inaccessible ordinary object allocation class'))
        # Exact linked references retained; runtime must reject wrong identity/state before a launch is credited.
        first_at,first_words,_=calls[1];event_id=next(i for i,f in enumerate(fields) if f[0]==BASE and f[1]=='event')
        first_store=next((at,w) for at,w,f in stores if f[1]=='first')
        allocations=[(where,w) for where,w in ops if w[0]&255==0x22]
        assert allocations[0][1][0]>>8==allocations[1][1][0]>>8
        reg=allocations[1][1][0]>>8;assert reg<16
        self_move=0x07|reg<<8|reg<<12
        dynamic=[('not-ready',bn,first_at,[self_move]*3,'ordinary object reference is not initialized'),('second-ctor',bn,allocations[1][0],[self_move]*2,'constructor may execute once'),('wrong-type',bn,first_store[0]+2,[event_id],'incompatible exact Activity reference field value'),('wrong-ctor',bn,first_at+2,[calls[-1][1][1]],'wrong exact class or identity')]
        for name,member,offset,words,reason in structural:
            file=mutation(allparts,member,offset,words,work/(name+'.apk'));cold=work/('refused-'+name)
            result=invoke([armr,'prepare-managed','--trusted-owned-apk',str(file),str(cold)])
            if result.returncode==0 or cold.exists() or reason.lower() not in combined(result).lower():raise SystemExit('wrong cold final field refusal:\n'+combined(result))
            result=invoke([armr,'import','app',str(file),'--force'],env)
            if result.returncode==0 or reason.lower() not in combined(result).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced final field refusal:\n'+combined(result))
            print(name,'cold and forced refused; exact original payload/save retained')
        for name,member,offset,words,reason in dynamic:
            file=mutation(allparts,member,offset,words,work/(name+'.apk'));isolated=work/('isolated-'+name)
            checked('prepare isolated object graph runtime control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(file),str(isolated)]))
            held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            result=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if result.returncode==0 or reason.lower() not in combined(result).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong dynamic final object refusal '+name+':\n'+combined(result))
            print(name,'isolated actual runtime refused; payload/save retained')
        checked('update reordered real graph',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved
        execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ACTIVITY_CONSTRUCTOR_OBJECTS_PASS three distinct ready objects plus exact fourth class, inherited final ctor-only fields, alias mutation, real D8 refusals and reordered update/save')
if __name__=='__main__':main()
