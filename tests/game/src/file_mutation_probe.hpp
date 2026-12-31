// Owned guest uses actual Java File operations on one disposable subtree in
// Context's private save directory. Android libc writes/reads the same bytes.
#pragma once
#include <jni.h>
#include <cstdio>
#include <cstring>
#include <string>

namespace armr_testgame {
inline void CheckFileMutations(JNIEnv* env, const std::string& no_backup, void (*check)(const char*, bool)) {
    if (no_backup.empty() || env->PushLocalFrame(40) != JNI_OK) {
        check("jni-file-mutation-frame", false);
        return;
    }
    auto file = env->FindClass("java/io/File");
    auto ctor = env->GetMethodID(file, "<init>", "(Ljava/lang/String;)V");
    auto mkdir = env->GetMethodID(file, "mkdir", "()Z");
    auto mkdirs = env->GetMethodID(file, "mkdirs", "()Z");
    auto create = env->GetMethodID(file, "createNewFile", "()Z");
    auto rename = env->GetMethodID(file, "renameTo", "(Ljava/io/File;)Z");
    auto remove = env->GetMethodID(file, "delete", "()Z");
    auto exists = env->GetMethodID(file, "exists", "()Z");
    auto directory = env->GetMethodID(file, "isDirectory", "()Z");
    const auto object = [&](const std::string& path) {
        return env->NewObject(file, ctor, env->NewStringUTF(path.c_str()));
    };
    const auto root_path = no_backup + "/armr-owned-java-ops";
    const auto middle_path = root_path + "/middle";
    const auto nested_path = middle_path + "/nested";
    const auto source_path = nested_path + "/source.bin";
    // NewStringUTF receives JNI's surrogate-pair modified UTF-8; libc uses
    // the equivalent scalar UTF-8 path for the real file read.
    const auto target_path = nested_path + "/renamed_\xf0\x9f\x8e\xae.bin";
    const auto target_java_path = nested_path + "/renamed_\xed\xa0\xbc\xed\xbe\xae.bin";
    auto root = object(root_path);
    auto middle = object(middle_path);
    auto nested = object(nested_path);
    auto source = object(source_path);
    auto target = object(target_java_path);
    if (!root || !middle || !nested || !source || !target || env->ExceptionCheck()) {
        if (env->ExceptionCheck()) env->ExceptionClear();
        check("jni-file-mutation-frame", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    // Native direct, C++ V convenience wrapper, and explicit A-form calls
    // all use the new Rust Boolean contract.
    const bool root_created = env->functions->CallBooleanMethod(env, root, mkdir);
    const bool root_repeat = env->CallBooleanMethod(root, mkdir);
    const bool nested_created = env->CallBooleanMethod(nested, mkdirs);
    const bool nested_repeat = env->CallBooleanMethod(nested, mkdirs);
    check("jni-file-mutation-mkdir", root_created && !root_repeat && nested_created &&
        !nested_repeat && env->CallBooleanMethod(middle, directory) &&
        env->CallBooleanMethod(nested, directory));

    const bool created = env->CallBooleanMethodA(source, create, nullptr);
    const bool already_exists = env->CallBooleanMethod(source, create);
    const bool target_created = env->CallBooleanMethod(target, create);
    check("jni-file-mutation-create", created && !already_exists && target_created &&
        env->CallBooleanMethod(source, exists));
    constexpr char marker[] = "ARMR-FILE";
    bool written = false;
    if (created && target_created) {
        if (auto* output = std::fopen(source_path.c_str(), "wb")) {
            const auto count = std::fwrite(marker, 1, sizeof(marker), output);
            written = std::fclose(output) == 0 && count == sizeof(marker);
        }
    }
    // A null rename target must be a Java exception and leave the file alone.
    jvalue null_target[1]{};
    const bool invalid_rename = env->CallBooleanMethodA(source, rename, null_target);
    auto null_error = env->ExceptionOccurred();
    if (null_error) env->ExceptionClear();
    auto npe = env->FindClass("java/lang/NullPointerException");
    const bool null_rejected = !invalid_rename && null_error && env->IsInstanceOf(null_error, npe) &&
        env->CallBooleanMethod(source, exists);
    jvalue target_arg[1]{};
    target_arg[0].l = target;
    const bool renamed = written && env->CallBooleanMethodA(source, rename, target_arg);
    char stored[sizeof(marker)]{};
    bool read = false;
    if (renamed) {
        if (auto* input = std::fopen(target_path.c_str(), "rb")) {
            const auto count = std::fread(stored, 1, sizeof(stored), input);
            read = std::fclose(input) == 0 && count == sizeof(stored) &&
                std::memcmp(stored, marker, sizeof(marker)) == 0;
        }
    }
    check("jni-file-mutation-rename", null_rejected && renamed && read &&
        !env->CallBooleanMethod(source, exists) && env->CallBooleanMethod(target, exists));

    // Root of the mounted package, reserved preferences, and read-only APK
    // are not writable through File methods. No real user files are involved.
    auto protected_root = object(no_backup);
    auto protected_pref = object("/data/data/dev.armr.testgame/shared_prefs/armr-owned-forbidden");
    auto escaped = object(no_backup + "/../armr-owned-forbidden");
    auto payload = object("/app/AndroidManifest.xml");
    auto other = object("/data/data/dev.armr.other/forbidden");
    const bool roots_refused = !env->CallBooleanMethod(protected_root, remove) &&
        !env->CallBooleanMethod(payload, remove) && env->CallBooleanMethod(payload, exists) &&
        !env->CallBooleanMethod(other, mkdir);
    auto io = env->FindClass("java/io/IOException");
    const auto failed_create = [&](jobject f) {
        const bool result = env->CallBooleanMethod(f, create);
        auto exception = env->ExceptionOccurred();
        if (exception) env->ExceptionClear();
        return !result && exception && env->IsInstanceOf(exception, io);
    };
    check("jni-file-mutation-protected", roots_refused && failed_create(protected_pref) &&
        failed_create(escaped));

    const bool nonempty_refused = !env->CallBooleanMethod(root, remove);
    const bool deleted = env->CallBooleanMethod(target, remove);
    const bool deleted_repeat = env->CallBooleanMethod(target, remove);
    const bool nested_deleted = env->CallBooleanMethod(nested, remove);
    const bool middle_deleted = env->CallBooleanMethod(middle, remove);
    const bool root_deleted = env->CallBooleanMethod(root, remove);
    check("jni-file-mutation-delete", nonempty_refused && deleted && !deleted_repeat &&
        nested_deleted && middle_deleted && root_deleted && !env->CallBooleanMethod(root, exists));
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->PopLocalFrame(nullptr);
}
}  // namespace armr_testgame
