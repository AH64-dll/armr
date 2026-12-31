#include "bionic_runtime.h"
#include "guest_jni_backend.h"
#include "aarch64_profile_runtime.h"
#include "host_platform.h"

#ifdef _WIN32
#include <windows.h>
#endif

#include <array>
#include <atomic>
#include <barrier>
#include <bit>
#include <cstdio>
#include <optional>
#include <string>
#include <string_view>
#include <thread>
#include <utility>

namespace {

int Fail(std::string_view stage, const std::string& error = {}) {
    std::fprintf(stderr, "ISOMR_GUEST_JNI_DESKTOP_FAIL stage=%.*s error=%s\n",
                 static_cast<int>(stage.size()), stage.data(), error.c_str());
    return 1;
}

#ifdef _WIN32
std::string Utf8(const wchar_t* text) {
    if (text == nullptr) return {};
    const int size = WideCharToMultiByte(CP_UTF8, 0, text, -1, nullptr, 0,
                                         nullptr, nullptr);
    if (size <= 1) return {};
    std::string result(static_cast<std::size_t>(size), '\0');
    (void)WideCharToMultiByte(CP_UTF8, 0, text, -1, result.data(), size,
                              nullptr, nullptr);
    result.pop_back();
    return result;
}

#else
std::string Utf8(const char* text) { return text ? text : ""; }
#endif

bool VerifyBackend(isomr::GuestJniBackend& jvm, std::string* error) {
    using Handle = isomr::GuestJniBackend::Handle;
    Handle probe = 0, other = 0, factory = 0, instance = 0, method = 0;
    Handle wrong_shape = 0, unused = 0;
    std::string expected;
    if (!jvm.FindClass("isomr/Probe", &probe, error) || !probe ||
        !jvm.FindClass("java/lang/String", &other, error) || !other ||
        !jvm.GetMethodId(probe, "probe", "()Lisomr/Probe;", true,
                         &factory, error) || !factory ||
        !jvm.GetMethodId(probe, "instanceProbe", "()Lisomr/Probe;", false,
                         &method, error) || !method ||
        !jvm.GetMethodId(other, "substring", "(I)Ljava/lang/String;", false,
                         &wrong_shape, error) || !wrong_shape ||
        !jvm.CallObjectMethod(probe, factory, true, &instance, error) || !instance)
        return false;

    // Reject invalid call shapes and receivers before entering the JVM.
    if (jvm.CallObjectMethod(other, factory, true, &unused, &expected) ||
        jvm.CallObjectMethod(other, method, false, &unused, &expected) ||
        jvm.CallObjectMethod(instance, wrong_shape, false, &unused, &expected) ||
        jvm.CallVoidMethod(instance, method, &expected) ||
        jvm.DeleteGlobalRef(instance, &expected) ||
        jvm.DetachCurrentThread(&expected) || jvm.Shutdown(&expected))
        return false;
    if (!jvm.DeleteLocalRef(probe, error) ||
        !jvm.CallObjectMethod(instance, method, false, &unused, error) || !unused ||
        !jvm.DeleteLocalRef(unused, error) ||
        !jvm.DeleteLocalRef(instance, error) ||
        !jvm.DeleteLocalRef(other, error) ||
        !jvm.DeleteMethod(wrong_shape, error) ||
        !jvm.DeleteMethod(method, error) || !jvm.DeleteMethod(factory, error))
        return false;
    return !jvm.DeleteMethod(factory, &expected) && jvm.method_count() == 0 &&
           jvm.reference_count() == 0;
}

// Four real host workers hold their guest JNIEnv concurrently. Two barriers
// keep the bindings alive until the owner has compared them. Workers still
// rendezvous on failure so an assertion cannot strand its peers.
template<class R>
bool VerifyConcurrentAttachments(R& runtime, std::uint64_t vm, std::uint64_t buffer) {
    constexpr std::size_t count = 4;
    std::barrier held(static_cast<std::ptrdiff_t>(count + 1));
    std::array<std::thread, count> workers;
    std::array<std::uint64_t, count> environments{};
    std::array<bool, count> results{};
    for (std::size_t i = 0; i < count; ++i) {
        workers[i] = std::thread([&, i] {
            std::string error;
            const auto invoke = [&](const char* name, std::uint64_t output,
                                    std::uint64_t version = 0) -> std::optional<std::uint64_t> {
                isomr::Aarch64ImportRegistry::Registers regs{};
                regs[0] = vm;
                regs[1] = output;
                regs[2] = version;
                if (!runtime.imports().Dispatch(name, &regs, &error)) return std::nullopt;
                return regs[0];
            };
            const auto out = buffer + i * 8;
            const bool host = runtime.thread_state().AttachCurrentThread(&error);
            bool ok = host &&
                !invoke("__isomr_jvm_attach", 0) && !runtime.jni().CurrentEnvironmentAddress() &&
                invoke("__isomr_jvm_get_env", out, 0x10006) == std::uint32_t(-2) &&
                runtime.heap().Read(out, &environments[i], 8) && environments[i] == 0 &&
                invoke("__isomr_jvm_attach", out) == 0 &&
                runtime.heap().Read(out, &environments[i], 8) && environments[i] != 0;
            std::uint64_t value = 0;
            if (ok) {
                ok = invoke("__isomr_jvm_attach_daemon", out) == 0 &&
                    runtime.heap().Read(out, &value, 8) && value == environments[i] &&
                    !invoke("__isomr_jvm_attach", 0) &&
                    runtime.jni().CurrentEnvironmentAddress() == environments[i] &&
                    invoke("__isomr_jvm_get_env", out, 0x12345678) == std::uint32_t(-3) &&
                    runtime.heap().Read(out, &value, 8) && value == 0 &&
                    invoke("__isomr_jvm_get_env", out, 0x10006) == 0 &&
                    runtime.heap().Read(out, &value, 8) && value == environments[i];
            }
            held.arrive_and_wait();
            held.arrive_and_wait();
            if (runtime.jni().CurrentEnvironmentAddress())
                ok = (invoke("__isomr_jvm_detach", 0) == 0) && ok;
            if (host) {
                ok = (invoke("__isomr_jvm_get_env", out, 0x10006) == std::uint32_t(-2)) && ok;
                ok = runtime.thread_state().DetachCurrentThread(&error) && ok;
            }
            results[i] = ok;
        });
    }
    held.arrive_and_wait();
    const auto main = runtime.jni().CurrentEnvironmentAddress();
    bool distinct = main.has_value() && runtime.jni().environment_count() == count + 1;
    for (std::size_t i = 0; i < count; ++i) {
        distinct = distinct && environments[i] && environments[i] != main;
        for (std::size_t j = 0; j < i; ++j)
            distinct = distinct && environments[i] != environments[j];
    }
    held.arrive_and_wait();
    for (auto& worker : workers) worker.join();
    for (bool pass : results) if (!pass) return false;
    return distinct && runtime.jni().environment_count() == 1;
}

}  // namespace

