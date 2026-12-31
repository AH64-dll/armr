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
    auto activity_class=env->FindClass("android/app/Activity");
    auto activity_ctor=activity_class?env->GetMethodID(activity_class,"<init>","()V"):nullptr;
    auto activity=activity_ctor?env->NewObject(activity_class,activity_ctor):nullptr;
    // Self-authored JNI caller. No commercial APK, SDK, login or decisions.
    // The app must see unavailability, not an apparently successful no-op.
    auto vendor=env->FindClass("csdk/glucentralservices/util/AndroidPlatform");
    auto unsupported=env->FindClass("java/lang/UnsupportedOperationException");
    auto no_provider=[&]() {
        auto problem=env->ExceptionOccurred();
        env->ExceptionClear();
        const bool match=problem&&unsupported&&env->IsInstanceOf(problem,unsupported);
        if(problem)env->DeleteLocalRef(problem);
        return match&&!env->ExceptionCheck();
    };
    jvalue args[4]{};
    auto form_ui=vendor?env->GetStaticMethodID(vendor,"showConsent","(JJLandroid/app/Activity;Ljava/lang/String;)V"):nullptr;
    args[2].l=activity;
    if(form_ui&&activity) env->CallStaticVoidMethodA(vendor,form_ui,args);
    check("jni-missing-vendor-consent-ui",form_ui&&activity&&no_provider());
    auto request=vendor?env->GetStaticMethodID(vendor,"requestCMPConsentInfo","(JLandroid/app/Activity;)V"):nullptr;
    args[1].l=activity;args[2].l=nullptr;
    if(request&&activity) env->CallStaticVoidMethodA(vendor,request,args);
    check("jni-missing-vendor-consent-request",request&&activity&&no_provider());
    auto cmp=vendor?env->GetStaticMethodID(vendor,"showCMPConsentForm","(JLandroid/app/Activity;ZZ)V"):nullptr;
    if(cmp&&activity) env->CallStaticVoidMethodA(vendor,cmp,args);
    check("jni-missing-vendor-consent-form",cmp&&activity&&no_provider());
    auto update = consent_cls ? env->GetMethodID(consent_cls, "requestConsentInfoUpdate",
        "(Landroid/app/Activity;Lcom/google/android/ump/ConsentRequestParameters;"
        "Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener;"
        "Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener;)V") : nullptr;
    if (consent && update && activity) {
        env->CallVoidMethod(consent, update, activity, nullptr, nullptr, nullptr);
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
    if (consent && update && activity && ok && err) {
        env->CallVoidMethod(consent, update, activity, nullptr, ok, err);
        check("jni-offline-consent-failure-queued", !env->ExceptionCheck());
    } else {
        check("jni-offline-consent-failure-queued", false);
    }
    auto ad_client = env->FindClass("com/google/android/gms/ads/identifier/AdvertisingIdClient");
    auto get_info = ad_client ? env->GetStaticMethodID(ad_client, "getAdvertisingIdInfo",
        "(Landroid/content/Context;)Lcom/google/android/gms/ads/identifier/AdvertisingIdClient$Info;") : nullptr;
    jvalue app_arg{};app_arg.l=context;
    auto info = get_info ? env->CallStaticObjectMethodA(ad_client,get_info,&app_arg) : nullptr;
    auto unavailable=env->ExceptionOccurred();
    if(unavailable) env->ExceptionClear();
    const auto io_error=env->FindClass("java/io/IOException");
    check("jni-offline-ad-id-unavailable",get_info&&!info&&unavailable&&io_error&&
          env->IsInstanceOf(unavailable,io_error)&&!env->ExceptionCheck());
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

// Owned JNIBridge native used only for the Handler.Callback fixture. The
// local Message created by obtainMessage is deleted before dispatch.
inline void (*queued_message_report)(const char*,bool)=nullptr;
inline jobject JNICALL OwnedMessageInvoke(JNIEnv* env,jclass,jlong handle,
                                          jclass iface,jobject method,jobjectArray args) {
    const auto cls=env->FindClass("android/os/Message");
    const auto reflect=env->FindClass("java/lang/reflect/Method");
    const auto get=reflect?env->GetMethodID(reflect,"getName","()Ljava/lang/String;"):nullptr;
    auto name=get?static_cast<jstring>(env->CallObjectMethod(method,get)):nullptr;
    const char* text=name?env->GetStringUTFChars(name,nullptr):nullptr;
    auto message=args&&env->GetArrayLength(args)==1?env->GetObjectArrayElement(args,0):nullptr;
    const bool ok=handle==7103&&iface&&cls&&message&&env->IsInstanceOf(message,cls)&&
        env->GetObjectRefType(message)==JNILocalRefType&&text&&!std::strcmp(text,"handleMessage")&&
        !env->ExceptionCheck();
    if(text)env->ReleaseStringUTFChars(name,text);
    if(message)env->DeleteLocalRef(message);
    if(name)env->DeleteLocalRef(name);
    if(reflect)env->DeleteLocalRef(reflect);
    if(cls)env->DeleteLocalRef(cls);
    if(queued_message_report) queued_message_report("jni-handler-message-dispatched",ok);
    return nullptr;
}
inline void CheckQueuedMessage(JNIEnv* env,void(*check)(const char*,bool)) {
    if(env->PushLocalFrame(24)!=JNI_OK){check("jni-handler-message-queued",false);return;}
    queued_message_report=check;
    const auto bridge=env->FindClass("bitter/jnibridge/JNIBridge");
    const JNINativeMethod invoke{"invoke",
        "(JLjava/lang/Class;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;",
        reinterpret_cast<void*>(OwnedMessageInvoke)};
    const bool registered=bridge&&env->RegisterNatives(bridge,&invoke,1)==JNI_OK;
    const auto helper=env->FindClass("com/unity3d/player/ReflectionHelper");
    const auto callback=env->FindClass("android/os/Handler$Callback");
    const auto factory=helper?env->GetStaticMethodID(helper,"newProxyInstance",
        "(Lcom/unity3d/player/UnityPlayer;JLjava/lang/Class;)Ljava/lang/Object;"):nullptr;
    jvalue proxy_args[3]{};proxy_args[1].j=7103;proxy_args[2].l=callback;
    auto proxy=factory&&callback?env->CallStaticObjectMethodA(helper,factory,proxy_args):nullptr;
    auto hc=env->FindClass("android/os/Handler"),mc=env->FindClass("android/os/Message");
    auto ctor=hc?env->GetMethodID(hc,"<init>","(Landroid/os/Handler$Callback;)V"):nullptr;
    auto obtain=hc?env->GetMethodID(hc,"obtainMessage","(I)Landroid/os/Message;"):nullptr;
    auto send=mc?env->GetMethodID(mc,"sendToTarget","()V"):nullptr;
    auto handler=ctor&&proxy?env->NewObject(hc,ctor,proxy):nullptr;
    auto message=handler&&obtain?env->CallObjectMethod(handler,obtain,jint(0)):nullptr;
    if(message&&send)env->CallVoidMethodA(message,send,nullptr);
    check("jni-handler-message-queued",registered&&message&&send&&!env->ExceptionCheck());
    if(env->ExceptionCheck())env->ExceptionClear();
    env->PopLocalFrame(nullptr);
}
