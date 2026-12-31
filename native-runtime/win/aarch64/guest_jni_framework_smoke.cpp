// SDK-free JNI import integration. No ARM instructions, GPU, network or game
// are involved. The AArch64 test game separately exercises the same behavior.
#include "bionic_thread_state.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "guest_jni.h"
#include "guest_jni_broadcast_probe.hpp"
#include "guest_jni_builder_probe.hpp"
#include "guest_jni_uri_probe.hpp"
#include "rust_files.h"

#include <array>
#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <initializer_list>
#include <stdexcept>
#include <string>
#include <string_view>

namespace {
using Word = std::uint64_t;

void Require(bool condition, std::string_view why) {
    if (!condition) throw std::runtime_error(std::string(why));
}

std::string Utf8(const std::filesystem::path& path) {
    const auto bytes = path.u8string();
    return std::string(bytes.begin(), bytes.end());
}

// Call the actual registered native imports, using guest memory for both
// jmethodID arguments and the AAPCS64 va_list. No mock method dispatcher.
class Host {
public:
    explicit Host(isomr::GuestJniBackend* backend = nullptr)
        : heap_(0x730000000000ULL, 8U * 1024U * 1024U), memory_(&heap_),
          thread_(&heap_), files_(&heap_, &memory_, &thread_, {}),
          imports_(0x690000000000ULL), jni_(&heap_, &memory_, &thread_, &files_, backend) {
        Check(jni_.RegisterImports(&imports_, &error_), "register JNI");
        Check(imports_.Seal(&error_), "seal imports");
        Check(jni_.Initialize(imports_, &error_), "initialize JNI");
        Check(thread_.AttachCurrentThread(&error_), "attach bionic");
        Check(jni_.AttachCurrentThread(&error_), "attach JNI");
        env_ = jni_.CurrentEnvironmentAddress().value_or(0);
        buffer_ = heap_.Callocate(1, 2048);
        Require(env_ != 0 && buffer_ != 0, "missing guest environment or allocation");
    }

