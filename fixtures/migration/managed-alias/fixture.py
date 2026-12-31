"""Package our unchanged Notice Board D8 bytecode behind ordinary Android launcher aliases.
Requires Google's aapt2, an Android framework resource APK and the owned notice-board APK.
Every variant is a newly authored test application; never repackage someone else's app.
"""
import argparse, subprocess, tempfile, zipfile, pathlib
P=pathlib.Path
a=argparse.ArgumentParser(); a.add_argument('--aapt2', required=True,type=P); a.add_argument('--framework',required=True,type=P); a.add_argument('--notice-board',required=True,type=P); a.add_argument('--out',required=True,type=P); args=a.parse_args()
with zipfile.ZipFile(args.notice_board) as z: dex=z.read('classes.dex')
args.out.mkdir(parents=True,exist_ok=True)
f='<intent-filter><action android:name="android.intent.action.MAIN"/><category android:name="android.intent.category.LAUNCHER"/></intent-filter>'
target='<activity android:name=".LanternActivity" android:exported="false"/>'
alias='<activity-alias android:name=".OpenNotice" android:targetActivity=".LanternActivity" android:exported="true">'+f+'</activity-alias>'
def manifest(rows, app=''):
 return '<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="dev.armr.paperlantern"><uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/><application '+app+'>'+rows+'</application></manifest>'
examples={'alias':manifest(target+alias),'direct':manifest('<activity android:name=".LanternActivity" android:exported="true">'+f+'</activity>'),'private-alias':manifest(target+alias.replace('exported="true"','exported="false"')),'disabled-alias':manifest(target+alias.replace('exported="true"','exported="true" android:enabled="false"')),'ordered-late':manifest(alias+target),'unknown-target':manifest(target+alias.replace('targetActivity=".LanternActivity"','targetActivity=".AnotherActivity"')),'privileged':manifest(target+alias.replace('exported="true"','exported="true" android:permission="example.REQUIRED"')),'protected-target':manifest(target.replace('/>',' android:permission="example.REQUIRED"/>')+alias),'two-launchers':manifest(target+alias+alias.replace('.OpenNotice','.OtherIcon')),'app-disabled':manifest(target+alias,'android:enabled="false"'),'service':manifest(target+alias+'<service android:name=".Example" android:exported="false"/>'),'missing-filter':manifest(target+alias.replace(f,'')),'data-filter':manifest(target+alias.replace('</intent-filter>','<data android:scheme="https"/></intent-filter>')),'target-private-sibling':manifest(target+'<activity android:name=".Inactive" android:exported="false"/>'+alias)}
with tempfile.TemporaryDirectory() as t:
 for key,xml in examples.items():
  path=P(t)/'AndroidManifest.xml'; path.write_text(xml); out=args.out/(key+'.apk')
  subprocess.run([args.aapt2,'link','--manifest',path,'-I',args.framework,'-o',out],check=True)
  with zipfile.ZipFile(out,'a') as z: z.writestr('classes.dex',dex,compress_type=zipfile.ZIP_DEFLATED)
