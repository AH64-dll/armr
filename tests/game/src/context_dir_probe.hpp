// These expected paths belong to ARMR's synthetic dev.armr.testgame profile.
#pragma once
#include <jni.h>
#include <cstring>

namespace armr_testgame {
inline void CheckContextDirs(JNIEnv* env, jobject context, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(28) != JNI_OK) {
        check("jni-context-dir-frame", false);
        return;
    }
    auto cls = env->FindClass("android/content/Context");
    auto file = env->FindClass("java/io/File");
    auto path = file ? env->GetMethodID(file, "getPath", "()Ljava/lang/String;") : nullptr;
    const auto read = [&](const char* name, bool takes_type, const char* type, const char* expected) {
        if (!cls || !path || env->ExceptionCheck()) return false;
        auto method = env->GetMethodID(cls, name, takes_type ? "(Ljava/lang/String;)Ljava/io/File;"
                                                             : "()Ljava/io/File;");
        if (!method || env->ExceptionCheck()) return false;
        auto arg = type ? env->NewStringUTF(type) : nullptr;
        if (type && !arg) return false;
        auto value = takes_type ? env->CallObjectMethod(context, method, arg) :
                                  env->CallObjectMethod(context, method);
        if (env->ExceptionCheck()) return false;
        if (!expected) return !value;
        if (!value) return false;
        auto text = static_cast<jstring>(env->CallObjectMethod(value, path));
        if (!text || env->ExceptionCheck()) return false;
        auto bytes = env->GetStringUTFChars(text, nullptr);
        const bool matches = bytes && std::strcmp(bytes, expected) == 0;
        if (bytes) env->ReleaseStringUTFChars(text, bytes);
        return matches;
    };
    check("jni-context-internal-dirs",
          read("getFilesDir", false, nullptr, "/data/data/dev.armr.testgame/files") &&
          read("getCacheDir", false, nullptr, "/data/data/dev.armr.testgame/cache"));
    if (env->ExceptionCheck()) env->ExceptionClear();
    check("jni-context-external-dirs",
          read("getExternalCacheDir", false, nullptr, "/data/Android/data/dev.armr.testgame/cache") &&
          read("getExternalFilesDir", true, nullptr, "/data/Android/data/dev.armr.testgame/files") &&
          read("getExternalFilesDir", true, "Pictures", "/data/Android/data/dev.armr.testgame/files/Pictures"));
    if (env->ExceptionCheck()) env->ExceptionClear();
    check("jni-context-rejects-parent-dir", read("getExternalFilesDir", true, "../other", nullptr));
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->PopLocalFrame(nullptr);
}
}  // namespace armr_testgame
