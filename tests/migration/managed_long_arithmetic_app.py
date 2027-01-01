#!/usr/bin/env python3
"""Real D8 Android Activity checking standard long bitwise/shift results."""
import argparse
import hashlib
import os
from pathlib import Path
import runpy
import tempfile
import xml.etree.ElementTree as ET

from managed_sdk_info_app import compile_java, write_apk, log_messages
from managed_range_app import ROOT, checked, combined, invoke

PACKAGE = "dev.armr.longmath"
CLASS = "LongMathActivity"
JAVA = """package dev.armr.longmath;
import android.app.Activity;
import android.os.Bundle;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.util.Log;
public final class LongMathActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        PackageInfo info;
        try { info = getPackageManager().getPackageInfo(getPackageName(), 0); }
        catch (PackageManager.NameNotFoundException error) {
            Log.i("LONGMATH", "own package missing"); finish(); return;
        }
        long value = info.getLongVersionCode();
        long bitsAnd = value & 15L;
        long bitsOr = value | 16L;
        long bitsXor = value ^ 3L;
        long negative = -value;
        long shifted = value << 65; // mask to 1
        long signed = negative >> 2;
        long unsigned = negative >>> 63;
        if (bitsAnd == 9L && bitsOr == 57L && bitsXor == 42L
                && shifted == 82L && signed == -11L && unsigned == 1L) {
            Log.i("LONGMATH", "six long operations match actual manifest version");
        } else { Log.i("LONGMATH", "wrong arithmetic"); }
        finish();
    }
}
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("armr", type=Path)
    parser.add_argument("--d8-classpath", required=True, type=Path)
    parser.add_argument("--android-framework", type=Path)
    args = parser.parse_args()
    launcher = args.armr.resolve(strict=True)
    framework = args.android_framework.resolve(strict=True) if args.android_framework else None
    make = runpy.run_path(str(ROOT / "fixtures/migration/native-activity/build_unsigned_fixture.py"))["make_manifest"]
    root = ET.fromstring(
        '<manifest xmlns:android="http://schemas.android.com/apk/res/android" '
        'package="dev.armr.longmath" android:versionCode="41">'
        '<uses-sdk android:minSdkVersion="21" android:targetSdkVersion="31"/>'
        '<application android:hasCode="true"><activity android:name=".LongMathActivity" android:exported="true">'
        '<intent-filter><action android:name="android.intent.action.MAIN"/>'
        '<category android:name="android.intent.category.LAUNCHER"/></intent-filter>'
        '</activity></application></manifest>'
    )
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        dex = compile_java(args.d8_classpath.resolve(strict=True), work, framework,
                           app_source=JAVA, package=PACKAGE, class_name=CLASS)
        apk, library = work / "longmath.apk", work / "library"
        write_apk(apk, make(root=root), dex)
        checked("long arithmetic prepare", invoke([
            str(launcher), "prepare-managed", "--trusted-owned-apk", str(apk), str(library)]))
        run = checked("long arithmetic run", invoke([
            str(launcher), "run", "app", "--wait", "--trusted-owned-apk"],
            env={**os.environ, "ARMR_HOME": str(library)}))
        text = combined(run)
        if (log_messages(text, "LONGMATH") != ["six long operations match actual manifest version"]
                or "phase=destroyed_after_finish" not in text):
            raise SystemExit("Long arithmetic guest computation or finish failed:\n" + text)
        print("Actual D8 long arithmetic Activity passed: DEX SHA256=" + hashlib.sha256(dex).hexdigest())


if __name__ == "__main__":
    main()
