#pragma once
#include <jni.h>
#include <cstring>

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
    // A jvalue is a union: bytes beyond its jboolean member are not
    // part of that member. A and C-varargs must agree even here.
    jvalue padded[2]{};
    padded[0].l = key;
    std::memset(&padded[1], 0xff, sizeof(padded[1]));
    padded[1].z = JNI_FALSE;
    const bool false_default = env->CallBooleanMethodA(b, getbool, padded) == JNI_FALSE;
    const bool false_ok = !env->ExceptionCheck() && false_default;
    padded[1].z = JNI_TRUE;
    check("jni-boolean-a-typed-default", false_ok &&
          env->CallBooleanMethodA(b, getbool, padded) == JNI_TRUE &&
          !env->ExceptionCheck() &&
          env->CallBooleanMethod(b, getbool, key, JNI_FALSE) == JNI_FALSE &&
          !env->ExceptionCheck());
    // Same live Bundle default through native direct, V, and real A forms.
    std::memset(&padded[1], 0xa5, sizeof(padded[1]));
    padded[1].i = -197;
    check("jni-integer-a-and-direct-default",
          env->CallIntMethodA(b, getint, padded) == -197 &&
          env->functions->CallIntMethod(env, b, getint, key, jint(-197)) == -197 &&
          env->CallIntMethod(b, getint, key, jint(-197)) == -197 &&
          !env->ExceptionCheck());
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

// Exercise public AArch64 JNI copy/merge overloads, including present-but-empty
// vs missing extras. Source and destination JNI references have independent lifetimes.
inline void CheckExtrasTransfer(JNIEnv* e, void (*check)(const char*, bool)) {
    if (e->PushLocalFrame(48) != JNI_OK) { check("jni-transfer-frame", false); return; }
    const auto bc = e->FindClass("android/os/Bundle");
    const auto ic = e->FindClass("android/content/Intent");
    const auto base = e->FindClass("android/os/BaseBundle");
    const auto pc = e->FindClass("android/os/PersistableBundle");
    const auto npe = e->FindClass("java/lang/NullPointerException");
    const auto uns = e->FindClass("java/lang/UnsupportedOperationException");
    const auto mid = [&](jclass c, const char* n, const char* s) { return c ? e->GetMethodID(c, n, s) : nullptr; };
    const auto ctor = [&](jclass c) { auto m = mid(c, "<init>", "()V"); return m ? e->NewObject(c,m) : nullptr; };
    const auto bs = ctor(bc), other = ctor(bc), pb = ctor(pc), a = ctor(ic), b = ctor(ic);
    const auto bi = mid(base, "putInt", "(Ljava/lang/String;I)V");
    const auto gi = mid(base, "getInt", "(Ljava/lang/String;I)I");
    const auto empty = mid(base, "isEmpty", "()Z");
    const auto key = e->NewStringUTF("score"), extra = e->NewStringUTF("extra");
    const auto putb = mid(bc,"putAll","(Landroid/os/Bundle;)V");
    const auto putp = mid(base,"putAll","(Landroid/os/PersistableBundle;)V");
    const auto set = mid(ic, "putExtras","(Landroid/os/Bundle;)Landroid/content/Intent;");
    const auto merge = mid(ic, "putExtras","(Landroid/content/Intent;)Landroid/content/Intent;");
    const auto rep = mid(ic, "replaceExtras","(Landroid/os/Bundle;)Landroid/content/Intent;");
    const auto copy = mid(ic, "replaceExtras","(Landroid/content/Intent;)Landroid/content/Intent;");
    const auto get = mid(ic, "getExtras","()Landroid/os/Bundle;");
    const auto value = mid(ic, "getIntExtra","(Ljava/lang/String;I)I");
    const auto unsupported = mid(bc, "putParcelable","(Ljava/lang/String;Landroid/os/Parcelable;)V");
    if (!(bs && other && pb && a && b && npe && uns && bi && gi && empty && key && extra &&
            putb && putp && set && merge && rep && copy && get && value && unsupported) || e->ExceptionCheck()) {
        e->ExceptionClear(); check("jni-transfer-setup", false); e->PopLocalFrame(nullptr); return;
    }
    const auto chain = [&](jobject object, jmethodID m, jobject arg) {
        auto alias=e->CallObjectMethod(object,m,arg);
        const bool valid=alias && e->IsSameObject(alias,object);
        if (alias) e->DeleteLocalRef(alias);
        return valid;
    };
    const auto raised = [&](jclass expected) {
        auto thrown=e->ExceptionOccurred();
        const bool pending=e->ExceptionCheck();
        e->ExceptionClear();
        const bool matches=pending && thrown && e->IsInstanceOf(thrown,expected);
        if (thrown) e->DeleteLocalRef(thrown);
        return matches && !e->ExceptionCheck();
    };
    bool ok=chain(a,set,bs);
    auto snap=e->CallObjectMethod(a,get);
    check("jni-transfer-empty-vs-absent", ok && snap && e->CallBooleanMethod(snap,empty) &&
          !e->CallObjectMethod(b,get) && chain(a,rep,nullptr) && !e->CallObjectMethod(a,get));
    e->CallVoidMethod(pb,bi,key,jint(11));
    e->CallVoidMethod(bs,bi,extra,jint(9));
    e->CallVoidMethod(bs,putp,pb);
    e->CallVoidMethod(other,putb,bs);
    e->CallVoidMethod(other,putb,other);
    e->CallVoidMethod(bs,bi,key,jint(77));
    check("jni-transfer-bundle-and-persistable", !e->ExceptionCheck() &&
          e->CallIntMethod(other,gi,key,jint(0))==11 && e->CallIntMethod(other,gi,extra,jint(0))==9);
    ok=chain(a,set,bs) && chain(b,merge,a) && chain(a,copy,a);
    e->CallVoidMethod(bs,bi,key,jint(99));
    auto snapshot=e->CallObjectMethod(b,get);
    ok=ok && chain(a,rep,other) && chain(b,copy,a);
    check("jni-transfer-intent-owned-replace", ok && snapshot && e->CallIntMethod(snapshot,gi,key,jint(0))==77 &&
          e->CallIntMethod(b,value,key,jint(0))==11 && e->CallIntMethod(a,value,extra,jint(0))==9);
    const auto ignored=e->CallObjectMethod(a,merge,static_cast<jobject>(nullptr));
    check("jni-transfer-null-intent-preserves-state", !ignored && raised(npe) && e->CallIntMethod(a,value,key,jint(0))==11);
    e->CallVoidMethod(bs,unsupported,key,static_cast<jobject>(nullptr));
    check("jni-transfer-unsupported-value-honest", raised(uns) && e->CallIntMethod(bs,gi,key,jint(0))==99);
    e->PopLocalFrame(nullptr);
}
inline void CheckIntentExtras(JNIEnv* env, void (*check)(const char*, bool)) {
    CheckExtrasTransfer(env, check);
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
