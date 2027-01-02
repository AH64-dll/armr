#!/usr/bin/env python3
"""Real D8 bounded same-class constructor delegation and typed array fields."""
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
from static_fields_app import read_strings, read_types, read_uleb

OWNER = ROOT_OWNER
SHELF = f'L{OWNER}/Shelf;'
NODE = f'L{OWNER}/Node;'
TOKEN = f'L{OWNER}/Token;'
SHELF_JAVA = '''package sample.armr.dispatch;
public final class Shelf {
    public final Node[] elements;
    public final Token[] tokens;
    public int stamp;
    public Shelf(){this(3);stamp+=100;}
    public Shelf(int capacity){this(capacity,@SEED@);stamp+=10;}
    public Shelf(int capacity,int seed){super();
        elements=new Node[capacity];tokens=new Token[capacity];
        elements[0]=null;tokens[0]=null;
        int[] scratch=new int[capacity];scratch[0]=seed;scratch[1]=capacity;
        stamp=scratch[0]+scratch[capacity-1];
    }
}'''
NODE_JAVA = '''package sample.armr.dispatch;
public final class Node {public int value; public Node(int v){value=v;}
    public Node alias(){return this;} public void bump(int v){value+=v;}}'''
TOKEN_JAVA = '''package sample.armr.dispatch;
public final class Token {private final int value;public Token(int n){value=n;}
    public int read(){return value;}}'''
ACTIVITY_JAVA = '''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    private final Shelf first,second;
    public EntryActivity(){super();first=new Shelf();second=new Shelf(@SIZE@,5);}
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Node a=new Node(@VALUE@),b=new Node(23),c=new Node(37);
        Token token=new Token(41);
        Node[] x=first.elements, alias=first.elements; Token[] ts=first.tokens;
        if(x.length==3 && ts.length==3 && x[0]==null && ts[0]==null
            && first.stamp==@STAMP@ && second.stamp==7
            && second.elements.length==2 && second.elements[0]==null) {
            x[0]=a;x[1]=b;x[2]=c;ts[0]=token;
            a.bump(2);
            if(x==alias && alias[0]==a && alias[0].alias()==a
                && alias[0].value==@BUMP@ && alias[1]==b && alias[2]==c
                && ts[0]==token && ts[0].read()==41
                && second.elements!=x && second.elements[0]==null)
                Log.i("DELEGATED_ARRAYS","@MARKER@");
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("DELEGATED_ARRAYS","destroy");}
}'''

def compile_parts(work,d8,update=False,size=2):
    work.mkdir()
    seed=9 if update else 7
    value=17 if update else 11
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/Shelf.java']=SHELF_JAVA.replace('@SEED@',str(seed))
    files[f'{OWNER}/Node.java']=NODE_JAVA
    files[f'{OWNER}/Token.java']=TOKEN_JAVA
    files[f'{OWNER}/EntryActivity.java']=ACTIVITY_JAVA.replace('@SIZE@',str(size)).replace('@VALUE@',str(value)).replace('@BUMP@',str(value+2)).replace('@STAMP@',str(seed+110)).replace('@MARKER@','updated delegated arrays' if update else 'exact delegated arrays')
    sources=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');sources.append(p)
    classes=work/'class';classes.mkdir()
    javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac delegated constructor graph',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,sources)]))
    names=['EntryActivity','Shelf','Node','Token']
    if update:names.reverse()
    parts={}
    for i,name in enumerate(names,1):
        dest=work/f'dex{i}';dest.mkdir()
        checked('D8 exact class part',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(dest),str(classes/OWNER/(name+'.class'))]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(dest/'classes.dex').read_bytes()
    return parts

def parsed(data):
    strings=read_strings(data);types=read_types(data,strings)
    count,start=struct.unpack_from('<II',data,0x48)
    sig=[]
    for i in range(count):
        _,ret,args=struct.unpack_from('<III',data,start+12*i)
        params=[] if args==0 else struct.unpack_from('<'+'H'*struct.unpack_from('<I',data,args)[0],data,args+4)
        sig.append('('+''.join(types[j] for j in params)+')'+types[ret])
    count,start=struct.unpack_from('<II',data,0x58)
    ids=[]
    for i in range(count):
        cls,proto,name=struct.unpack_from('<HHI',data,start+8*i)
        ids.append((types[cls],strings[name],sig[proto]))
    count,start=struct.unpack_from('<II',data,0x60)
    methods={}
    for i in range(count):
        cls,_,_,_,_,_,at,_=struct.unpack_from('<8I',data,start+32*i)
        if not at:continue
        counts=[]
        for _ in range(4):v,at=read_uleb(data,at);counts.append(v)
        for _ in range(counts[0]+counts[1]):
            _,at=read_uleb(data,at);_,at=read_uleb(data,at)
        for n in counts[2:]:
            idx=0
            for _ in range(n):
                diff,at=read_uleb(data,at);idx+=diff
                _,at=read_uleb(data,at);off,at=read_uleb(data,at)
                assert ids[idx][0]==types[cls]
                methods[ids[idx]]=off
    return types,ids,methods

