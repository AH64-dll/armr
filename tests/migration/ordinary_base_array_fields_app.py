#!/usr/bin/env python3
"""Actual self-authored D8 exact ordinary concrete-component array fields in an abstract base."""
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
from ordinary_inherited_layout_app import owner_part
from ordinary_virtual_dispatch_app import verified_mutation
from delegated_constructor_arrays_app import scan

OWNER=ROOT_OWNER
BASE=f'L{OWNER}/RackBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
NODE=f'L{OWNER}/Node;'
TOKEN=f'L{OWNER}/Token;'
NARRAY='['+NODE
TARRAY='['+TOKEN
BASE_JAVA='''package sample.armr.dispatch;
public abstract class RackBase {
    public final Node token;
    public final Node[] slots;
    public Node[] current,hidden;
    public Token[] alternate;
    @EXTRA@
    protected RackBase(int n){super();token=new Node(n);slots=new Node[2];slots[0]=token;current=slots;hidden=slots;}
    public Node first(){return current[0];}
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends RackBase {
    public Node[] hidden;
    public Meter(int n){super(n);hidden=new Node[1];hidden[0]=token;}
    public Node parentFirst(){return super.slots[0];}
    public Node parentHidden(){return super.hidden[0];}
}'''
GAUGE_JAVA='''package sample.armr.dispatch;
public final class Gauge extends RackBase {
    public Node[] hidden;
    public Gauge(int n){super(n);hidden=new Node[1];hidden[0]=token;}
}'''
NODE_JAVA='''package sample.armr.dispatch;
public final class Node {public int value;public Node(int n){value=n;}public void bump(int n){value+=n;}}'''
TOKEN_JAVA='''package sample.armr.dispatch;
public final class Token {public final int value;public Token(int n){value=n;}}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Gauge g=new Gauge(31);Meter m=new Meter(@SEED@);RackBase a=m,b=g;
        Node extra=new Node(77);Node[] replacement=new Node[2];replacement[0]=extra;
        Token wrong=new Token(9);Token[] other=new Token[1];other[0]=wrong;
        if(a.slots!=b.slots && a.slots[0]==a.token && b.slots[0]==g.token && a.token!=b.token
            && a.slots[1]==null && b.slots[1]==null && a.slots.length==2
            && a.current==a.slots && g.current==b.slots && a.hidden==a.slots && b.hidden==b.slots
            && m.hidden!=a.hidden && g.hidden!=b.hidden && m.hidden[0]==m.token && g.hidden[0]==g.token
            && m.parentFirst()==m.token && m.parentHidden()==m.token && a.alternate==null && b.alternate==null) {
            a.current=replacement;b.current=a.slots;m.hidden=replacement;g.hidden=b.slots;a.alternate=other;
            a.current[1]=b.token;b.current[1]=extra;
            if(m.current==replacement && g.current==m.slots && a.current[0]==extra && a.current[1]==g.token
                && a.slots[1]==extra && b.slots[1]==null && a.alternate[0]==wrong && wrong.value==9 && b.alternate==null
                && m.hidden==replacement && a.hidden==a.slots && g.hidden==b.slots && b.first()==m.token) {
                b.current[0].bump(7);a.current=null;
                try {Node ignored=a.current[0];Log.i("WRONG","null array returned");}
                catch(NullPointerException expected){Log.i("BASE_ARRAYS","null array caught");}
                try {Node ignored=b.slots[2];Log.i("WRONG","bounds returned");}
                catch(ArrayIndexOutOfBoundsException expected){Log.i("BASE_ARRAYS","bounds caught");}
                if(a.current==null && m.current==null && b.current[0]==m.token && m.token.value==@BUMP@
                    && g.token.value==31 && extra.value==77 && a.slots[1]==extra && m.hidden[1]==g.token)
                    Log.i("BASE_ARRAYS","@MARKER@");
            }
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("BASE_ARRAYS","destroy");}
}'''

def compile_parts(work,d8,updated=False,extra='',unused=False):
    work.mkdir();seed=17 if updated else 11
    files=dict(JAVA_STUBS);files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/RackBase.java']=BASE_JAVA.replace('@EXTRA@',extra);files[f'{OWNER}/Meter.java']=METER_JAVA;files[f'{OWNER}/Gauge.java']=GAUGE_JAVA;files[f'{OWNER}/Node.java']=NODE_JAVA;files[f'{OWNER}/Token.java']=TOKEN_JAVA
    if unused:files[f'{OWNER}/Unused.java']='package sample.armr.dispatch;public final class Unused{public Unused(){}}'
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA.replace('@SEED@',str(seed)).replace('@BUMP@',str(seed+7)).replace('@MARKER@','updated base arrays' if updated else 'exact base arrays')
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary base reference array fields',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['RackBase','Gauge'],['Meter'],['Node','Token']]
    if unused:groups[-1].append('Unused')
    if updated:groups.reverse()
    parts={}
    for i,names in enumerate(groups,1):
        out=work/f'dex{i}';out.mkdir();checked('D8 exact source class parts',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),*(str(classes/OWNER/(name+'.class')) for name in names)]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts

