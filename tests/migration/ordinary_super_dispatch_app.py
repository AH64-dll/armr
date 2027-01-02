#!/usr/bin/env python3
"""Actual self-authored D8 exact ordinary direct-parent super calls."""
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
from ordinary_virtual_dispatch_app import owner_part, verified_mutation
from delegated_constructor_arrays_app import scan

OWNER=ROOT_OWNER
BASE=f'L{OWNER}/DialBase;'
METER=f'L{OWNER}/Meter;'
GAUGE=f'L{OWNER}/Gauge;'
NODE=f'L{OWNER}/Node;'
STRING='Ljava/lang/String;'
BASE_JAVA='''package sample.armr.dispatch;
public abstract class DialBase {
    public final int id;public int total;
    protected DialBase(int n){super();id=n;total=1;}
    public int score(int n){total+=n;return id+n;}
    public DialBase relay(DialBase other,int n){total+=n;return other;}
    public Node node(Node value){total+=1;return value;}
    public String label(String value){return value;}
    public final int readTotal(){return total;}
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends DialBase {
    public Meter(int n){super(n);}
    @Override public int score(int n){int v=super.score(n);total+=n;return v+@BIAS@;}
    @Override public DialBase relay(DialBase other,int n){DialBase v=super.relay(other,n);if(v==other){total+=2*n;return this;}return v;}
    @Override public Node node(Node value){Node v=super.node(value);total+=2;return v;}
    @Override public String label(String value){if(value==null)return super.label(null);return super.label("@LABEL@");}
    public int parentScore(int n){return super.score(n);}
    public int parentTotal(){return super.readTotal();}
    public int parentWithOther(Meter other,int n){int keep=other.id;int v=super.score(n);return keep+v;}
}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Meter m=new Meter(@SEED@);Meter another=new Meter(7);DialBase a=m;
        Gauge g=new Gauge(31);DialBase b=g;Node n=new Node(9);
        if(a.score(2)==@SCORE2@ && b.score(3)==34 && m.score(1)==@SCORE1@ && g.score(4)==35
            && m.parentScore(1)==@PARENT@ && m.parentWithOther(another,1)==@OTHER@ && another.total==1) {
            if(a.relay(b,2)==m && b.relay(a,3)==m && m.relay(null,1)==m && g.relay(null,2)==null
                && a.node(n)==n && b.node(n)==n && m.node(null)==null && g.node(null)==null
                && m.parentTotal()==24 && a.readTotal()==24 && b.readTotal()==15 && another.total==1 && n.value==9) {
                Log.i("ORDINARY_SUPER",a.label("first"));Log.i("ORDINARY_SUPER",g.label("@LABEL2@"));
                if(a.label(null)==null && b.label(null)==null && a==m && b==g){
                    DialBase none=null;try{none.score(1);Log.i("WRONG","null returned");}
                    catch(NullPointerException expected){Log.i("ORDINARY_SUPER","null virtual caught");}
                    Log.i("ORDINARY_SUPER","@MARKER@");
                }
            }
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("ORDINARY_SUPER","destroy");}
}'''
SIG={'score':'(I)I','relay':f'({BASE}I){BASE}','node':f'({NODE}){NODE}','label':f'({STRING}){STRING}','readTotal':'()I'}

def compile_parts(work,d8,update=False):
    work.mkdir();seed=17 if update else 11;bias=120 if update else 100
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/DialBase.java']=BASE_JAVA
    files[f'{OWNER}/Meter.java']=METER_JAVA.replace('@BIAS@',str(bias)).replace('@LABEL@','super meter updated' if update else 'super meter exact')
    files[f'{OWNER}/Gauge.java']='package sample.armr.dispatch; public final class Gauge extends DialBase {public Gauge(int n){super(n);}}'
    files[f'{OWNER}/Node.java']='package sample.armr.dispatch; public final class Node {public final int value;public Node(int n){value=n;}}'
    replacement={'@SEED@':str(seed),'@SCORE2@':str(seed+2+bias),'@SCORE1@':str(seed+1+bias),'@PARENT@':str(seed+1),'@OTHER@':str(seed+1+7),'@LABEL2@':'gauge updated' if update else 'gauge exact','@MARKER@':'updated ordinary super' if update else 'exact ordinary super'}
    entry=ENTRY_JAVA
    for key,value in replacement.items():entry=entry.replace(key,value)
    files[f'{OWNER}/EntryActivity.java']=entry
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac ordinary super',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    groups=[['EntryActivity'],['DialBase'],['Meter'],['Gauge','Node']]
    if update:groups.reverse()
    parts={}
    for i,names in enumerate(groups,1):
        out=work/f'dex{i}';out.mkdir();checked('D8 actual ordinary super parts',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),*(str(classes/OWNER/(name+'.class')) for name in names)]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts

