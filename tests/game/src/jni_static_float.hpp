#pragma once
#include <jni.h>
#include <cstdarg>
#include <cstdint>
#include <cstring>

namespace armr_testgame {
inline jfloat StaticFloatV(JNIEnv* env, jclass type, jmethodID method, ...) {
    va_list args;
    va_start(args, method);
    const auto result = env->CallStaticFloatMethodV(type, method, args);
    va_end(args);
    return result;
}
inline jdouble StaticDoubleV(JNIEnv* env, jclass type, jmethodID method, ...) {
    va_list args;
    va_start(args, method);
    const auto result = env->CallStaticDoubleMethodV(type, method, args);
    va_end(args);
    return result;
}
inline bool UseStaticFloat(JNIEnv* env) {
    if (env->PushLocalFrame(8) != JNI_OK) return false;
    const bool ok = [&]() {
        auto f = env->FindClass("java/lang/Float");
        auto d = env->FindClass("java/lang/Double");
        auto math = env->FindClass("java/lang/Math");
        if (!f || !d || !math || env->ExceptionCheck()) return false;
        const auto toFloat = env->GetStaticMethodID(f, "intBitsToFloat", "(I)F");
        const auto toDouble = env->GetStaticMethodID(d, "longBitsToDouble", "(J)D");
        const auto min = env->GetStaticMethodID(math, "min", "(FF)F");
        const auto max = env->GetStaticMethodID(math, "max", "(DD)D");
        if (!toFloat || !toDouble || !min || !max || env->ExceptionCheck()) return false;
        const auto floatBits = [](jfloat value) {
            std::uint32_t bits = 0;
            std::memcpy(&bits, &value, sizeof(bits));
            return bits;
        };
        const auto doubleBits = [](jdouble value) {
            std::uint64_t bits = 0;
            std::memcpy(&bits, &value, sizeof(bits));
            return bits;
        };
        const auto first = env->CallStaticFloatMethod(f, toFloat, static_cast<jint>(0x80000000u));
        if (env->ExceptionCheck() || floatBits(first) != 0x80000000u) return false;
        jvalue args[2]{};
        args[0].j = static_cast<jlong>(0x7ff8123456789abcULL);
        const auto second = env->CallStaticDoubleMethodA(d, toDouble, args);
        if (env->ExceptionCheck() || doubleBits(second) != 0x7ff8123456789abcULL) return false;
        const auto tiny = StaticFloatV(env, math, min, 0.0f, -0.0f);
        if (env->ExceptionCheck() || floatBits(tiny) != 0x80000000u) return false;
        args[0].f = -2.0f;
        args[1].f = -3.0f;
        const auto minimum = env->CallStaticFloatMethodA(math, min, args);
        if (env->ExceptionCheck() || minimum != -3.0f) return false;
        const auto zero = StaticDoubleV(env, math, max, -0.0, 0.0);
        if (env->ExceptionCheck() || doubleBits(zero) != 0) return false;
        const auto last = env->CallStaticDoubleMethod(math, max, 1.0, 2.0);
        return !env->ExceptionCheck() && last == 2.0;
    }();
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->PopLocalFrame(nullptr);
    return ok;
}
}
