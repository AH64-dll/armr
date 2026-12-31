// Only the optional mixed native/Dex APK contains these actual declarations.
// The running guest is the original ARM64 native library, never the DEX class.
#pragma once
#include <jni.h>
#include <cstdio>
#include <cstdint>
// Real ELF guest implementations for the two declared native methods. Their
// addresses are observed through the existing registry, never invoked by DEX.
extern "C" __attribute__((visibility("default"), used, noinline)) jint JNICALL armr_owned_native_ping(JNIEnv*, jobject, jint value) {
    return value + 1;
}
extern "C" __attribute__((visibility("default"), used, noinline)) jlong JNICALL armr_owned_native_static_ping(JNIEnv*, jclass, jlong value) {
    return value + 2;
}
extern "C" __attribute__((visibility("default"), used, noinline)) jint JNICALL armr_owned_native_ping_replacement(JNIEnv*, jobject, jint value) {
    return value + 3;
}
namespace armr_testgame {
inline void CheckDexMetadata(JNIEnv* env, void (*check)(const char*, bool)) {
    FILE* dex = std::fopen("/app/classes.dex", "rb");
    if (!dex) return;
    std::fclose(dex);
    if (env->PushLocalFrame(32) != JNI_OK) { check("jni-dex-frame", false); return; }
    auto app = env->FindClass("dev/armr/testgame/Game");
    auto cls = env->FindClass("java/lang/Class");
    auto loader_cls = env->FindClass("java/lang/ClassLoader");
    auto get_loader = cls ? env->GetMethodID(cls, "getClassLoader", "()Ljava/lang/ClassLoader;") : nullptr;
    auto loader = app && get_loader ? env->CallObjectMethod(app, get_loader) : nullptr;
    auto load = loader_cls ? env->GetMethodID(loader_cls, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;") : nullptr;
    auto actual_name = env->NewStringUTF("dev.armr.testgame.OwnedActivity");
    auto actual = loader && load && actual_name && !env->ExceptionCheck() ? static_cast<jclass>(env->CallObjectMethod(loader, load, actual_name)) : nullptr;
    auto parent = actual && !env->ExceptionCheck() ? env->GetSuperclass(actual) : nullptr;
    auto expected = env->FindClass("android/app/Activity");
    check("jni-dex-class-declaration", actual && parent && expected && !env->ExceptionCheck() && env->IsSameObject(parent, expected));
    if (env->ExceptionCheck()) env->ExceptionClear();
    auto runnable = env->FindClass("java/lang/Runnable");
    auto context = env->FindClass("android/content/Context");
    check("jni-dex-interface-ancestry", actual && runnable && context && !env->ExceptionCheck() &&
          env->IsAssignableFrom(actual, runnable) && env->IsAssignableFrom(actual, context) && !env->ExceptionCheck());
    if (env->ExceptionCheck()) env->ExceptionClear();
    // Prior compatibility FindClass tokens do not establish declarations.
    auto absent_token = env->FindClass("dev/armr/testgame/NotDeclared");
    auto absent_name = env->NewStringUTF("dev.armr.testgame.NotDeclared");
    auto absent = loader && load && absent_name ? env->CallObjectMethod(loader, load, absent_name) : nullptr;
    auto ex = env->ExceptionOccurred();
    if (env->ExceptionCheck()) env->ExceptionClear();
    auto cnf = env->FindClass("java/lang/ClassNotFoundException");
    check("jni-dex-missing-class", absent_token && !absent && ex && cnf && env->IsInstanceOf(ex, cnf));
    if (env->ExceptionCheck()) env->ExceptionClear();
    JNINativeMethod instance{"nativePing", "(I)I", reinterpret_cast<void*>(armr_owned_native_ping)};
    JNINativeMethod statik{"nativeStaticPing", "(J)J", reinterpret_cast<void*>(armr_owned_native_static_ping)};
    const JNINativeMethod good[]{instance, statik};
    check("jni-dex-native-registration", actual && env->RegisterNatives(actual, good, 2) == JNI_OK && !env->ExceptionCheck());
    if (env->ExceptionCheck()) env->ExceptionClear();
    // The first record would replace a valid entry; the second is an actual
    // managed declaration, not native. The whole batch must be rejected.
    JNINativeMethod replacement{"nativePing", "(I)I", reinterpret_cast<void*>(armr_owned_native_ping_replacement)};
    JNINativeMethod managed{"run", "()V", reinterpret_cast<void*>(armr_owned_native_ping_replacement)};
    const JNINativeMethod wrong_batch[]{replacement, managed};
    JNINativeMethod wrong_signature{"nativePing", "(J)I", reinterpret_cast<void*>(armr_owned_native_ping_replacement)};
    check("jni-dex-native-atomic-reject", actual && env->RegisterNatives(actual, wrong_batch, 2) == JNI_ERR &&
          env->RegisterNatives(actual, &wrong_signature, 1) == JNI_ERR && !env->ExceptionCheck());
    if (env->ExceptionCheck()) env->ExceptionClear();
    // An aligned pointer to data is not a loaded ELF executable instruction.
    alignas(4) static volatile std::uint32_t data_target=0;
    JNINativeMethod wrong_code{"nativePing", "(I)I", const_cast<std::uint32_t*>(&data_target)};
    check("jni-dex-native-elf-provenance", actual && env->RegisterNatives(actual, &wrong_code, 1) == JNI_ERR && !env->ExceptionCheck());
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->PopLocalFrame(nullptr);
}
}
