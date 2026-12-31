#pragma once
#include <jni.h>
#include <atomic>
#include <thread>
#include <time.h>

namespace armr_testgame {
inline bool MonitorException(JNIEnv* env, const char* name) {
    jthrowable error = env->ExceptionOccurred();
    env->ExceptionClear();
    jclass expected = env->FindClass(name);
    const bool ok = error && expected && env->IsInstanceOf(error, expected);
    if (error) env->DeleteLocalRef(error);
    if (expected) env->DeleteLocalRef(expected);
    return ok && !env->ExceptionCheck();
}
inline void MonitorPause() {
    const timespec delay{0, 5'000'000};
    nanosleep(&delay, nullptr);
}
inline void UseMonitors(JNIEnv* env, void (*check)(const char*, bool)) {
    const bool null_enter = env->MonitorEnter(nullptr) == JNI_ERR &&
        MonitorException(env, "java/lang/NullPointerException");
    const bool null_exit = env->MonitorExit(nullptr) == JNI_ERR &&
        MonitorException(env, "java/lang/NullPointerException");
    check("jni-monitor-null", null_enter && null_exit);

    jobject value = env->NewStringUTF("shared monitor");
    jobject global = value ? env->NewGlobalRef(value) : nullptr;
    jobject independent = env->NewStringUTF("independent monitor");
    JavaVM* vm = nullptr;
    const bool setup = value && global && independent &&
        env->GetJavaVM(&vm) == JNI_OK && vm;
    if (!setup) {
        check("jni-monitor-alias-contention", false);
        return;
    }
    // Different handles for the same object must contend on one identity.
    const bool first = env->MonitorEnter(value) == JNI_OK;
    const bool second = first && env->MonitorEnter(global) == JNI_OK;
    std::atomic<int> stage{0};
    bool wrong_owner = false, handoff = false, detached = false;
    std::thread worker([&] {
        JNIEnv* work = nullptr;
        if (vm->AttachCurrentThread(&work, nullptr) != JNI_OK || !work) {
            stage.store(-1);
            return;
        }
        // Global alias is valid in another actual guest thread, owner local isn't.
        wrong_owner = work->MonitorExit(global) == JNI_ERR &&
            MonitorException(work, "java/lang/IllegalMonitorStateException");
        stage.store(1);
        handoff = work->MonitorEnter(global) == JNI_OK;
        stage.store(2);
        if (handoff) {
            handoff = work->MonitorEnter(global) == JNI_OK;
            // Deliberately leave two native-entered levels held. JNI detach
            // releases those monitors; it must not wait on its own ownership.
            const bool did_detach = vm->DetachCurrentThread() == JNI_OK;
            void* missing = nullptr;
            detached = did_detach && vm->GetEnv(&missing, JNI_VERSION_1_6) == JNI_EDETACHED;
            // ARMR attaches guest workers at the native worker boundary.
            // Restore the worker attachment for its ordinary return cleanup.
            detached = vm->AttachCurrentThread(&work, nullptr) == JNI_OK && detached;
        }
        stage.store(3);
    });
    for (int i = 0; i < 200 && stage.load() == 0; ++i) MonitorPause();
    const bool ready = stage.load() == 1;
    for (int i = 0; i < 5; ++i) MonitorPause();
    const bool blocked_twice = stage.load() == 1;
    // Monitor operations on another identity continue while this worker waits.
    const bool separate = env->MonitorEnter(independent) == JNI_OK &&
        env->MonitorExit(independent) == JNI_OK;
    const bool one_exit = second && env->MonitorExit(value) == JNI_OK;
    for (int i = 0; i < 5; ++i) MonitorPause();
    const bool blocked_once = stage.load() == 1;
    const bool last_exit = first && env->MonitorExit(global) == JNI_OK;
    worker.join();
    check("jni-monitor-alias-contention", first && second && ready && blocked_twice &&
          separate && one_exit && blocked_once && last_exit && handoff && wrong_owner &&
          stage.load() == 3);
    const bool reacquired = env->MonitorEnter(value) == JNI_OK &&
        env->MonitorExit(global) == JNI_OK;
    const bool unowned = env->MonitorExit(value) == JNI_ERR &&
        MonitorException(env, "java/lang/IllegalMonitorStateException");
    check("jni-monitor-detach-release", detached && reacquired && unowned);

    // Class objects share identity across separate FindClass handles too.
    jclass a = env->FindClass("java/lang/String");
    jclass b = env->FindClass("java/lang/String");
    const bool class_monitor = a && b && env->MonitorEnter(a) == JNI_OK &&
        env->MonitorExit(b) == JNI_OK;
    check("jni-monitor-class-identity", class_monitor);
    if (a) env->DeleteLocalRef(a);
    if (b) env->DeleteLocalRef(b);
    env->DeleteLocalRef(independent);
    env->DeleteGlobalRef(global);
    env->DeleteLocalRef(value);
}
}  // namespace armr_testgame
