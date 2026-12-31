// Self-authored guest JNI checks using path strings and the test game's own mount.
#pragma once
#include <cstring>
#include <jni.h>
#include <sys/stat.h>

namespace armr_testgame {
inline void CheckFileConstructors(JNIEnv* env, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(32) != JNI_OK) {
        check("jni-file-constructors-frame", false);
        return;
    }
    const auto cls = env->FindClass("java/io/File");
    const auto npe = env->FindClass("java/lang/NullPointerException");
    const auto single = cls ? env->GetMethodID(cls, "<init>", "(Ljava/lang/String;)V") : nullptr;
    const auto pair = cls ? env->GetMethodID(cls, "<init>", "(Ljava/lang/String;Ljava/lang/String;)V") : nullptr;
    const auto nested = cls ? env->GetMethodID(cls, "<init>", "(Ljava/io/File;Ljava/lang/String;)V") : nullptr;
    const auto path = cls ? env->GetMethodID(cls, "getPath", "()Ljava/lang/String;") : nullptr;
    const auto parent = env->NewStringUTF("/data//fixture/");
    const auto child = env->NewStringUTF("//asset/./x/");
    const auto empty = env->NewStringUTF("");
    if (!(single && pair && nested && path && npe && parent && child && empty) ||
        env->ExceptionCheck()) {
        env->ExceptionClear();
        check("jni-file-constructors-setup", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    const auto is_path = [&](jobject file, const char* expected) {
        if (!file || env->ExceptionCheck()) return false;
        const auto str = static_cast<jstring>(env->CallObjectMethod(file, path));
        if (!str || env->ExceptionCheck()) return false;
        const auto bytes = env->GetStringUTFChars(str, nullptr);
        const bool same = bytes && std::strcmp(bytes, expected) == 0;
        if (bytes) env->ReleaseStringUTFChars(str, bytes);
        return same;
    };
    // V, A and direct table calls share the same implementation; exercise
    // repeated public A/direct dispatch without allocating result objects.
    auto string_class = env->FindClass("java/lang/String");
    auto len = string_class ? env->GetMethodID(string_class, "length", "()I") : nullptr;
    bool stable = len != nullptr;
    // The C++ JNI wrapper forwards variadics to V. Use the raw function
    // table to exercise the distinct direct C ABI entry point.
    for (int i = 0; stable && i < 32; ++i) {
        stable = env->functions->CallIntMethod(env, parent, len) == 15 &&
                 env->CallIntMethodA(parent, len, nullptr) == 15 &&
                 !env->ExceptionCheck();
    }
    check("jni-adapter-repeated-scalars", stable);
    if (env->ExceptionCheck()) env->ExceptionClear();

    const auto base = env->NewObject(cls, single, parent);
    check("jni-file-constructor-string", is_path(base, "/data/fixture"));
    if (env->ExceptionCheck()) env->ExceptionClear();

    // Test an explicit jvalue[] entry, then a varargs entry.
    jvalue args[2]{};
    args[0].l = base;
    args[1].l = child;
    const auto joined = base ? env->NewObjectA(cls, nested, args) : nullptr;
    check("jni-file-constructor-file-parent", is_path(joined, "/data/fixture/asset/./x"));
    if (env->ExceptionCheck()) env->ExceptionClear();
    const auto relative = env->NewStringUTF("asset//x/");
    const auto orphan = env->NewObject(cls, pair, static_cast<jstring>(nullptr), relative);
    check("jni-file-constructor-null-parent", is_path(orphan, "asset/x"));
    if (env->ExceptionCheck()) env->ExceptionClear();
    const auto rooted = env->NewObject(cls, pair, empty, relative);
    check("jni-file-constructor-empty-parent", is_path(rooted, "/asset/x"));
    if (env->ExceptionCheck()) env->ExceptionClear();
    // Clear before calling IsInstanceOf: only a restricted set of JNI calls is
    // legal while an exception is pending.
    const auto bad = env->NewObject(cls, single, static_cast<jstring>(nullptr));
    const bool pending = env->ExceptionCheck();
    const auto thrown = env->ExceptionOccurred();
    env->ExceptionClear();
    check("jni-file-constructor-null-exception",
          !bad && pending && thrown && !env->ExceptionCheck() && env->IsInstanceOf(thrown, npe));
    env->PopLocalFrame(nullptr);
}
// This fixture is for the ARMR test game's mounted asset, not the JVM oracle.
inline void CheckMountedFiles(JNIEnv* env, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(20) != JNI_OK) {
        check("jni-mounted-files-frame", false);
        return;
    }
    const auto cls = env->FindClass("java/io/File");
    const auto ctor = cls ? env->GetMethodID(cls, "<init>", "(Ljava/lang/String;)V") : nullptr;
    const auto exists = cls ? env->GetMethodID(cls, "exists", "()Z") : nullptr;
    const auto file = cls ? env->GetMethodID(cls, "isFile", "()Z") : nullptr;
    const auto directory = cls ? env->GetMethodID(cls, "isDirectory", "()Z") : nullptr;
    const auto length = cls ? env->GetMethodID(cls, "length", "()J") : nullptr;
    if (!(ctor && exists && file && directory && length) || env->ExceptionCheck()) {
        env->ExceptionClear();
        check("jni-mounted-files-setup", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    const auto probe = [&](const char* path, bool want_exists, bool want_file,
                           bool want_directory, jlong size) {
        auto name = env->NewStringUTF(path);
        auto object = name ? env->NewObject(cls, ctor, name) : nullptr;
        if (!object || env->ExceptionCheck()) return false;
        return bool(env->CallBooleanMethod(object, exists)) == want_exists &&
               bool(env->CallBooleanMethod(object, file)) == want_file &&
               bool(env->CallBooleanMethod(object, directory)) == want_directory &&
               env->CallLongMethod(object, length) == size && !env->ExceptionCheck();
    };
    constexpr auto asset = "/app/assets/hello.txt";
    struct stat info {};
    check("jni-mounted-file", ::stat(asset, &info) == 0 && info.st_size > 0 &&
          probe(asset, true, true, false, info.st_size));
    if (env->ExceptionCheck()) env->ExceptionClear();
    check("jni-mounted-directory", probe("/app/assets", true, false, true, 0));
    if (env->ExceptionCheck()) env->ExceptionClear();
    check("jni-mounted-missing", probe("/app/assets/missing", false, false, false, 0));
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->PopLocalFrame(nullptr);
}
}  // namespace armr_testgame
