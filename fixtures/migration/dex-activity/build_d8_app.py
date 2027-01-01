"""Compile a second owned, headless Android Activity with genuine javac and D8.

Only original app classes are supplied to D8. The tiny source declarations
are compile-time types, not implementations shipped inside the APK. Requires
a JDK and an external official D8 classpath (e.g. bundletool-all-1.18.3.jar).
"""
import argparse
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zipfile

a=argparse.ArgumentParser(description=__doc__)
a.add_argument("--d8-classpath", type=Path, required=True)
a.add_argument("--output", type=Path, required=True)
a.add_argument("--variant", choices=("notice-board","finish","stay","unsupported","counter","helpers","family","family-static-init","family-static-fields","family-static-host-clinit","clock","array","resources","view","framelayout","lifecycle","missing-destroy-super","foreground","missing-resume-super","touchboard","offline-catalog","context-catalog","platform-card","field-panel","field-static-control","field-float-control","station-dial","trail-map","trail-errors","view-bind","split-desk","inherited-activity","inherited-activity-unmodeled","inherited-activity-cross-package","inherited-activity-cross-package-unmodeled","inherited-activity-cross-package-fields","inherited-activity-cross-package-fields-side-effect","inherited-activity-cross-package-fields-unsupported","inherited-activity-cross-package-statics","inherited-activity-cross-package-statics-reverse","inherited-activity-cross-package-statics-host-effect","inherited-activity-cross-package-statics-foreign-write","inherited-activity-cross-package-helpers","inherited-activity-cross-package-helpers-reverse","inherited-activity-cross-package-helpers-update","inherited-activity-cross-package-helpers-host-override","inherited-activity-family","inherited-activity-family-reverse","inherited-activity-family-update","inherited-activity-family-host-override","reachable-activity","reachable-small-benchmark","reachable-activity-reverse","reachable-activity-update","reachable-active-load","reachable-untaken-load","reachable-active-native","reachable-active-object","reachable-active-clinit","reachable-active-field","reachable-external-callback","reachable-active-budget","reachable-framework-override","object-identity","object-identity-reverse","object-identity-update","object-nonfinal","object-interface","object-reference-field","object-constructor-effect","object-clinit-effect","object-heap-exhaustion"),default="finish")
a.add_argument("--aapt2", type=Path, help="Required only for the resources variant")
a.add_argument("--android-framework", type=Path, help="Local framework-res.apk or android.jar for aapt2")
a.add_argument("--omit-catalog-version-name", action="store_true", help="Context catalog negative control with no manifest versionName")
args=a.parse_args()
if args.output.exists(): a.error("choose a fresh output APK")
here=Path(__file__).resolve().parent
package="dev.armr.paperlantern"
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    files={
        "android/content/Context.java":"package android.content; public class Context {}",
        "android/view/ViewGroup.java":"package android.view; public class ViewGroup extends View {public ViewGroup(android.content.Context c){super(c);} public static class LayoutParams { public LayoutParams(int w,int h){} } public native void addView(View v,LayoutParams p); public native void removeView(View v);}",
        "android/widget/FrameLayout.java":"package android.widget; public class FrameLayout extends android.view.ViewGroup {public FrameLayout(android.content.Context c){super(c);} public static class LayoutParams extends android.view.ViewGroup.LayoutParams { public LayoutParams(int w,int h,int gravity){super(w,h);} }}",
        "android/view/View.java":"package android.view; public class View { public View(android.content.Context context) {} public native void setBackgroundColor(int color); public interface OnClickListener {void onClick(View v);} public native void setOnClickListener(OnClickListener l); public native void setId(int id); public native int getId(); }",
        "android/content/Intent.java":"package android.content; public class Intent { public native int getIntExtra(String key,int fallback); }",
        "android/os/Bundle.java":"package android.os; public final class Bundle {}",
        "android/app/Activity.java":"package android.app; public class Activity extends android.content.Context { public Activity() {} public native void setContentView(android.view.View v); protected void onCreate(android.os.Bundle b) {} protected void onStart() {} protected void onResume() {} protected void onPause() {} protected void onStop() {} protected void onDestroy() {} public native boolean isFinishing(); public native boolean isDestroyed(); public void finish() {} public native String getString(int id); public native android.content.res.Resources getResources(); public android.content.Intent getIntent() { return null; } }",
        "android/content/res/Resources.java":"package android.content.res; public class Resources { public native String getString(int id); public native int getInteger(int id); public native boolean getBoolean(int id); }",
        "android/util/Log.java":"package android.util; public final class Log { public static native int i(String tag,String text); }",
        "dev/armr/paperlantern/LanternActivity.java":'''package dev.armr.paperlantern;
import android.app.Activity; import android.os.Bundle; import android.util.Log;
public final class LanternActivity extends Activity {
    '''+('''@Override protected void onDestroy() {
        if (isFinishing() && isDestroyed()) Log.i("AFTERGLOW","destroy entered while finishing and destroyed");
        super.onDestroy();
        if (isFinishing() && isDestroyed()) Log.i("AFTERGLOW","released after parent");
    }''' if args.variant=="lifecycle" else ('''@Override protected void onDestroy() { Log.i("AFTERGLOW","invalid no-super path"); }''' if args.variant=="missing-destroy-super" else ""))+'''
    '''+((here/"foreground.java.inc").read_text(encoding="utf-8").replace("super.onResume();","" if args.variant=="missing-resume-super" else "super.onResume();") if args.variant in ("foreground","missing-resume-super") else "")+'''
    '''+('''private static int score(int n) { if(n <= 0) return 0; return n + score(n-1); }
    private static int score(int a, int b) { return a*2+b; }
    private static void record(int n) {
        if(n==17) Log.i("HELPER","Seventeen"); else if(n==5) Log.i("HELPER","Five"); else Log.i("HELPER","Different");
    }''' if args.variant=="helpers" else "")+'''
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Log.i("LANTERN","A paper lantern woke");
        '''+({"finish":'Log.i("LIGHT","Amber, then blue"); finish();',
               "inherited-activity":"","inherited-activity-unmodeled":"","inherited-activity-cross-package":"","inherited-activity-cross-package-unmodeled":"","inherited-activity-cross-package-fields":"","inherited-activity-cross-package-fields-side-effect":"","inherited-activity-cross-package-fields-unsupported":"","inherited-activity-cross-package-statics":"","inherited-activity-cross-package-statics-reverse":"","inherited-activity-cross-package-statics-host-effect":"","inherited-activity-cross-package-statics-foreign-write":"","inherited-activity-cross-package-helpers":"","inherited-activity-cross-package-helpers-reverse":"","inherited-activity-cross-package-helpers-update":"","inherited-activity-cross-package-helpers-host-override":"","inherited-activity-family":"","inherited-activity-family-reverse":"","inherited-activity-family-update":"","inherited-activity-family-host-override":"","reachable-activity":"","reachable-small-benchmark":"","reachable-activity-reverse":"","reachable-activity-update":"","reachable-active-load":"","reachable-untaken-load":"","reachable-active-native":"","reachable-active-object":"","reachable-active-clinit":"","reachable-active-field":"","reachable-external-callback":"","reachable-active-budget":"","reachable-framework-override":"","object-identity":"","object-identity-reverse":"","object-identity-update":"","object-nonfinal":"","object-interface":"","object-reference-field":"","object-constructor-effect":"","object-clinit-effect":"","object-heap-exhaustion":"","notice-board":"","split-desk":"","view-bind":"","trail-errors":"","trail-map":"","station-dial":"","field-panel":"","field-static-control":"","field-float-control":"","platform-card":'setContentView(getIntent().getIntExtra("read",0)==0 ? 0x7f040001 : 0x7f040002);',
               "offline-catalog":((here/"offline_catalog.java.inc").read_text(encoding="utf-8") if args.variant=="offline-catalog" else ""),
               "context-catalog":((here/"context_catalog.java.inc").read_text(encoding="utf-8") if args.variant=="context-catalog" else ""),
               "touchboard":((here/"touch_board.java.inc").read_text(encoding="utf-8") if args.variant=="touchboard" else ""),
               "foreground":'Log.i("SCENE","created"); if(getIntent().getIntExtra("close",0)==1) finish();',
               "missing-resume-super":'Log.i("SCENE","created");',
               "framelayout": ((here/"frame_swatches.java.inc").read_text(encoding="utf-8") if args.variant=="framelayout" else ""),
               "view":'''android.view.View first = new android.view.View(this); first.setBackgroundColor(0xffb24933); setContentView(first);
                    android.view.View second = new android.view.View(this); second.setBackgroundColor(getIntent().getIntExtra("argb",0xff196763));
                    int choice=getIntent().getIntExtra("choice",1);
                    if(choice!=0) { setContentView(second); first.setBackgroundColor(0xff111111); }
                    if(choice==2) second.setBackgroundColor(0xffeed36c);
                    if(choice==3) finish();
                    if(choice==4) second.setBackgroundColor(0x807baadd);
                    Log.i("SWATCH","view selected");''',
               "stay":'Log.i("LIGHT","Still awake");',
               "unsupported":'System.getenv("ARMR_UNUSED_ENV"); finish();',
               "lifecycle":'''if(!isFinishing() && !isDestroyed()) Log.i("AFTERGLOW","created");
                   if(getIntent().getIntExtra("close",1)==1) {
                       finish(); finish();
                       if(isFinishing() && !isDestroyed()) Log.i("AFTERGLOW","finish requested, still creating");
                   } else { Log.i("AFTERGLOW","kept open"); }''',
               "missing-destroy-super":'finish();',
               "resources":'''android.content.res.Resources res=getResources();
                   int id=getIntent().getIntExtra("label",0x7f010001);
                   Log.i("ATELIER",getString(id)); Log.i("ATELIER",res.getString(0x7f010002));
                   if(res.getBoolean(0x7f030001) && res.getInteger(0x7f020001)==7) {
                       Log.i("ATELIER","resource flags matched"); finish();
                   }''',
               "array":'''int n=getIntent().getIntExtra("count",5); int[] ink=new int[n];
                   for(int i=0;i<n;i++){ ink[i]=i*3+1; }
                   if(n>1){ System.arraycopy(ink,0,ink,1,n-1); }
                   int[] out=new int[n]; System.arraycopy(ink,0,out,0,n);
                   int sum=0; for(int i=0;i<out.length;i++){sum+=out[i];}
                   if(n==5 && sum==23 && ink[1]==1 && out[4]==10){Log.i("INK","Five swatches, checksum 23");finish();}
                   else if(n==0 && out.length==0 && sum==0){Log.i("INK","Empty palette");finish();}
                   else{Log.i("INK","Other palette");}''',
               "clock":'int sec=getIntent().getIntExtra("epoch",0); long t0=System.nanoTime(); long wall=System.currentTimeMillis(); long t1=System.nanoTime(); long span=t1-t0; long delta=wall-((long)sec*1000L); if(span>=0L && delta>=-10000L && delta<=10000L){Log.i("CLOCK","Wall and elapsed validated");finish();}else{Log.i("CLOCK","Outside supplied window");}',
               "helpers":'int n=getIntent().getIntExtra("rounds",3); int s=score(score(n),5); record(s); if(s==17) finish();',
               "family":'int n=getIntent().getIntExtra("rounds",3); int value=ColorMath.score(n); Palette.record(value); if(value==17) finish();',
               "family-static-fields":"",
               "family-static-host-clinit":"",
               "family-static-init":'int n=getIntent().getIntExtra("rounds",3); int value=ColorMath.score(n); Palette.record(value); if(value==17) finish();',
               "counter":'int rounds=getIntent().getIntExtra("rounds",3); int score=0; for (int i=0;i<rounds;i++) { score+=i+1; } if(score==10) { Log.i("SCORE","Ten"); finish(); } else if(score==6) { Log.i("SCORE","Six"); } else { Log.i("SCORE","Other"); }' }[args.variant])+'''
    }
}''',
    }
    if args.variant=="view-bind":
        for owner in ["android/app/Activity.java","android/view/View.java"]:
            files[owner]=files[owner].replace("{", "{ public native <T extends android.view.View> T findViewById(int id);",1)
        files["android/widget/TextView.java"]="package android.widget; public class TextView extends android.view.View { public TextView(android.content.Context c){super(c);} public native void setText(CharSequence text); }"
    if args.variant in ("view-bind","trail-map","trail-errors"): files["dev/armr/paperlantern/LanternActivity.java"]=(here/(args.variant.replace("-","_")+".java.inc")).read_text(encoding="utf-8")
    if args.variant.startswith("object-"):
        updated=args.variant.endswith("-update")
        delta=100 if updated else 0
        marker="updated exact object identity" if updated else "distinct typed object identities and aliases"
        effect='Log.i("WRONG","constructor side effect");' if args.variant=="object-constructor-effect" else ""
        init_effect='Log.i("WRONG","class initializer side effect");' if args.variant=="object-clinit-effect" else ""
        qualifier="" if args.variant=="object-nonfinal" else "final"
        interface="implements Runnable" if args.variant=="object-interface" else ""
        external="public void run() {}" if interface else ""
        ref_field="public Counter reference;" if args.variant=="object-reference-field" else ""
        exhaust="for(int n=0;n<33;n++){ Counter ignored=new Counter(n); if(ignored.value==999) Log.i(\"WRONG\",\"bad value\"); }" if args.variant=="object-heap-exhaustion" else ""
        files["dev/armr/paperlantern/Counter.java"]=f"""
package dev.armr.paperlantern;
import android.util.Log;
public {qualifier} class Counter {interface} {{
    public int value;
    private int secret;
    public long wide;
    public final int basis;
    public byte small;
    public char letter;
    public boolean enabled;
    public short low;
    private static int start=3;
    static {{ start=start+2; {init_effect} }}
    {ref_field}
    public Counter(int n) {{ super(); value=n+{delta}; secret=n+1; wide=0x100000002L; basis=n*2; small=(byte)-5; letter=(char)0xA5A5; enabled=true; low=(short)-300; {effect} }}
    private int increment(int d) {{ secret=secret+d; return secret; }}
    public int bump(int d) {{ value=value+d; return increment(d)+value; }}
    public Counter alias(Counter other) {{ return other; }}
    public Counter maybe(int yes) {{ if(yes==0) return null; return this; }}
    public int combine(Counter other) {{ return value+other.value; }}
    public int seed() {{ return start; }}
    public int tick() {{ start=start+1; return start; }}
    {external}
}}
"""
        files["dev/armr/paperlantern/Token.java"]="""
package dev.armr.paperlantern;
public final class Token {
    private int value;
    public Token(int n) { super(); value=n; }
    public int read() { return value; }
}
"""
        files["dev/armr/paperlantern/LanternActivity.java"]=f"""
package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class LanternActivity extends Activity {{
    @Override protected void onCreate(Bundle state) {{
        super.onCreate(state);
        Counter a=new Counter(4);
        int firstStart=a.tick();
        Counter b=new Counter(10);
        Token t=new Token(20);
        {exhaust}
        Counter alias=b.alias(a);
        Counter no=a.maybe(0);
        int g=alias.bump(3);
        int combined=b.combine(a);
        int seed=a.seed();
        if(a.wide==0x100000002L && b.wide==0x100000002L) a.wide=0x100000005L;
        a.value=a.value+1;
        a.small=(byte)130; a.letter=(char)0x7777; a.enabled=false; a.low=(short)65535;
        if(a!=b && alias==a && b.alias(a)==a && no==null && a.maybe(1)==a
            && g=={15+delta} && combined=={17+2*delta} && a.value=={8+delta} && b.value=={10+delta}
            && a.basis==8 && b.basis==20 && a.wide==0x100000005L && b.wide==0x100000002L
            && alias.small==-126 && b.small==-5 && alias.letter==0x7777 && b.letter==0xA5A5
            && !alias.enabled && b.enabled && alias.low==-1 && b.low==-300
            && firstStart==6 && seed==6 && b.seed()==6 && t.read()==20)
            Log.i("OBJECTS","{marker}");
        else Log.i("OBJECTS","WRONG");
        try {{ no.bump(1); Log.i("OBJECTS","WRONG null"); }}
        catch(NullPointerException e) {{ Log.i("OBJECTS","null receiver caught"); }}
        try {{ Counter wrong=(Counter)(Object)t; wrong.bump(1); Log.i("OBJECTS","WRONG cast"); }}
        catch(ClassCastException e) {{ Log.i("OBJECTS","wrong class cast caught"); }}
        finish();
    }}
    @Override protected void onDestroy() {{ super.onDestroy(); Log.i("OBJECTS","destroy"); }}
}}
"""
    if args.variant.startswith("reachable-"):
        updated = args.variant == "reachable-activity-update"
        small = args.variant == "reachable-small-benchmark"
        marker = "updated exact reachable closure" if updated else "exact reachable closure"
        expected = 29 if updated else 19
        bias = 13 if updated else 3
        entry = {
            "reachable-active-load": "dormantLoad();",
            "reachable-untaken-load": 'if(getIntent().getIntExtra("runUnsafe",0)==1) dormantLoad();',
            "reachable-active-native": "if(dormantNative(2)==1) Log.i(\"UNREACHABLE\",\"bad native succeeded\");",
            "reachable-active-object": "if(dormantObject()!=null) Log.i(\"UNREACHABLE\",\"bad object succeeded\");",
            "reachable-active-field": "if(Museum.value==2) Log.i(\"UNREACHABLE\",\"bad initializer succeeded\");",
            "reachable-active-budget": "int many=0;" + "".join(f"many+=ColorMath.unused{i:02d}();" for i in range(17)) + "if(many==0) Log.i(\"UNREACHABLE\",\"unexpected zero\");",
        }.get(args.variant, "")
        external = "public int externalCallback(){ return 7; }" if args.variant=="reachable-external-callback" else ""
        override = "@Override public void finish(){ Log.i(\"UNREACHABLE\",\"wrong framework override\"); }" if args.variant=="reachable-framework-override" else ""
        dead_root = "\n".join(f"private {'static ' if i%2==0 else ''}int dead{i:02d}(){{ return {i}; }}" for i in range(5 if small else 80))
        files["dev/armr/paperlantern/LanternActivity.java"] = f"""
package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class LanternActivity extends Activity {{
    private static int offset=7;
    static {{ offset=offset+1; }}
    private static int adjust(int n) {{ return ColorMath.score(n)+offset; }}
    private static native int dormantNative(int n);
    private static void dormantLoad() {{ System.loadLibrary("armr_absent_dead_only"); }}
    private static Object dormantObject() {{ return new Object(); }}
    private static Object dormantField() {{ return ArchiveOnly.object; }}
    {dead_root}
    {external}
    {override}
    @Override protected void onCreate(Bundle state) {{
        super.onCreate(state);
        {entry}
        if(adjust(3)=={expected} && ColorMath.score(3)=={expected-8})
            Log.i("REACHABLE", "{marker}");
        else Log.i("REACHABLE", "WRONG");
        finish();
    }}
    @Override protected void onDestroy() {{
        super.onDestroy();
        Log.i("REACHABLE", "destroy");
    }}
}}
"""
        if small:
            path = "dev/armr/paperlantern/LanternActivity.java"
            files[path] = "\n".join(line for line in files[path].splitlines() if "dormant" not in line)
        clinit = 'Log.i("UNREACHABLE", "wrong initializer");' if args.variant=="reachable-active-clinit" else ""
        dead_utility = "\n".join(f"public static int unused{i:02d}(){{ return {i}; }}" for i in range(8 if small else 40))
        files["dev/armr/paperlantern/ColorMath.java"] = f"""
package dev.armr.paperlantern;
import android.util.Log;
public final class ColorMath {{
    private ColorMath() {{}}
    private static int bias={bias};
    static {{ bias=bias+2; {clinit} }}
    public static int score(int n) {{ return n*2+bias; }}
    {dead_utility}
    public static void unusedLoad() {{ System.loadLibrary("armr_absent_utility"); }}
}}
"""
        if small:
            path = "dev/armr/paperlantern/ColorMath.java"
            files[path] = "\n".join(line for line in files[path].splitlines() if "unusedLoad" not in line)
        files["dev/armr/paperlantern/Museum.java"] = """
package dev.armr.paperlantern;
import android.util.Log;
public final class Museum {
    private Museum() {}
    public static int value=1;
    static { value=value+1; Log.i("UNREACHABLE", "museum initializer"); }
}
"""
        files["dev/armr/paperlantern/ArchiveOnly.java"] = """
package dev.armr.paperlantern;
public final class ArchiveOnly {
    private ArchiveOnly() {}
    public static Object object;
}
"""
    if args.variant.startswith("family"):
        files["dev/armr/paperlantern/ColorMath.java"] = """package dev.armr.paperlantern;
        public final class ColorMath { private ColorMath() {} public static int score(int n) {
            if(n<0) return Palette.score(n);
            if(n==0) return 5; return Palette.score(n)+score(n-1);
        } }"""
        files["dev/armr/paperlantern/Palette.java"] = """package dev.armr.paperlantern;
        import android.util.Log; public final class Palette { private Palette() {}
        """ + ('static { Log.i("CLASS","must not be skipped"); }' if args.variant=="family-static-init" else "") + """
        public static int score(int n) { if(n<0) return ColorMath.score(n); return n*2; }
        public static void record(int n) { if(n==17) Log.i("PALETTE","Amber");
            else if(n==7) Log.i("PALETTE","Cyan"); else Log.i("PALETTE","Other"); } }"""
    if args.variant.startswith("field-"):
        text=(here/"field_panel.java.inc").read_text(encoding="utf-8")
        if args.variant=="field-static-control": text=text.replace("private int taps;", "private static int taps;")
        if args.variant=="field-float-control": text=text.replace("private int taps;","private int taps; private float unsupportedFraction;")
        files["dev/armr/paperlantern/LanternActivity.java"]=text
    if args.variant=="station-dial":
        files["dev/armr/paperlantern/LanternActivity.java"]=(here/"station_dial.java.inc").read_text(encoding="utf-8")
    if args.variant=="notice-board":
        files["dev/armr/paperlantern/LanternActivity.java"]=(here/"notice_board.java.inc").read_text(encoding="utf-8")
        files["android/widget/TextView.java"]="package android.widget; public class TextView extends android.view.View { public TextView(android.content.Context c){super(c);} public native void setText(CharSequence text); }"
    if args.variant in ("inherited-activity","inherited-activity-unmodeled","inherited-activity-cross-package","inherited-activity-cross-package-unmodeled"):
        base="inherited_base_unmodeled.java.inc" if args.variant.endswith("unmodeled") else "inherited_base.java.inc"
        base_source=(here/base).read_text(encoding="utf-8")
        child_source=(here/"inherited_activity.java.inc").read_text(encoding="utf-8")
        if "cross-package" in args.variant:
            base_source=base_source.replace("package dev.armr.paperlantern;", "package dev.armr.sharedbase;").replace("public BaseActivity()", "protected BaseActivity()")
            child_source=child_source.replace("import android.os.Bundle;", "import android.os.Bundle;\nimport dev.armr.sharedbase.BaseActivity;")
            files["dev/armr/sharedbase/BaseActivity.java"]=base_source
        else:
            files["dev/armr/paperlantern/BaseActivity.java"]=base_source
        files["dev/armr/paperlantern/LanternActivity.java"]=child_source
    if args.variant.startswith("inherited-activity-cross-package-fields"):
        base_source='''package dev.armr.sharedbase;
import android.app.Activity;
public class BaseActivity extends Activity {
    protected int inheritedCount;
    protected long inheritedSpan;
    protected BaseActivity() { super(); }
}
'''
        child_source='''package dev.armr.paperlantern;
import android.os.Bundle;
import android.util.Log;
import dev.armr.sharedbase.BaseActivity;
public final class LanternActivity extends BaseActivity {
    private int inheritedCount;
    public LanternActivity() { super(); }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        int rootBefore = this.inheritedCount;
        int baseBefore = super.inheritedCount;
        long spanBefore = inheritedSpan;
        this.inheritedCount = 7;
        super.inheritedCount = 11;
        inheritedSpan = 0x100000002L;
        if (rootBefore == 0 && baseBefore == 0 && spanBefore == 0L
                && this.inheritedCount == 7 && super.inheritedCount == 11
                && inheritedSpan == 0x100000002L && super.inheritedSpan == inheritedSpan) {
            Log.i("INHERITED_FIELDS", "shadow and inherited fields distinct");
        } else {
            Log.i("INHERITED_FIELDS", "field check failed");
        }
        finish();
    }
}
'''
        if args.variant.endswith("-side-effect"):
            base_source=base_source.replace(
                "    protected int inheritedCount;",
                '    protected int inheritedCount = android.util.Log.i("INHERITED_FIELDS", "base field initializer");')
        elif args.variant.endswith("-unsupported"):
            base_source=base_source.replace(
                "    protected long inheritedSpan;",
                "    protected long inheritedSpan;\n    protected float inheritedRatio;")
            child_source='''package dev.armr.paperlantern;
import android.os.Bundle;
import android.util.Log;
import dev.armr.sharedbase.BaseActivity;
public final class LanternActivity extends BaseActivity {
    public LanternActivity() { super(); }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        inheritedRatio = 1.5f;
        if (inheritedRatio > 0.0f) Log.i("INHERITED_FIELDS", "unsupported field present");
        finish();
    }
}
'''
        files["dev/armr/sharedbase/BaseActivity.java"]=base_source
        files["dev/armr/paperlantern/LanternActivity.java"]=child_source
    if args.variant.startswith("inherited-activity-cross-package-helpers"):
        base_source = """package dev.armr.sharedbase;
import android.app.Activity;
public class BaseActivity extends Activity {
    private int seed;
    protected int count;
    protected long span;
    protected BaseActivity() {
        super();
        seed = 13;
        count = 7;
        span = 0x100000004L;
    }
    private int bump(int value) { seed += value; return seed; }
    protected int adjust(int value) { return bump(value) + count; }
    protected int viaBase(int value) { return adjust(value); }
    protected int inherit(int value) { count += value; return count; }
}
"""
        child_source = """package dev.armr.paperlantern;
import android.os.Bundle;
import android.util.Log;
import dev.armr.sharedbase.BaseActivity;
public final class LanternActivity extends BaseActivity {
    private int count;
    public LanternActivity() { super(); count = 99; }
    @Override protected int adjust(int value) { return super.adjust(value) + count; }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        int inherited = inherit(3);
        int virtual = viaBase(2);
        int direct = super.adjust(4);
        int overridden = adjust(1);
        if (inherited == 10 && virtual == 124 && direct == 29 && overridden == 129
                && count == 99 && super.count == 10 && span == 0x100000004L) {
            Log.i("INHERITED_HELPERS", "base constructor and private/virtual/super helpers matched");
        } else {
            Log.i("INHERITED_HELPERS", "helper state mismatch");
        }
        finish();
    }
}
""".replace("int virtual =", "int dispatched =").replace("virtual == 124", "dispatched == 124")
        if args.variant.endswith("-update"):
            base_source = base_source.replace("seed = 13;", "seed = 113;")
            child_source = child_source.replace("dispatched == 124", "dispatched == 224").replace("direct == 29", "direct == 129").replace("overridden == 129", "overridden == 229").replace("base constructor and private/virtual/super helpers matched", "updated base constructor and dispatch matched")
        elif args.variant.endswith("-host-override"):
            base_source = base_source.replace("    private int bump", '    @Override public void finish() { android.util.Log.i("BAD_BASE", "must not skip override"); }\n    private int bump')
        files["dev/armr/sharedbase/BaseActivity.java"] = base_source
        files["dev/armr/paperlantern/LanternActivity.java"] = child_source
    if args.variant.startswith("inherited-activity-family"):
        grand_source="""package dev.armr.grandbase;
import android.app.Activity;
public class GrandActivity extends Activity {
    protected static int grand = 40;
    static { grand = grand + 1; }
    private int seed;
    protected int value;
    protected long span;
    protected GrandActivity() { super(); seed = 10; value = 3; span = 0x100000005L; }
    private int bump(int amount) { seed += amount; return seed; }
    protected int score(int amount) { return bump(amount) + value; }
    protected int viaGrand(int amount) { return score(amount); }
    protected int inherited(int amount) { value += amount; return value; }
}
"""
        middle_source="""package dev.armr.sharedbase;
import dev.armr.grandbase.GrandActivity;
public class BaseActivity extends GrandActivity {
    protected static int middle;
    static { middle = grand + 2; }
    protected int value;
    protected BaseActivity() { super(); value = 20; }
    @Override protected int score(int amount) { return super.score(amount) + value; }
    protected int viaMiddle(int amount) { return score(amount); }
    protected int grandOnly(int amount) { return super.inherited(amount); }
}
"""
        child_source="""package dev.armr.paperlantern;
import android.os.Bundle;
import android.util.Log;
import dev.armr.sharedbase.BaseActivity;
public final class LanternActivity extends BaseActivity {
    private static int root;
    static { root = middle + grand; }
    private int value;
    public LanternActivity() { super(); value = 100; }
    @Override protected int score(int amount) { return super.score(amount) + value; }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        int first = super.inherited(2);
        int g = viaGrand(1);
        int m = viaMiddle(2);
        int direct = super.score(3);
        int overridden = score(4);
        int next = grandOnly(1);
        if (grand == 41 && middle == 43 && root == 84
                && first == 5 && g == 136 && m == 138 && direct == 41 && overridden == 145
                && next == 6 && value == 100 && super.value == 20 && span == 0x100000005L) {
            Log.i("DEEP_FAMILY", "three layer constructors, static order, private virtual and super dispatch matched");
        } else { Log.i("DEEP_FAMILY", "family state mismatch"); }
        finish();
    }
}
"""
        if args.variant.endswith("-update"):
            grand_source=grand_source.replace("seed = 10;", "seed = 110;")
            child_source=child_source.replace("g == 136","g == 236").replace("m == 138","m == 238").replace("direct == 41","direct == 141").replace("overridden == 145","overridden == 245").replace("three layer constructors, static order, private virtual and super dispatch matched","updated grand constructor and full class dispatch matched")
        elif args.variant.endswith("-host-override"):
            grand_source=grand_source.replace("    private int bump", '    @Override public void finish() { android.util.Log.i("BAD_GRAND", "must not skip"); }\n    private int bump')
        files["dev/armr/grandbase/GrandActivity.java"]=grand_source
        files["dev/armr/sharedbase/BaseActivity.java"]=middle_source
        files["dev/armr/paperlantern/LanternActivity.java"]=child_source
    if args.variant.startswith("inherited-activity-cross-package-statics"):
        base_source='''package dev.armr.sharedbase;
import android.app.Activity;
public class BaseActivity extends Activity {
    protected static int seed = 40;
    protected static int shadowed = 5;
    protected static long wide = 0x100000007L;
    protected int inheritedCount;
    protected long inheritedSpan;
    static { seed = seed + 1; }
    protected BaseActivity() { super(); }
}
'''
        child_source='''package dev.armr.paperlantern;
import android.os.Bundle;
import android.util.Log;
import dev.armr.sharedbase.BaseActivity;
public final class LanternActivity extends BaseActivity {
    private static int rootSeed;
    private static long rootWide;
    private static int shadowed = 9;
    private int inheritedCount;
    static { rootSeed = seed; rootWide = BaseActivity.wide; }
    public LanternActivity() { super(); }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        int rootBefore = this.inheritedCount;
        int baseBefore = super.inheritedCount;
        long spanBefore = inheritedSpan;
        this.inheritedCount = 7;
        super.inheritedCount = 11;
        inheritedSpan = 0x100000002L;
        if (rootSeed == 41 && seed == 41 && shadowed == 9 && BaseActivity.shadowed == 5
                && rootWide == 0x100000007L
                && rootBefore == 0 && baseBefore == 0 && spanBefore == 0L
                && this.inheritedCount == 7 && super.inheritedCount == 11
                && inheritedSpan == 0x100000002L && super.inheritedSpan == inheritedSpan) {
            seed = seed + 10;
            if (seed == 51 && rootSeed == 41) {
                Log.i("INHERITED_STATIC", "base ran before root; static and instance shadows distinct");
            }
        } else {
            Log.i("INHERITED_FIELDS", "field check failed");
        }
        finish();
    }
}
'''
        if args.variant.endswith("-host-effect"):
            base_source=base_source.replace(
                "    protected static int seed = 40;",
                '    protected static int seed = android.util.Log.i("INHERITED_FIELDS", "base static initializer");')
        elif args.variant.endswith("-foreign-write"):
            child_source=child_source.replace(
                "    static { rootSeed = seed; rootWide = BaseActivity.wide; }",
                "    static { seed = 7; rootSeed = seed; rootWide = BaseActivity.wide; }")
        files["dev/armr/sharedbase/BaseActivity.java"]=base_source
        files["dev/armr/paperlantern/LanternActivity.java"]=child_source

    if args.variant=="split-desk":
        files["dev/armr/paperlantern/LanternActivity.java"]=(here/"split_desk.java.inc").read_text(encoding="utf-8")
        files["dev/armr/paperlantern/Swatches.java"]=(here/"split_swatches.java.inc").read_text(encoding="utf-8")
        files["dev/armr/paperlantern/Choices.java"]=(here/"split_choices.java.inc").read_text(encoding="utf-8")
        files["android/widget/TextView.java"]="package android.widget; public class TextView extends android.view.View { public TextView(android.content.Context c){super(c);} public native void setText(CharSequence text); }"
    if args.variant in ("family-static-fields", "family-static-host-clinit"):
        files["dev/armr/paperlantern/ColorMath.java"]='''package dev.armr.paperlantern;
public final class ColorMath {
    private ColorMath() {}
    static int NEG = -7;
    static long WIDE = 0x100000002L;
    static boolean FLAG = true;
    static byte BYTE = -5;
    static char LETTER = '\uA5A5';
    static short SHORT = -300;
    static int zzDefault;
}
'''
        files["dev/armr/paperlantern/Palette.java"]='''package dev.armr.paperlantern;
public final class Palette {
    private Palette() {}
    static int shared = 2;
    static int initRuns;
    static int calls;
    static int taps;
    static { shared = shared + 3; initRuns = initRuns + 1; }
    static int touch(int amount) { calls = calls + amount; return calls; }
}
'''
        if args.variant == "family-static-host-clinit":
            files["dev/armr/paperlantern/Palette.java"] = files["dev/armr/paperlantern/Palette.java"].replace(
                "static { shared = shared + 3;", 'static { android.util.Log.i("CLASS", "must not be skipped"); shared = shared + 3;')
        files["dev/armr/paperlantern/LanternActivity.java"]='''package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class LanternActivity extends Activity {
    private int taps = 7;
    private static int shared = 1;
    private static long span = 0x200000003L;
    private static int zeroDefault;
    static { shared = shared + 3; }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        int first = Palette.touch(2);
        int second = Palette.touch(4);
        if (ColorMath.NEG == -7 && ColorMath.WIDE == 0x100000002L
                && ColorMath.FLAG && ColorMath.BYTE == -5 && ColorMath.LETTER == 0xA5A5
                && ColorMath.SHORT == -300 && ColorMath.zzDefault == 0
                && shared == 4 && Palette.shared == 5 && taps == 7 && Palette.taps == 0
                && Palette.initRuns == 1 && Palette.calls == 6 && first == 2 && second == 6
                && span == 0x200000003L && zeroDefault == 0) {
            ColorMath.NEG = -11;
            ColorMath.WIDE = 0x300000004L;
            if (ColorMath.NEG == -11 && ColorMath.WIDE == 0x300000004L && span == 0x200000003L) {
                Log.i("STATIC_FIELDS", "encoded values, once-only initialization, distinct slots");
            }
        }
        finish();
    }
}
'''
    paths=[]
    if args.variant=="touchboard":
        activity="dev/armr/paperlantern/LanternActivity.java"
        files[activity]=files[activity].replace("extends Activity {","""extends Activity implements android.view.View.OnClickListener {
            @Override public void onClick(android.view.View selected) {
                int id=selected.getId();
                if(id==73) {
                    selected.setBackgroundColor(0xffebbc40);
                    selected.setOnClickListener(null);
                    Log.i("BOARD","top");
                } else if(id==42) {
                    selected.setBackgroundColor(0xff4a9cae);
                    Log.i("BOARD","back");
                    if(getIntent().getIntExtra("close",0)==1) finish();
                } else if(id==17) {selected.setBackgroundColor(0xff75562d); Log.i("BOARD","leaf");}
            }""")
    if args.variant=="platform-card": files["android/app/Activity.java"]=files["android/app/Activity.java"].replace("public native void setContentView(android.view.View v);","public native void setContentView(android.view.View v);public native void setContentView(int id);")
    if args.variant in ("offline-catalog","context-catalog"):
        files["android/content/Context.java"]="package android.content; public class Context {public native String getPackageName(); public native android.content.pm.PackageManager getPackageManager();}"
        files["android/util/AndroidException.java"]="package android.util; public class AndroidException extends Exception {}"
        files["android/content/pm/PackageManager.java"]="package android.content.pm; public abstract class PackageManager {public static class NameNotFoundException extends android.util.AndroidException {} public abstract PackageInfo getPackageInfo(String name,int flags) throws NameNotFoundException;}"
        files["android/content/pm/PackageInfo.java"]="package android.content.pm; public class PackageInfo { public int versionCode; public native long getLongVersionCode();}"
        files["android/content/res/Resources.java"]=files["android/content/res/Resources.java"].replace("class Resources {","class Resources {public static class NotFoundException extends RuntimeException {}")
    if args.variant=="context-catalog":
        files["android/content/Context.java"]=files["android/content/Context.java"].replace("class Context {","class Context { public native android.content.Context getApplicationContext();")
        files["android/content/pm/PackageInfo.java"]=files["android/content/pm/PackageInfo.java"].replace("public int versionCode;","public int versionCode; public String packageName; public String versionName;")
    for name,source in files.items():
        f=root/name;f.parent.mkdir(parents=True,exist_ok=True);f.write_text(source,encoding="utf-8");paths.append(f)
    classes=root/"classes";classes.mkdir()
    compiler = ["javac"] if shutil.which("javac") else ["java", "-m", "jdk.compiler/com.sun.tools.javac.Main"]
    subprocess.run([*compiler,"-encoding","UTF-8","-source","8","-target","8","-Xlint:-options","-g:none","-d",classes,*paths],check=True)
    dex=root/"dex";dex.mkdir()
    owned=classes/"dev/armr/paperlantern"
    groups=[[owned/"Choices.class"],[owned/"LanternActivity.class"],[owned/"Swatches.class"]] if args.variant=="split-desk" else [sorted(owned.glob("*.class"))]
    if args.variant.startswith("object-"):
        groups=[[owned/"LanternActivity.class"],[owned/"Counter.class"],[owned/"Token.class"]]
        if args.variant.endswith("-reverse"):
            groups.reverse()
    elif args.variant.startswith("reachable-"):
        groups=[[owned/"LanternActivity.class"],[owned/"ColorMath.class"],[owned/"Museum.class",owned/"ArchiveOnly.class"]]
        if args.variant.endswith("-reverse"):
            groups.reverse()
    elif args.variant.startswith("inherited-activity-family"):
        shared=sorted((classes/"dev/armr/sharedbase").glob("*.class"))
        grand=sorted((classes/"dev/armr/grandbase").glob("*.class"))
        root=sorted(owned.glob("*.class"))
        groups=[grand,shared,root] if args.variant.endswith("-reverse") else [root,shared,grand]
    elif args.variant.startswith(("inherited-activity-cross-package-statics", "inherited-activity-cross-package-helpers")):
        shared=sorted((classes/"dev/armr/sharedbase").glob("*.class"))
        root=sorted(owned.glob("*.class"))
        groups=[shared,root] if args.variant.endswith("-reverse") else [root,shared]
    elif args.variant.startswith("inherited-activity-cross-package"):
        groups[0].extend(sorted((classes/"dev/armr/sharedbase").glob("*.class")))
    dex_parts={}
    for i,group in enumerate(groups,1):
        folder=dex/str(i);folder.mkdir()
        subprocess.run(["java","-cp",args.d8_classpath.resolve(),"com.android.tools.r8.D8",
                    "--release","--min-api","21","--no-desugaring","--output",folder,*group],check=True)
        dex_parts["classes"+("" if i==1 else str(i))+".dex"]=(folder/"classes.dex").read_bytes()
    uri="http://schemas.android.com/apk/res/android"
    manifest=ET.fromstring(f'<manifest xmlns:android="{uri}" package="{package}"><uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/><application android:hasCode="true"><activity android:name=".LanternActivity" android:exported="true"><intent-filter><action android:name="android.intent.action.MAIN"/><category android:name="android.intent.category.LAUNCHER"/></intent-filter></activity></application></manifest>')
    if args.variant.endswith(("-helpers-update","-family-update","-activity-update","-identity-update")): manifest.set("{"+uri+"}versionCode","2")
    if args.variant in ("offline-catalog","context-catalog"): manifest.set("{"+uri+"}versionCode","41")
    if args.variant=="context-catalog" and not args.omit_catalog_version_name: manifest.set("{"+uri+"}versionName","release-41")
    xml=runpy.run_path(str(here.parent/"native-activity/build_unsigned_fixture.py"))["make_manifest"](root=manifest)
    xml_layouts={}
    table=None
    if args.variant in ("resources","platform-card"):
        if args.aapt2 is None or args.android_framework is None:
            a.error("resource fixture requires --aapt2 and --android-framework")
        res=root/"res"
        texts={"values":("Night window","Workshop"),"values-ar":("شباك الليل","الورشة"),"values-ar-rEG":("شباك مصري","ورشة مصر")}
        for folder,(label,room) in texts.items():
            sub=res/folder;sub.mkdir(parents=True)
            scalar='<integer name="number">7</integer><bool name="open">true</bool>' if folder=="values" else ""
            (sub/"values.xml").write_text(f'<resources><string name="label">{label}</string><string name="room">{room}</string>{scalar}</resources>',encoding="utf-8")
        ids=root/"ids.txt"
        ids.write_text("".join(f"{package}:{ty}/{name} = {i}\n" for ty,name,i in (
            ("string","label","0x7f010001"),("string","room","0x7f010002"),("integer","number","0x7f020001"),("bool","open","0x7f030001"))))
        if args.variant=="platform-card":
            l=res/"layout";l.mkdir()
            for i,(name,tag,label) in enumerate([("departure","EditText","Platform seven"),("arrivals","TextView","Arrivals board")],1):
                (l/(name+".xml")).write_text(f'<{tag} xmlns:android="{uri}" android:layout_width="match_parent" android:layout_height="match_parent" android:textSize="24sp" android:text="{label}"/>')
                with ids.open("a") as out: out.write(f"{package}:layout/{name} = 0x7f04000{i}\n")
        raw_manifest=root/"AndroidManifest.xml";raw_manifest.write_bytes(ET.tostring(manifest,encoding="utf-8"))
        subprocess.run([args.aapt2,"compile","--dir",res,"-o",root/"flat.zip"],check=True)
        subprocess.run([args.aapt2,"link","-I",args.android_framework,"--manifest",raw_manifest,"--stable-ids",ids,"--min-sdk-version","21","-o",root/"linked.apk",root/"flat.zip"],check=True)
        with zipfile.ZipFile(root/"linked.apk") as linked:
            xml=linked.read("AndroidManifest.xml");table=linked.read("resources.arsc")
            xml_layouts={name:linked.read(name) for name in linked.namelist() if name.startswith("res/layout/")}
    with zipfile.ZipFile(args.output,"x",compression=zipfile.ZIP_DEFLATED) as out:
        for name,data in xml_layouts.items():out.writestr(name,data)
        if table is not None:out.writestr("resources.arsc",table)
        out.writestr("AndroidManifest.xml",xml)
        for member,payload in dex_parts.items(): out.writestr(member,payload)
print(args.output)
