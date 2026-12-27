// Self-authored, OS-independent guest JNI paths. No host filesystem access.
#pragma once
#include <cstring>
#include <jni.h>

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
}  // namespace armr_testgame
