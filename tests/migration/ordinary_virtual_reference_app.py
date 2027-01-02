#!/usr/bin/env python3
"""Actual self-authored D8 inherited virtual calls with exact nullable scalar refs."""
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
    public final int id;
    public int total;
    protected DialBase(int n){super();id=n;total=1;}
    public DialBase relay(DialBase other,int n){total+=n;return other;}
    public Node node(Node value){total+=1;return value;}
    public String label(String value){return value;}
    public final Meter exactMeter(Meter value){return value;}
    @EXTRA@
}'''
METER_JAVA='''package sample.armr.dispatch;
public final class Meter extends DialBase {
    public Meter(int n){super(n);}
    @Override public DialBase relay(DialBase other,int n){total+=2*n;return this;}
    @Override public Node node(Node value){total+=2;return value;}
    @Override public String label(String value){if(value==null)return null;return "@LABEL@";}
}'''
ENTRY_JAVA='''package sample.armr.dispatch;
import android.app.Activity;import android.os.Bundle;import android.util.Log;
public final class EntryActivity extends Activity {
    private static DialBase makeGauge(int n){return new Gauge(n);}
    private static DialBase through(DialBase receiver,DialBase arg,int n){return receiver.relay(arg,n);}
    @Override protected void onCreate(Bundle state){super.onCreate(state);
        Meter m=new Meter(@SEED@);DialBase a=m;
        Gauge g=(Gauge)makeGauge(31);DialBase b=g;
        Node node=new Node(9);
        @MORE@
        if(a.relay(b,2)==m && b.relay(a,3)==m && m.relay(null,4)==m && g.relay(null,5)==null
            && through(a,b,1)==m && through(b,a,2)==m && m.id==@SEED@ && g.id==31) {
            if(a.node(node)==node && b.node(node)==node && m.node(null)==null && g.node(null)==null
                && b.exactMeter(m)==m && a.exactMeter(null)==null && node.value==9 && m.total==19 && g.total==13) {
                Log.i("VIRTUAL_REF",a.label("ignored"));Log.i("VIRTUAL_REF",b.label("@LABEL2@"));
                Log.i("VIRTUAL_REF",m.label("leaf input"));Log.i("VIRTUAL_REF",g.label("symbolic leaf"));
                if(a.label(null)==null && b.label(null)==null && a==m && b==g){
                    DialBase none=null;
                    try{through(none,a,1);Log.i("WRONG","null virtual returned");}
                    catch(NullPointerException expected){Log.i("VIRTUAL_REF","null receiver caught");}
                    Log.i("VIRTUAL_REF","@MARKER@");
                }
            }
        }
        finish();
    }
    @Override protected void onDestroy(){super.onDestroy();Log.i("VIRTUAL_REF","destroy");}
}'''

def compile_parts(work,d8,update=False,extra='',more='',unused=False):
    work.mkdir();seed=17 if update else 11;label='meter updated' if update else 'meter exact';marker='updated typed virtual' if update else 'exact typed virtual';label2='gauge updated' if update else 'gauge exact'
    files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='package android.app;public class Activity {public Activity(){} protected void onCreate(android.os.Bundle state){} protected void onDestroy(){} public void finish(){}}'
    files[f'{OWNER}/DialBase.java']=BASE_JAVA.replace('@EXTRA@',extra)
    files[f'{OWNER}/Meter.java']=METER_JAVA.replace('@LABEL@',label)
    files[f'{OWNER}/Gauge.java']='package sample.armr.dispatch; public final class Gauge extends DialBase {public Gauge(int n){super(n);}}'
    files[f'{OWNER}/Node.java']='package sample.armr.dispatch; public final class Node {public final int value;public Node(int n){value=n;}}'
    if unused: files[f'{OWNER}/Unused.java']='package sample.armr.dispatch; public final class Unused {public Unused(){}}'
    files[f'{OWNER}/EntryActivity.java']=ENTRY_JAVA.replace('@SEED@',str(seed)).replace('@MARKER@',marker).replace('@LABEL2@',label2).replace('@MORE@',more)
    src=[]
    for name,content in files.items():
        p=work/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(content,encoding='utf-8');src.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac typed inherited virtual fixture',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,src)]))
    names=[['EntryActivity'],['DialBase'],['Meter'],['Gauge','Node']]
    if unused:names[-1].append('Unused')
    if update:names.reverse()
    parts={}
    for i,group in enumerate(names,1):
        out=work/f'dex{i}';out.mkdir()
        checked('D8 exact class parts',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(out),*(str(classes/OWNER/(name+'.class')) for name in group)]))
        parts[f'classes{str(i) if i>1 else ""}.dex']=(out/'classes.dex').read_bytes()
    return parts

SIGNATURES={'relay':f'({BASE}I){BASE}','node':f'({NODE}){NODE}','label':f'({STRING}){STRING}','exactMeter':f'({METER}){METER}'}
def proof(parts):
    root=owner_part(parts,ACT);rn,r,rt,ri,rm=root
    ops=list(scan(r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]))
    calls=[ri[w[1]] for _,w in ops if w[0]&255 in (0x6e,0x74)]
    wanted={(o,n,SIGNATURES[n]) for o in (BASE,METER,GAUGE) for n in ('relay','node','label')}
    assert wanted<=set(calls),calls
    assert (BASE,'exactMeter',SIGNATURES['exactMeter']) in calls
    for k in ('relay','node','label'):
        assert (BASE,k,SIGNATURES[k]) in owner_part(parts,BASE)[4]
        assert (METER,k,SIGNATURES[k]) in owner_part(parts,METER)[4]
        assert (GAUGE,k,SIGNATURES[k]) not in owner_part(parts,GAUGE)[4]
    through=list(scan(r,rm[(ACT,'through',f'({BASE}{BASE}I){BASE}')]))
    assert [(BASE,'relay',SIGNATURES['relay'])]==[ri[w[1]] for _,w in through if w[0]&255 in (0x6e,0x74)]
    print('actual D8 exact typed reference virtual calls',calls,'Meter overrides and Gauge inherits; exact base and concrete reference words and String')
    return root,ops

def execute(armr,library,updated=False):
    env={**os.environ,'ARMR_HOME':str(library)}
    result=combined(checked('actual inherited typed reference launch',invoke([armr,'run','app','--wait','--trusted-owned-apk'],env)))
    label='meter updated' if updated else 'meter exact';label2='gauge updated' if updated else 'gauge exact';marker='updated typed virtual' if updated else 'exact typed virtual'
    expected=[f'android_log_info tag="VIRTUAL_REF" message="{m}"' for m in (label,label2,label,'symbolic leaf','null receiver caught',marker,'destroy')]
    actual=[l for l in result.splitlines() if l.startswith('android_log_info tag="VIRTUAL_REF"')]
    if actual!=expected or 'phase=destroyed_after_finish' not in result or 'tag="WRONG"' in result:
        raise SystemExit('actual typed inherited virtual mismatch:\n'+result)
    print(' | '.join(actual),next(l for l in result.splitlines() if l.startswith('managed_class=')))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);args=p.parse_args()
    armr=str(args.armr.resolve(strict=True));d8=args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work=Path(tmp);parts=compile_parts(work/'base',d8);changed=compile_parts(work/'update',d8,True)
        original=apk(work/'virtual-ref.apk',parts);updated=apk(work/'virtual-ref-v2.apk',changed,2);assert original.read_bytes()!=updated.read_bytes()
        (rn,r,rt,ri,rm),ops=proof(parts);proof(changed)
        if args.legacy_armr:
            old=combined(invoke([str(args.legacy_armr.resolve(strict=True)),'inspect-routes',str(original)]));assert 'managed_pilot=not_admitted' in old,old
            print('previous exact engine refused:',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
        line=next(l for l in combined(checked('inspect typed inherited virtual',invoke([armr,'inspect-routes',str(original)]))).splitlines() if l.startswith('managed_pilot='));assert 'layout_candidate' in line,line;print('bounded source selection',line)
        lib=work/'library';checked('prepare typed inherited virtual',invoke([armr,'prepare-managed','--trusted-owned-apk',str(original),str(lib)]));execute(armr,lib);execute(armr,lib)
        payload=lib/'payload'/'base.apk';before=payload.read_bytes();save=lib/'saves'/'عداد-🌱.bin';saved=b'typed-virtual\x00\xff';save.write_bytes(saved);env={**os.environ,'ARMR_HOME':str(lib)}
        invalid_sources=[
            ('platform-ref','public Object bad(Object v){return v;}','','()','ordinary inherited base requires an exact abstract direct Object class'),
            ('abstract-array-ref','public DialBase[] bad(DialBase[] v){return v;}','','()','ordinary inherited base requires an exact abstract direct Object class'),
            ('wide-ref','public long bad(long v){return v;}','','()','ordinary inherited base requires an exact abstract direct Object class'),
            ('clone-ref','public DialBase clone(){return this;}','','clone','ordinary inherited base requires an exact abstract direct Object class'),
            ('unallocated-ref','public Unused bad(Unused v){return v;}','if(a.bad(null)!=null)Log.i("WRONG","unexpected");','unused','ordinary object method requires a bounded exact'),
        ]
        for name,extra,more,mode,reason in invalid_sources:
            badparts=compile_parts(work/name,d8,extra=extra,more=more,unused=mode=='unused');bad=apk(work/(name+'.apk'),badparts)
            assert any(k[0]==BASE and k[1]==('clone' if mode=='clone' else 'bad') for k in owner_part(badparts,BASE)[4])
            cold=work/('refused-'+name);out=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
            if out.returncode==0 or cold.exists() or reason.lower() not in combined(out).lower():raise SystemExit('wrong cold refusal '+name+':\n'+combined(out))
            out=invoke([armr,'import','app',str(bad),'--force'],env)
            if out.returncode==0 or reason.lower() not in combined(out).lower() or payload.read_bytes()!=before or save.read_bytes()!=saved:raise SystemExit('wrong forced refusal '+name+':\n'+combined(out))
            print(name,'cold and forced refused; exact payload/save retained')
        allparts={'AndroidManifest.xml':manifest(1),**parts};controls=[]
        def first_call(name,owner=BASE):
            mid=ri.index((owner,name,SIGNATURES[name]));at,w=next((a,w) for a,w in ops if w[0]&255 in (0x6e,0x74) and w[1]==mid)
            assert w[0]&255==0x6e and w[0]>>12==(3 if name=='relay' else 2),(name,w)
            return at,w
        registers,inputs=struct.unpack_from('<HH',r,rm[(ACT,'onCreate','(Landroid/os/Bundle;)V')]);this=registers-inputs;assert this<16
        for name,method,reason,activity in [('base-arg','relay','wrong exact declared type',True),('node-arg','node','ordinary object receiver has wrong exact class or identity',False),('string-arg','label','managed argument is not a String',False),('narrow-arg','exactMeter','ordinary object receiver has wrong exact class or identity',False)]:
            at,w=first_call(method);replacement=this if activity else w[2]&15;assert (w[2]>>4)&15!=replacement
            word=(w[2]&0xff0f)|(replacement<<4)
            bad=verified_mutation(allparts,rn,at+4,[word],work/(name+'.apk'));controls.append((name,bad,reason))
        bn,bd,bt,bi,bm=owner_part(parts,BASE)
        for name,method,reason in [('node-result','node','ordinary object receiver has wrong exact class or identity'),('string-result','label','managed argument is not a String')]:
            off=bm[(BASE,method,SIGNATURES[method])];regs,inputs=struct.unpack_from('<HH',bd,off);receiver=regs-inputs
            returns=[(at,w) for at,w in scan(bd,off) if w[0]&255==0x11];assert len(returns)==1;at,w=returns[0]
            assert w[0]>>8!=receiver
            bad=verified_mutation(allparts,bn,at,[(receiver<<8)|0x11],work/(name+'.apk'));controls.append((name,bad,reason))
        for name,bad,reason in controls:
            isolated=work/('isolated-'+name);checked('prepare typed virtual runtime control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]));held=(isolated/'payload'/'base.apk').read_bytes();s=isolated/'saves'/save.name;s.write_bytes(saved)
            out=invoke([armr,'run','app','--wait','--trusted-owned-apk'],{**os.environ,'ARMR_HOME':str(isolated)})
            if out.returncode==0 or reason.lower() not in combined(out).lower() or (isolated/'payload'/'base.apk').read_bytes()!=held or s.read_bytes()!=saved:raise SystemExit('wrong runtime refusal '+name+':\n'+combined(out))
            print(name,'isolated actual runtime refused; exact payload/save retained')
        checked('update reordered typed inherited virtual',invoke([armr,'import','app',str(updated),'--force'],env));assert payload.read_bytes()==updated.read_bytes() and save.read_bytes()==saved;execute(armr,lib,True);execute(armr,lib,True)
        print('v2 exact updated archive',hashlib.sha256(updated.read_bytes()).hexdigest())
    print('ARMR_ORDINARY_VIRTUAL_REFERENCE_PASS actual bounded typed inherited dispatch, nullable exact base/concrete references and String, transactional refusals, update/save')
if __name__=='__main__':main()
