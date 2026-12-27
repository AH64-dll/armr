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
