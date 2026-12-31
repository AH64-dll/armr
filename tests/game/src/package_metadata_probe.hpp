// Exercises the actual JNIEnv package queries in the project-owned ARM64 app.
// The version differs deliberately from testgame.profile; this must read AXML.
#pragma once
#include <jni.h>
#include <cstring>
#include "resource_probe.hpp"
#include "dex_metadata_probe.hpp"

namespace armr_testgame {
inline void CheckPackageMetadata(JNIEnv* env, jobject context, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(32) != JNI_OK) { check("jni-package-frame", false); return; }
    const auto ctx = env->FindClass("android/content/Context");
    const auto pm = env->FindClass("android/content/pm/PackageManager");
    const auto pkg = env->FindClass("android/content/pm/PackageInfo");
    const auto app = env->FindClass("android/content/pm/ApplicationInfo");
    const auto meth = [&](jclass c, const char* n, const char* s) {
        return c && !env->ExceptionCheck() ? env->GetMethodID(c, n, s) : nullptr;
    };
    auto manager_id = meth(ctx, "getPackageManager", "()Landroid/content/pm/PackageManager;");
    auto get = meth(pm, "getPackageInfo", "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;");
    auto long_code = meth(pkg, "getLongVersionCode", "()J");
    auto manager = manager_id && !env->ExceptionCheck() ? env->CallObjectMethod(context, manager_id) : nullptr;
    auto self = env->NewStringUTF("dev.armr.testgame");
    auto info = self && manager && get && !env->ExceptionCheck() ? env->CallObjectMethod(manager, get, self, 0) : nullptr;
    const auto version = pkg && info && !env->ExceptionCheck() ? env->GetFieldID(pkg, "versionName", "Ljava/lang/String;") : nullptr;
    auto str = version && !env->ExceptionCheck() ? static_cast<jstring>(env->GetObjectField(info, version)) : nullptr;
    const char* v = str && !env->ExceptionCheck() ? env->GetStringUTFChars(str, nullptr) : nullptr;
    const bool version_ok = v && std::strcmp(v, "1.0.7") == 0;
    if (v) env->ReleaseStringUTFChars(str, v);
    check("jni-package-manifest-version", version_ok && info && long_code && !env->ExceptionCheck() &&
        env->CallLongMethod(info, long_code) == ((2LL << 32) | 1234567));
    if (env->ExceptionCheck()) env->ExceptionClear();
    // Existing vendor version facade now reads the same mounted manifest,
    // not the deliberately different profile version.
    const auto callstack=env->FindClass("com/king/core/AndroidCallstackUtils");
    const auto static_version=callstack?env->GetStaticMethodID(callstack,"getPackageVersionName",
        "(Landroid/content/Context;)Ljava/lang/String;"):nullptr;
    jvalue context_arg{};context_arg.l=context;
    const auto version_result=static_version?static_cast<jstring>(
        env->CallStaticObjectMethodA(callstack,static_version,&context_arg)):nullptr;
    const char* static_text=version_result?env->GetStringUTFChars(version_result,nullptr):nullptr;
    check("jni-static-manifest-version",static_text&&std::strcmp(static_text,"1.0.7")==0&&!env->ExceptionCheck());
    if(static_text)env->ReleaseStringUTFChars(version_result,static_text);
    if (env->ExceptionCheck()) env->ExceptionClear();
    auto app_field = info && pkg ? env->GetFieldID(pkg, "applicationInfo", "Landroid/content/pm/ApplicationInfo;") : nullptr;
    auto app_object = app_field && !env->ExceptionCheck() ? env->GetObjectField(info, app_field) : nullptr;
    auto sdk = app && app_object && !env->ExceptionCheck() ? env->GetFieldID(app, "targetSdkVersion", "I") : nullptr;
    auto min = app && app_object && !env->ExceptionCheck() ? env->GetFieldID(app, "minSdkVersion", "I") : nullptr;
    check("jni-package-manifest-target", app_object && sdk && min && !env->ExceptionCheck() &&
        env->GetIntField(app_object, sdk) == 31 && env->GetIntField(app_object, min) == 24 && !env->ExceptionCheck());
    if (env->ExceptionCheck()) env->ExceptionClear();
    const auto enabled=app&&app_object?env->GetFieldID(app,"enabled","Z"):nullptr;
    check("jni-package-enabled-manifest-bool", enabled&&env->GetBooleanField(app_object,enabled)&&!env->ExceptionCheck());
    const auto typed_error = [&](const char* type) {
        auto e=env->ExceptionOccurred();env->ExceptionClear();
        auto cls=env->FindClass(type);
        return e&&cls&&env->IsInstanceOf(e,cls)&&!env->ExceptionCheck();
    };
    const auto permissions=pkg?env->GetFieldID(pkg,"permissions","[Landroid/content/pm/PermissionInfo;"):nullptr;
    const auto install=pkg?env->GetFieldID(pkg,"firstInstallTime","J"):nullptr;
    const auto absent_permissions=permissions?env->GetObjectField(info,permissions):nullptr;
    const bool no_permissions=!absent_permissions&&typed_error("java/lang/UnsupportedOperationException");
    const auto absent_time=install?env->GetLongField(info,install):1;
    const bool no_time=absent_time==0&&typed_error("java/lang/UnsupportedOperationException");
    check("jni-instance-field-no-fabricated-values",permissions&&install&&no_permissions&&no_time);
    const auto null_sdk=sdk?env->GetIntField(nullptr,sdk):1;
    const bool null_error=null_sdk==0&&typed_error("java/lang/NullPointerException");
    if(sdk)env->SetIntField(app_object,sdk,99);
    const bool no_write=typed_error("java/lang/UnsupportedOperationException");
    check("jni-instance-field-null-and-immutable",sdk&&null_error&&no_write&&
          env->GetIntField(app_object,sdk)==31&&!env->ExceptionCheck());
    if (env->ExceptionCheck()) env->ExceptionClear();
    auto missing = env->NewStringUTF("com.google.android.gms");
    auto other = get && manager && missing ? env->CallObjectMethod(manager, get, missing, 0) : nullptr;
    auto exception = env->ExceptionOccurred();
    if (exception) env->ExceptionClear();
    auto nfe = env->FindClass("android/content/pm/PackageManager$NameNotFoundException");
    check("jni-package-play-absent", !other && exception && nfe && env->IsInstanceOf(exception, nfe));
    if (env->ExceptionCheck()) env->ExceptionClear();
    // SDK 35 is advertised by the guest, so clients can also use the API 33
    // long-flags overload. A high bit must not silently become zero.
    auto flags_cls = env->FindClass("android/content/pm/PackageManager$PackageInfoFlags");
    auto of = flags_cls ? env->GetStaticMethodID(flags_cls, "of",
        "(J)Landroid/content/pm/PackageManager$PackageInfoFlags;") : nullptr;
    auto read = meth(flags_cls, "getValue", "()J");
    auto typed = meth(pm, "getPackageInfo", "(Ljava/lang/String;Landroid/content/pm/PackageManager$PackageInfoFlags;)Landroid/content/pm/PackageInfo;");
    auto zero = of && !env->ExceptionCheck() ? env->CallStaticObjectMethod(flags_cls, of, jlong{0}) : nullptr;
    auto high = of && !env->ExceptionCheck() ? env->CallStaticObjectMethod(flags_cls, of, jlong{1} << 45) : nullptr;
    auto modern = typed && manager && self && zero && !env->ExceptionCheck() ?
        env->CallObjectMethod(manager, typed, self, zero) : nullptr;
    check("jni-package-api33-flags", modern && high && read && !env->ExceptionCheck() &&
        env->CallLongMethod(high, read) == (jlong{1} << 45));
    if (env->ExceptionCheck()) env->ExceptionClear();
    auto check_self = meth(ctx, "checkSelfPermission", "(Ljava/lang/String;)I");
    auto check_package = meth(pm, "checkPermission", "(Ljava/lang/String;Ljava/lang/String;)I");
    auto mic = env->NewStringUTF("android.permission.RECORD_AUDIO");
    check("jni-permission-no-android-grant",
          check_self && check_package && manager && mic && self && !env->ExceptionCheck() &&
          env->CallIntMethod(context, check_self, mic) == -1 && !env->ExceptionCheck() &&
          env->CallIntMethod(manager, check_package, mic, self) == -1 && !env->ExceptionCheck());
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->PopLocalFrame(nullptr);
    CheckResources(env, context, check);
    CheckDexMetadata(env, check);
}
}
