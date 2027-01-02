#!/usr/bin/env python3
"""Actual self-authored D8 scalar reference cells in an ordinary abstract base."""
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
BASE=f'L{OWNER}/LinkBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
NODE=f'L{OWNER}/Node;'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class LinkBase {
    public final int id;
    public final Node token;
    public Node current,hidden;
    public LinkBase peer;
    @EXTRA@
    protected LinkBase(int n){super();id=n;token=new Node(n);current=token;hidden=token;}
    public Node getCurrent(){return current;}
    public void setCurrent(Node n){current=n;}
    public LinkBase getPeer(){return peer;}
    public void setPeer(LinkBase n){peer=n;}
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends LinkBase {
    public Node hidden;
    public Meter(int n){super(n);hidden=new Node(301);}
    public Node parentToken(){return super.token;}
    public Node parentHidden(){return super.hidden;}
}'''
GAUGE_JAVA='''package sample.armr.dispatch;
public final class Gauge extends LinkBase {
    public Node hidden;
    public Gauge(int n){super(n);hidden=new Node(431);}
}'''
NODE_JAVA='''package sample.armr.dispatch;
public final class Node {public int value;public Node(int n){value=n;}public void bump(int n){value+=n;}}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Gauge g=new Gauge(31);Meter m=new Meter(@SEED@);LinkBase a=m,b=g;
        Node extra=new Node(77);
        if(a.token==a.current && g.token==g.current && a.token!=b.token
            && a.hidden==a.token && m.hidden!=a.hidden && b.hidden==b.token && g.hidden!=b.hidden
            && a.peer==null && g.peer==null && a.id==@SEED@ && b.id==31
            && m.parentToken()==m.token && m.parentHidden()==a.hidden
            && a.token.value==@TOKEN@ && g.token.value==31 && m.hidden.value==@HIDDEN@ && g.hidden.value==431) {
            a.current=extra;b.current=a.token;m.hidden=extra;g.hidden=b.token;
            a.peer=b;b.peer=m;
            if(m.current==extra && g.current==m.token && a.getCurrent()==m.hidden
                && a.peer==g && g.peer==m && m.getPeer()==g && b.getPeer()==m
                && m.parentHidden()==m.token && a.hidden==a.token && g.hidden==b.token) {
                b.getCurrent().bump(7);a.setPeer(null);a.setCurrent(null);
                if(a.peer==null && m.current==null && b.peer==m && g.current==m.token
                    && m.token.value==@BUMP@ && b.token.value==31 && extra.value==77 && a.hidden==a.token && m.hidden==extra) {
                    LinkBase none=null;try{Node ignored=none.current;Log.i("WRONG","null field returned");}
                    catch(NullPointerException expected){Log.i("BASE_REFS","null field caught");}
                    Log.i("BASE_REFS","@MARKER@");
                }
            }
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("BASE_REFS","destroy");}
}'''

def compile_parts(work,d8,updated=False,extra='',unused=False):
    work.mkdir();seed=17 if updated else 11
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/LinkBase.java']=BASE_JAVA.replace('@EXTRA@',extra)
    files[f'{OWNER}/Meter.java']=METER_JAVA;files[f'{OWNER}/Gauge.java']=GAUGE_JAVA;files[f'{OWNER}/Node.java']=NODE_JAVA
    if unused:files[f'{OWNER}/Unused.java']='package sample.armr.dispatch;public final class Unused{public Unused(){}}'
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA.replace('@SEED@',str(seed)).replace('@TOKEN@',str(seed)).replace('@HIDDEN@','301').replace('@BUMP@',str(seed+7)).replace('@MARKER@','updated base references' if updated else 'exact base references')
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary base scalar reference fields',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['LinkBase','Gauge'],['Meter'],['Node']]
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
    calls=[bi[w[1]] for _,w in ops if w[0]&255 in (0x70,0x76)]
    assert calls==[('Ljava/lang/Object;','<init>','()V'),(NODE,'<init>','(I)V')],calls
    assert [bt[w[1]] for _,w in ops if w[0]&255==0x22]==[NODE]
    writes=[bf[w[1]] for _,w in ops if w[0]&255==0x5b]
    assert [(BASE,'token',NODE),(BASE,'current',NODE),(BASE,'hidden',NODE)]==writes,writes
    mn,md,mt,mi,mm,mf=meter
    leaf_ops=list(scan(md,mm[(METER,'<init>','(I)V')]))
    assert [mi[w[1]] for _,w in leaf_ops if w[0]&255 in (0x70,0x76)]==[(BASE,'<init>','(I)V'),(NODE,'<init>','(I)V')]
    assert [mf[w[1]] for _,w in leaf_ops if w[0]&255==0x5b]==[(METER,'hidden',NODE)]
    assert [mf[w[1]] for _,w in scan(md,mm[(METER,'parentToken',f'(){NODE}')]) if w[0]&255==0x54]==[(BASE,'token',NODE)]
    assert [mf[w[1]] for _,w in scan(md,mm[(METER,'parentHidden',f'(){NODE}')]) if w[0]&255==0x54]==[(BASE,'hidden',NODE)]
    rn,r,rt,ri,rm,rf=root;rops=list(scan(r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    uses={rf[w[1]] for _,w in rops if w[0]&255 in (0x54,0x5b)}
    assert {(BASE,'current',NODE),(BASE,'token',NODE),(BASE,'hidden',NODE),(BASE,'peer',BASE),(METER,'current',NODE),(GAUGE,'current',NODE),(METER,'hidden',NODE),(GAUGE,'hidden',NODE)}<=uses,uses
    print('actual D8 base constructor creates independent Ready Node, three exact reference stores, leaf hidden and explicit base declaration remain distinct; root exact symbolic base/leaf reference fields',sorted(uses))
    return root,rops,base,ops,meter,leaf_ops

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)};result=combined(checked('actual ordinary base reference fields launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    marker='updated base references' if updated else 'exact base references';expected=[f'android_log_info tag="BASE_REFS" message="{m}"' for m in ('null field caught',marker,'destroy')];actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="BASE_REFS"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result or 'tag="WRONG"' in result:raise SystemExit('actual ordinary base reference fields mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);args=p.parse_args();armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'base-ref.apk',parts);updated=apk(work/'base-ref-v2.apk',changed,2);assert original.read_bytes()!=updated.read_bytes()
        (rn,r,rt,ri,rm,rf),rops,(bn,bd,bt,bi,bm,bf),bops,(mn,md,mt,mi,mm,mf),mops=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old;print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect ordinary base reference fields',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='));assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare exact ordinary base refs',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]));execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'ordinary-base-refs\x00\xff';save.write_bytes(saved);env={**os.environ,'ARMR_HOME':str(lib)}
        controls=[]
        invalid=[('abstract-array-field','public LinkBase[] forbidden;','['+BASE,False,'ordinary inherited base requires an exact abstract direct Object class'),('static-field','public static Node forbidden;',NODE,False,'ordinary inherited base requires an exact abstract direct Object class'),('platform-field','public String forbidden;','Ljava/lang/String;',False,'ordinary inherited base requires an exact abstract direct Object class'),('unallocated-field','public Unused forbidden;',f'L{OWNER}/Unused;',True,'ordinary app reference field target is not an actually allocated admitted class')]
        for name,extra,desc,unused,reason in invalid:
            badparts=compile_parts(work/name,d8,extra=extra,unused=unused);assert (BASE,'forbidden',desc) in owner_part(badparts,BASE)[-1]
            controls.append((name,apk(work/(name+'.apk'),badparts),reason))
        allparts={'AndroidManifest.xml':manifest(1),**parts}
        current_id=rf.index((BASE,'current',NODE));token_id=rf.index((BASE,'token',NODE));peer_id=rf.index((BASE,'peer',BASE));cur_at,cur_w=next((at,w) for at,w in rops if w[0]&255==0x5b and w[1]==current_id)
        leaf_at,leaf_w=next((at,w) for at,w in mops if w[0]&255==0x5b and mf[w[1]]==(METER,'hidden',NODE))
        for name,member,at,word in [('final-base-write',rn,cur_at+2,token_id),('leaf-final-base-write',mn,leaf_at+2,mf.index((BASE,'token',NODE)))]:
            controls.append((name,verified_mutation(allparts,member,at,[word],work/(name+'.apk')),'final ordinary object field write outside constructor'))
        for name,bad,reason in controls:
            cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or reason.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or reason.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        dynamic=[];assert (cur_w[0]>>8)&15!=cur_w[0]>>12
        bad=verified_mutation(allparts,rn,cur_at,[(cur_w[0]&0xf0ff)|((cur_w[0]>>12)<<8)],work/'wrong-node-value.apk');dynamic.append(('wrong-node-value',bad,'ordinary object receiver has wrong exact class or identity'))
        regs,inputs=struct.unpack_from('<HH',r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]);this=regs-inputs;peer_at,peer_w=next((at,w) for at,w in rops if w[0]&255==0x5b and w[1]==peer_id);assert this<16 and (peer_w[0]>>8)&15!=this
        bad=verified_mutation(allparts,rn,peer_at,[(peer_w[0]&0xf0ff)|(this<<8)],work/'wrong-peer-value.apk');dynamic.append(('wrong-peer-value',bad,'wrong exact declared type'))
        ga_id=rf.index((GAUGE,'current',NODE));me_id=rf.index((METER,'current',NODE));ga_at,_=next((at,w) for at,w in rops if w[0]&255==0x54 and w[1]==ga_id)
        bad=verified_mutation(allparts,rn,ga_at+2,[me_id],work/'wrong-symbolic-sibling.apk');dynamic.append(('wrong-symbolic-sibling',bad,'wrong exact class or identity'))
        base_hidden_id=bf.index((BASE,'hidden',NODE));gauge_hidden_id=bf.index((GAUGE,'hidden',NODE));hide_at,hide_w=next((at,w) for at,w in bops if w[0]&255==0x5b and w[1]==base_hidden_id)
        bad=verified_mutation(allparts,bn,hide_at+2,[gauge_hidden_id],work/'unfinished-leaf-field.apk');dynamic.append(('unfinished-leaf-field',bad,'ordinary abstract base constructor cannot access an unfinished leaf field'))
        # Same actual constructor/reference store opcode, but change the value
        # to the original unfinished receiver and the slot to the scalar base
        # peer declaration. It must not publish an unready reference.
        assert (hide_w[0]>>8)&15!=hide_w[0]>>12
        bad=verified_mutation(allparts,bn,hide_at,[(hide_w[0]&0xf0ff)|((hide_w[0]>>12)<<8),bf.index((BASE,'peer',BASE))],work/'unready-peer.apk');dynamic.append(('unready-peer',bad,'ordinary app object receiver is not initialized'))
        for name,bad,reason in dynamic:
            isolated=work/('isolated-'+name);checked('prepare ordinary scalar reference runtime control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]));held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            out=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if out.returncode==0 or reason.lower() not in combined(out).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong runtime refusal '+name+':\n'+combined(out))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered exact scalar base fields',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved;execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_BASE_REFERENCE_FIELDS_PASS authoritative inherited scalar refs, exact declaring final constructor/hidden slots, independent Ready identity and null, transactional refusals and update/save')
if __name__=='__main__':main()
