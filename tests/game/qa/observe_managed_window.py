from pathlib import Path
import subprocess as sp,os,sys,re
root,out,apk,activity=map(lambda x:Path(x).resolve(),sys.argv[1:5]);out.mkdir()
helper=root/'Try-Managed-APK.sh'; lib=out/'لوحة النقر 🎨';life=out/'lifecycle'
def go(label,args,rc=0,deadline=900):
 env={**os.environ,'SDL_VIDEODRIVER':'offscreen'};env.pop('ARMR_VIEW_CLOSE_MS',None)
 if deadline is not None:env['ARMR_VIEW_CLOSE_MS']=str(deadline)
 p=sp.run([helper,*map(str,args)],env=env,timeout=20,capture_output=True,text=True)
 log=p.stdout+p.stderr;(out/(label+'.log')).write_text(log)
 assert p.returncode==rc,(label,p.returncode,log);return log
go('prepare',['prepare',apk,lib]);go('prepare-life',['prepare',activity,life]);args=['run','--trusted-owned-apk',lib,'--interact']
base=('943953','2b5544','4653a0');top=('ebbc40','2b5544','4653a0');back=('ebbc40','4a9cae','4653a0');leaf=('ebbc40','4a9cae','75562d')
def states(s):return re.findall('verified_pixels=230400 center=([0-9a-f]+) back=([0-9a-f]+) leaf=([0-9a-f]+)',s)
def logs(s,tag):return re.findall('android_log_info tag="'+tag+'" message="([^"]+)"',s)
s=go('replay',[*args,'--tap',320,180,'--tap',320,180,'--tap',69,49])
assert logs(s,'BOARD')==['ready','top','back','leaf'] and states(s)==[base,top,back,leaf] and 'phase=destroyed_after_finish' in s,s
print('One live Activity: 3 SDL pointer pairs, guest top/back/leaf, 4 individually verified 640x360 frames, graceful window close.',flush=True)
s=go('no-input',args);assert logs(s,'BOARD')==['ready'] and states(s)==[base] and 'phase=destroyed_after_finish' in s,s
s=go('guest-close',[*args,'--tap',211,111,'--int-extra','close',1],deadline=None)
assert logs(s,'BOARD')==['ready','back'] and states(s)==[base] and 'phase=destroyed_after_finish' in s,s
print('Guest finish on first click releases the viewer and parent without an auto-close timer.',flush=True)
s=go('foreground',['run','--trusted-owned-apk',life,'--interact'])
assert logs(s,'SCENE')==['created','started','resumed','paused while finishing','stopped while finishing','destroyed'] and states(s)==[('3257a5',)*3],s
assert 'do not also request static' in go('mixed',[*args,'--show-view'],1)
print('Closing presenter ran onPause/onStop/onDestroy; incompatible snapshot flags rejected.',flush=True)
