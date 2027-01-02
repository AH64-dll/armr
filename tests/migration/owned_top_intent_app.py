#!/usr/bin/env python3
"""Self-authored Activity same-top relaunch and actual Intent identity checks."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import tempfile
from managed_range_app import checked, combined, invoke
from managed_multi_native_app import JAVA_STUBS
from interface_dispatch_app import ROOT_OWNER, ACT, apk, manifest, find
from object_identity_app import scan, mutation

BASE='Lsample/armr/base/IntentActivity;'
JAVABODY='''
    private Intent original, delivered;
    private int resumes, basis;
    public @CLASS@(){super();basis=@BASIS@;}
    @Override protected void onCreate(Bundle b){super.onCreate(b);original=getIntent();Log.i("TOP_INTENT","create");}
    @Override protected void onStart(){super.onStart();Log.i("TOP_INTENT","start");}
    @Override protected void onResume(){super.onResume();resumes++;
        if(resumes==1){if(getIntent()==original && original.hasExtra("value") && original.getIntExtra("value",-1)==11 && basis==@BASIS@)Log.i("TOP_INTENT","resume-original");
            if(original.getIntExtra("cold",0)==1)finish();
        }else if(resumes==2){
            if(delivered!=null && original!=delivered && original.getIntExtra("value",-1)==11 && delivered.getIntExtra("value",-1)==@NEXT@ && basis==@BASIS@){
                int replace=delivered.getIntExtra("replace",0);
                if(replace==1 && getIntent()==delivered)Log.i("TOP_INTENT","@UPDATED@resume-replaced");
                if(replace==0 && getIntent()==original)Log.i("TOP_INTENT","@UPDATED@resume-original-retained");
                if(replace==2 && getIntent()==null)Log.i("TOP_INTENT","@UPDATED@resume-null");
            }
            finish();
        }
    }
    @Override protected void onPause(){super.onPause();Log.i("TOP_INTENT","pause"); if(original.getIntExtra("stopBefore",0)==1)finish(); }
    @Override protected void onNewIntent(Intent intent){@SUPER@
        if(getIntent()==original && intent!=original && intent.hasExtra("value") && !intent.hasExtra("missing") && intent.getIntExtra("missing",47)==47 && intent.getIntExtra("value",-1)==@NEXT@ && resumes==1)Log.i("TOP_INTENT","new-distinct-original-retained");
        delivered=intent;
        int replace=intent.getIntExtra("replace",0);
        if(replace==1)setIntent(intent);
        if(replace==2)setIntent(null);
        if(intent.getIntExtra("finish",0)==1)finish();
    }
    @Override protected void onStop(){super.onStop();Log.i("TOP_INTENT","stop");}
    @Override protected void onDestroy(){super.onDestroy();Log.i("TOP_INTENT","destroy");}
'''

LEAF='''package sample.armr.dispatch;
import sample.armr.base.IntentActivity;import android.os.Bundle;import android.content.Intent;import android.util.Log;
public final class EntryActivity extends IntentActivity {
    public EntryActivity(){super();}
    @Override protected void onCreate(Bundle state){super.onCreate(state);Log.i("TOP_INTENT","leaf-create");}
    @Override protected void onResume(){super.onResume();Log.i("TOP_INTENT","leaf-resume");}
    @Override protected void onPause(){super.onPause();Log.i("TOP_INTENT","leaf-pause");}
    @Override protected void onNewIntent(Intent intent){@LEAF_SUPER@ Log.i("TOP_INTENT","leaf-new");}
}'''

def compile_parts(work,d8,family=False,updated=False,variant='positive'):
    work.mkdir();files=dict(JAVA_STUBS)
    files['android/app/Activity.java']='''package android.app; public class Activity {public Activity(){} protected void onCreate(android.os.Bundle b){} protected void onStart(){} protected void onResume(){} protected void onPause(){} protected void onStop(){} protected void onDestroy(){} protected void onNewIntent(android.content.Intent i){} public android.content.Intent getIntent(){return null;} public void setIntent(android.content.Intent i){} public void finish(){} }'''
    files['android/content/Intent.java']='''package android.content;public class Intent {public int getIntExtra(String k,int d){return d;} public boolean hasExtra(String k){return false;} }'''
    cls='IntentActivity' if family else 'EntryActivity';pkg='sample.armr.base' if family else 'sample.armr.dispatch'
    body=JAVABODY.replace('@CLASS@',cls).replace('@BASIS@','19' if updated else '7').replace('@NEXT@','29' if updated else '23').replace('@UPDATED@','updated-' if updated else '').replace('@SUPER@','super.onNewIntent(intent);' if family else '')
    files[pkg.replace('.','/')+'/'+cls+'.java']=f'package {pkg}; import android.app.Activity;import android.os.Bundle;import android.content.Intent;import android.util.Log;public {"" if family else "final "}class {cls} extends Activity {{'+body+'}'
    if family:
        leaf={'double':'super.onNewIntent(intent);super.onNewIntent(intent);','wrong':'super.onNewIntent(getIntent());'}.get(variant,'super.onNewIntent(intent);')
        files[f'{ROOT_OWNER}/EntryActivity.java']=LEAF.replace('@LEAF_SUPER@',leaf)
    sources=[]
    for n,body in files.items():p=work/n;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(body,encoding='utf-8');sources.append(p)
    classes=work/'class';classes.mkdir();javac=['javac'] if shutil.which('javac') else ['java','-m','jdk.compiler/com.sun.tools.javac.Main']
    checked('javac owned top Intent Activity',invoke([*javac,'-source','8','-target','8','-Xlint:-options','-g:none','-d',str(classes),*map(str,sources)]))
    groups=[classes/ROOT_OWNER/'EntryActivity.class'];
    if family:groups.append(classes/'sample/armr/base/IntentActivity.class')
    if updated:groups.reverse()
    result={}
    for i,clsfile in enumerate(groups,1):
        dest=work/f'dex{i}';dest.mkdir()
        checked('D8 exact owned Activity declaration',invoke(['java','-cp',str(d8),'com.android.tools.r8.D8','--release','--min-api','26','--no-desugaring','--output',str(dest),str(clsfile)]))
        result[f'classes{str(i) if i>1 else ""}.dex']=(dest/'classes.dex').read_bytes()
    return result

def prove(parts,family):
    owner=BASE if family else ACT;n,data,defs,ids=find(parts,owner)
    cb=defs[owner]['onNewIntent'];assert cb[0]&4 and cb[1]
    calls=[ids[w[1]] for _,w in scan(data,cb[1]) if w[0]&255 in (0x6e,0x6f,0x70,0x71,0x74,0x75,0x76,0x77)]
    assert ('Landroid/content/Intent;','getIntExtra') in calls and ('Landroid/content/Intent;','hasExtra') in calls
    assert any(method=='setIntent' for _,method in calls)
    print('actual D8',n,owner,'onNewIntent calls exact Intent extras and setIntent; retained initial and delivered fields')

def launch(armr,lib,initial=(),relaunch=None):
    args=[armr,'run','app','--wait','--trusted-owned-apk','--int-extra','value','11']
    for k,v in initial:args+=['--int-extra',k,str(v)]
    if relaunch is not None:
        args+=['--relaunch-single-top']
        for k,v in relaunch:args+=['--next-int-extra',k,str(v)]
    return invoke(args,{**os.environ,'ARMR_HOME':str(lib)})

def expected(family,updated=False,replace=1,finish=False,cold=False):
    x=['create']+(['leaf-create'] if family else [])+['start','resume-original']+(['leaf-resume'] if family else [])+['pause']+(['leaf-pause'] if family else [])
    if not cold:
        x+=['new-distinct-original-retained']+(['leaf-new'] if family else [])
        if not finish:x+=([('updated-' if updated else '')+['resume-original-retained','resume-replaced','resume-null'][replace]]+(['leaf-resume'] if family else [])+['pause']+(['leaf-pause'] if family else []))
    return x+['stop','destroy']

def check_run(armr,lib,family,updated=False,replace=1,finish=False,cold=False):
    fresh=[('value',29 if updated else 23),('replace',replace),('finish',int(finish))]
    out=combined(checked('actual owned same-top Activity',launch(armr,lib,[('cold',1)] if cold else [],None if cold else fresh)))
    logs=[l.split('message="',1)[1][:-1] for l in out.splitlines() if l.startswith('android_log_info tag="TOP_INTENT"')]
    assert logs==expected(family,updated,replace,finish,cold),(logs,expected(family,updated,replace,finish,cold),out)
    assert ('ARMR_OWNED_TOP_INTENT_REUSE delivered=1' in out)==(not cold),out
    assert 'phase=destroyed_after_finish' in out,out
    print('actual '+('family' if family else 'direct')+' '+('cold' if cold else 'same-top')+' '+str(replace)+' '+('finish-in-new' if finish else '')+': '+' | '.join(logs))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('armr',type=Path);p.add_argument('--d8-classpath',required=True,type=Path);p.add_argument('--legacy-armr',type=Path);a=p.parse_args();armr=str(a.armr.resolve(strict=True));d8=a.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        w=Path(tmp)
        for family in (False,True):
            label='family' if family else 'direct';parts=compile_parts(w/(label+'-code'),d8,family);prove(parts,family);f=apk(w/(label+'.apk'),parts)
            if a.legacy_armr:
                old=combined(invoke([str(a.legacy_armr.resolve(strict=True)),'inspect-routes',str(f)]));assert 'managed_pilot=not_admitted' in old,old
                print('previous exact package refused',next(l for l in old.splitlines() if l.startswith('managed_pilot=')))
            lib=w/(label+'-library');checked('prepare actual owned same-top fixture',invoke([armr,'prepare-managed','--trusted-owned-apk',str(f),str(lib)]))
            for replace in (0,1,2):check_run(armr,lib,family,replace=replace)
            check_run(armr,lib,family,finish=True);check_run(armr,lib,family,cold=True)
            payload=lib/'payload'/'base.apk';held=payload.read_bytes();save=lib/'saves'/'نية-🌿.bin';saved=b'local-intent-save\x00\xff';save.write_bytes(saved)
            for initial,reason in (([('cold',1)],'finished before delivery'),([('stopBefore',1)],'finished before delivery')):
                res=launch(armr,lib,initial,[('value',23)]);assert res.returncode and reason in combined(res),combined(res)
                assert payload.read_bytes()==held and save.read_bytes()==saved
                print(label,'explicit early-finish relaunch refused; exact payload/save retained')
            res=launch(armr,lib,[],[('value',23),('value',24)]);assert res.returncode and 'duplicate launch-extra' in combined(res),combined(res)
            assert payload.read_bytes()==held and save.read_bytes()==saved
            print(label,'duplicate next-extra refused; exact payload/save retained')
            # Explicit request is mandatory; arbitrary ambient next extras do not relaunch.
            res=invoke([armr,'run','app','--wait','--trusted-owned-apk','--next-int-extra','value','23'],{**os.environ,'ARMR_HOME':str(lib)})
            assert res.returncode and 'requires --relaunch-single-top' in combined(res),combined(res)
            assert payload.read_bytes()==held and save.read_bytes()==saved
            print(label,'unrequested next-extra refused; exact payload/save retained')
            # The direct trusted APK CLI exercises the identical explicit local path.
            out=combined(checked('direct owned APK same-top command',invoke([armr,'run-owned-dex','--trusted-owned-apk',str(f),'--int-extra','value','11','--relaunch-single-top','--next-int-extra','value','23','--next-int-extra','replace','1'])))
            assert 'ARMR_OWNED_TOP_INTENT_REUSE delivered=1' in out and 'resume-replaced' in out and 'phase=destroyed_after_finish' in out,out
            print(label,'direct trusted APK CLI same-top delivery verified')
            if family:
                n,data,defs,ids=find(parts,ACT)
                site,words=next((offset,insn) for offset,insn in scan(data,defs[ACT]['onNewIntent'][1]) if insn[0]&255==0x6f and ids[insn[1]]==(BASE,'onNewIntent'))
                bad=mutation({'AndroidManifest.xml':manifest(1),**parts},n,site,[(words[0]&0xff00)|0x6e],w/'wrong-opcode.apk')
                cold=w/'wrong-opcode-library';res=invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(cold)])
                assert res.returncode and not cold.exists() and 'lifecycle super invoke' in combined(res),combined(res)
                res=invoke([armr,'import','app',str(bad),'--force'],{**os.environ,'ARMR_HOME':str(lib)})
                assert res.returncode and 'lifecycle super invoke' in combined(res) and payload.read_bytes()==held and save.read_bytes()==saved,combined(res)
                print('wrong-opcode cold and forced refused; payload/save retained')
                for variant in ('wrong','double'):
                    bad=apk(w/(variant+'.apk'),compile_parts(w/(variant+'-code'),d8,True,False,variant));isolated=w/(variant+'-library')
                    checked('prepare isolated callback control',invoke([armr,'prepare-managed','--trusted-owned-apk',str(bad),str(isolated)]));s=isolated/'saves'/save.name;s.write_bytes(saved);before=(isolated/'payload'/'base.apk').read_bytes()
                    res=launch(armr,isolated,[],[('value',23)]);assert res.returncode and ('once-only super call' in combined(res) or 'unsupported managed invocation' in combined(res)),combined(res)
                    assert s.read_bytes()==saved and (isolated/'payload'/'base.apk').read_bytes()==before
                    print(variant,'isolated real callback refused; payload/save retained')
            updparts=compile_parts(w/(label+'-update'),d8,family,True);upd=apk(w/(label+'-v2.apk'),updparts,2)
            checked('reordered owned callback update',invoke([armr,'import','app',str(upd),'--force'],{**os.environ,'ARMR_HOME':str(lib)}));assert payload.read_bytes()==upd.read_bytes() and save.read_bytes()==saved
            check_run(armr,lib,family,True);print(label,'v2 SHA256',hashlib.sha256(upd.read_bytes()).hexdigest())
    print('ARMR_OWNED_TOP_INTENT_PASS real direct/family onNewIntent, distinct original/new identities, explicit setIntent/retention/null, ordered pause/new/resume, no implicit delivery, early finish/error controls and update/save')
if __name__=='__main__':main()
