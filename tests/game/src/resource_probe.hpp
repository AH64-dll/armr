// Read the original AAPT2-compiled resource table shipped in this APK.
#pragma once
#include <jni.h>
#include <cstring>

namespace armr_testgame {
inline void CheckResources(JNIEnv* env, jobject context, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(32) != JNI_OK) { check("jni-resource-frame", false); return; }
    const auto ctx = env->FindClass("android/content/Context");
    const auto res = env->FindClass("android/content/res/Resources");
    const auto method = [&](jclass cls, const char* name, const char* sig) {
        return cls && !env->ExceptionCheck() ? env->GetMethodID(cls, name, sig) : nullptr;
    };
    const auto get = method(ctx, "getResources", "()Landroid/content/res/Resources;");
    const auto ctxstring = method(ctx, "getString", "(I)Ljava/lang/String;");
    const auto getstring = method(res, "getString", "(I)Ljava/lang/String;");
    const auto gettext = method(res, "getText", "(I)Ljava/lang/CharSequence;");
    auto resources = get && context && !env->ExceptionCheck() ? env->CallObjectMethod(context, get) : nullptr;
    const auto matches = [&](jobject obj, const char* expected) {
        const auto value = static_cast<jstring>(obj);
        const char* chars = value && !env->ExceptionCheck() ? env->GetStringUTFChars(value, nullptr) : nullptr;
        const bool result = chars && std::strcmp(chars, expected) == 0;
        if (chars) env->ReleaseStringUTFChars(value, chars);
        return result && !env->ExceptionCheck();
    };
    const auto clear = [&]() { if (env->ExceptionCheck()) env->ExceptionClear(); };
    const auto threw = [&](jobject obj, const char* type) {
        const auto ex = env->ExceptionOccurred();
        clear();
        const auto cls = env->FindClass(type);
        const bool ok = !obj && ex && cls && env->IsInstanceOf(ex, cls);
        clear();
        return ok;
    };
    // Resource IDs from stable-ids.txt, not guessed translations. U+1F30A
    // is two Java UTF-16 units and six JNI modified UTF-8 bytes.
    constexpr const char* title = "Canal caf\xc3\xa9 \xed\xa0\xbc\xed\xbc\x8a";
    auto fromctx = ctxstring && context && !env->ExceptionCheck() ? env->CallObjectMethod(context, ctxstring, jint{0x7f010001}) : nullptr;
    jvalue a[1]{};
    a[0].i = 0x7f010000;
    auto alias = getstring && resources && !env->ExceptionCheck() ? env->CallObjectMethodA(resources, getstring, a) : nullptr;
    check("jni-resource-base-alias", resources && matches(fromctx, title) && matches(alias, title));
    clear();
    auto empty = getstring && resources ? env->CallObjectMethod(resources, getstring, jint{0x7f010002}) : nullptr;
    auto text = gettext && resources && !env->ExceptionCheck() ? env->CallObjectMethod(resources, gettext, jint{0x7f010001}) : nullptr;
    const auto sequence = env->FindClass("java/lang/CharSequence");
    check("jni-resource-empty-text", matches(empty, "") && matches(text, title) && sequence && env->IsInstanceOf(text, sequence));
    clear();
    auto styled = getstring && resources ? env->CallObjectMethod(resources, getstring, jint{0x7f010004}) : nullptr;
    const bool styled_ok = matches(styled, "A blue wake");
    clear();
    auto styled_text = gettext && resources ? env->CallObjectMethod(resources, gettext, jint{0x7f010004}) : nullptr;
    check("jni-resource-styled", styled_ok && threw(styled_text, "java/lang/UnsupportedOperationException"));
    clear();
    auto localized = getstring && resources ? env->CallObjectMethod(resources, getstring, jint{0x7f010003}) : nullptr;
    const bool localized_missing = threw(localized, "android/content/res/Resources$NotFoundException");
    auto system = getstring && resources ? env->CallObjectMethod(resources, getstring, jint{0x01040000}) : nullptr;
    const bool system_missing = threw(system, "android/content/res/Resources$NotFoundException");
    auto unknown = getstring && resources ? env->CallObjectMethod(resources, getstring, jint{0x7f01ffff}) : nullptr;
    check("jni-resource-missing", localized_missing && system_missing && threw(unknown, "android/content/res/Resources$NotFoundException"));
    clear();
    // Real typed scalars, including Java signed int narrowing, default
    // qualifier selection and false (not mistaken for absent).
    auto integer = method(res, "getInteger", "(I)I");
    auto boolean = method(res, "getBoolean", "(I)Z");
    a[0].i = 0x7f020002;
    const bool integers_ok = integer && resources && !env->ExceptionCheck() &&
        env->CallIntMethodA(resources, integer, a) == -37 &&
        env->CallIntMethod(resources, integer, jint{0x7f020003}) == 7 && !env->ExceptionCheck();
    check("jni-resource-integer-default", integers_ok);
    clear();
    a[0].i = 0x7f030001;
    check("jni-resource-boolean", boolean && resources && !env->ExceptionCheck() &&
        env->CallBooleanMethod(resources, boolean, jint{0x7f030000}) &&
        !env->CallBooleanMethodA(resources, boolean, a) && !env->ExceptionCheck());
    clear();
    if (integer && resources) env->CallIntMethod(resources, integer, jint{0x7f030000});
    const bool wrong_type = threw(nullptr, "android/content/res/Resources$NotFoundException");
    auto config = method(res, "getConfiguration", "()Landroid/content/res/Configuration;");
    auto actual = config && resources && !env->ExceptionCheck() ? env->CallObjectMethod(resources, config) : nullptr;
    check("jni-resource-config-boundary", wrong_type && threw(actual, "java/lang/UnsupportedOperationException"));
    clear();
    env->PopLocalFrame(nullptr);
}
}
