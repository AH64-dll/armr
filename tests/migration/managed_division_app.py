#!/usr/bin/env python3
"""Real D8 Android Activity checking signed int/long division and remainder."""
import argparse
import hashlib
import os
from pathlib import Path
import runpy
import tempfile
import xml.etree.ElementTree as ET

from managed_sdk_info_app import compile_java, write_apk, log_messages
from managed_range_app import ROOT, checked, combined, invoke

PACKAGE = "dev.armr.division"
CLASS = "DivisionActivity"
TAG = "DIVISION"
SUCCESS = "division checks passed"
JAVA = """package dev.armr.division;
import android.app.Activity;
import android.os.Bundle;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.util.Log;
public final class DivisionActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        PackageInfo info;
        try { info = getPackageManager().getPackageInfo(getPackageName(), 0); }
        catch (PackageManager.NameNotFoundException error) {
            Log.i("DIVISION", "own package missing"); finish(); return;
        }
        int value = info.versionCode;
        long longValue = info.getLongVersionCode();
        int minusOne = value - 42;
        long longMinusOne = longValue - 42L;
        int zero = value - 41;
        long longZero = longValue - 41L;
        int negative = -value;
        long longNegative = -longValue;
        boolean ok = value == 41 && longValue == 41L
                && value / 7 == 5 && value % 7 == 6
                && longValue / 7L == 5L && longValue % 7L == 6L
                && negative / 7 == -5 && negative % 7 == -6
                && longNegative / 7L == -5L && longNegative % 7L == -6L
                && value / minusOne == -41 && value % minusOne == 0
                && longValue / longMinusOne == -41L && longValue % longMinusOne == 0L
                && Integer.MIN_VALUE / minusOne == Integer.MIN_VALUE
                && Integer.MIN_VALUE % minusOne == 0
                && Long.MIN_VALUE / longMinusOne == Long.MIN_VALUE
                && Long.MIN_VALUE % longMinusOne == 0L;
        try {
            if (value / zero == 0) Log.i("DIVISION", "wrong zero quotient");
            else Log.i("DIVISION", "wrong nonzero quotient");
            ok = false;
        } catch (ArithmeticException error) {
            Log.i("DIVISION", "int div caught ArithmeticException");
        }
        try {
            if (value % zero == 0) Log.i("DIVISION", "wrong zero remainder");
            else Log.i("DIVISION", "wrong nonzero remainder");
            ok = false;
        } catch (RuntimeException error) {
            Log.i("DIVISION", "int rem caught RuntimeException");
        }
        try {
            if (longValue / longZero == 0L) Log.i("DIVISION", "wrong long quotient");
            else Log.i("DIVISION", "wrong long nonzero quotient");
            ok = false;
        } catch (ArithmeticException error) {
            Log.i("DIVISION", "long div caught ArithmeticException");
        }
        try {
            if (longValue % longZero == 0L) Log.i("DIVISION", "wrong long remainder");
            else Log.i("DIVISION", "wrong long nonzero remainder");
            ok = false;
        } catch (RuntimeException error) {
            Log.i("DIVISION", "long rem caught RuntimeException");
        }
        if (ok) { Log.i("DIVISION", "division checks passed"); }
        else { Log.i("DIVISION", "wrong division"); }
        finish();
    }
}
"""

UNCAUGHT_PACKAGE = "dev.armr.divisionuncaught"
UNCAUGHT_CLASS = "DivisionUncaughtActivity"
UNCAUGHT_JAVA = """package dev.armr.divisionuncaught;
import android.app.Activity;
import android.os.Bundle;
import android.content.pm.PackageManager;
import android.util.Log;
public final class DivisionUncaughtActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        int value;
        try {
            value = getPackageManager().getPackageInfo(getPackageName(), 0).versionCode;
        } catch (PackageManager.NameNotFoundException error) {
            Log.i("DIVISION", "own package missing"); finish(); return;
        }
        int zero = value - 41;
        Log.i("DIVISION", "uncaught dividing by computed zero");
        int result = value / zero;
        if (result == 0) Log.i("DIVISION", "unexpected zero result");
        else Log.i("DIVISION", "unexpected nonzero result");
        Log.i("DIVISION", "division checks passed");
        finish();
    }
}
"""


def manifest(make_manifest, package, class_name):
    root = ET.fromstring(
        '<manifest xmlns:android="http://schemas.android.com/apk/res/android" '
        f'package="{package}" android:versionCode="41">'
        '<uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/>'
        '<application android:hasCode="true">'
        f'<activity android:name=".{class_name}" android:exported="true">'
        '<intent-filter><action android:name="android.intent.action.MAIN"/>'
        '<category android:name="android.intent.category.LAUNCHER"/></intent-filter>'
        '</activity></application></manifest>'
    )
    return make_manifest(root=root)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    parser.add_argument("--android-framework", type=Path)
    args = parser.parse_args()
    launcher = args.armr.resolve(strict=True)
    framework = args.android_framework.resolve(strict=True) if args.android_framework else None
    make = runpy.run_path(
        str(ROOT / "fixtures/migration/native-activity/build_unsigned_fixture.py")
    )["make_manifest"]
    d8 = args.d8_classpath.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        main_work = work / "main"
        main_work.mkdir()
        dex = compile_java(d8, main_work, framework, app_source=JAVA,
                           package=PACKAGE, class_name=CLASS)
        apk, library = main_work / "division.apk", main_work / "library"
        write_apk(apk, manifest(make, PACKAGE, CLASS), dex)
        checked("division prepare", invoke([
            str(launcher), "prepare-managed", "--trusted-owned-apk", str(apk), str(library)]))
        run = checked("division run", invoke([
            str(launcher), "run", "app", "--wait", "--trusted-owned-apk"],
            env={**os.environ, "ARMR_HOME": str(library)}))
        text = combined(run)
        expected = [
            "int div caught ArithmeticException",
            "int rem caught RuntimeException",
            "long div caught ArithmeticException",
            "long rem caught RuntimeException",
            SUCCESS,
        ]
        if log_messages(text, TAG) != expected or "phase=destroyed_after_finish" not in text:
            raise SystemExit("Division guest computation or finish failed: " + text)

        uncaught_work = work / "uncaught"
        uncaught_work.mkdir()
        uncaught_dex = compile_java(
            d8, uncaught_work, framework, app_source=UNCAUGHT_JAVA,
            package=UNCAUGHT_PACKAGE, class_name=UNCAUGHT_CLASS)
        uncaught_apk = uncaught_work / "division-uncaught.apk"
        uncaught_library = uncaught_work / "library"
        write_apk(uncaught_apk, manifest(make, UNCAUGHT_PACKAGE, UNCAUGHT_CLASS), uncaught_dex)
        checked("division uncaught prepare", invoke([
            str(launcher), "prepare-managed", "--trusted-owned-apk",
            str(uncaught_apk), str(uncaught_library)]))
        uncaught_run = invoke([
            str(launcher), "run", "app", "--wait", "--trusted-owned-apk"],
            env={**os.environ, "ARMR_HOME": str(uncaught_library)})
        uncaught_text = combined(uncaught_run)
        if (uncaught_run.returncode == 0
                or "uncaught Java exception: java/lang/ArithmeticException" not in uncaught_text
                or "phase=destroyed_after_finish" in uncaught_text
                or SUCCESS in uncaught_text):
            raise SystemExit("Uncaught division control did not fail correctly: " + uncaught_text)
        print("Actual D8 division Activity passed: DEX SHA256=" + hashlib.sha256(dex).hexdigest())


if __name__ == "__main__":
    main()
