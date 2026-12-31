#pragma once

#include <jni.h>
#include <string>
#include <cstring>

// StringBuilder and StringBuffer return the same object, not the same
// disposable JNI reference. A local return alias must never consume an input.
inline bool CheckBuilderFluentClass(JNIEnv* env, const char* type) {
    if (env->PushLocalFrame(24) != JNI_OK) return false;
    const auto cls = env->FindClass(type);
    const auto object_class = env->FindClass("java/lang/Object");
    const auto unsupported = env->FindClass("java/lang/UnsupportedOperationException");
    const std::string ret = std::string("L") + type + ";";
    const auto mid = [&](const char* name, const char* args) {
        return cls ? env->GetMethodID(cls, name, (std::string(args) + ret).c_str()) : nullptr;
    };
    const auto ctor = cls ? env->GetMethodID(cls, "<init>", "()V") : nullptr;
    const auto object_ctor = object_class ? env->GetMethodID(object_class, "<init>", "()V") : nullptr;
    const auto as_string = cls ? env->GetMethodID(cls, "toString", "()Ljava/lang/String;") : nullptr;
    const auto integer = mid("append", "(I)");
    const auto text = mid("append", "(Ljava/lang/String;)");
    const auto chars = mid("append", "(C)");
    const auto sequence = mid("append", "(Ljava/lang/CharSequence;)");
    const auto object = mid("append", "(Ljava/lang/Object;)");
    const auto decimal = mid("append", "(D)");
    const auto original = ctor ? env->NewObject(cls, ctor) : nullptr;
    const auto unknown = object_ctor ? env->NewObject(object_class, object_ctor) : nullptr;
    const auto global = original ? env->NewGlobalRef(original) : nullptr;
    bool ok = cls && unsupported && original && unknown && global && as_string &&
              integer && text && chars && sequence && object && decimal && !env->ExceptionCheck();
    const auto chain = [&](jobject source, jobject result) {
        if (!result || result == source || env->ExceptionCheck() ||
            !env->IsSameObject(result,source) || env->GetObjectRefType(result) != JNILocalRefType)
            return false;
        env->DeleteLocalRef(result);
        return env->GetObjectRefType(source) != JNIInvalidRefType && !env->ExceptionCheck();
    };
    if (ok) {
        // Dirty A-form union padding must not become part of a Java jchar.
        jvalue padded{};std::memset(&padded,0xa5,sizeof(padded));padded.c=0x20ac;
        ok = chain(original, env->CallObjectMethod(original, integer, jint(-7))) &&
             chain(global, env->CallObjectMethod(global, text, static_cast<jstring>(nullptr))) &&
             chain(original, env->CallObjectMethodA(original, chars, &padded)) &&
             chain(original, env->functions->CallObjectMethod(env, original, chars, jint(0))) &&
             chain(global, env->CallObjectMethod(global, sequence, original));
    }
    const auto raises = [&](jobject result) {
        const bool pending = env->ExceptionCheck();
        const auto ex = env->ExceptionOccurred();
        env->ExceptionClear();
        const bool correct = !result && pending && ex && env->IsInstanceOf(ex,unsupported);
        if (ex) env->DeleteLocalRef(ex);
        return correct;
    };
    if (ok) {
        ok = raises(env->CallObjectMethod(original, object, unknown)) &&
             raises(env->CallObjectMethod(global, decimal, jdouble(1.25)));
    }
    if (ok) {
        auto value = static_cast<jstring>(env->CallObjectMethod(global, as_string));
        const jchar* p = value ? env->GetStringChars(value, nullptr) : nullptr;
        const jchar expected[] = {'-', '7', 'n', 'u', 'l', 'l', 0x20ac, 0,
                                  '-', '7', 'n', 'u', 'l', 'l', 0x20ac, 0};
        ok = p && env->GetStringLength(value) == 16;
        for (unsigned i=0; ok && i<16; ++i) ok = p[i] == expected[i];
        if (p) env->ReleaseStringChars(value,p);
    }
    if (env->ExceptionCheck()) { env->ExceptionClear(); ok=false; }
    if (global) env->DeleteGlobalRef(global);
    env->PopLocalFrame(nullptr);
    return ok;
}
inline void CheckBuilderFluent(JNIEnv* env, void (*check)(const char*, bool)) {
    check("jni-builder-owned-fluent", CheckBuilderFluentClass(env,"java/lang/StringBuilder"));
    check("jni-buffer-owned-fluent", CheckBuilderFluentClass(env,"java/lang/StringBuffer"));
}