def proof(parts):
    root=owner_part(parts,ACT);base=owner_part(parts,BASE);meter=owner_part(parts,METER)
    bn,bd,bt,bi,bm,bf=base;ops=list(scan(bd,bm[(BASE,'<init>','(I)V')]))
    assert [bi[w[1]] for _,w in ops if w[0]&255 in (0x70,0x76)]==[('Ljava/lang/Object;','<init>','()V'),(NODE,'<init>','(I)V')]
    assert [bt[w[1]] for _,w in ops if w[0]&255==0x22]==[NODE]
    assert [bt[w[1]] for _,w in ops if w[0]&255==0x23]==[NARRAY]
    writes=[bf[w[1]] for _,w in ops if w[0]&255==0x5b];assert [(BASE,'token',NODE),(BASE,'slots',NARRAY),(BASE,'current',NARRAY),(BASE,'hidden',NARRAY)]==writes,writes
    assert len([w for _,w in ops if w[0]&255==0x4d])==1
    mn,md,mt,mi,mm,mf=meter;mops=list(scan(md,mm[(METER,'<init>','(I)V')]))
    assert [mt[w[1]] for _,w in mops if w[0]&255==0x23]==[NARRAY]
    assert [mf[w[1]] for _,w in mops if w[0]&255==0x5b]==[(METER,'hidden',NARRAY)]
    assert [mf[w[1]] for _,w in scan(md,mm[(METER,'parentFirst',f'(){NODE}')]) if w[0]&255==0x54]==[(BASE,'slots',NARRAY)]
    assert [mf[w[1]] for _,w in scan(md,mm[(METER,'parentHidden',f'(){NODE}')]) if w[0]&255==0x54]==[(BASE,'hidden',NARRAY)]
    rn,r,rt,ri,rm,rf=root;rops=list(scan(r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    uses={rf[w[1]] for _,w in rops if w[0]&255 in (0x54,0x5b)}
    assert {(BASE,'slots',NARRAY),(BASE,'current',NARRAY),(BASE,'hidden',NARRAY),(BASE,'alternate',TARRAY),(METER,'current',NARRAY),(GAUGE,'current',NARRAY),(METER,'hidden',NARRAY),(GAUGE,'hidden',NARRAY)}<=uses,uses
    assert {rt[w[1]] for _,w in rops if w[0]&255==0x23}=={NARRAY,TARRAY}
    print('actual D8 base final exact Node[] and Ready child store; separate declaring/hidden leaf array declarations; root real Node[] and Token[] aliases', sorted(uses))
    return root,rops,base,ops,meter,mops

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)};result=combined(checked('actual ordinary base array field launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated base arrays' if updated else 'exact base arrays';expected=[f'android_log_info tag="BASE_ARRAYS" message="{m}"' for m in ('null array caught','bounds caught',marker,'destroy')];actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="BASE_ARRAYS"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result or 'tag="WRONG"' in result:raise SystemExit('actual ordinary base array fields mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);args=p.parse_args();armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'base-array.apk',parts);updated=apk(work/'base-array-v2.apk',changed,2);assert original.read_bytes()!=updated.read_bytes()
        (rn,r,rt,ri,rm,rf),rops,(bn,bd,bt,bi,bm,bf),bops,(mn,md,mt,mi,mm,mf),mops=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old;print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect ordinary inherited array fields',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='));assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare exact inherited array fields',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]));execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'ordinary-base-arrays\x00\xff';save.write_bytes(saved);env={**os.environ,'ARMR_HOME':str(lib)}
        controls=[];reason='ordinary inherited base requires an exact abstract direct Object class'
        invalid=[('abstract-array','public RackBase[] forbidden;','['+BASE,False,reason),('multi-array','public Node[][] forbidden;','['+NARRAY,False,reason),('static-array','public static Node[] forbidden;',NARRAY,False,reason),('platform-array','public String[] forbidden;','[Ljava/lang/String;',False,reason),('primitive-array','public int[] forbidden;','[I',False,reason),('unallocated-array','public Unused[] forbidden;',f'[L{OWNER}/Unused;',True,'ordinary app reference field target is not an actually allocated admitted class')]
        for name,extra,desc,unused,why in invalid:
            badparts=compile_parts(work/name,d8,extra=extra,unused=unused);assert (BASE,'forbidden',desc) in owner_part(badparts,BASE)[-1];controls.append((name,apk(work/(name+'.apk'),badparts),why))
        allparts={'AndroidManifest.xml':manifest(1),**parts};cur_id=rf.index((BASE,'current',NARRAY));slots_id=rf.index((BASE,'slots',NARRAY));alt_id=rf.index((BASE,'alternate',TARRAY));cur_at,cur_w=next((at,w) for at,w in rops if w[0]&255==0x5b and w[1]==cur_id)
        leaf_at,_=next((at,w) for at,w in mops if w[0]&255==0x5b and mf[w[1]]==(METER,'hidden',NARRAY))
        for name,member,at,word in [('final-base-array-write',rn,cur_at+2,slots_id),('leaf-final-base-array-write',mn,leaf_at+2,mf.index((BASE,'slots',NARRAY)))]:
            controls.append((name,verified_mutation(allparts,member,at,[word],work/(name+'.apk')),'final ordinary object field write outside constructor'))
        for name,bad,why in controls:
            cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or why.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or why.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        dynamic=[];alt_at,_=next((at,w) for at,w in rops if w[0]&255==0x5b and w[1]==alt_id)
        bad=verified_mutation(allparts,rn,alt_at+2,[cur_id],work/'wrong-array-component.apk');dynamic.append(('wrong-array-component',bad,'incompatible ordinary object field value or exact reference type'))
        ga_id=rf.index((GAUGE,'current',NARRAY));me_id=rf.index((METER,'current',NARRAY));ga_at,_=next((at,w) for at,w in rops if w[0]&255==0x54 and w[1]==ga_id)
        bad=verified_mutation(allparts,rn,ga_at+2,[me_id],work/'wrong-symbolic-sibling.apk');dynamic.append(('wrong-symbolic-sibling',bad,'wrong exact class or identity'))
        base_hidden_id=bf.index((BASE,'hidden',NARRAY));gauge_hidden_id=bf.index((GAUGE,'hidden',NARRAY));hide_at,_=next((at,w) for at,w in bops if w[0]&255==0x5b and w[1]==base_hidden_id)
        bad=verified_mutation(allparts,bn,hide_at+2,[gauge_hidden_id],work/'unfinished-leaf-array.apk');dynamic.append(('unfinished-leaf-array',bad,'ordinary abstract base constructor cannot access an unfinished leaf field'))
        boff=bm[(BASE,'<init>','(I)V')];regs,inputs=struct.unpack_from('<HH',bd,boff);this=regs-inputs;put_at,put_w=next((at,w) for at,w in bops if w[0]&255==0x4d);assert put_w[0]>>8!=this
        bad=verified_mutation(allparts,bn,put_at,[(this<<8)|0x4d],work/'unready-array-element.apk');dynamic.append(('unready-array-element',bad,'ordinary object reference is not initialized'))
        # Retarget an actual compiler Token[] element store to the simultaneously
        # live Node[] register, leaving value/index unchanged. The wrong Ready
        # element class must produce the existing Java array-store exception.
        n_at,n_w=next((at,w) for at,w in rops if w[0]&255==0x23 and rt[w[1]]==NARRAY);t_at,t_w=next((at,w) for at,w in rops if w[0]&255==0x23 and rt[w[1]]==TARRAY)
        n_reg=(n_w[0]>>8)&15;t_reg=(t_w[0]>>8)&15;assert n_at<t_at and n_reg!=t_reg
        wrong_put_at,wrong_put=next((at,w) for at,w in rops if at>t_at and w[0]&255==0x4d and w[1]&255==t_reg)
        bad=verified_mutation(allparts,rn,wrong_put_at+2,[(wrong_put[1]&0xff00)|n_reg],work/'wrong-ready-array-element.apk');dynamic.append(('wrong-ready-array-element',bad,'ArrayStoreException'))
        for name,bad,why in dynamic:
            isolated=work/('isolated-'+name);checked('prepare inherited array runtime control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]));held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            out=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if out.returncode==0 or why.lower() not in combined(out).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong runtime refusal '+name+':\n'+combined(out))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered exact base arrays',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved;execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_BASE_ARRAY_FIELDS_PASS exact concrete component, inherited final and hidden array fields, Ready elements and aliases, null/bounds, transactional refusals and update/save')
if __name__=='__main__':main()
