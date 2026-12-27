#pragma once
#include <jni.h>
#include <cstring>

// Self-authored JNI client exercising the SDK-free host. No Google classes,
// account or service are bundled. The test game has no shared .compat file.
inline void CheckOfflineAvailability(JNIEnv* env, jobject context,
                                     void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(24) != JNI_OK) {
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
    auto ump = env->FindClass("com/google/android/ump/UserMessagingPlatform");
    auto consent_cls = env->FindClass("com/google/android/ump/ConsentInformation");
    auto get_consent = ump ? env->GetStaticMethodID(ump, "getConsentInformation",
        "(Landroid/content/Context;)Lcom/google/android/ump/ConsentInformation;") : nullptr;
    auto consent = get_consent ? env->CallStaticObjectMethod(ump, get_consent, context) : nullptr;
    auto status = consent_cls ? env->GetMethodID(consent_cls, "getConsentStatus", "()I") : nullptr;
    auto ads = consent_cls ? env->GetMethodID(consent_cls, "canRequestAds", "()Z") : nullptr;
    auto form = consent_cls ? env->GetMethodID(consent_cls, "isConsentFormAvailable", "()Z") : nullptr;
    check("jni-offline-consent-unknown", consent && status && ads && form &&
          env->CallIntMethod(consent, status) == 0 &&
          !env->CallBooleanMethod(consent, ads) && !env->CallBooleanMethod(consent, form));
    auto update = consent_cls ? env->GetMethodID(consent_cls, "requestConsentInfoUpdate",
        "(Landroid/app/Activity;Lcom/google/android/ump/ConsentRequestParameters;"
        "Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener;"
        "Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener;)V") : nullptr;
    if (consent && update) {
        env->CallVoidMethod(consent, update, context, nullptr, nullptr, nullptr);
        check("jni-offline-consent-no-listener", env->ExceptionCheck() == JNI_TRUE);
        env->ExceptionClear();
    } else {
        check("jni-offline-consent-no-listener", false);
    }
    // Self-authored bridge handles only, never invoked as real SDK code.
    auto bridge = env->FindClass("com/unity3d/player/ReflectionHelper");
    auto factory = bridge ? env->GetStaticMethodID(bridge, "newProxyInstance",
        "(Lcom/unity3d/player/UnityPlayer;JLjava/lang/Class;)Ljava/lang/Object;") : nullptr;
    auto ok_cls = env->FindClass("com/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener");
    auto err_cls = env->FindClass("com/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener");
    auto ok = factory && ok_cls ? env->CallStaticObjectMethod(bridge, factory, nullptr, jlong(7101), ok_cls) : nullptr;
    auto err = factory && err_cls ? env->CallStaticObjectMethod(bridge, factory, nullptr, jlong(7102), err_cls) : nullptr;
    if (consent && update && ok && err) {
        env->CallVoidMethod(consent, update, context, nullptr, ok, err);
        check("jni-offline-consent-failure-queued", !env->ExceptionCheck());
    } else {
        check("jni-offline-consent-failure-queued", false);
    }
    auto ad_client = env->FindClass("com/google/android/gms/ads/identifier/AdvertisingIdClient");
    auto info_cls = env->FindClass("com/google/android/gms/ads/identifier/AdvertisingIdClient$Info");
    auto get_info = ad_client ? env->GetStaticMethodID(ad_client, "getAdvertisingIdInfo",
        "(Landroid/content/Context;)Lcom/google/android/gms/ads/identifier/AdvertisingIdClient$Info;") : nullptr;
    auto info = get_info ? env->CallStaticObjectMethod(ad_client, get_info, context) : nullptr;
    auto lat = info_cls ? env->GetMethodID(info_cls, "isLimitAdTrackingEnabled", "()Z") : nullptr;
    check("jni-offline-ad-tracking-limited", info && lat &&
          env->CallBooleanMethod(info, lat) == JNI_TRUE);
    env->PopLocalFrame(nullptr);
}

// Receives the scheduled argument *after* the requesting JNI frame is gone.
inline bool CheckOfflineFormError(JNIEnv* env, jobject error) {
    auto cls = env->FindClass("com/google/android/ump/FormError");
    auto code = cls ? env->GetMethodID(cls, "getErrorCode", "()I") : nullptr;
    auto message = cls ? env->GetMethodID(cls, "getMessage", "()Ljava/lang/String;") : nullptr;
    if (!error || !code || !message || !env->IsInstanceOf(error, cls) ||
        env->CallIntMethod(error, code) != 3)
        return false;
    auto text = static_cast<jstring>(env->CallObjectMethod(error, message));
    auto bytes = text ? env->GetStringUTFChars(text, nullptr) : nullptr;
    const bool ok = bytes && std::strcmp(bytes,
        "No consent service is available in the native-only host") == 0;
    if (bytes) env->ReleaseStringUTFChars(text, bytes);
    return ok;
}
