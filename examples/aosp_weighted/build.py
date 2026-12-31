"""Pin and package AOSP ApiDemos' original LinearLayout4 source, layout and colors.
The single-screen wrapper and explicit window background are ARMR fixture inputs.
"""
from pathlib import Path
import argparse,hashlib,subprocess,tempfile,zipfile
P=Path(__file__).resolve().parent
a=argparse.ArgumentParser();a.add_argument('--aapt2',required=True,type=Path);a.add_argument('--framework',required=True,type=Path);a.add_argument('--d8',required=True,type=Path);a.add_argument('--out',required=True,type=Path);a.add_argument('--bundled-jar',type=Path,help='Add an optional unmodified application dependency to the compiled DEX');a.add_argument('--entry-case',choices=['private-first','private-last','ambiguous','split','data','permission','other-launch','public-alias']);a.add_argument('--control',choices=['vertical','light','nomatte','unsupported']);a=a.parse_args()
if a.out.exists():raise SystemExit('Choose a new APK path')
names=['LinearLayout4.java','linear_layout_4.xml','colors.xml']
for line in (P/'SHA256SUMS').read_text().splitlines():
 h,n=line.split();assert hashlib.sha256((P/'upstream'/n).read_bytes()).hexdigest()==h
with tempfile.TemporaryDirectory() as t:
 d=Path(t);(d/'res/layout').mkdir(parents=True);(d/'res/values').mkdir();(d/'src').mkdir();(d/'classes').mkdir();(d/'dex').mkdir();(d/'gen').mkdir()
 layout=(P/'upstream'/names[1]).read_text()
 if a.control=='vertical':
  layout=layout.replace('"horizontal"','"vertical"').replace('android:layout_width="0dip"\n        android:layout_height="match_parent"','android:layout_width="match_parent"\n        android:layout_height="0dip"').replace('android:layout_weight="1"','android:layout_weight="2"',1)
 if a.control=='unsupported':layout=layout.replace('android:layout_weight="1"','android:layout_weight="0"',1)
 (d/'res/layout/linear_layout_4.xml').write_text(layout)
 (d/'res/values/colors.xml').write_bytes((P/'upstream'/names[2]).read_bytes())
 matte='#fff4f4f4' if a.control=='light' else '#ff000000'
 (d/'res/values/style.xml').write_text('<resources><style name="PanelWindow" parent="@android:style/Theme.NoTitleBar"><item name="android:windowBackground">'+matte+'</item></style></resources>')
 theme='' if a.control=='nomatte' else ' android:theme="@style/PanelWindow"'
 intent='<intent-filter><action android:name="android.intent.action.MAIN"/><category android:name="android.intent.category.LAUNCHER"/></intent-filter>'
 primary=intent
 if a.entry_case=='split':primary=intent.replace('<category','</intent-filter><intent-filter><category')
 if a.entry_case=='data':primary=intent.replace('</intent-filter>','<data android:scheme="https"/></intent-filter>')
 perm=' android:permission="example.permission.WORK"' if a.entry_case=='permission' else ''
 activity='<activity android:name=".view.LinearLayout4" android:exported="true"'+theme+perm+'>'+primary+'</activity>'
 if a.entry_case:
  secondary='<activity android:name=".view.SettingsScreen" android:exported="false"/>'
  if a.entry_case in ('ambiguous','other-launch'):
   secondary='<activity android:name=".view.SettingsScreen" android:exported="true">'+intent+'</activity>'
   if a.entry_case=='other-launch':activity='<activity android:name=".view.LinearLayout4" android:exported="false"/>'
  activity=secondary+activity if a.entry_case=='private-first' else activity+secondary
 if a.entry_case=='public-alias':
  activity='<activity android:name=".view.LinearLayout4" android:exported="false"'+theme+'/>' + '<activity-alias android:name=".OpenScreen" android:targetActivity=".view.LinearLayout4" android:exported="true">'+intent+'</activity-alias>'
 (d/'AndroidManifest.xml').write_text('<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.android.apis"><uses-sdk android:minSdkVersion="21" android:targetSdkVersion="28"/><application>'+activity+'</application></manifest>')
 def run(*c):subprocess.run([str(i)for i in c],check=True)
 run(a.aapt2.resolve(),'compile','--dir',d/'res','-o',d/'flat.zip')
 run(a.aapt2.resolve(),'link','-I',a.framework.resolve(),'--manifest',d/'AndroidManifest.xml','--java',d/'gen','-o',a.out.resolve(),d/'flat.zip')
 for rel,txt in {'android/app/Activity.java':'package android.app; public class Activity {protected void onCreate(android.os.Bundle b){} public native void setContentView(int id);}', 'android/os/Bundle.java':'package android.os; public final class Bundle {}'}.items():
  f=d/'src'/rel;f.parent.mkdir(parents=True,exist_ok=True);f.write_text(txt)
 if a.entry_case:
  f=d/'src/com/example/android/apis/view/SettingsScreen.java';f.parent.mkdir(parents=True);f.write_text('package com.example.android.apis.view; public class SettingsScreen extends android.app.Activity { protected void onCreate(android.os.Bundle b){super.onCreate(b);System.gc();}}')
 run('java','-m','jdk.compiler/com.sun.tools.javac.Main','-source','8','-target','8','-Xlint:-options','-g:none','-d',d/'classes',*list((d/'src').rglob('*.java')),*list((d/'gen').rglob('*.java')),P/'upstream/LinearLayout4.java')
 run('java','-cp',a.d8.resolve(),'com.android.tools.r8.D8','--release','--no-desugaring','--min-api','21','--output',d/'dex',d/'classes/com/example/android/apis/view/LinearLayout4.class',*([d/'classes/com/example/android/apis/view/SettingsScreen.class'] if a.entry_case else []),*([a.bundled_jar.resolve()] if a.bundled_jar else []))
 with zipfile.ZipFile(a.out,'a')as z:z.write(d/'dex/classes.dex','classes.dex',compress_type=zipfile.ZIP_DEFLATED)
