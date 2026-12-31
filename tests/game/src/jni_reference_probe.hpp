#pragma once
#include <jni.h>
#include <thread>
// Owned guest calls JNI through the actual NDK vtable, including slot 232.
namespace armr_testgame {
inline void CheckReferenceKinds(JNIEnv* env, void (*check)(const char*, bool)) {
    const auto local = env->FindClass("java/lang/Object");
    const auto global = local ? env->NewGlobalRef(local) : nullptr;
    const auto weak = global ? env->NewWeakGlobalRef(global) : nullptr;
    const auto alias = weak ? env->NewLocalRef(weak) : nullptr;
    bool ok = local && global && weak && alias &&
        env->GetObjectRefType(nullptr) == JNIInvalidRefType &&
        env->GetObjectRefType(local) == JNILocalRefType &&
        env->GetObjectRefType(global) == JNIGlobalRefType &&
        env->GetObjectRefType(weak) == JNIWeakGlobalRefType &&
        env->GetObjectRefType(alias) == JNILocalRefType;
    JavaVM* vm = nullptr;
    bool worker_ok = false;
    if (ok && env->GetJavaVM(&vm) == JNI_OK && vm) {
        // No local reference is handed to another thread. GetEnv may already
        // succeed if the embedding runtime attaches new guest threads itself.
        std::thread worker([&] {
            JNIEnv* worker_env = nullptr;
            const auto status = vm->GetEnv(reinterpret_cast<void**>(&worker_env), JNI_VERSION_1_6);
            const bool own_attach = status == JNI_EDETACHED;
            if (own_attach && vm->AttachCurrentThread(&worker_env, nullptr) != JNI_OK) return;
            if ((!own_attach && status != JNI_OK) || !worker_env) return;
            const auto promoted = worker_env->NewLocalRef(weak);
            worker_ok = promoted && worker_env->GetObjectRefType(weak) == JNIWeakGlobalRefType &&
                worker_env->GetObjectRefType(promoted) == JNILocalRefType &&
                worker_env->IsSameObject(promoted, global);
            if (promoted) worker_env->DeleteLocalRef(promoted);
            if (own_attach && vm->DetachCurrentThread() != JNI_OK) worker_ok = false;
        });
        worker.join();
    }
    check("jni-worker-reference-promotion", worker_ok);
    if (weak) env->DeleteWeakGlobalRef(weak);
    if (local) env->DeleteLocalRef(local);
    ok = ok && env->IsSameObject(global, alias);
    if (global) env->DeleteGlobalRef(global);
    if (alias) env->DeleteLocalRef(alias);
    check("jni-reference-kinds-and-promotion", ok && !env->ExceptionCheck());
}
}  // namespace armr_testgame