def scan(data,at):
    n=struct.unpack_from('<I',data,at+12)[0]
    w=struct.unpack_from('<'+'H'*n,data,at+16);i=0
    while i<n:
        op=w[i]&255
        if op==0x18:width=5
        elif op in (0x03,0x06,0x09,0x14,0x17,0x26,0x2a,0x2b,0x2c) or 0x6e<=op<=0x72 or 0x74<=op<=0x78:width=3
        elif op in (0x02,0x05,0x08,0x13,0x15,0x16,0x19,0x1a,0x1c,0x1f,0x20,0x22,0x23,0x29,0x31) or 0x32<=op<=0x3d or 0x44<=op<=0x6d or 0x90<=op<=0xa5 or 0xd0<=op<=0xe2:width=2
        elif op in (0,1,4,7,0x0a,0x0b,0x0c,0x0d,0x0e,0x0f,0x11,0x12,0x21,0x27,0x28,0x81,0x84,0x8d,0x8e,0x8f) or 0x7b<=op<=0x7e or 0xb0<=op<=0xc5:width=1
        else:raise AssertionError(f'unexpected actual D8 opcode {op:#x}')
        assert i+width<=n
        yield at+16+2*i,w[i:i+width];i+=width

def proof(parts):
    for member,data in parts.items():
        types,ids,methods=parsed(data)
        if (SHELF,'<init>','()V') not in methods:continue
        calls=[]
        for desc,expected in [('()V',(SHELF,'<init>','(I)V')),('(I)V',(SHELF,'<init>','(II)V')),('(II)V',('Ljava/lang/Object;','<init>','()V'))]:
            ops=list(scan(data,methods[(SHELF,'<init>',desc)]))
            call=[(at,w) for at,w in ops if w[0]&255 in (0x70,0x76)]
            assert len(call)==1 and ids[call[0][1][1]]==expected,(desc,call,expected)
            calls.append(call[0])
        arrays=[(at,w,types[w[1]]) for at,w in ops if w[0]&255==0x23]
        assert sorted(a[2] for a in arrays)==sorted(['[I','['+NODE,'['+TOKEN]),arrays
        codes={w[0]&255 for _,w in ops};assert {0x44,0x4b,0x4d,0x5b}<=codes,codes
        print('actual D8 overload chain ()V -> (I)V -> (II)V -> Object; exact arrays', [a[2] for a in arrays])
        return member,data,types,ids,calls,arrays
    raise AssertionError('no exact Shelf DEX')

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual delegated arrays Activity launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated delegated arrays' if updated else 'exact delegated arrays'
    expected=[f'android_log_info tag="DELEGATED_ARRAYS" message="{m}"' for m in (marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="DELEGATED_ARRAYS"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result:
        raise SystemExit('Actual delegated array identity mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path)
    a=p.parse_args();armr=str(a.armr.resolve(strict=True));d8=a.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'shelf.apk',parts);updated=apk(work/'shelf-v2.apk',changed,2)
        member,data,types,ids,calls,arrays=proof(parts);proof(changed)
        if a.legacy_armr:
            old=combined(invoke([str(a.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old
            print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect delegated arrays',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line
        print('bounded source selection',line)
        lib=work/'library';checked('prepare delegated arrays',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]))
        execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'رف-🌱.bin';saved=b'delegated-arrays\x00\xff';save.write_bytes(saved)
        env={**os.environ,'ARMR_HOME':str(lib)};allparts={'AndroidManifest.xml':manifest(1),**parts}
        at,w=calls[1];self_id=ids.index((SHELF,'<init>','(I)V'))
        if w[0]&255==0x70:
            assert w[0]>>12==3
            cycle=[(w[0]&255)|0x2000,self_id,w[2]&255]
            wrong=[w[0],w[1],(w[2]&0xfff0)|((w[2]>>4)&15)]
        else:
            assert w[0]&255==0x76 and w[0]>>8==3
            cycle=[0x0276,self_id,w[2]]
            wrong=[w[0],w[1],w[2]+1]
        structural=[('cycle',at,cycle,'constructor delegation cycle'),('wrong-receiver',at,wrong,'must first invoke exact Object')]
        for name,offset,words,reason in structural:
            file=mutation(allparts,member,offset,words,work/(name+'.apk'));cold=work/('refused-'+name)
            result=invoke([armr,'prepare-managed','--trusted-owned-apk',str(file),str(cold)])
            if result.returncode==0 or cold.exists() or reason.lower() not in combined(result).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(result))
            result=invoke([armr,'import','app',str(file),'--force'],env)
            if result.returncode==0 or reason.lower() not in combined(result).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(result))
            print(name,'cold and forced refused; exact payload/save retained')
        at,w,_=next(a for a in arrays if a[2]=='['+NODE)
        wrong_array=mutation(allparts,member,at+2,[types.index('['+TOKEN)],work/'wrong-array.apk')
        bad_size=apk(work/'negative-size.apk',compile_parts(work/'negative',d8,size=-1))
        empty_size=apk(work/'empty-size.apk',compile_parts(work/'empty',d8,size=0))
        for name,file,reason in [('wrong-array',wrong_array,'incompatible ordinary object field value or exact reference type'),('negative-size',bad_size,'NegativeArraySizeException'),('empty-size',empty_size,'ArrayIndexOutOfBoundsException')]:
            isolated=work/('isolated-'+name)
            checked('prepare isolated constructor array runtime control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(file),str(isolated)]))
            held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            result=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if result.returncode==0 or reason.lower() not in combined(result).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong dynamic refusal '+name+':\n'+combined(result))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered real graph',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved
        execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_DELEGATED_CONSTRUCTOR_ARRAYS_PASS exact same-class overload chain, typed arrays, alias and update, structural and runtime refusal controls')
if __name__=='__main__':main()
