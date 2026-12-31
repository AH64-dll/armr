// These expected paths belong to ARMR's synthetic dev.armr.testgame profile.
#pragma once
#include <jni.h>
#include <cstring>
#include <cstdio>
#include <string>
#include <android/log.h>
#include "package_metadata_probe.hpp"
#include "file_mutation_probe.hpp"

namespace armr_testgame {
inline void CheckContextDirs(JNIEnv* env, jobject context, void (*check)(const char*, bool)) {
    CheckPackageMetadata(env, context, check);
    if (env->PushLocalFrame(64) != JNI_OK) {
        check("jni-context-dir-frame", false);
        return;
    }
    auto cls = env->FindClass("android/content/Context");
    auto file = env->FindClass("java/io/File");
    auto path = file ? env->GetMethodID(file, "getPath", "()Ljava/lang/String;") : nullptr;
    auto is_directory = file ? env->GetMethodID(file, "isDirectory", "()Z") : nullptr;
    auto parent = file ? env->GetMethodID(file, "getParentFile", "()Ljava/io/File;") : nullptr;
    const auto verify = [&](jobject value, const char* expected, std::string* resolved,
                            bool database) {
        if (env->ExceptionCheck()) return false;
        if (!expected) return !value;
        if (!value || !is_directory) return false;
        auto text = static_cast<jstring>(env->CallObjectMethod(value, path));
        if (!text || env->ExceptionCheck()) return false;
        auto bytes = env->GetStringUTFChars(text, nullptr);
        const bool matches = bytes && std::strcmp(bytes, expected) == 0;
        if (matches && resolved) *resolved = bytes;
        if (bytes) env->ReleaseStringUTFChars(text, bytes);
        const auto directory = database ? env->CallObjectMethod(value, parent) : value;
        return matches && directory && env->CallBooleanMethod(directory, is_directory) && !env->ExceptionCheck();
    };
    const auto read = [&](const char* name, bool takes_type, const char* type, const char* expected,
                          std::string* resolved = nullptr, bool database = false) {
        if (!cls || !path || env->ExceptionCheck()) return false;
        auto method = env->GetMethodID(cls, name, takes_type ? "(Ljava/lang/String;)Ljava/io/File;"
                                                             : "()Ljava/io/File;");
        if (!method || env->ExceptionCheck()) return false;
        auto arg = type ? env->NewStringUTF(type) : nullptr;
        if (type && !arg) return false;
        auto value = takes_type ? env->CallObjectMethod(context, method, arg) :
                                  env->CallObjectMethod(context, method);
        return verify(value, expected, resolved, database);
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
    std::string no_backup;
    check("jni-context-private-storage",
          read("getDataDir", false, nullptr, "/data/data/dev.armr.testgame") &&
          read("getNoBackupFilesDir", false, nullptr, "/data/data/dev.armr.testgame/no_backup", &no_backup) &&
          read("getCodeCacheDir", false, nullptr, "/data/data/dev.armr.testgame/code_cache") &&
          read("getDatabasePath", true, "owned.probe", "/data/data/dev.armr.testgame/databases/owned.probe", nullptr, true));
    if (env->ExceptionCheck()) env->ExceptionClear();
    auto get_dir = env->GetMethodID(cls, "getDir", "(Ljava/lang/String;I)Ljava/io/File;");
    auto custom = env->CallObjectMethod(context, get_dir, env->NewStringUTF("game-custom"), 0);
    check("jni-context-custom-dir", verify(custom, "/data/data/dev.armr.testgame/app_game-custom", nullptr, false));
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->CallObjectMethod(context, get_dir, env->NewStringUTF("../other"), 0);
    auto bad = env->ExceptionOccurred();
    if (bad) env->ExceptionClear();
    auto illegal = env->FindClass("java/lang/IllegalArgumentException");
    check("jni-context-custom-dir-no-traversal", bad && env->IsInstanceOf(bad, illegal));
    // Actually open the File path returned from Java through Android libc.
    // A second run in the same imported game library must observe the first
    // run's value without copying any host or account files.
    constexpr unsigned marker = 0x41524d52;
    unsigned previous = 0, stored = 0;
    bool valid = !no_backup.empty();
    if (valid) {
        const auto filename = no_backup + "/armr-owned-marker";
        if (auto* existing = std::fopen(filename.c_str(),"rb")) {
            valid = std::fread(&previous,sizeof(previous),1,existing) == 1 && previous == marker;
            std::fclose(existing);
        }
        if (auto* output = std::fopen(filename.c_str(),"wb")) {
            const auto written = std::fwrite(&marker,sizeof(marker),1,output);
            const auto closed = std::fclose(output);
            valid = valid && written == 1 && closed == 0;
        } else valid = false;
        if (auto* input = std::fopen(filename.c_str(),"rb")) {
            valid = valid && std::fread(&stored,sizeof(stored),1,input) == 1;
            std::fclose(input);
        } else valid = false;
    }
    __android_log_print(ANDROID_LOG_INFO,"armrtest","CONTEXT-DATA previous=%08x stored=%08x",previous,stored);
    check("jni-context-private-storage-file", valid && stored == marker);
    if (env->ExceptionCheck()) env->ExceptionClear();
    CheckFileMutations(env, no_backup, check);
    check("jni-context-rejects-parent-dir", read("getExternalFilesDir", true, "../other", nullptr));
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->PopLocalFrame(nullptr);
}
}  // namespace armr_testgame