#ifdef _WIN32
int wmain(int argc, wchar_t** argv) {
#else
int main(int argc, char** argv) {
#endif
    if (argc != 3 && argc != 4) return Fail("arguments");

    isomr::GuestJniBackend jvm;
    std::string error;
    const std::string class_path = Utf8(argv[2]);
    if (!jvm.Start(Utf8(argv[1]), class_path, &error)) return Fail("jvm-start", error);

    if (!VerifyBackend(jvm, &error)) return Fail("backend-lifetime", error);
    std::puts("ISOMR_JVM_BACKEND lifetime=pass receiver=pass signature=pass");

    constexpr std::uint64_t kHeapBase = 0x730000000000ULL;
    constexpr std::uint64_t kImportBase = 0x690000000000ULL;
    isomr::BionicRuntime runtime(
        kHeapBase, 64U * 1024U, kImportBase,
        [](std::uint64_t, std::string*) -> isomr::BionicThreads::GuestCall {
            return {};
        },
        {}, {}, 4096, &jvm);
    if (!runtime.Initialize(&error) || !runtime.AttachCurrentThread(&error))
        return Fail("runtime-start", error);

    std::uint64_t compatibility_reference = 1;
    if (runtime.jni().CreateCompatibilityClassReference(
            "isomr/Probe", &compatibility_reference, &error) ||
        compatibility_reference != 0 ||
        error.find("desktop JVM backend") == std::string::npos ||
        runtime.jni().CreateCompatibilityTypedObjectReference(
            "Lisomr/Probe;", &compatibility_reference, &error) ||
        compatibility_reference != 0 ||
        runtime.jni().CreateCompatibilityStringReference(
            "probe", &compatibility_reference, &error) ||
        compatibility_reference != 0)
        return Fail("compatibility-refusal", error);

    const std::uint64_t buffer = runtime.heap().Callocate(1, 512);
    const std::optional<std::uint64_t> environment =
        runtime.jni().CurrentEnvironmentAddress();
    const std::uint64_t vm = runtime.jni().vm_address();
    if (buffer == 0 || !environment || vm == 0)
        return Fail("guest-allocation");

    const auto call = [&](std::string_view name, std::uint64_t first = 0,
                          std::uint64_t second = 0,
                          std::uint64_t third = 0,
                          std::uint64_t fourth = 0)
        -> std::optional<std::uint64_t> {
        isomr::Aarch64ImportRegistry::Registers registers{};
        registers[0] = first;
        registers[1] = second;
        registers[2] = third;
        registers[3] = fourth;
        std::string dispatch_error;
        if (!runtime.imports().Dispatch(name, &registers, &dispatch_error)) {
            error = std::move(dispatch_error);
            return std::nullopt;
        }
        return registers[0];
    };
    const auto write_text = [&](std::uint64_t offset, std::string_view text) {
        std::string terminated(text);
        terminated.push_back('\0');
        return runtime.heap().Write(buffer + offset, terminated.data(),
                                    terminated.size());
    };

    constexpr std::array<std::uint8_t, 32> kEmptyVaList{};
    if (!write_text(0, "isomr/Probe") ||
        !write_text(64, "probe") ||
        !write_text(96, "()Lisomr/Probe;") ||
        !runtime.heap().Write(buffer + 160, kEmptyVaList.data(),
                              kEmptyVaList.size()))
        return Fail("guest-input");

    const std::optional<std::uint64_t> version =
        call("__isomr_jni_get_version", *environment);
    const std::optional<std::uint64_t> clazz =
        call("__isomr_jni_find_class", *environment, buffer);
    if (!version || *version != 0x00010006U || !clazz || *clazz == 0)
        return Fail("find-class", error);
    const bool class_pass = true;

    // Invalid address/field token remains a refusal before JVM access.
    if (call("__isomr_jni_get_static_field_id", *environment, *clazz) ||
        call("__isomr_jni_get_static_int_field", *environment, *clazz))
        return Fail("invalid-field-refusal", error);
    const bool static_field_refusal_pass = true;

    const auto local_class = call("__isomr_jni_new_local_ref", *environment, *clazz);
    if (!local_class || !*local_class || *local_class == *clazz ||
        call("__isomr_jni_get_object_ref_type", *environment, *local_class) != 1 ||
        call("__isomr_jni_is_same_object", *environment, *local_class, *clazz) != 1 ||
        !call("__isomr_jni_delete_local_ref", *environment, *local_class) ||
        call("__isomr_jni_get_object_ref_type", *environment, 0) != 0 ||
        call("__isomr_jni_new_local_ref", *environment, 0) != 0)
        return Fail("local-ref-class", error);

    if (call("__isomr_jni_exception_occurred", *environment) ||
        error.find("unavailable with an active backend") ==
            std::string::npos)
        return Fail("exception-object-refusal", error);
    const bool exception_object_refusal_pass = true;

    if (call("__isomr_jni_new_string", *environment, buffer + 224, 1) ||
        error.find("unavailable with an active backend") ==
            std::string::npos ||
        call("__isomr_jni_get_string_length", *environment, *clazz) ||
        error.find("unavailable with an active backend") ==
            std::string::npos ||
        call("__isomr_jni_get_string_chars", *environment, *clazz,
             buffer + 224) ||
        error.find("unavailable with an active backend") ==
            std::string::npos ||
        call("__isomr_jni_release_string_chars", *environment, *clazz,
             buffer + 224) ||
        error.find("unavailable with an active backend") ==
            std::string::npos)
        return Fail("string-chars-refusal", error);
    const bool string_chars_refusal_pass = true;

    if (!write_text(64, "<init>") || !write_text(96, "()V"))
        return Fail("constructor-input");
    const std::optional<std::uint64_t> constructor =
        call("__isomr_jni_get_method_id", *environment, *clazz,
             buffer + 64, buffer + 96);
    if (!constructor || !*constructor) return Fail("constructor-lookup", error);
    const auto release = [&](std::uint64_t handle) {
        return call("__isomr_jni_delete_local_ref", *environment, handle).has_value();
    };
    const auto bare = call("__isomr_jni_new_object_a", *environment, *clazz, *constructor, 0);
    if (!bare || !*bare || call("__isomr_jni_get_object_ref_type", *environment, *bare) != 1 ||
        !release(*bare) || !write_text(96, "(IFJD)V"))
        return Fail("constructor-noarguments", error);
    const auto typed = call("__isomr_jni_get_method_id", *environment, *clazz, buffer + 64, buffer + 96);
    if (!typed || !*typed || !write_text(64,"constructedValues") || !write_text(96,"()Lisomr/Probe;"))
        return Fail("constructor-typed-lookup", error);
    const auto verify = call("__isomr_jni_get_method_id", *environment, *clazz, buffer + 64, buffer + 96);
    const auto verified = [&](std::optional<std::uint64_t> made) {
        if (!made || !*made || !verify || !*verify) return false;
        auto echoed = call("__isomr_jni_call_object_method_v", *environment, *made, *verify, buffer + 160);
        return echoed && *echoed && call("__isomr_jni_is_same_object", *environment, *echoed, *made) == 1 &&
            release(*echoed) && release(*made);
    };
    constexpr std::uint64_t wide = 0x0102030405060708ULL;
    constexpr std::uint64_t real = std::bit_cast<std::uint64_t>(9.5);
    std::array<std::uint64_t, 4> values = {std::uint32_t(-7), std::bit_cast<std::uint32_t>(-3.25f), wide, real};
    if (!runtime.heap().Write(buffer + 320, values.data(), sizeof(values)) ||
        !verified(call("__isomr_jni_new_object_a", *environment, *clazz, *typed, buffer + 320)))
        return Fail("constructor-typed-jvalues", error);
    // C va_list on the stack and a direct call in GP/SIMD registers receive
    // promoted doubles, not the float bits inside a jvalue[].
    values[1] = std::bit_cast<std::uint64_t>(-3.25);
    std::array<std::uint64_t, 4> va = {buffer + 320, 0, 0, 0};
    if (!runtime.heap().Write(buffer + 320, values.data(), sizeof(values)) ||
        !runtime.heap().Write(buffer + 360, va.data(), sizeof(va)) ||
        !verified(call("__isomr_jni_new_object_v", *environment, *clazz, *typed, buffer + 360)))
        return Fail("constructor-typed-va", error);
    isomr::Aarch64ImportRegistry::Registers args{};
    args[0] = *environment; args[1] = *clazz; args[2] = *typed;
    args[3] = values[0]; args[4] = wide;
    args.vector[0][0] = values[1]; args.vector[1][0] = real;
    if (!runtime.imports().Dispatch("__isomr_jni_new_object", &args, &error) || !verified(args[0]))
        return Fail("constructor-typed-direct", error);
    // Refuse a nonconstructor, mismatched class, and an out-of-bounds jvalue array.
    if (call("__isomr_jni_new_object_a", *environment, *clazz, *verify, 0) ||
        call("__isomr_jni_new_object_a", *environment, *clazz, *typed, 1) ||
        !write_text(0, "java/lang/Thread") || !write_text(64, "<init>") || !write_text(96, "()V"))
        return Fail("constructor-shape", error);
    const auto thread_cls = call("__isomr_jni_find_class", *environment, buffer);
    const auto thread_ctor = thread_cls ? call("__isomr_jni_get_method_id", *environment, *thread_cls, buffer+64, buffer+96) : std::nullopt;
    if (!thread_cls || !*thread_cls || !thread_ctor || !*thread_ctor ||
        call("__isomr_jni_new_object_a", *environment, *thread_cls, *thread_ctor, 0) ||
        call("__isomr_jni_new_object_a", *environment, *clazz, *thread_ctor, 0) ||
        !release(*thread_cls)) return Fail("constructor-host-scope",error);
    struct ValueType { const char* name; const char* signature; };
    constexpr std::array<ValueType, 8> primitive_classes{{
        {"java/lang/Boolean", "(Z)V"}, {"java/lang/Byte", "(B)V"},
        {"java/lang/Character", "(C)V"}, {"java/lang/Short", "(S)V"},
        {"java/lang/Integer", "(I)V"}, {"java/lang/Long", "(J)V"},
        {"java/lang/Float", "(F)V"}, {"java/lang/Double", "(D)V"}}};
    for (const auto& spec : primitive_classes) {
        if (!write_text(0, spec.name) || !write_text(64,"<init>") || !write_text(96,spec.signature))
            return Fail("boxed-input");
        const auto cls = call("__isomr_jni_find_class", *environment, buffer);
        const auto method = cls ? call("__isomr_jni_get_method_id", *environment, *cls, buffer+64, buffer+96) : std::nullopt;
        const auto obj = cls && method ? call("__isomr_jni_new_object_a", *environment, *cls, *method, buffer+320) : std::nullopt;
        if (!cls || !*cls || !obj || !*obj || !release(*obj) || !release(*cls))
            return Fail("boxed-primitive",error);
    }
    // A throwing real constructor returns Java null with its exception pending.
    values[0]=42; values[1]=std::bit_cast<std::uint32_t>(-3.25f);
    if (!runtime.heap().Write(buffer+320,values.data(),sizeof(values)) ||
        call("__isomr_jni_new_object_a", *environment, *clazz, *typed, buffer+320) != 0 ||
        call("__isomr_jni_exception_check", *environment) != 1 ||
        !call("__isomr_jni_exception_clear", *environment))
        return Fail("constructor-exception",error);
    std::puts("ISOMR_JNI_CONSTRUCTORS zero=pass jvalues=pass va-list=pass direct-registers=pass mixed=IFJD primitive-wrappers=8 exception=pass policy=restricted");

    if (!write_text(224, "native-string") ||
        call("__isomr_jni_new_string_utf", *environment, buffer + 224) ||
        error.find("unavailable with an active backend") ==
            std::string::npos)
        return Fail("string-refusal", error);
    const bool string_refusal_pass = true;

    if (!write_text(64, "probe") ||
        !write_text(96, "()Lisomr/Probe;"))
        return Fail("static-input");
    const std::optional<std::uint64_t> static_method =
        call("__isomr_jni_get_static_method_id", *environment, *clazz,
             buffer + 64, buffer + 96);
    const std::optional<std::uint64_t> static_object =
        static_method && *static_method != 0
            ? call("__isomr_jni_call_static_object_method_v", *environment,
                   *clazz, *static_method, buffer + 160)
            : std::nullopt;
    if (!write_text(64, "instanceProbe") ||
        !write_text(96, "()Lisomr/Probe;"))
        return Fail("instance-input");
    const std::optional<std::uint64_t> instance_method =
        call("__isomr_jni_get_method_id", *environment, *clazz,
             buffer + 64, buffer + 96);
    const std::optional<std::uint64_t> instance_object =
        instance_method && *instance_method != 0 && static_object &&
                *static_object != 0
            ? call("__isomr_jni_call_object_method_v", *environment,
                   *static_object, *instance_method, buffer + 160)
            : std::nullopt;
    if (!static_method || *static_method == 0 || !static_object ||
        *static_object == 0 || !instance_method || *instance_method == 0 ||
        !instance_object || *instance_object == 0)
        return Fail("method-calls", error);

    // Exact real public declared fields; reject forged shapes and immutable
    // or private writes without ever calling an incompatible JNI function.
    const auto field_id = [&](std::string_view name, std::string_view sig, bool is_static) {
        if (!write_text(64,name) || !write_text(96,sig)) return std::optional<std::uint64_t>{};
        return call(is_static ? "__isomr_jni_get_static_field_id" : "__isomr_jni_get_field_id",
            *environment,*clazz,buffer+64,buffer+96);
    };
    const auto value_field=field_id("fieldI","I",false);
    const auto final_field=field_id("FIELD_FINAL","I",true);
    const auto object_field=field_id("fieldL","Lisomr/Probe;",false);
    if (!value_field || !*value_field || !final_field || !*final_field || !object_field || !*object_field ||
        field_id("fieldI","I",false)!=value_field ||
        call("__isomr_jni_get_static_int_field",*environment,*clazz,*final_field)!=91 ||
        call("__isomr_jni_set_static_int_field",*environment,*clazz,*final_field,13) ||
        call("__isomr_jni_get_static_int_field",*environment,*clazz,*final_field)!=91 ||
        field_id("voidCalls","I",false) ||
        call("__isomr_jni_set_long_field",*environment,*static_object,*value_field,1) ||
        call("__isomr_jni_set_static_int_field",*environment,*clazz,*value_field,1) ||
        call("__isomr_jni_set_object_field",*environment,*static_object,*object_field,*clazz) ||
        call("__isomr_jni_get_int_field",*environment,*clazz,*value_field) ||
        !call("__isomr_jni_set_int_field",*environment,*static_object,*value_field,std::uint32_t(-123456789)) ||
        call("__isomr_jni_get_int_field",*environment,*static_object,*value_field)!=std::uint32_t(-123456789) ||
        !call("__isomr_jni_set_object_field",*environment,*static_object,*object_field,*static_object))
        return Fail("real-field-provenance", error);
    const auto same_field_object=call("__isomr_jni_get_object_field",*environment,*static_object,*object_field);
    if (!same_field_object || !*same_field_object ||
        call("__isomr_jni_is_same_object",*environment,*same_field_object,*static_object)!=1 ||
        !release(*same_field_object) ||
        !call("__isomr_jni_set_object_field",*environment,*static_object,*object_field,0) ||
        call("__isomr_jni_get_object_field",*environment,*static_object,*object_field)!=0 ||
        field_id("doesNotExist","I",false)!=0 ||
        call("__isomr_jni_exception_check",*environment)!=1 ||
        !call("__isomr_jni_exception_clear",*environment))
        return Fail("real-field-refs-and-missing",error);
    const auto reflected=call("__isomr_jni_to_reflected_field",*environment,*clazz,*value_field,0);
    if (!reflected || !*reflected ||
        call("__isomr_jni_from_reflected_field",*environment,*reflected)!=value_field ||
        call("__isomr_jni_from_reflected_method",*environment,*reflected) ||
        call("__isomr_jni_to_reflected_field",*environment,*clazz,*value_field,1) ||
        !release(*reflected))
        return Fail("actual-reflection-field-kind",error);
    std::puts("ISOMR_DESKTOP_FIELDS actual=pass type=pass public=pass final=refused wrong-receiver=refused object-alias=pass null=pass missing=exception");

    if (!write_text(0, "isomr/Probe") ||
        !write_text(64, "voidProbe") || !write_text(96, "()V"))
        return Fail("void-method-input");
    const std::optional<std::uint64_t> void_class =
        call("__isomr_jni_find_class", *environment, buffer);
    const std::optional<std::uint64_t> void_method =
        void_class && *void_class != 0
            ? call("__isomr_jni_get_method_id", *environment, *void_class,
                   buffer + 64, buffer + 96)
            : std::nullopt;
    const bool void_class_released =
        void_class && *void_class != 0 &&
        call("__isomr_jni_delete_local_ref", *environment,
             *void_class).has_value();
    const std::optional<std::uint64_t> void_result =
        void_method && *void_method != 0
            ? call("__isomr_jni_call_void_method_v", *environment,
                   *static_object, *void_method, buffer + 160)
            : std::nullopt;
    if (!write_text(64, "voidProbeResult") ||
        !write_text(96, "()Lisomr/Probe;"))
        return Fail("void-result-input");
    const std::optional<std::uint64_t> void_result_method =
        call("__isomr_jni_get_method_id", *environment, *clazz,
             buffer + 64, buffer + 96);
    const std::optional<std::uint64_t> void_state =
        void_result_method && *void_result_method != 0
            ? call("__isomr_jni_call_object_method_v", *environment,
                   *static_object, *void_result_method, buffer + 160)
            : std::nullopt;
    if (!void_class_released || !void_method || *void_method == 0 ||
        !void_result ||
        *void_result != 0 || !void_result_method ||
        *void_result_method == 0 || !void_state || *void_state == 0 ||
        call("__isomr_jni_is_same_object", *environment,
             *static_object, *void_state) != 1)
        return Fail("void-method", error);

    if (!write_text(64, "staticVoidProbe") || !write_text(96, "()V"))
        return Fail("void-static-input");
    const std::optional<std::uint64_t> static_void_method =
        call("__isomr_jni_get_static_method_id", *environment, *clazz,
             buffer + 64, buffer + 96);
    if (!write_text(0, "java/lang/Thread") ||
        !write_text(64, "interrupt") || !write_text(96, "()V"))
        return Fail("void-other-class-input");
    const std::optional<std::uint64_t> other_class =
        call("__isomr_jni_find_class", *environment, buffer);
    const std::optional<std::uint64_t> other_void_method =
        other_class && *other_class != 0
            ? call("__isomr_jni_get_method_id", *environment,
                   *other_class, buffer + 64, buffer + 96)
            : std::nullopt;
    std::array<std::uint8_t, 32> malformed_va_list{};
    malformed_va_list[24] = 1;
    if (!runtime.heap().Write(buffer + 192, malformed_va_list.data(),
                              malformed_va_list.size()) ||
        !static_void_method || *static_void_method == 0 || !other_class ||
        *other_class == 0 || !other_void_method ||
        *other_void_method == 0 ||
        call("__isomr_jni_call_void_method_v", 1, *static_object,
             *void_method, buffer + 160) ||
        call("__isomr_jni_call_void_method_v", *environment, 1,
             *void_method, buffer + 160) ||
        call("__isomr_jni_call_void_method_v", *environment,
             *static_object, 1, buffer + 160) ||
        call("__isomr_jni_call_void_method_v", *environment,
             *static_object, *static_void_method, buffer + 160) ||
        call("__isomr_jni_call_void_method_v", *environment,
             *static_object, *instance_method, buffer + 160) ||
        call("__isomr_jni_call_void_method_v", *environment,
             *static_object, *other_void_method, buffer + 160) ||
        call("__isomr_jni_call_void_method_v", *environment,
             *static_object, *void_method, 0) ||
        call("__isomr_jni_call_void_method_v", *environment,
             *static_object, *void_method, 1) ||
        call("__isomr_jni_call_void_method_v", *environment,
             *static_object, *void_method, buffer + 192))
        return Fail("void-method-refusal", error);
    const bool void_method_pass = true;

    const std::optional<std::uint64_t> global_object =
        call("__isomr_jni_new_global_ref", *environment, *instance_object);
    const std::optional<std::uint64_t> object_class =
        global_object && *global_object != 0
            ? call("__isomr_jni_get_object_class", *environment,
                   *global_object)
            : std::nullopt;
    const bool identity_pass =
        global_object && *global_object != 0 && object_class &&
        *object_class != 0 &&
        call("__isomr_jni_is_same_object", *environment, *static_object,
             *instance_object) == 1 &&
        call("__isomr_jni_is_same_object", *environment, *instance_object,
             *global_object) == 1 &&
        call("__isomr_jni_is_same_object", *environment, 0, 0) == 1;
    if (!identity_pass) return Fail("identity", error);
    const auto weak = call("__isomr_jni_new_weak_global_ref", *environment, *global_object);
    if (!weak || !*weak || call("__isomr_jni_get_object_ref_type", *environment, *weak) != 3 ||
        call("__isomr_jni_get_object_ref_type", *environment, *global_object) != 2 ||
        call("__isomr_jni_delete_global_ref", *environment, *weak) ||
        call("__isomr_jni_delete_weak_global_ref", *environment, *global_object))
        return Fail("weak-global-kind", error);

    if (!write_text(64, "missingProbe") ||
        !write_text(96, "()Lisomr/Probe;"))
        return Fail("missing-input");
    const std::optional<std::uint64_t> missing_method =
        call("__isomr_jni_get_method_id", *environment, *clazz,
             buffer + 64, buffer + 96);
    const bool exception_pass =
        missing_method && *missing_method == 0 &&
        call("__isomr_jni_exception_check", *environment) == 1 &&
        call("__isomr_jni_exception_clear", *environment).has_value() &&
        call("__isomr_jni_exception_check", *environment) == 0;
    if (!exception_pass) return Fail("exception", error);

    std::atomic<bool> thread_pass{false};
    std::thread worker([&] {
        std::string thread_error;
        if (!runtime.thread_state().AttachCurrentThread(&thread_error)) return;
        isomr::Aarch64ImportRegistry::Registers attach{};
        attach[0] = vm;
        attach[1] = buffer + 224;
        const bool attached = runtime.imports().Dispatch(
            "__isomr_jvm_attach", &attach, &thread_error);
        std::uint64_t worker_environment = 0;
        const bool environment_written =
            runtime.heap().Read(buffer + 224, &worker_environment,
                                sizeof(worker_environment));
        isomr::Aarch64ImportRegistry::Registers cross_thread_local{};
        cross_thread_local[0] = worker_environment;
        cross_thread_local[1] = *clazz;
        cross_thread_local[2] = buffer + 64;
        cross_thread_local[3] = buffer + 96;
        const bool local_reference_rejected =
            attached && environment_written && worker_environment != 0 &&
            !runtime.imports().Dispatch(
                "__isomr_jni_get_static_method_id", &cross_thread_local,
                &thread_error);
        isomr::Aarch64ImportRegistry::Registers cross_thread_void{};
        cross_thread_void[0] = *environment;
        cross_thread_void[1] = *static_object;
        cross_thread_void[2] = *void_method;
        cross_thread_void[3] = buffer + 160;
        const bool void_method_rejected =
            !runtime.imports().Dispatch(
                "__isomr_jni_call_void_method_v", &cross_thread_void,
                &thread_error);
        cross_thread_void[0] = worker_environment;
        const bool local_void_method_rejected =
            !runtime.imports().Dispatch(
                "__isomr_jni_call_void_method_v", &cross_thread_void,
                &thread_error);
        // A foreign local cannot be promoted; a live global or weak can. Keep
        // one strong owner throughout to avoid relying on a GC scheduling race.
        const auto guest_ref = [&](const char* name, std::uint64_t a, std::uint64_t b = 0)
                -> std::optional<std::uint64_t> {
            isomr::Aarch64ImportRegistry::Registers r{};
            r[0] = worker_environment; r[1] = a; r[2] = b;
            if (!runtime.imports().Dispatch(name, &r, &thread_error)) return std::nullopt;
            return r[0];
        };
        const auto from_weak = guest_ref("__isomr_jni_new_local_ref", *weak);
        const auto from_global = guest_ref("__isomr_jni_new_local_ref", *global_object);
        const bool aliases_ok =
            from_weak && *from_weak && from_global && *from_global && *from_weak != *from_global &&
            guest_ref("__isomr_jni_get_object_ref_type", *clazz) == 0 &&
            !guest_ref("__isomr_jni_new_local_ref", *clazz) &&
            guest_ref("__isomr_jni_get_object_ref_type", *from_weak) == 1 &&
            guest_ref("__isomr_jni_get_object_ref_type", *weak) == 3 &&
            guest_ref("__isomr_jni_get_object_ref_type", *global_object) == 2 &&
            guest_ref("__isomr_jni_is_same_object", *from_weak, *from_global) == 1 &&
            guest_ref("__isomr_jni_delete_weak_global_ref", *weak) &&
            guest_ref("__isomr_jni_is_same_object", *from_weak, *global_object) == 1 &&
            guest_ref("__isomr_jni_delete_local_ref", *from_global) &&
            guest_ref("__isomr_jni_delete_local_ref", *from_weak);
        isomr::Aarch64ImportRegistry::Registers detach{};
        detach[0] = vm;
        const bool detached = attached && runtime.imports().Dispatch(
                                              "__isomr_jvm_detach", &detach,
                                              &thread_error);
        const bool state_detached =
            runtime.thread_state().DetachCurrentThread(&thread_error);
        thread_pass.store(attached && attach[0] == 0 && environment_written &&
                              worker_environment != 0 && detached &&
                              detach[0] == 0 && state_detached &&
                              aliases_ok && local_reference_rejected &&
                              void_method_rejected &&
                              local_void_method_rejected,
                          std::memory_order_relaxed);
    });
    worker.join();
    if (!thread_pass.load(std::memory_order_relaxed) ||
        runtime.jni().environment_count() != 1 ||
        jvm.attached_thread_count() != 0)
        return Fail("threads", error);

    if (!VerifyConcurrentAttachments(runtime, vm, buffer + 256) || jvm.attached_thread_count() != 0)
        return Fail("concurrent-attachments", error);
    std::puts("ISOMR_GUEST_JNI_VM workers=4 simultaneous=pass repeated=stable bad-out=unattached cleanup=pass");

    const bool deleted =
        call("__isomr_jni_delete_local_ref", *environment,
             *object_class).has_value() &&
        call("__isomr_jni_delete_local_ref", *environment,
             *instance_object).has_value() &&
        call("__isomr_jni_delete_local_ref", *environment,
             *void_state).has_value() &&
        call("__isomr_jni_delete_local_ref", *environment,
             *static_object).has_value() &&
        call("__isomr_jni_delete_local_ref", *environment,
             *other_class).has_value() &&
        call("__isomr_jni_delete_global_ref", *environment,
             *global_object).has_value() &&
        call("__isomr_jni_delete_local_ref", *environment,
             *clazz).has_value();
    if (!deleted || runtime.jni().class_reference_count() != 0 ||
        runtime.jni().object_reference_count() != 0 ||
        runtime.jni().global_reference_count() != 0 ||
        !runtime.heap().Release(buffer, &error) ||
        !runtime.DetachCurrentThread(&error) || !runtime.Shutdown(&error) ||
        runtime.jni().environment_count() != 0 ||
        runtime.jni().class_reference_count() != 0 ||
        runtime.jni().method_reference_count() != 0 ||
        runtime.jni().field_reference_count() != 0 ||
        runtime.jni().object_reference_count() != 0 ||
        runtime.jni().global_reference_count() != 0 ||
        runtime.heap().allocation_count() != 0 ||
        jvm.reference_count() != 0 || jvm.method_count() != 0 ||
        jvm.field_count() != 0 || jvm.attached_thread_count() != 0)
        return Fail("cleanup", error);

    // Optional real compiled ARM64 library (no host JNI stubs substituted).
    // This is a desktop Java bridge demonstration, not Android ART.
    if (argc == 4) {
        isomr::Aarch64ProfileRuntimeConfig config;
        config.heap_base = 0x40000000;
        config.heap_capacity = 64U*1024U*1024U;
        config.jni_backend = &jvm;
        config.fail_closed_unimplemented_imports = true;
        const auto path = isomr::host::PathFromUtf8(Utf8(argv[3]));
        isomr::Aarch64ProfileRuntime guest(std::move(config));
        if (!guest.Load(path,&error) || !guest.RunInitializers(&error))
            return Fail("real-arm64-field-load",error);
        const auto env = guest.bionic()->jni().CurrentEnvironmentAddress();
        std::uint64_t result=0;
        std::array<std::uint64_t,8> arguments{};
        if (!env) return Fail("real-arm64-field-environment",error);
        arguments[0]=*env;
        if (!guest.CallExport("armr_desktop_field_probe",arguments,&result,&error) || result!=1)
            return Fail("real-arm64-field-call",error+" result="+std::to_string(result));
        if (!guest.Shutdown(&error) || jvm.field_count()!=0 || jvm.reference_count()!=0 ||
            jvm.method_count()!=0 || jvm.attached_thread_count()!=0)
            return Fail("real-arm64-field-cleanup",error);
        std::puts("ISOMR_ARM64_DESKTOP_FIELDS=pass primitives=16 references=2 Java-observed=pass reflection=pass cleanup=pass");
    }
    if (!jvm.Shutdown(&error)) return Fail("jvm-shutdown",error);

    std::puts("ISOMR_GUEST_JNI_DESKTOP class=pass methods=pass void-method=slot62-backend-pass-refusal-pass static-field=actual-public static-int-field=actual-public local-ref=pass weak-global=pass ref-types=pass constructor=typed-ADirectV string=refused string-utf16=refused string-length-chars=refused identity=pass exception-object=refused exception=pass threads=pass cleanup=pass");
    std::puts("ISOMR_NATIVE_GUEST_JNI_DESKTOP=pass");
    return class_pass && static_field_refusal_pass &&
                   string_refusal_pass &&
                   exception_object_refusal_pass && string_chars_refusal_pass &&
                   void_method_pass
               ? 0
               : 1;
}
