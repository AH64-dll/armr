#!/usr/bin/env python3
"""Actual self-authored D8 exact ordinary final-component array arguments/results."""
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
NODE=f'L{OWNER}/Node;'
TOKEN=f'L{OWNER}/Token;'
NARRAY='['+NODE
TARRAY='['+TOKEN
RELAY=f'({NARRAY}I){NARRAY}'
CHOOSE=f'({NARRAY}{TARRAY}){NARRAY}'
ECHO=f'({NARRAY}){NARRAY}'
TECHO=f'({TARRAY}){TARRAY}'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class RackBase {
    public int total;
    protected RackBase(int n){super();total=n;}
    public Node[] relay(Node[] a,int n){total+=n;if(a!=null)a[0].bump(n);return a;}
    public final Node[] echo(Node[] a){return a;}
    @EXTRA@
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends RackBase {
    public Meter(int n){super(n);}
    @Override public Node[] relay(Node[] a,int n){return super.relay(a,n*2);}
    @LEAF_EXTRA@
    public Node[] choose(Node[] a,Token[] b){return a;}
    public Token[] tokenEcho(Token[] a){return a;}
}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    @ROOT_EXTRA@
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Meter m=new Meter(@SEED@);RackBase a=m;Gauge g=new Gauge(31);RackBase b=g;
        Node node=new Node(10);Node[] nodes=new Node[2];nodes[0]=node;
        Token token=new Token(91);Token[] tokens=new Token[2];tokens[0]=token;
        @MORE@
        if(a.relay(nodes,3)==nodes && node.value==16 && m.total==@TOTAL1@
            && b.relay(nodes,5)==nodes && node.value==21 && g.total==36
            && m.relay(nodes,4)==nodes && node.value==29 && m.total==@TOTAL2@
            && g.relay(null,2)==null && g.total==38
            && a.echo(nodes)==nodes && b.echo(null)==null
            && m.tokenEcho(tokens)==tokens && m.choose(nodes,tokens)==nodes
            && m.choose(null,tokens)==null && tokens[0]==token && token.value==91
            && nodes[0]==node && nodes[1]==null && nodes.length==2){
            RackBase none=null;
            try{none.echo(nodes);Log.i("WRONG","null receiver returned");}
            catch(NullPointerException expected){Log.i("ARRAY_CALLS","null receiver caught");}
            try{Node ignored=a.echo(nodes)[2];Log.i("WRONG","bounds returned");}
            catch(ArrayIndexOutOfBoundsException expected){Log.i("ARRAY_CALLS","bounds caught");}
            Log.i("ARRAY_CALLS","@MARKER@");
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("ARRAY_CALLS","destroy");}
}'''

def compile_parts(work,d8,updated=False,extra='',more='',unused=False,leaf_extra='',root_extra=''):
    work.mkdir();seed=17 if updated else 11
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/RackBase.java']=BASE_JAVA.replace('@EXTRA@',extra)
    files[f'{OWNER}/Meter.java']=METER_JAVA.replace('@LEAF_EXTRA@',leaf_extra)
    files[f'{OWNER}/Gauge.java']='package sample.armr.dispatch;public final class Gauge extends RackBase{public Gauge(int n){super(n);}}'
    files[f'{OWNER}/Node.java']='package sample.armr.dispatch;public final class Node{public int value;public Node(int n){value=n;}public void bump(int n){value+=n;}}'
    files[f'{OWNER}/Token.java']='package sample.armr.dispatch;public final class Token{public final int value;public Token(int n){value=n;}}'
    if unused:files[f'{OWNER}/Unused.java']='package sample.armr.dispatch;public final class Unused{public Unused(){}}'
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA.replace('@ROOT_EXTRA@',root_extra).replace('@SEED@',str(seed)).replace('@TOTAL1@',str(seed+6)).replace('@TOTAL2@',str(seed+14)).replace('@MORE@',more).replace('@MARKER@','updated array calls' if updated else 'exact array calls')
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary array calls',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['RackBase','Gauge'],['Meter'],['Node','Token']]
    if unused:groups[-1].append('Unused')
    if updated:groups.reverse()
    parts={}
    for i,names in enumerate(groups,1):
        out=work/f'dex{i}';out.mkdir()
        checked('D8 exact ordinary array method parts',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),*(str(classes/OWNER/(name+'.class')) for name in names)]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts

def proof(parts):
    root=owner_part(parts,ACT);rn,r,rt,ri,rm,rf=root
    rops=list(scan(r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    calls=[ri[w[1]] for _,w in rops if w[0]&255 in (0x6e,0x74)]
    assert {(BASE,'relay',RELAY),(METER,'relay',RELAY),(GAUGE,'relay',RELAY),(BASE,'echo',ECHO),(METER,'choose',CHOOSE),(METER,'tokenEcho',TECHO)}<=set(calls),calls
    meter=owner_part(parts,METER);mn,md,mt,mi,mm,mf=meter
    super_calls=[mi[w[1]] for _,w in scan(md,mm[(METER,'relay',RELAY)]) if w[0]&255 in (0x6f,0x75)]
    assert super_calls==[(BASE,'relay',RELAY)],super_calls
    assert (BASE,'relay',RELAY) in owner_part(parts,BASE)[4] and (GAUGE,'relay',RELAY) not in owner_part(parts,GAUGE)[4]
    assert {rt[w[1]] for _,w in rops if w[0]&255==0x23}=={NARRAY,TARRAY}
    print('actual D8 array virtual declaration, inherited target, exact override and invoke-super; direct leaf exact array signatures',calls,super_calls)
    return root,rops,meter

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual ordinary typed array call launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated array calls' if updated else 'exact array calls'
    expected=[f'android_log_info tag="ARRAY_CALLS" message="{m}"' for m in ('null receiver caught','bounds caught',marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="ARRAY_CALLS"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result or 'tag="WRONG"' in result:raise SystemExit('actual ordinary array calls mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);args=p.parse_args()
    armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'array-calls.apk',parts);updated=apk(work/'array-calls-v2.apk',changed,2);assert original.read_bytes()!=updated.read_bytes()
        (rn,r,rt,ri,rm,rf),rops,(mn,md,mt,mi,mm,mf)=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]))
            assert 'managed_pilot=not_admitted' in old,old
            print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect ordinary typed array methods',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='))
        assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare ordinary typed array methods',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]));execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'ordinary-array-calls\x00\xff';save.write_bytes(saved);env={**os.environ,'ARMR_HOME':str(lib)}
        reason='ordinary inherited base requires an exact abstract direct Object class'
        invalid=[('abstract-array','public RackBase[] bad(RackBase[] a){return a;}','',False,reason),('multi-array','public Node[][] bad(Node[][] a){return a;}','',False,reason),('platform-array','public String[] bad(String[] a){return a;}','',False,reason),('primitive-array','public int[] bad(int[] a){return a;}','',False,reason),('clone-array','public Node[] clone(){return null;}','',False,reason),('unadmitted-array','public Unused[] bad(Unused[] a){return a;}','if(a.bad(null)!=null)Log.i("WRONG","unexpected");',True,'ordinary object method requires a bounded exact')]
        for name,extra,more,unused,why in invalid:
            badparts=compile_parts(work/name,d8,extra=extra,more=more,unused=unused)
            assert any(k[0]==BASE and k[1]==('clone' if name=='clone-array' else 'bad') for k in owner_part(badparts,BASE)[4])
            bad=apk(work/(name+'.apk'),badparts);cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or why.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or why.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        # These real selected call sites prove the extension is limited to
        # ordinary nonconstructor methods, not Activity helpers or Object.clone.
        excluded=[
            ('root-helper', '', 'private static Node[] bad(Node[] a){return a;}', 'if(bad(nodes)!=nodes)Log.i("WRONG","unexpected");',ACT,'bad',ECHO,'helper must accept at most five input words and exact admitted argument/result types'),
            ('array-constructor', 'public Meter(Node[] a){super(7);}', '', 'Meter extra=new Meter(nodes);if(extra.total!=7)Log.i("WRONG","unexpected");',METER,'<init>',f'({NARRAY})V','ordinary object method requires a bounded exact'),
            ('leaf-clone', 'public Node[] clone(){return null;}', '', 'if(m.clone()!=null)Log.i("WRONG","unexpected");',METER,'clone',f'(){NARRAY}','ordinary exact array method cannot model a platform clone override'),
        ]
        for name,leaf_extra,root_extra,more,owner,method,desc,why in excluded:
            badparts=compile_parts(work/name,d8,more=more,leaf_extra=leaf_extra,root_extra=root_extra)
            assert (owner,method,desc) in owner_part(badparts,owner)[4]
            bad=apk(work/(name+'.apk'),badparts);cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or why.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or why.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        allparts={'AndroidManifest.xml':manifest(1),**parts};dynamic=[]
        # The compiler emits a real Token[] argument, so retarget that exact
        # invoke to the same receiver's inherited Node[] method. The reference
        # register stays untouched, and the call must refuse before effects.
        at,w=next((at,w) for at,w in rops if w[0]&255 in (0x6e,0x74) and ri[w[1]]==(METER,'tokenEcho',TECHO))
        target=ri.index((BASE,'echo',ECHO))
        dynamic.append(('wrong-component-argument',verified_mutation(allparts,rn,at+2,[target],work/'wrong-component-argument.apk'),'wrong exact declared type'))
        # Retarget the actual return-object from the Node[] parameter to the
        # simultaneously live Token[] parameter, keeping the declared result.
        off=mm[(METER,'choose',CHOOSE)];regs,inputs=struct.unpack_from('<HH',md,off);node_reg=regs-inputs+1;token_reg=regs-inputs+2
        returns=[(at,w) for at,w in scan(md,off) if w[0]&255==0x11];assert len(returns)==1;at,w=returns[0];assert w[0]>>8==node_reg
        dynamic.append(('wrong-component-result',verified_mutation(allparts,mn,at,[(token_reg<<8)|0x11],work/'wrong-component-result.apk'),'wrong exact declared type'))
        dynamic.append(('scalar-result',verified_mutation(allparts,mn,at,[((regs-inputs)<<8)|0x11],work/'scalar-result.apk'),'wrong exact declared type'))
        for name,bad,why in dynamic:
            isolated=work/('isolated-'+name);checked('prepare ordinary array runtime control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]));held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            out=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if out.returncode==0 or why.lower() not in combined(out).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong runtime refusal '+name+':\n'+combined(out))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered ordinary array calls',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved;execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_ARRAY_CALLS_PASS exact nullable final-component arrays through ordinary direct/inherited/override/super calls, identity and mutation, transactional refusals and update/save')
if __name__=='__main__':main()
