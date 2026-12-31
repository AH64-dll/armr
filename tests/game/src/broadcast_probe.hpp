#pragma once
#include <jni.h>

// The local owned fixture has no sticky broadcast producer. Querying it
// cannot register a receiver or manufacture a sticky system/event payload.
inline void CheckBroadcastQuery(JNIEnv* env, jobject context, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(24) != JNI_OK) {
        check("jni-broadcast-frame", false);
        return;
    }
    const auto ctx = env->FindClass("android/content/Context");
    const auto fc = env->FindClass("android/content/IntentFilter");
    const auto rc = env->FindClass("android/app/admin/DeviceAdminReceiver");
    const auto npe = env->FindClass("java/lang/NullPointerException");
    const auto iae = env->FindClass("java/lang/IllegalArgumentException");
    const auto uns = env->FindClass("java/lang/UnsupportedOperationException");
    const auto mid = [&](jclass c, const char* name, const char* sig) {
        return c ? env->GetMethodID(c, name, sig) : nullptr;
    };
    const auto reg = mid(ctx, "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;");
    const auto flags = mid(ctx, "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;I)Landroid/content/Intent;");
    const auto handler = mid(ctx, "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;Ljava/lang/String;Landroid/os/Handler;)Landroid/content/Intent;");
    const auto all = mid(ctx, "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;Ljava/lang/String;Landroid/os/Handler;I)Landroid/content/Intent;");
    const auto ctor = mid(fc, "<init>", "()V");
    const auto add = mid(fc, "addAction", "(Ljava/lang/String;)V");
    const auto rc_ctor = mid(rc, "<init>", "()V");
    const auto filter = ctor ? env->NewObject(fc, ctor) : nullptr;
    const auto receiver = rc_ctor ? env->NewObject(rc, rc_ctor) : nullptr;
    const auto action = env->NewStringUTF("dev.armr.testgame.OWNED_NO_STICKY");
    if (!(context && ctx && reg && flags && handler && all && filter && receiver && add && action &&
          npe && iae && uns) || env->ExceptionCheck()) {
        env->ExceptionClear();
        check("jni-broadcast-setup", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    const auto raised = [&](jclass expected) {
        const bool pending = env->ExceptionCheck();
        const auto ex = env->ExceptionOccurred();
        env->ExceptionClear();
        const bool matches = pending && ex && env->IsInstanceOf(ex, expected);
        if (ex) env->DeleteLocalRef(ex);
        return matches && !env->ExceptionCheck();
    };
    // One action added through all three JNI call forms is one Java entry.
    const auto count=mid(fc,"countActions","()I");
    const auto has=mid(fc,"hasAction","(Ljava/lang/String;)Z");
    const auto get=mid(fc,"getAction","(I)Ljava/lang/String;");
    jvalue args[1]{};args[0].l=action;
    env->CallVoidMethod(filter, add, action);
    env->CallVoidMethodA(filter,add,args);
    env->functions->CallVoidMethod(env,filter,add,action);
    auto first=get?static_cast<jstring>(env->CallObjectMethod(filter,get,jint(0))):nullptr;
    auto string=env->FindClass("java/lang/String");
    auto equals=string?env->GetMethodID(string,"equals","(Ljava/lang/Object;)Z"):nullptr;
    check("jni-intent-filter-real-actions",count&&has&&first&&equals&&
        env->CallIntMethod(filter,count)==1&&env->CallBooleanMethod(filter,has,action)&&
        env->CallBooleanMethod(first,equals,action)&&!env->ExceptionCheck());

    const auto no_receiver = static_cast<jobject>(nullptr);
    const auto no_perm = static_cast<jstring>(nullptr);
    const auto no_handler = static_cast<jobject>(nullptr);
    const bool basic = !env->CallObjectMethod(context, reg, no_receiver, filter) &&
                       !env->ExceptionCheck();
    check("jni-broadcast-no-sticky", basic);
    if (env->ExceptionCheck()) env->ExceptionClear();
    const bool all_null = !env->CallObjectMethod(context, flags, no_receiver, filter, jint(0)) &&
        !env->ExceptionCheck() &&
        !env->CallObjectMethod(context, handler, no_receiver, filter, no_perm, no_handler) &&
        !env->ExceptionCheck() &&
        !env->CallObjectMethod(context, all, no_receiver, filter, no_perm, no_handler, jint(4)) &&
        !env->ExceptionCheck();
    check("jni-broadcast-query-overloads", all_null);
    if (env->ExceptionCheck()) env->ExceptionClear();
    auto result = env->CallObjectMethod(context, reg, no_receiver, no_receiver);
    check("jni-broadcast-null-filter", raised(npe) && !result);
    result = env->CallObjectMethod(context, flags, no_receiver, filter, jint(6));
    check("jni-broadcast-conflicting-flags", raised(iae) && !result);
    result = env->CallObjectMethod(context, reg, receiver, filter);
    check("jni-broadcast-no-fake-registration", raised(uns) && !result &&
          !env->CallObjectMethod(context, reg, no_receiver, filter) && !env->ExceptionCheck());
    env->PopLocalFrame(nullptr);
}