def first_super(part,method,signature,target):
    _,data,types,ids,defs=part;off=defs[(METER,method,signature)];regs,inputs=struct.unpack_from('<HH',data,off);receiver=regs-inputs
    ops=list(scan(data,off));calls=[(a,w) for a,w in ops if w[0]&255 in (0x6f,0x75)]
    assert calls and all(ids[w[1]]==(BASE,target,SIG[target]) for _,w in calls),(method,calls)
    for a,w in calls:
        slots=[w[2]&15,(w[2]>>4)&15,(w[2]>>8)&15,w[2]>>12,(w[0]>>8)&15][:w[0]>>12] if w[0]&255==0x6f else list(range(w[2],w[2]+(w[0]>>8)))
        assert slots[0]==receiver,(method,w,receiver,slots)
    return calls[0],ops,receiver

def proof(parts):
    root=owner_part(parts,ACT);meter=owner_part(parts,METER);rn,r,rt,ri,rm=root
    root_ops=list(scan(r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    root_calls=[ri[w[1]] for _,w in root_ops if w[0]&255 in (0x6e,0x74)]
    assert {(BASE,'score',SIG['score']),(METER,'score',SIG['score']),(GAUGE,'score',SIG['score']), (BASE,'relay',SIG['relay']), (BASE,'node',SIG['node']), (METER,'parentScore','(I)I'),(METER,'parentTotal','()I'),(METER,'parentWithOther',f'({METER}I)I')}<=set(root_calls),root_calls
    methods=[('score',SIG['score'],'score'),('relay',SIG['relay'],'relay'),('node',SIG['node'],'node'),('label',SIG['label'],'label'),('parentScore','(I)I','score'),('parentTotal','()I','readTotal'),('parentWithOther',f'({METER}I)I','score')]
    for name,desc,target in methods:first_super(meter,name,desc,target)
    print('actual D8 seven exact ordinary direct-parent invoke-super method bodies, including typed reference calls and virtual/super shared exact declaration; original this register proved')
    return root,root_ops,meter

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)};result=combined(checked('actual ordinary super launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    expected=[f'android_log_info tag="ORDINARY_SUPER" message="{m}"' for m in ('super meter updated' if updated else 'super meter exact','gauge updated' if updated else 'gauge exact','null virtual caught','updated ordinary super' if updated else 'exact ordinary super','destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="ORDINARY_SUPER"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result or 'tag="WRONG"' in result:raise SystemExit('actual ordinary super mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);args=p.parse_args();armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'super.apk',parts);updated=apk(work/'super-v2.apk',changed,2);assert original.read_bytes()!=updated.read_bytes()
        (rn,r,rt,ri,rm),rops,meter=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]))
            old_library=work/'old-library';old_prepare=invoke([str(args.legacy_armr.resolve(strict=True)),'prepare-managed','--trusted-owned-apk',str(original),str(old_library)])
            assert old_prepare.returncode!=0 and not old_library.exists(),combined(old_prepare)
            print('previous exact engine refused before staging:',combined(old_prepare).strip())
        line=next(l for l in combined(checked('inspect exact ordinary super',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='));assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare exact ordinary super',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]));execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'ordinary-super\x00\xff';save.write_bytes(saved);env={**os.environ,'ARMR_HOME':str(lib)}
        allparts={'AndroidManifest.xml':manifest(1),**parts};mn,md,mt,mi,mm=meter
        (score_at,score_words),_,this=first_super(meter,'score',SIG['score'],'score');assert score_words[0]&255==0x6f and score_words[0]>>12==2
        root_at,root_w=next((a,w) for a,w in rops if w[0]&255 in (0x6e,0x74) and ri[w[1]]==(BASE,'score',SIG['score']))
        root_opcode=(root_w[0]&0xff00)|(0x6f if root_w[0]&255==0x6e else 0x75)
        own_id=mi.index((METER,'score',SIG['score']));total_id=mi.index((BASE,'readTotal',SIG['readTotal']));assert score_words[2]&15==this and (score_words[2]>>4)&15!=this
        (final_at,final_words),_,_=first_super(meter,'parentTotal','()I','readTotal')
        final_opcode=(final_words[0]&0xff00)|(0x70 if final_words[0]&255==0x6f else 0x76)
        controls=[
            ('root-super',rn,root_at,[root_opcode],'ordinary super requires exact selected leaf and direct parent'),
            ('wrong-super-owner',mn,score_at+2,[own_id],'ordinary super requires exact direct admitted parent declaration'),
            ('wrong-super-count',mn,score_at+2,[total_id],'ordinary object call requires exact owner, opcode, access and argument count'),
            ('wrong-super-receiver',mn,score_at+4,[(score_words[2]&0xfff0)|((score_words[2]>>4)&15)],'ordinary super requires exact direct parent, caller and this register'),
            ('wrong-super-opcode',mn,final_at,[final_opcode],'ordinary inherited virtual requires exact opcode'),
        ]
        for name,member,at,words,reason in controls:
            bad=verified_mutation(allparts,member,at,words,work/(name+'.apk'));cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or reason.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or reason.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        (node_at,node_words),_,node_this=first_super(meter,'node',SIG['node'],'node');assert node_words[0]&255==0x6f and node_words[0]>>12==2 and (node_words[2]>>4)&15!=node_this
        bad=verified_mutation(allparts,mn,node_at+4,[(node_words[2]&0xff0f)|(node_this<<4)],work/'wrong-super-argument.apk')
        dynamic=[('wrong-super-argument',bad,'ordinary object receiver has wrong exact class or identity')]
        bn,bd,bt,bi,bm=owner_part(parts,BASE);off=bm[(BASE,'node',SIG['node'])];regs,inputs=struct.unpack_from('<HH',bd,off);base_this=regs-inputs
        ret=[(at,w) for at,w in scan(bd,off) if w[0]&255==0x11];assert len(ret)==1;ret_at,ret_words=ret[0];assert ret_words[0]>>8!=base_this
        bad=verified_mutation(allparts,bn,ret_at,[(base_this<<8)|0x11],work/'wrong-super-result.apk');dynamic.append(('wrong-super-result',bad,'ordinary object receiver has wrong exact class or identity'))
        (_,_),other_ops,other_this=first_super(meter,'parentWithOther',f'({METER}I)I','score');other_reg=other_this+1;n_reg=other_this+2
        # Replace a real two-word getfield from another ready Meter with two
        # one-word instructions: move-object this <- other, then const/4 of
        # the original field output. The invoke-super still reads the exact
        # this register; only the original distinct frame identity is wrong.
        iget_at,iget=next((a,w) for a,w in other_ops if w[0]&255==0x52 and w[0]>>12==other_reg)
        saved_reg=(iget[0]>>8)&15;assert other_this<16 and other_reg<16 and saved_reg not in (other_this,n_reg)
        pair=[(other_reg<<12)|(other_this<<8)|0x07,(saved_reg<<8)|0x12]
        bad=verified_mutation(allparts,mn,iget_at,pair,work/'changed-this-same-class.apk');dynamic.append(('changed-this-same-class',bad,'ordinary super requires the original frame receiver identity'))
        for name,bad,reason in dynamic:
            isolated=work/('isolated-'+name);checked('prepare ordinary super runtime control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]));held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            out=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if out.returncode==0 or reason.lower() not in combined(out).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong runtime refusal '+name+':\n'+combined(out))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered exact ordinary super',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved;execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_SUPER_DISPATCH_PASS actual exact direct parent methods on original Ready leaf, distinct from virtual dispatch, typed and transactional refusal controls and update/save')
if __name__=='__main__':main()