    void Stop() {
        Check(jni_.DetachCurrentThread(&error_), "detach JNI");
        Check(thread_.DetachCurrentThread(&error_), "detach bionic");
        Check(jni_.Shutdown(&error_), "shutdown JNI");
    }
    void Check(bool valid, std::string_view stage) const {
        if (!valid) throw std::runtime_error(std::string(stage) + ": " + error_);
    }
    Word Dispatch(std::string_view slot, Word a = 0, Word b = 0, Word c = 0) {
        isomr::Aarch64ImportRegistry::Registers regs{};
        regs[0] = env_;
        regs[1] = a;
        regs[2] = b;
        regs[3] = c;
        error_.clear();
        Check(imports_.Dispatch("__isomr_jni_" + std::string(slot), &regs, &error_), slot);
        return regs[0];
    }
    Word Class(const char* name) {
        WriteText(buffer_, name);
        return Dispatch("find_class", buffer_);
    }
    Word Object(std::string_view type) {
        Word ref = 0;
        Check(jni_.CreateCompatibilityTypedObjectReference(type, &ref, &error_), "object");
        return ref;
    }
    Word String(std::string_view text) {
        Word ref = 0;
        Check(jni_.CreateCompatibilityStringReference(text, &ref, &error_), "string");
        return ref;
    }
    Word Method(Word cls, const char* name, const char* sig, bool is_static = false) {
        WriteText(buffer_, name);
        WriteText(buffer_ + 256, sig);
        const auto ref = Dispatch(is_static ? "get_static_method_id" : "get_method_id",
                                  cls, buffer_, buffer_ + 256);
        Require(ref != 0, std::string("missing method: ") + name);
        return ref;
    }
    Word Invoke(const char* kind, Word receiver, Word method,
                std::initializer_list<Word> args = {}) {
        // All covered JNI signatures use only general/integer arguments.
        // An exhausted register save area places them consecutively on stack.
        std::array<Word, 4> va{buffer_ + 1200, 0, 0, 0};
        Require(heap_.Write(buffer_ + 1024, va.data(), sizeof(va)), "write va_list");
        Word at = buffer_ + 1200;
        for (const auto x : args) {
            Require(heap_.Write(at, &x, sizeof(x)), "write JNI argument");
            at += sizeof(x);
        }
        return Dispatch(std::string("call_") + kind + "_method_v", receiver, method,
                        buffer_ + 1024);
    }
    bool TextEquals(Word ref, const std::string& expected) {
        const auto p = Dispatch("get_string_utf_chars", ref);
        if (!p) return false;
        std::string bytes(expected.size() + 1, '\0');
        const bool read = heap_.Read(p, bytes.data(), bytes.size());
        Dispatch("release_string_utf_chars", ref, p);
        return read && bytes.back() == '\0' && bytes.compare(0, expected.size(), expected) == 0;
    }
    std::size_t LoadOfflineLayer(const std::string& path) {
        error_.clear();
        const auto count = jni_.LoadCompatOverrides(path, &error_, true);
        Check(error_.empty(), "offline policy layer");
        return count;
    }
    auto TakeUiTasks() { return jni_.TakeReadyPendingUiTasks(); }

private:
    void WriteText(Word addr, const std::string& s) {
        Require(s.size() < 512 && heap_.Write(addr, s.c_str(), s.size() + 1),
                "write guest text");
    }
    isomr::GuestHeap heap_;
    isomr::GuestAddressSpace memory_;
    isomr::BionicThreadState thread_;
    isomr::BionicFileSystem files_;
    isomr::Aarch64ImportRegistry imports_;
    isomr::GuestJni jni_;
    std::string error_;
    Word env_{}, buffer_{};
};

void OfflineServices(Host& h) {
    constexpr auto availability_sig = "(Landroid/content/Context;)I";
    const auto ctx = h.Object("Landroid/content/Context;");
    const auto api = h.Class("com/google/android/gms/common/GoogleApiAvailability");
    const auto get = h.Method(api, "getInstance",
        "()Lcom/google/android/gms/common/GoogleApiAvailability;", true);
    const auto instance = h.Invoke("static_object", api, get);
    Require(instance && h.Invoke("int", instance, h.Method(api, "isGooglePlayServicesAvailable",
            availability_sig), {ctx}) == 1, "modern Play availability must be SERVICE_MISSING");
    const auto legacy = h.Class("com/google/android/gms/common/GooglePlayServicesUtil");
    Require(h.Invoke("static_int", legacy, h.Method(legacy, "isGooglePlayServicesAvailable",
            availability_sig, true), {ctx}) == 1, "legacy availability must be SERVICE_MISSING");

    const auto ump = h.Class("com/google/android/ump/UserMessagingPlatform");
    const auto cls = h.Class("com/google/android/ump/ConsentInformation");
    const auto info = h.Invoke("static_object", ump, h.Method(ump, "getConsentInformation",
        "(Landroid/content/Context;)Lcom/google/android/ump/ConsentInformation;", true), {ctx});
    Require(info != 0 && h.Invoke("boolean", info, h.Method(cls, "canRequestAds", "()Z")) == 0 &&
            h.Invoke("int", info, h.Method(cls, "getConsentStatus", "()I")) == 0,
            "no consent or ad permission exists offline");
    // UMP accepts an Activity here, not an arbitrary Context. Keep the real
    // assignability checks and the negative no-provider/failure-only outcome.
    const auto activity = h.Object("Landroid/app/Activity;");
    const auto update = h.Method(cls, "requestConsentInfoUpdate",
        "(Landroid/app/Activity;Lcom/google/android/ump/ConsentRequestParameters;"
        "Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener;"
        "Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener;)V");
    h.Invoke("void", info, update, {activity, 0, 0, 0});
    Require(h.Dispatch("exception_check") != 0, "missing failure listener silently succeeded");
    h.Dispatch("exception_clear");

    const auto helper = h.Class("com/unity3d/player/ReflectionHelper");
    const auto factory = h.Method(helper, "newProxyInstance",
        "(Lcom/unity3d/player/UnityPlayer;JLjava/lang/Class;)Ljava/lang/Object;", true);
    const auto success = h.Class("com/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener");
    const auto failure = h.Class("com/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener");
    h.Dispatch("push_local_frame", 12);
    const auto a = h.Invoke("static_object", helper, factory, {0, 7101, success});
    const auto b = h.Invoke("static_object", helper, factory, {0, 7102, failure});
    Require(a != 0 && b != 0, "failed to allocate owned listener proxies");
    h.Invoke("void", info, update, {activity, 0, a, b});
    h.Dispatch("pop_local_frame");
    const auto tasks = h.TakeUiTasks();
    Require(tasks.size() == 1 && tasks[0].native_handle == 7102 &&
            tasks[0].dispatch_name == "onConsentInfoUpdateFailure" &&
            tasks[0].dispatch_signature == "(Lcom/google/android/ump/FormError;)V",
            "wrong offline consent callback");
    const auto err = tasks[0].argument_reference;
    const auto errcls = h.Class("com/google/android/ump/FormError");
    Require(h.Invoke("int", err, h.Method(errcls, "getErrorCode", "()I")) == 3,
            "missing failure diagnostic after local frame was released");
    const auto msg = h.Invoke("object", err, h.Method(errcls, "getMessage", "()Ljava/lang/String;"));
    Require(h.TextEquals(msg, "No consent service is available in the native-only host"),
            "untruthful offline diagnostic");
    constexpr auto ad_type = "com/google/android/gms/ads/identifier/AdvertisingIdClient$Info";
    const auto ad = h.Object(std::string("L") + ad_type + ";");
    Require(h.Invoke("boolean", ad, h.Method(h.Class(ad_type), "isLimitAdTrackingEnabled", "()Z")) == 1,
            "offline advertising fallback cannot allow tracking");
}

void Framework(Host& h) {
    const auto base = h.Class("android/os/BaseBundle");
    const auto key = h.String("score");
    const auto bundle = h.Object("Landroid/os/Bundle;");
    const auto put = h.Method(base, "putInt", "(Ljava/lang/String;I)V");
    const auto get = h.Method(base, "getInt", "(Ljava/lang/String;I)I");
    h.Invoke("void", bundle, put, {key, 99});
    Require(h.Invoke("boolean", bundle, h.Method(base, "containsKey", "(Ljava/lang/String;)Z"),
                     {key}) == 1, "Bundle discarded the scalar");
    const auto global = h.Dispatch("new_global_ref", bundle);
    h.Dispatch("delete_local_ref", bundle);
    Require(h.Invoke("int", global, get, {key, 22}) == 99, "Bundle alias lost its state");
    h.Dispatch("delete_global_ref", global);

    const auto cls = h.Class("android/content/Intent");
    const auto intent = h.Object("Landroid/content/Intent;");
    const auto get_extras = h.Method(cls, "getExtras", "()Landroid/os/Bundle;");
    Require(!h.Invoke("object", intent, get_extras), "fresh Intent unexpectedly contains extras");
    const auto alias = h.Invoke("object", intent,
        h.Method(cls, "putExtra", "(Ljava/lang/String;I)Landroid/content/Intent;"), {key, 42});
    Require(alias && h.Dispatch("is_same_object", intent, alias), "fluent return is not the Intent");
    h.Dispatch("delete_local_ref", alias);
    const auto a = h.Invoke("object", intent, get_extras);
    const auto b = h.Invoke("object", intent, get_extras);
    Require(a && b && !h.Dispatch("is_same_object", a, b) &&
            h.Invoke("int", a, get, {key, 99}) == 42, "extras snapshot identity or data");
    h.Invoke("void", a, put, {key, 98});
    Require(h.Invoke("int", intent, h.Method(cls, "getIntExtra", "(Ljava/lang/String;I)I"),
                     {key, 99}) == 42, "snapshot changed the original Intent");
    h.Invoke("void", intent, h.Method(cls, "removeExtra", "(Ljava/lang/String;)V"), {key});
    Require(!h.Invoke("object", intent, get_extras) &&
            h.Invoke("int", a, get, {key, 99}) == 98 &&
            h.Invoke("int", b, get, {key, 99}) == 42, "snapshots changed after removeExtra");
}

int Run(const std::filesystem::path& offline_path, const std::filesystem::path& jvm_path,
        const std::filesystem::path& fixture_classes) {
    const auto policy = Utf8(offline_path);
    Require(std::filesystem::is_regular_file(offline_path), "expected a real shared policy file");
    {
        Host host;
        // No disk-loaded policy has been supplied. Exercise the embedded fallback first.
        OfflineServices(host);
        Framework(host);
        CheckBroadcastRegistry(host);
        CheckBuilderRegistry(host);
        CheckUriRegistry(host);
        Require(host.LoadOfflineLayer(policy) != 0, "native offline layer not loaded");
        host.Stop();
    }
    isomr::GuestJniBackend jvm;
    std::string error;
    if (!jvm.Start(Utf8(jvm_path), Utf8(fixture_classes), &error))
        throw std::runtime_error("start desktop JVM: " + error);
    {
        Host host(&jvm);
        Require(host.LoadOfflineLayer(policy) == 0, "embedded absence policy leaked into JVM");
        const auto clazz = host.Class("isomr/Probe");
        const auto factory = host.Method(clazz, "probe", "()Lisomr/Probe;", true);
        Require(clazz != 0 && host.Invoke("static_object", clazz, factory) != 0,
                "desktop JVM did not call the owned Java fixture");
        Require(host.Class("com/google/android/gms/common/GoogleApiAvailability") == 0,
                "desktop JVM unexpectedly synthesized a Google class");
        Require(host.Dispatch("exception_check") != 0, "missing real class should raise on JVM");
        host.Dispatch("exception_clear");
        host.Stop();
    }
    if (!jvm.Shutdown(&error)) throw std::runtime_error("stop desktop JVM: " + error);
    std::puts("ARMR_JNI_FRAMEWORK_SMOKE=pass");
    return 0;
}
} // namespace

#ifdef _WIN32
int wmain(int argc, wchar_t** argv) {
#else
int main(int argc, char** argv) {
#endif
    if (argc != 4) {
        std::fputs("usage: ArmrJniFrameworkSmoke <offline.compat> <JVM library> <fixture classes>\n", stderr);
        return 2;
    }
    try {
        return Run(argv[1], argv[2], argv[3]);
    } catch (const std::exception& e) {
        std::fprintf(stderr, "ARMR_JNI_FRAMEWORK_SMOKE=fail: %s\n", e.what());
        return 1;
    }
}
