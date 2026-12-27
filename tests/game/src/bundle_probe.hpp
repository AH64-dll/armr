#pragma once
#include <jni.h>

// SDK-free JNI client: every value below is inserted by the guest rather
// than by a profile. Exercise inheritance, null keys, aliases and wrong types.
inline void CheckBundleScalars(JNIEnv* env, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(16) != JNI_OK) {
        check("jni-bundle-frame", false);
        return;
    }
    auto cls = env->FindClass("android/os/Bundle");
    auto base = env->FindClass("android/os/BaseBundle");
    auto ctor = cls ? env->GetMethodID(cls, "<init>", "()V") : nullptr;
    auto b = ctor ? env->NewObject(cls, ctor) : nullptr;
    auto peer = ctor ? env->NewObject(cls, ctor) : nullptr;
    auto key = env->NewStringUTF("score");
    auto emptykey = env->NewStringUTF("");
    auto mid = [&](const char* name, const char* sig) {
        return base ? env->GetMethodID(base, name, sig) : nullptr;
    };
    const auto has = mid("containsKey", "(Ljava/lang/String;)Z");
    const auto getint = mid("getInt", "(Ljava/lang/String;I)I");
    const auto getbool = mid("getBoolean", "(Ljava/lang/String;Z)Z");
    const auto getlong = mid("getLong", "(Ljava/lang/String;)J");
    const auto putint = mid("putInt", "(Ljava/lang/String;I)V");
    const auto putbool = mid("putBoolean", "(Ljava/lang/String;Z)V");
    const auto putlong = mid("putLong", "(Ljava/lang/String;J)V");
    const auto erase = mid("remove", "(Ljava/lang/String;)V");
    const auto clear = mid("clear", "()V");
    const auto size = mid("size", "()I");
    const auto empty = mid("isEmpty", "()Z");
    if (!b || !peer || !key || !emptykey || !has || !getint || !getbool ||
        !getlong || !putint || !putbool || !putlong || !erase || !clear ||
        !size || !empty) {
        check("jni-bundle-setup", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    check("jni-bundle-base-and-empty",
          env->IsInstanceOf(b, base) && env->CallBooleanMethod(b, empty) &&
          !env->CallBooleanMethod(b, has, key) &&
          env->CallIntMethod(b, getint, key, jint(-14)) == -14);
    env->CallVoidMethod(b, putint, key, jint(-123));
    env->CallVoidMethod(b, putlong, nullptr, jlong(0x12345678abcdefLL));
    env->CallVoidMethod(b, putbool, emptykey, JNI_FALSE);
    auto alias = env->NewGlobalRef(b);
    env->DeleteLocalRef(b);
    check("jni-bundle-stable-alias-and-types", alias && env->CallIntMethod(alias, size) == 3 &&
          env->CallIntMethod(alias, getint, key, jint(5)) == -123 &&
          env->CallLongMethod(alias, getlong, nullptr) == jlong(0x12345678abcdefLL) &&
          env->CallBooleanMethod(alias, has, emptykey) &&
          !env->CallBooleanMethod(alias, getbool, emptykey, JNI_TRUE) &&
          env->CallBooleanMethod(alias, getbool, key, JNI_TRUE) &&
          !env->CallBooleanMethod(peer, has, key));
    if (alias) {
        env->CallVoidMethod(alias, putbool, key, JNI_TRUE);
        env->CallVoidMethod(alias, erase, nullptr);
        check("jni-bundle-overwrite-remove",
              env->CallIntMethod(alias, size) == 2 &&
              env->CallIntMethod(alias, getint, key, jint(-7)) == -7 &&
              env->CallBooleanMethod(alias, getbool, key, JNI_FALSE) &&
              !env->CallBooleanMethod(alias, has, nullptr));
        env->CallVoidMethod(alias, clear);
        check("jni-bundle-clear", env->CallBooleanMethod(alias, empty) &&
              env->CallIntMethod(alias, size) == 0);
        env->DeleteGlobalRef(alias);
    }
    env->PopLocalFrame(nullptr);
}

inline void CheckIntentExtras(JNIEnv* env, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(20) != JNI_OK) {
        check("jni-intent-frame", false);
        return;
    }
    auto cls = env->FindClass("android/content/Intent");
    auto bundle = env->FindClass("android/os/Bundle");
    auto mid = [&](const char* n, const char* s) {
        return cls ? env->GetMethodID(cls, n, s) : nullptr;
    };
    auto ctor = mid("<init>", "()V");
    auto a = ctor ? env->NewObject(cls, ctor) : nullptr;
    auto b = ctor ? env->NewObject(cls, ctor) : nullptr;
    auto k = env->NewStringUTF("level");
    auto bits = env->NewStringUTF("ticks");
    auto put = mid("putExtra", "(Ljava/lang/String;I)Landroid/content/Intent;");
    auto putlong = mid("putExtra", "(Ljava/lang/String;J)Landroid/content/Intent;");
    auto putbool = mid("putExtra", "(Ljava/lang/String;Z)Landroid/content/Intent;");
    auto get = mid("getIntExtra", "(Ljava/lang/String;I)I");
    auto getlong = mid("getLongExtra", "(Ljava/lang/String;J)J");
    auto getbool = mid("getBooleanExtra", "(Ljava/lang/String;Z)Z");
    auto has = mid("hasExtra", "(Ljava/lang/String;)Z");
    auto rm = mid("removeExtra", "(Ljava/lang/String;)V");
    auto extras = mid("getExtras", "()Landroid/os/Bundle;");
    auto bg = bundle ? env->GetMethodID(bundle, "getInt", "(Ljava/lang/String;I)I") : nullptr;
    auto bp = bundle ? env->GetMethodID(bundle, "putInt", "(Ljava/lang/String;I)V") : nullptr;
    if (!a || !b || !k || !bits || !put || !putlong || !putbool || !get || !getlong ||
        !getbool || !has || !rm || !extras || !bg || !bp) {
        check("jni-intent-setup", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    check("jni-intent-initial-absence",
          !env->CallObjectMethod(a, extras) && env->CallIntMethod(a, get, k, jint(-42)) == -42);
    auto alias = env->CallObjectMethod(a, put, k, jint(-6));
    check("jni-intent-put-fluent", alias && env->IsSameObject(alias, a));
    if (alias) env->DeleteLocalRef(alias);
    // Deleting the fluent return handle must not delete the original local.
    constexpr jlong wide = 0x00123456789abcdeLL;
    auto chain = env->CallObjectMethod(a, putlong, bits, wide);
    if (chain) env->DeleteLocalRef(chain);
    check("jni-intent-typed-extras",
          env->CallIntMethod(a, get, k, jint(0)) == -6 &&
          env->CallLongMethod(a, getlong, bits, jlong(1)) == wide &&
          env->CallBooleanMethod(a, has, k) &&
          env->CallBooleanMethod(a, getbool, k, JNI_TRUE) &&
          !env->CallBooleanMethod(b, has, k));
    auto snapshot = env->CallObjectMethod(a, extras);
    auto other = env->CallObjectMethod(a, extras);
    const bool valid = snapshot && other && env->IsInstanceOf(snapshot, bundle) &&
                       !env->IsSameObject(snapshot, other);
    check("jni-intent-fresh-snapshots", valid);
    if (valid) {
        env->CallVoidMethod(snapshot, bp, k, jint(77));
        auto overwritten = env->CallObjectMethod(a, putbool, k, JNI_FALSE);
        if (overwritten) env->DeleteLocalRef(overwritten);
        check("jni-intent-snapshot-isolation",
              env->CallIntMethod(snapshot, bg, k, jint(0)) == 77 &&
              env->CallIntMethod(other, bg, k, jint(0)) == -6 &&
              env->CallIntMethod(a, get, k, jint(9)) == 9 &&
              !env->CallBooleanMethod(a, getbool, k, JNI_TRUE));
    }
    env->CallVoidMethod(a, rm, k);
    env->CallVoidMethod(a, rm, bits);
    check("jni-intent-removal-and-lifetime",
          !env->CallBooleanMethod(a, has, k) && !env->CallObjectMethod(a, extras) &&
          valid && env->CallIntMethod(other, bg, k, jint(0)) == -6);
    env->PopLocalFrame(nullptr);
}
