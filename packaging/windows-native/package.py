"""Assemble the Windows native development overlay from an actual PE host.
DLLs from the earlier Windows SDK, commercial games and credentials are excluded.
"""
import argparse, hashlib, os, re, shutil, struct, subprocess, tempfile, zipfile
from pathlib import Path

ap=argparse.ArgumentParser(description=__doc__)
for name in ('host','cli','audio','winpthread','game_data','dynarmic','mingw_notices','rust_notices','out'):
    ap.add_argument('--'+name.replace('_','-'),dest=name,type=Path,required=True)
a=ap.parse_args()
root=Path(__file__).resolve().parents[2]; here=Path(__file__).resolve().parent
data=a.game_data; head=subprocess.check_output(['git','rev-parse','HEAD'],cwd=root).decode().strip()
def pe(p):
    b=p.read_bytes()
    if len(b)<128 or b[:2]!=b'MZ':raise ValueError(f'{p}: no DOS header')
    at=struct.unpack_from('<I',b,60)[0]
    if b[at:at+4]!=b'PE\0\0' or struct.unpack_from('<H',b,at+4)[0]!=0x8664 or struct.unpack_from('<H',b,at+24)[0]!=0x20b:raise ValueError(f'{p}: not x64 PE32+')
    return b
with tempfile.TemporaryDirectory() as work:
    p=Path(work)/'ARMR-Windows-Native';p.mkdir()
    def add(src,name):
        dest=p/name;dest.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(src,dest)
    for src,dst in ((a.host,'ArmrCtrEntryProbe.exe'),(a.cli,'armr.exe'),(a.audio,'armr_audio_host.dll'),(a.winpthread,'libwinpthread-1.dll')):
        pe(src);add(src,'bin/'+dst)
    for n in ['Try-Local-APK.ps1','Try-Managed-APK.ps1','Inspect-APK.cmd','Run-Clock-Lantern.cmd','Run-Ink-Palette.cmd','Run-Atelier.cmd','Prepare-Dependencies.ps1','Run-NDK-Colors.cmd','Run-Signal-Garden.cmd','Run-Owned-Game.cmd','Run-Raylib-Snake.cmd','Run-Waving-Cubes.cmd','DEPENDENCY-SHA256.txt','START-HERE.txt']:
        text=(here/n).read_text().replace('\n','\r\n');(p/n).write_bytes(text.encode())
    for n in ['LICENSE','NOTICE.md','Cargo.lock']:add(root/n,n)
    (p/'BUILD-COMMIT').write_text(head+'\n')
    for n in ['tests/game/games/testgame.lua','tests/game/games/testgame.profile','demo/testgame.apk','examples/managed_lantern/clock.apk','examples/managed_lantern/ink.apk','examples/managed_lantern/atelier.apk','examples/managed_lantern/afterglow.apk','tests/game/games/atelier.profile','tests/game/games/ink.profile','tests/game/games/clock.profile','examples/ndk_color/native-activity.apk','examples/ndk_color/games/aosp-native.profile','examples/ndk_color/upstream/LICENSE','examples/signal_garden/signal_garden.apk','examples/signal_garden/games/signal_garden.profile','examples/ndk_color/upstream/REVISION','examples/ndk_color/upstream/main.cpp']:
        add(data/n,n)
    for name in ['TRY-A-MANAGED-APK.md','MANAGED-FINISH-LIFECYCLE.md','MANAGED-RESOURCES.md']:
        add(root/'docs/migration'/name,'docs/migration/'+name)
    # Copy only the independently exercised, redistributable Android program,
    # profile and notices, never a tested game's generated saves or .runtime.
    # The digest belongs to this shipped APK, not every source rebuild.
    snake=data/'examples/raylib_snake'
    if hashlib.sha256((snake/'raysnake.apk').read_bytes()).hexdigest()!='0fcf0fce27f36498e44ce0c3aff733bfe2d70f301d5b4a9905a23073ba946426':
        raise ValueError('Expected the original packaged Android Snake; refusing changed input.')
    for n in ['raysnake.apk','games/raysnake.profile','raylib-games-LICENSE.txt','raylib-LICENSE.txt','sources.json']:
        add(snake/n,'examples/raylib_snake/'+n)
    tone=data/'examples/raw_audio'
    for n in ['rawtone.apk','README.md','sources.json','build.py','AndroidManifest.xml',
              'raylib-LICENSE.txt','miniaudio-LICENSE.txt']:
        add(tone/n,'examples/raw_audio/'+n)
    cubes=data/'examples/waving_cubes'
    if hashlib.sha256((cubes/'wavingcubes.apk').read_bytes()).hexdigest()!='3205b997a7a158e010265a327314c4094499cde25df822f8d03952ce400c712d':
        raise ValueError('Expected pinned packaged Android Waving Cubes; refusing changed input.')
    for n in ['wavingcubes.apk','games/wavingcubes.profile','raylib-LICENSE.txt','sources.json','README.md']:
        add(cubes/n,'examples/waving_cubes/'+n)
    for f in (data/'games/lib').glob('*.lua'): add(f,'games/lib/'+f.name)
    for n in ['COPYRIGHT','LICENSE-APACHE','LICENSE-MIT']:add(a.rust_notices/n,'licenses/rust/'+n)
    for n in ['mingw-w64-common','mingw-w64-x86-64-dev','gcc-mingw-w64-x86-64-posix-runtime']:
        add(a.mingw_notices/n/'copyright','licenses/mingw/'+n+'.txt')
    for n in ['LICENSE.txt','externals/fmt/LICENSE.rst','externals/mcl/LICENSE','externals/robin-map/LICENSE','externals/xbyak/COPYRIGHT','externals/zydis/LICENSE','externals/zycore/LICENSE']:
        add(a.dynarmic/n,'licenses/dynarmic/'+n)
    for f in (root/'LICENSES').iterdir():
        if f.is_file():add(f,'licenses/ARMR/'+f.name)
    add(data/'licenses/Boost-Debian.copyright','licenses/Boost.txt')
    registry=Path(os.environ['CARGO_HOME'])/'registry/src'; versions=set()
    for package in ['armr-runtime','armr-audio-host','armr-cli']:
        cmd=['cargo','tree','--locked','--offline','--target','x86_64-pc-windows-gnu','-p',package,'-e','normal','--prefix','none','--format','{p}']
        if package=='armr-cli':cmd.extend(['--features','import-apk'])
        for line in subprocess.check_output(cmd,text=True,cwd=root).splitlines():
            if str(root) in line:continue
            m=re.fullmatch(r'([\w.-]+) v([\w.+-]+)(?: .*)?',line.strip())
            if not m:raise ValueError('unknown dependency row '+line)
            versions.add('-'.join(m.groups()))
    for version in sorted(versions):
        cr=next(registry.glob('*/'+version)); lic=[q for q in cr.rglob('*') if q.is_file() and q.name.upper().startswith(('LICENSE','NOTICE','COPYING','COPYRIGHT'))]
        if not lic and version=='winapi-x86_64-pc-windows-gnu-0.4.0':
            add(cr/'Cargo.toml','licenses/crates/'+version+'/Cargo.toml')
            for n in ['LICENSE-APACHE','LICENSE-MIT']:add(cr.parent/'winapi-0.3.9'/n,'licenses/crates/'+version+'/'+n)
        elif not lic and version in ('dasp_sample-0.11.0','jni-sys-macros-0.4.1'):
            for n in ['LICENSE-MIT','SOURCE.txt']:add(here/'notices'/version/n,'licenses/crates/'+version+'/'+n)
        elif not lic:raise ValueError('no license text for '+version)
        for q in lic:add(q,'licenses/crates/'+version+'/'+str(q.relative_to(cr)))
    (p/'licenses/CRATES.txt').write_text('\n'.join(sorted(versions))+'\n')
    listing=sorted(f for f in p.rglob('*') if f.is_file());(p/'SHA256SUMS').write_text(''.join(hashlib.sha256(f.read_bytes()).hexdigest()+'  '+f.relative_to(p).as_posix()+'\n' for f in listing))
    with zipfile.ZipFile(a.out,'x',zipfile.ZIP_DEFLATED,compresslevel=6) as z:
        for q in sorted(f for f in p.rglob('*') if f.is_file()):z.write(q,q.relative_to(p.parent))
    print(len(listing),'hashed files; Windows execution is not verified')
