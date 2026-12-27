#pragma once
#include <jni.h>

// Self-authored JNI client exercising the SDK-free host. No Google classes,
// account or service are bundled. The test game has no shared .compat file.
inline void CheckOfflineAvailability(JNIEnv* env, jobject context,
                                     void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(8) != JNI_OK) {
        check("jni-play-availability-frame", false);
        return;
    }
    auto api = env->FindClass("com/google/android/gms/common/GoogleApiAvailability");
    auto get = api ? env->GetStaticMethodID(api, "getInstance",
        "()Lcom/google/android/gms/common/GoogleApiAvailability;") : nullptr;
    auto instance = get ? env->CallStaticObjectMethod(api, get) : nullptr;
    auto query = api ? env->GetMethodID(api, "isGooglePlayServicesAvailable",
        "(Landroid/content/Context;)I") : nullptr;
    auto version = api ? env->GetMethodID(api, "isGooglePlayServicesAvailable",
        "(Landroid/content/Context;I)I") : nullptr;
    check("jni-play-services-missing", context && instance && query && version &&
          env->CallIntMethod(instance, query, context) == 1 &&
          env->CallIntMethod(instance, version, context, 1) == 1);
    auto util = env->FindClass("com/google/android/gms/common/GooglePlayServicesUtil");
    auto legacy = util ? env->GetStaticMethodID(util, "isGooglePlayServicesAvailable",
        "(Landroid/content/Context;)I") : nullptr;
    check("jni-play-services-legacy-missing", context && legacy &&
          env->CallStaticIntMethod(util, legacy, context) == 1);
    env->PopLocalFrame(nullptr);
}
