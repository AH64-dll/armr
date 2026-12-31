"""Independent local-only FLOAT_LE output oracle for the owned ARM64 app."""
from pathlib import Path
import subprocess as sp,os,time,select,json,shutil
import numpy as np
import argparse, tempfile
parser=argparse.ArgumentParser(description="Verify a packaged ARMR Android game's float writes at an actual ALSA file endpoint; requires Linux, ALSA, NumPy and software EGL.")
parser.add_argument("package",type=Path,help="unpacked ARMR Linux package")
parser.add_argument("output",type=Path,help="new private output directory for the log and JSON result")
parser.add_argument("--apk",type=Path,help="use this owned ARMR diagnostic APK instead of the one packaged")
parser.add_argument("--channel-gains",action="store_true",help="verify queued stereo-gain changes instead of float[] writes")
args=parser.parse_args()
root=args.package.resolve();out=args.output.resolve();apk=(args.apk or root/"demo/testgame.apk").resolve();game="testgame"
if not all(p.exists() for p in (root/"bin/armr",root/"bin/ArmrCtrEntryProbe",root/"tests/game/games",root/"games/lib",apk)): parser.error("missing package or diagnostic APK")
out.mkdir(mode=0o700,parents=True,exist_ok=False);home=out/"tests/game";home.mkdir(parents=True)
shutil.copytree(root/"tests/game/games",home/"games");shutil.copytree(root/"games/lib",out/"games/lib")
# ALSA configuration file lists split on spaces. Never reconfigure the host or depend on a particular output directory name.
scratch=tempfile.TemporaryDirectory(prefix="armr-float-",dir="/tmp")
fifo=Path(scratch.name)/"samples";os.mkfifo(fifo,0o600);conf=Path(scratch.name)/"alsa.conf"
conf.write_text(f'pcm.silent {{type null}}\npcm.observed {{type file slave.pcm "silent" file "{fifo}" format "raw"}}\npcm.!default {{type plug slave {{ pcm "observed" rate 44100 channels 2 format FLOAT_LE }}}}\n')
env={k:v for k,v in os.environ.items() if not k.startswith(('ARMR_','ISOMR_'))}
env.update(ARMR_HOME=str(home),ARMR_BUILD_DIR=str(root/'bin'),LD_LIBRARY_PATH=str(root/'lib'),ARMR_AUDIO='1',ARMR_AUDIO_HOST_LIBRARY=str(root/'bin/libarmr_audio_host.so'),ALSA_CONFIG_PATH=str(conf),SDL_VIDEODRIVER='offscreen',LIBGL_ALWAYS_SOFTWARE='1',ISOMR_ALLOW_SOFTWARE_GLES='1',ARMR_TEST_FRAMES='240')
cli=str(root/'bin/armr')
imp=sp.run([cli,'import',game,apk],env=env,capture_output=True);(out/'import.log').write_bytes(imp.stdout+imp.stderr);assert not imp.returncode
fd=os.open(fifo,os.O_RDWR|os.O_NONBLOCK); pending=b''; counts=[0,0,0];encountered=[];total=0
A=np.array([0.123456791,-0.333333343],dtype='<f4');B=np.array([-0.745678902,0.234567895],dtype='<f4');sentinel=np.float32(0.94)
if args.channel_gains:
 base=np.array([15008,-20336],dtype='<f4')/np.float32(32768)
 # The fixture enqueues identical unscaled samples before each gain call.
 # Test all three resulting channel pairs and reject any unchanged raw samples.
 A=base*np.array([0.375,0.6875],dtype='<f4')
 B=base*np.array([0,1],dtype='<f4')
 C=base*np.float32(0.4375);counts=[0,0,0,0]
with (out/'run.log').open('wb') as log:
 p=sp.Popen([cli,'run',game,'--wait'],env=env,stdout=log,stderr=sp.STDOUT);t=time.monotonic()
 while True:
  if time.monotonic()-t>150:p.terminate();raise RuntimeError('app timed out')
  rd,_,_=select.select([fd],[],[],.05)
  if not rd:
   if p.poll() is not None:break
   continue
  buf=pending+os.read(fd,65536);end=len(buf)//8*8;pending=buf[end:]
  if end:
   frames=np.frombuffer(buf[:end],dtype='<f4').reshape(-1,2);total+=len(frames)
   cls=np.where((frames==A).all(axis=1),1,np.where((frames==B).all(axis=1),2,0))
   if args.channel_gains:
    cls=np.where((frames==C).all(axis=1),3,cls)
    counts[2]+=int((cls==3).sum());counts[3]+=int(np.count_nonzero((frames==base).all(axis=1)))
   else: counts[2]+=int(np.count_nonzero((frames==sentinel).all(axis=1)))
   sel=cls[cls!=0]
   if len(sel):
    counts[0]+=int((sel==1).sum());counts[1]+=int((sel==2).sum())
    for c in sel:
     if not encountered or c!=encountered[-1]:encountered.append(int(c))
os.close(fd)
logs=(out/'run.log').read_text(errors='replace')
checks=sum(' CHECK ' in s and s.endswith(' pass') for s in logs.splitlines())
result=dict(rc=p.returncode,guest_checks=checks,checked_frames=total,markerA=counts[0],markerB=counts[1],guard=counts[-1],order=encountered,partial_bytes=len(pending))
if args.channel_gains:result.update(markerC=counts[2],gains="independently observed at virtual stereo output")
(out/'measured.json').write_text(json.dumps(result,indent=2)+'\n');print(result,flush=True)
scratch.cleanup()
expected=([48,48,48,0],[1,2,3],"CHECK jni-audiotrack-buffered-stereo-and-scalar-replacement pass") if args.channel_gains else ([128,64,0],[1,2],"CHECK jni-audiotrack-float-released pass")
if not (p.returncode==0 and counts==expected[0] and encountered==expected[1] and not pending and expected[2] in logs):raise SystemExit("Playback not verified. See measured.json and run.log.")
