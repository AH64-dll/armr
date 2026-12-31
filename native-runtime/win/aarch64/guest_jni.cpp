#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include "host_platform.h"
#ifdef _WIN32
#include <windows.h>

#include <endpointvolume.h>
#include <mmdeviceapi.h>
#include <objbase.h>
#endif

#include "guest_jni.h"
#include "host_vorbis_decoder.h"
#include "armr_jni.h"
#include "host_audio.h"

#include "rust_files.h"
#include "bionic_thread_state.h"
#include "guest_address_space.h"
#include "guest_heap.h"

#include <algorithm>
#include <array>
#include <bit>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <cstdio>
#include <functional>
#include <limits>
#include <new>
#include <sstream>
#include <string_view>
#include <atomic>
#include <thread>
#include <utility>
#include <vector>

namespace isomr {
namespace {

int ReceiveReferences(void* raw, const std::uint64_t* references,
                      std::size_t count) noexcept {
    try {
        auto& result = *static_cast<std::vector<std::uint64_t>*>(raw);
        if (count != 0) result.assign(references, references + count);
        return 1;
    } catch (...) { return 0; }
}

ArmrJniText JniText(std::string_view value) {
    return {value.data(), value.size()};
}
int ReceiveJniText(void* context, const char* data, std::size_t length) noexcept {
    try {
        static_cast<std::string*>(context)->assign(data, length);
        return 1;
    } catch (...) {
        return 0;
    }
}


constexpr std::string_view kGetVersion = "__isomr_jni_get_version";
constexpr std::string_view kFindClass = "__isomr_jni_find_class";
constexpr std::string_view kFromReflectedMethod =
    "__isomr_jni_from_reflected_method";
constexpr std::string_view kToReflectedMethod =
    "__isomr_jni_to_reflected_method";
constexpr std::string_view kGetStaticMethodId =
    "__isomr_jni_get_static_method_id";
constexpr std::string_view kGetStaticFieldId =
    "__isomr_jni_get_static_field_id";
constexpr std::string_view kGetStaticObjectField =
    "__isomr_jni_get_static_object_field";
constexpr std::string_view kGetStaticByteField = "__isomr_jni_get_static_byte_field";
constexpr std::string_view kGetStaticCharField = "__isomr_jni_get_static_char_field";
constexpr std::string_view kGetStaticShortField = "__isomr_jni_get_static_short_field";
constexpr std::string_view kGetStaticLongField = "__isomr_jni_get_static_long_field";
constexpr std::string_view kGetStaticFloatField = "__isomr_jni_get_static_float_field";
constexpr std::string_view kGetStaticDoubleField = "__isomr_jni_get_static_double_field";
constexpr std::string_view kGetStaticIntField =
    "__isomr_jni_get_static_int_field";
constexpr std::string_view kGetMethodId = "__isomr_jni_get_method_id";
constexpr std::string_view kGetFieldId = "__isomr_jni_get_field_id";
constexpr std::string_view kGetBooleanField = "__isomr_jni_get_boolean_field";
constexpr std::string_view kGetObjectField =
    "__isomr_jni_get_object_field";
constexpr std::string_view kGetIntField = "__isomr_jni_get_int_field";
constexpr std::string_view kGetLongField = "__isomr_jni_get_long_field";
constexpr std::string_view kSetIntField = "__isomr_jni_set_int_field";
constexpr std::string_view kSetFloatField = "__isomr_jni_set_float_field";
constexpr std::string_view kGetFloatField = "__isomr_jni_get_float_field";
constexpr std::string_view kGetDoubleField = "__isomr_jni_get_double_field";
constexpr std::string_view kNewObject = "__isomr_jni_new_object";
constexpr std::string_view kNewObjectV = "__isomr_jni_new_object_v";
constexpr std::string_view kNewObjectA = "__isomr_jni_new_object_a";
constexpr std::string_view kNewString = "__isomr_jni_new_string";
constexpr std::string_view kGetStringLength =
    "__isomr_jni_get_string_length";
constexpr std::string_view kGetStringChars = "__isomr_jni_get_string_chars";
constexpr std::string_view kReleaseStringChars =
    "__isomr_jni_release_string_chars";
constexpr std::string_view kNewStringUtf = "__isomr_jni_new_string_utf";
constexpr std::string_view kGetStringUtfLength =
    "__isomr_jni_get_string_utf_length";
constexpr std::string_view kGetStringUtfChars =
    "__isomr_jni_get_string_utf_chars";
constexpr std::string_view kReleaseStringUtfChars =
    "__isomr_jni_release_string_utf_chars";
constexpr std::string_view kGetArrayLength =
    "__isomr_jni_get_array_length";
constexpr std::string_view kNewObjectArray =
    "__isomr_jni_new_object_array";
constexpr std::string_view kGetObjectArrayElement =
    "__isomr_jni_get_object_array_element";
constexpr std::string_view kSetObjectArrayElement =
    "__isomr_jni_set_object_array_element";
constexpr std::string_view kNewByteArray = "__isomr_jni_new_byte_array";
constexpr std::string_view kNewIntArray = "__isomr_jni_new_int_array";
constexpr std::string_view kNewLongArray = "__isomr_jni_new_long_array";
constexpr std::string_view kGetPrimitiveArrayCritical =
    "__isomr_jni_get_primitive_array_critical";
constexpr std::string_view kReleasePrimitiveArrayCritical =
    "__isomr_jni_release_primitive_array_critical";
constexpr std::string_view kGetByteArrayElements =
    "__isomr_jni_get_byte_array_elements";
constexpr std::string_view kGetIntArrayElements =
    "__isomr_jni_get_int_array_elements";
constexpr std::string_view kGetLongArrayElements =
    "__isomr_jni_get_long_array_elements";
constexpr std::string_view kReleaseByteArrayElements =
    "__isomr_jni_release_byte_array_elements";
constexpr std::string_view kReleaseIntArrayElements =
    "__isomr_jni_release_int_array_elements";
constexpr std::string_view kReleaseLongArrayElements =
    "__isomr_jni_release_long_array_elements";
constexpr std::string_view kGetByteArrayRegion =
    "__isomr_jni_get_byte_array_region";
constexpr std::string_view kGetIntArrayRegion =
    "__isomr_jni_get_int_array_region";
constexpr std::string_view kGetLongArrayRegion =
    "__isomr_jni_get_long_array_region";
constexpr std::string_view kSetByteArrayRegion =
    "__isomr_jni_set_byte_array_region";
constexpr std::string_view kSetIntArrayRegion =
    "__isomr_jni_set_int_array_region";
constexpr std::string_view kSetLongArrayRegion =
    "__isomr_jni_set_long_array_region";
constexpr std::string_view kCallObjectMethod =
    "__isomr_jni_call_object_method";
constexpr std::string_view kCallObjectMethodV =
    "__isomr_jni_call_object_method_v";
constexpr std::string_view kCallObjectMethodA =
    "__isomr_jni_call_object_method_a";
constexpr std::string_view kCallBooleanMethod =
    "__isomr_jni_call_boolean_method";
constexpr std::string_view kCallBooleanMethodV =
    "__isomr_jni_call_boolean_method_v";
constexpr std::string_view kCallBooleanMethodA =
    "__isomr_jni_call_boolean_method_a";
constexpr std::string_view kCallByteMethod =
    "__isomr_jni_call_byte_method";
constexpr std::string_view kCallByteMethodV =
    "__isomr_jni_call_byte_method_v";
constexpr std::string_view kCallByteMethodA =
    "__isomr_jni_call_byte_method_a";
constexpr std::string_view kCallCharMethod =
    "__isomr_jni_call_char_method";
constexpr std::string_view kCallCharMethodV =
    "__isomr_jni_call_char_method_v";
constexpr std::string_view kCallCharMethodA =
    "__isomr_jni_call_char_method_a";
constexpr std::string_view kCallShortMethod =
    "__isomr_jni_call_short_method";
constexpr std::string_view kCallShortMethodV =
    "__isomr_jni_call_short_method_v";
constexpr std::string_view kCallShortMethodA =
    "__isomr_jni_call_short_method_a";
constexpr std::string_view kCallIntMethod =
    "__isomr_jni_call_int_method";
constexpr std::string_view kCallIntMethodV =
    "__isomr_jni_call_int_method_v";
constexpr std::string_view kCallIntMethodA =
    "__isomr_jni_call_int_method_a";
constexpr std::string_view kCallLongMethod =
    "__isomr_jni_call_long_method";
constexpr std::string_view kCallLongMethodV =
    "__isomr_jni_call_long_method_v";
constexpr std::string_view kCallLongMethodA =
    "__isomr_jni_call_long_method_a";
constexpr std::string_view kCallFloatMethod =
    "__isomr_jni_call_float_method";
constexpr std::string_view kCallFloatMethodV =
    "__isomr_jni_call_float_method_v";
constexpr std::string_view kCallFloatMethodA =
    "__isomr_jni_call_float_method_a";
constexpr std::string_view kCallDoubleMethod =
    "__isomr_jni_call_double_method";
constexpr std::string_view kCallDoubleMethodV =
    "__isomr_jni_call_double_method_v";
constexpr std::string_view kCallDoubleMethodA =
    "__isomr_jni_call_double_method_a";
constexpr std::string_view kCallVoidMethod =
    "__isomr_jni_call_void_method";
constexpr std::string_view kCallVoidMethodV =
    "__isomr_jni_call_void_method_v";
constexpr std::string_view kCallVoidMethodA =
    "__isomr_jni_call_void_method_a";
constexpr std::string_view kDeleteLocalRef = "__isomr_jni_delete_local_ref";
constexpr std::string_view kIsSameObject = "__isomr_jni_is_same_object";
constexpr std::string_view kNewLocalRef = "__isomr_jni_new_local_ref";
constexpr std::string_view kGetObjectClass = "__isomr_jni_get_object_class";
constexpr std::string_view kIsInstanceOf = "__isomr_jni_is_instance_of";
constexpr std::string_view kNewGlobalRef = "__isomr_jni_new_global_ref";
constexpr std::string_view kDeleteGlobalRef = "__isomr_jni_delete_global_ref";
constexpr std::string_view kNewWeakGlobalRef =
    "__isomr_jni_new_weak_global_ref";
constexpr std::string_view kDeleteWeakGlobalRef =
    "__isomr_jni_delete_weak_global_ref";
constexpr std::string_view kCallStaticObjectMethod =
    "__isomr_jni_call_static_object_method";
constexpr std::string_view kCallStaticObjectMethodV =
    "__isomr_jni_call_static_object_method_v";
constexpr std::string_view kCallStaticObjectMethodA =
    "__isomr_jni_call_static_object_method_a";
constexpr std::string_view kCallStaticBooleanMethod =
    "__isomr_jni_call_static_boolean_method";
constexpr std::string_view kCallStaticBooleanMethodV =
    "__isomr_jni_call_static_boolean_method_v";
constexpr std::string_view kCallStaticBooleanMethodA =
    "__isomr_jni_call_static_boolean_method_a";
constexpr std::string_view kCallStaticByteMethod =
    "__isomr_jni_call_static_byte_method";
constexpr std::string_view kCallStaticByteMethodV =
    "__isomr_jni_call_static_byte_method_v";
constexpr std::string_view kCallStaticByteMethodA =
    "__isomr_jni_call_static_byte_method_a";
constexpr std::string_view kCallStaticCharMethod =
    "__isomr_jni_call_static_char_method";
constexpr std::string_view kCallStaticCharMethodV =
    "__isomr_jni_call_static_char_method_v";
constexpr std::string_view kCallStaticCharMethodA =
    "__isomr_jni_call_static_char_method_a";
constexpr std::string_view kCallStaticShortMethod =
    "__isomr_jni_call_static_short_method";
constexpr std::string_view kCallStaticShortMethodV =
    "__isomr_jni_call_static_short_method_v";
constexpr std::string_view kCallStaticShortMethodA =
    "__isomr_jni_call_static_short_method_a";
constexpr std::string_view kCallStaticIntMethod =
    "__isomr_jni_call_static_int_method";
constexpr std::string_view kCallStaticIntMethodV =
    "__isomr_jni_call_static_int_method_v";
constexpr std::string_view kCallStaticIntMethodA =
    "__isomr_jni_call_static_int_method_a";
constexpr std::string_view kCallStaticLongMethod =
    "__isomr_jni_call_static_long_method";
constexpr std::string_view kCallStaticLongMethodV =
    "__isomr_jni_call_static_long_method_v";
constexpr std::string_view kCallStaticLongMethodA =
    "__isomr_jni_call_static_long_method_a";
constexpr std::string_view kCallStaticFloatMethod =
    "__isomr_jni_call_static_float_method";
constexpr std::string_view kCallStaticFloatMethodV =
    "__isomr_jni_call_static_float_method_v";
constexpr std::string_view kCallStaticFloatMethodA =
    "__isomr_jni_call_static_float_method_a";
constexpr std::string_view kCallStaticDoubleMethod =
    "__isomr_jni_call_static_double_method";
constexpr std::string_view kCallStaticDoubleMethodV =
    "__isomr_jni_call_static_double_method_v";
constexpr std::string_view kCallStaticDoubleMethodA =
    "__isomr_jni_call_static_double_method_a";
constexpr std::string_view kCallStaticVoidMethod =
    "__isomr_jni_call_static_void_method";
constexpr std::string_view kCallStaticVoidMethodV =
    "__isomr_jni_call_static_void_method_v";
constexpr std::string_view kCallStaticVoidMethodA =
    "__isomr_jni_call_static_void_method_a";
constexpr std::string_view kThrowNew =
    "__isomr_jni_throw_new";
constexpr std::string_view kThrowThrowable =
    "__isomr_jni_throw";
constexpr std::string_view kExceptionOccurred =
    "__isomr_jni_exception_occurred";
constexpr std::string_view kExceptionDescribe =
    "__isomr_jni_exception_describe";
constexpr std::string_view kEnsureLocalCapacity =
    "__isomr_jni_ensure_local_capacity";
constexpr std::string_view kExceptionClear =
    "__isomr_jni_exception_clear";
constexpr std::string_view kFatalError = "__isomr_jni_fatal_error";
constexpr std::string_view kPushLocalFrame =
    "__isomr_jni_push_local_frame";
constexpr std::string_view kPopLocalFrame =
    "__isomr_jni_pop_local_frame";
constexpr std::string_view kRegisterNatives =
    "__isomr_jni_register_natives";
constexpr std::string_view kUnregisterNatives =
    "__isomr_jni_unregister_natives";
constexpr std::string_view kMonitorEnter = "__isomr_jni_monitor_enter";
constexpr std::string_view kMonitorExit = "__isomr_jni_monitor_exit";
constexpr std::string_view kGetJavaVm = "__isomr_jni_get_java_vm";
constexpr std::string_view kExceptionCheck =
    "__isomr_jni_exception_check";
constexpr std::string_view kVmDestroy = "__isomr_jvm_destroy";
constexpr std::string_view kVmAttach = "__isomr_jvm_attach";
constexpr std::string_view kVmDetach = "__isomr_jvm_detach";
constexpr std::string_view kVmGetEnv = "__isomr_jvm_get_env";

std::optional<float> NativeWindowsOutputVolume() {
#ifndef _WIN32
    // There is no Linux hardware-endpoint volume query here. App mixer
    // unity gain is not a measurement of the user's physical device.
    return std::nullopt;
#else
    const HRESULT initialization =
        CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    const bool uninitialize = SUCCEEDED(initialization);
    if (FAILED(initialization) && initialization != RPC_E_CHANGED_MODE)
        return std::nullopt;

    IMMDeviceEnumerator* enumerator = nullptr;
    IMMDevice* device = nullptr;
    IAudioEndpointVolume* endpoint = nullptr;
    float volume = 0.0f;
    HRESULT result = CoCreateInstance(
        __uuidof(MMDeviceEnumerator), nullptr, CLSCTX_INPROC_SERVER,
        __uuidof(IMMDeviceEnumerator),
        reinterpret_cast<void**>(&enumerator));
    if (SUCCEEDED(result))
        result = enumerator->GetDefaultAudioEndpoint(
            eRender, eMultimedia, &device);
    if (SUCCEEDED(result))
        result = device->Activate(
            __uuidof(IAudioEndpointVolume), CLSCTX_INPROC_SERVER, nullptr,
            reinterpret_cast<void**>(&endpoint));
    if (SUCCEEDED(result))
        result = endpoint->GetMasterVolumeLevelScalar(&volume);
    if (endpoint != nullptr) endpoint->Release();
    if (device != nullptr) device->Release();
    if (enumerator != nullptr) enumerator->Release();
    if (uninitialize) CoUninitialize();
    if (FAILED(result) || !std::isfinite(volume)) return std::nullopt;
    return std::clamp(volume, 0.0f, 1.0f);
#endif
}
constexpr std::string_view kVmAttachDaemon =
    "__isomr_jvm_attach_daemon";

constexpr std::int32_t kJniOk = 0;
constexpr std::int32_t kJniError = -1;
constexpr std::int32_t kJniDetached = -2;
constexpr std::int32_t kJniVersionError = -3;
constexpr std::uint32_t kJniVersion11 = 0x00010001U;
constexpr std::uint32_t kJniVersion12 = 0x00010002U;
constexpr std::uint32_t kJniVersion14 = 0x00010004U;
constexpr std::uint32_t kJniVersion16 = 0x00010006U;

// JNI reference-op census: [0]=NewGlobalRef, [1]=DeleteGlobalRef,
// [2]=DeleteLocalRef. Bounded periodic totals identify churn-bound
// phases (deserialization loops that marshal object refs per record).
std::atomic<std::uint64_t> ref_op_counts[3];
constexpr std::size_t kMaximumObjectArrayLength = 1024U * 1024U;

std::chrono::steady_clock::time_point UiTaskReadyAt(
    std::uint64_t delay_milliseconds) {
    const auto now = std::chrono::steady_clock::now();
    const auto maximum_delay = std::chrono::duration_cast<
        std::chrono::milliseconds>(
        std::chrono::steady_clock::time_point::max() - now);
    const auto bounded_delay = static_cast<std::chrono::milliseconds::rep>(
        std::min<std::uint64_t>(
            delay_milliseconds,
            static_cast<std::uint64_t>(maximum_delay.count())));
    return now + std::chrono::milliseconds(bounded_delay);
}

enum class CompatibilityReferenceKind {
    kClass,
    kObject,
    kString,
};

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

std::string NormalizeCompatibilityType(std::string_view type) {
    if (type.size() >= 2 && type.front() == 'L' && type.back() == ';')
        return std::string(type.substr(1, type.size() - 2));
    return std::string(type);
}

// Reference .type fields are stored inconsistently: NewStringUTF keeps the
// descriptor form "Ljava/lang/String;" while objects created through the
// compatibility path keep the normalized "java/lang/String". Normalize before
// comparing a stored reference type so either representation matches.
bool IsStringTypeName(std::string_view type) {
    return NormalizeCompatibilityType(type) == "java/lang/String";
}

bool ReceiverClassMatches(std::string_view receiver,
                          std::string_view declaring) {
    return armr_jni_matches(JniText(receiver), JniText(declaring), 0) != 0;
}

std::uint64_t AllocateCompatibilityReference(
    GuestHeap* heap, CompatibilityReferenceKind kind, std::string_view type,
    std::string_view value, std::string* error) {
    if (heap == nullptr) {
        SetError(error, "compatibility reference heap is invalid");
        return 0;
    }
    const auto allocation = armr_jni_allocate(
        heap->get(), static_cast<std::uint32_t>(kind), JniText(type), JniText(value));
    if (allocation == 0)
        SetError(error, "compatibility reference allocation failed");
    return allocation;
}

std::uint64_t AllocateJniReference(
    GuestHeap* heap, bool compatibility, CompatibilityReferenceKind kind,
    std::string_view type, std::string_view value, std::string* error) {
    if (compatibility)
        return AllocateCompatibilityReference(heap, kind, type, value, error);
    if (heap == nullptr) {
        SetError(error, "guest JNI reference heap is invalid");
        return 0;
    }
    const std::uint64_t allocation = heap->Callocate(1, 8);
    if (allocation == 0)
        SetError(error, "guest JNI reference allocation failed");
    return allocation;
}

constexpr std::array<std::pair<std::size_t, std::string_view>,8> kPrimitiveTypes{{
    {ARMR_ARRAY_BOOLEAN,"[Z"},{ARMR_ARRAY_BYTE,"[B"},{ARMR_ARRAY_CHAR,"[C"},
    {ARMR_ARRAY_SHORT,"[S"},{ARMR_ARRAY_INT,"[I"},{ARMR_ARRAY_LONG,"[J"},
    {ARMR_ARRAY_FLOAT,"[F"},{ARMR_ARRAY_DOUBLE,"[D"}
}};
std::size_t PrimitiveKind(std::string_view type) {
    for (const auto& [kind,name] : kPrimitiveTypes) if (type==name) return kind;
    return ARMR_ARRAY_ANY;
}
const char* PrimitiveDescriptor(std::size_t tag) {
    for (const auto& [kind,name] : kPrimitiveTypes) if (tag==kind) return name.data();
    return nullptr;
}

std::uint64_t JniResult(std::int32_t value) {
    return static_cast<std::uint32_t>(value);
}

bool IsSupportedVersion(std::uint64_t value) {
    const std::uint32_t version = static_cast<std::uint32_t>(value);
    return version == kJniVersion11 || version == kJniVersion12 ||
           version == kJniVersion14 || version == kJniVersion16;
}

// ISOMR_JNI_TRACE=1 logs each JNI env call to stderr so a protected loader's
// boot sequence (FindClass/GetMethodID/RegisterNatives/...) is visible.
bool JniTraceEnabled() {
    static const bool enabled = [] {
        return host::EnvFlag("ISOMR_JNI_TRACE");
    }();
    return enabled;
}

bool ReadGuestText(GuestAddressSpace* memory, std::uint64_t address,
                   std::string_view kind, std::string* text,
                   std::string* error) {
    std::uint64_t length = 0;
    if (memory == nullptr || text == nullptr || address == 0 ||
        !memory->BoundedStringLength(address, 1025, &length, error) ||
        length == 0 || length > 1024) {
        SetError(error, "guest JNI " + std::string(kind) +
                            " is invalid or too long");
        return false;
    }
    text->assign(static_cast<std::size_t>(length), '\0');
    if (memory->Read(address, text->data(), text->size())) return true;
    SetError(error, "guest JNI " + std::string(kind) +
                        " could not be read");
    return false;
}

bool IsBoundedMetadata(std::string_view value, std::size_t maximum) {
    return !value.empty() && value.size() <= maximum &&
           value.find('\0') == std::string_view::npos;
}

std::string ReturnType(std::string_view signature) {
    const std::size_t close = signature.find(')');
    return close != std::string_view::npos && close + 1 < signature.size()
               ? std::string(signature.substr(close + 1))
               : std::string();
}

bool IsFieldSignature(std::string_view signature) {
    return armr_jni_descriptor(JniText(signature), 0) != 0;
}

bool IsMethodSignature(std::string_view signature) {
    return armr_jni_descriptor(JniText(signature), 1) != 0;
}

using Aarch64VaList = ArmrJniVaList;
static_assert(sizeof(Aarch64VaList) == 32);

bool ReadGuestVaList(GuestAddressSpace* memory, std::uint64_t list_address,
                     Aarch64VaList* list, std::string* error) {
    if (memory == nullptr || list == nullptr || list_address == 0 ||
        !memory->Read(list_address, list, sizeof(*list))) {
        SetError(error, "guest JNI could not read the AArch64 va_list");
        return false;
    }
    if (!armr_jni_va_valid(list)) {
        SetError(error, "guest JNI AArch64 va_list is malformed");
        return false;
    }
    return true;
}

bool ReadGuestGeneralArgument(GuestAddressSpace* memory,
                              std::uint64_t list_address,
                              std::uint64_t* value,
                              std::string* error,
                              std::size_t argument_index = 0) {
    Aarch64VaList list{};
    if (value == nullptr ||
        !ReadGuestVaList(memory, list_address, &list, error))
        return false;
    const std::uint64_t source = armr_jni_general(&list, argument_index);
    if (source == 0 || !memory->Read(source, value, sizeof(*value))) {
        SetError(error,
                 "guest JNI could not read an AArch64 general argument");
        return false;
    }
    return true;
}

}  // namespace

GuestJni::GuestJni(GuestHeap* heap, GuestAddressSpace* address_space,
                   BionicThreadState* thread_state, BionicFileSystem* files,
                   GuestJniBackend* backend)
    : arrays_(armr_arrays_create(), armr_arrays_destroy),
      locals_(armr_locals_create(), armr_locals_destroy),
      policy_(backend ? armr_policy_create() : armr_policy_create_offline(),
              armr_policy_destroy),
      refs_(armr_refs_create(), armr_refs_destroy),
      monitors_(armr_monitors_create(), armr_monitors_destroy),
      heap_(heap), address_space_(address_space),
      thread_state_(thread_state), files_(files), backend_(backend) {
    if (!natives_ || !arrays_ || !locals_ || !policy_ || !refs_ || !monitors_ ||
        !method_references_.store || !field_references_.store)
        throw std::bad_alloc();
    if (!backend_) {
        const ArmrJavaAudioApiV1 api{
            [](std::uint32_t rate,std::uint32_t channels,std::uint32_t frames) noexcept -> std::uint64_t {
                try {
                    auto source=OpenHostAudioSource({rate,channels,16,16,HostAudioSampleKind::kSigned,false,frames},nullptr);
                    return reinterpret_cast<std::uintptr_t>(source.release());
                } catch(...) {return 0;}
            },
            [](std::uint64_t raw) noexcept {delete reinterpret_cast<HostAudioSource*>(static_cast<std::uintptr_t>(raw));},
            [](std::uint64_t raw,const std::uint8_t* bytes,std::size_t size,std::uint32_t wait) noexcept -> std::int32_t {
                return static_cast<std::int32_t>(reinterpret_cast<HostAudioSource*>(static_cast<std::uintptr_t>(raw))->Write(bytes,size,wait));
            },
            [](std::uint64_t raw,std::int32_t playing) noexcept {
                reinterpret_cast<HostAudioSource*>(static_cast<std::uintptr_t>(raw))->SetPlaying(playing!=0);
            },
            [](std::uint64_t raw) noexcept {reinterpret_cast<HostAudioSource*>(static_cast<std::uintptr_t>(raw))->Clear();},
            [](std::uint64_t raw) noexcept -> std::uint64_t {
                return reinterpret_cast<HostAudioSource*>(static_cast<std::uintptr_t>(raw))->PlayedFrames();
            },
            [](std::uint64_t raw) noexcept -> std::int32_t {
                return reinterpret_cast<HostAudioSource*>(static_cast<std::uintptr_t>(raw))->DeviceLost()?1:0;
            },
            [](std::uint64_t raw,std::int32_t mb,std::int32_t mute) noexcept -> std::int32_t {
                return reinterpret_cast<HostAudioSource*>(static_cast<std::uintptr_t>(raw))->SetVolume(static_cast<std::int16_t>(mb),mute!=0)?1:0;
            },
        };
        if(!armr_java_audio_configure_v1(refs_.get(),&api))throw std::bad_alloc();
        armr_java_audio_float_source_v1(refs_.get(),
            [](std::uint32_t rate,std::uint32_t channels,std::uint32_t frames) noexcept -> std::uint64_t {
                try {
                    auto source=OpenHostAudioSource({rate,channels,32,32,HostAudioSampleKind::kFloat,false,frames},nullptr);
                    return reinterpret_cast<std::uintptr_t>(source.release());
                } catch(...) { return 0; }
            });
        armr_java_audio_channel_gains_v1(refs_.get(),
            [](std::uint64_t raw, float left, float right) noexcept -> std::int32_t {
                return reinterpret_cast<HostAudioSource*>(static_cast<std::uintptr_t>(raw))->SetChannelGains(left, right);
            });
        armr_java_audio_output_properties_v1(refs_.get(), HostAudioOutputProperty);
        armr_java_media_codec_v1(refs_.get(), &native_vorbis::kApi);
    }
}

auto GuestJni::MemberTable::find(std::uint64_t address) const
    -> std::optional<Record> {
    ArmrMemberView view{};
    if (!armr_member_get(store.get(), address, &view)) return std::nullopt;
    const auto copy = [](ArmrJniText text) {
        return std::string(text.data, text.length);
    };
    return Record{address, MemberReference{
        view.identity, copy(view.type), copy(view.name), copy(view.signature),
        view.is_static != 0, view.backend}};
}

std::uint64_t GuestJni::MemberTable::id(
    const ArmrHeap* heap, std::uint64_t identity, std::string_view type,
    std::string_view name, std::string_view signature, bool is_static,
    std::uint64_t backend) const {
    return armr_member_id(store.get(), heap,
                          {identity, backend, is_static ? 1 : 0, JniText(type),
                           JniText(name), JniText(signature)});
}

GuestJni::~GuestJni() {
    armr_jni_vm_destroy(vm_tables_, heap_ ? heap_->get() : nullptr);
}

bool GuestJni::ConfigureCompatibility(GuestJniCompatibilityConfig config,
                                      std::string* error) {
    const std::lock_guard lock(mutex_);
    if (initialization_attempted_ || initialized_) {
        SetError(error,
                 "guest JNI compatibility must be configured before initialization");
        return false;
    }
    const bool has_package_name = !config.package_name.empty();
    const bool has_package_code_path = !config.package_code_path.empty();
    const bool has_package_version = !config.package_version.empty();
    const bool has_any_package =
        has_package_name || has_package_code_path || has_package_version;
    const bool has_complete_package =
        has_package_name && has_package_code_path && has_package_version;
    if ((has_any_package && !has_complete_package) ||
        (has_complete_package &&
         (!IsBoundedMetadata(config.package_name, 1024) ||
          !IsBoundedMetadata(config.package_code_path, 4096) ||
          !IsBoundedMetadata(config.package_version, 1024))) ||
        (!config.splash_removal_class.empty() &&
         !IsBoundedMetadata(config.splash_removal_class, 1024))) {
        SetError(error,
                 "guest JNI compatibility configuration is incomplete or invalid");
        return false;
    }
    // Install once at launch. Dispatch must never derive an app-specific
    // directory from ambient host state or from a stale previous package.
    if (!armr_java_configure_package(refs_.get(), JniText(config.package_name))) {
        SetError(error, "guest JNI compatibility package identifier is invalid");
        return false;
    }
    compatibility_ = std::move(config);
    return true;
}

bool GuestJni::SetResourceViewport(std::uint32_t width, std::uint32_t height) {
    const std::lock_guard lock(mutex_);
    return armr_java_resource_viewport(refs_.get(),width,height)!=0;
}

std::uint64_t GuestJni::Attachment() const {
    return thread_state_ ? thread_state_->CurrentErrnoAddress().value_or(0) : 0;
}

bool GuestJni::has_pending_thrown_exception() const {
    return armr_local_op(locals_.get(), ARMR_LOCAL_PENDING, Attachment(), 0) != 0;
}

bool GuestJni::RegisterImports(Aarch64ImportRegistry* imports,
                               std::string* error) {
    if (registration_attempted_) {
        SetError(error, "guest JNI import registration already attempted");
        return false;
    }
    registration_attempted_ = true;
    if (imports == nullptr || heap_ == nullptr || address_space_ == nullptr ||
        thread_state_ == nullptr || files_ == nullptr) {
        SetError(error, "guest JNI configuration is invalid");
        return false;
    }

    const auto get_version =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error, "guest JNI environment is invalid");
                return false;
            }
            if (backend_ != nullptr && backend_->GetVersion() == 0) {
                SetError(call_error, "desktop JVM version is unavailable");
                return false;
            }
            // Keep the Android-facing JNI contract stable even when HotSpot
            // supports a newer desktop JNI revision.
            (*registers)[0] = kJniVersion16;
            return true;
        };
    const auto find_class =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0]) ||
                (*registers)[1] == 0) {
                SetError(call_error,
                         "guest JNI FindClass arguments are invalid");
                return false;
            }
            std::string name;
            if (!ReadGuestText(address_space_, (*registers)[1],
                               "class name", &name, call_error))
                return false;
            if (JniTraceEnabled())
                std::fprintf(stderr, "ISOMR_JNI_TRACE FindClass name=%s\n",
                             name.c_str());
            GuestJniBackend::Handle backend_reference = 0;
            if (backend_ != nullptr &&
                !backend_->FindClass(name, &backend_reference, call_error))
                return false;
            if (backend_ != nullptr && backend_reference == 0) {
                (*registers)[0] = 0;
                return true;
            }
            const std::uint64_t reference = AllocateJniReference(
                heap_, backend_ == nullptr, CompatibilityReferenceKind::kClass,
                name, {}, call_error);
            if (reference == 0) {
                if (backend_reference != 0) {
                    std::string ignored;
                    (void)backend_->DeleteLocalRef(backend_reference,
                                                   &ignored);
                }
                SetError(call_error,
                         "guest JNI class reference allocation failed");
                return false;
            }
            const std::lock_guard lock(mutex_);
            class_references_.emplace(
                reference,
                ClassReference{reference, std::move(name),
                               backend_reference});
            TrackLocalReferenceLocked(reference);
            (*registers)[0] = reference;
            return true;
        };
    const auto register_natives =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI RegisterNatives environment is invalid");
                return false;
            }
            std::string class_type;
            {
                const std::lock_guard lock(mutex_);
                if (backend_ != nullptr) {
                    SetError(call_error,
                             "guest JNI RegisterNatives cannot expose AArch64 "
                             "targets to the desktop JVM");
                    return false;
                }
                const std::optional<std::string_view> type =
                    ClassTypeLocked((*registers)[1]);
                if (!type || !IsClassReferenceLocked((*registers)[1])) {
                    SetError(call_error,
                             "guest JNI RegisterNatives class is invalid");
                    return false;
                }
                class_type.assign(*type);
            }

            const std::int32_t count = static_cast<std::int32_t>(
                static_cast<std::uint32_t>((*registers)[3]));
            ArmrNativeBatch* raw = nullptr;
            const int result = armr_natives_stage(
                address_space_->get(), (*registers)[2], count, &raw);
            std::unique_ptr<ArmrNativeBatch, decltype(&armr_natives_discard)>
                batch(raw, armr_natives_discard);
            if (result < 0) {
                SetError(call_error,
                         "guest JNI RegisterNatives table or metadata is unreadable");
                return false;
            }
            if (!result) {
                (*registers)[0] = JniResult(kJniError);
                return true;
            }
            const std::lock_guard lock(mutex_);
            const std::optional<std::string_view> current_type =
                ClassTypeLocked((*registers)[1]);
            if (!current_type || *current_type != class_type ||
                !IsClassReferenceLocked((*registers)[1])) {
                SetError(call_error,
                         "guest JNI RegisterNatives class became invalid");
                return false;
            }
            const auto check_elf = [](void* context, std::uint64_t pc) -> int {
                auto* space = static_cast<GuestAddressSpace*>(context);
                return space && space->IsElfCodeAddress(pc);
            };
            (*registers)[0] = JniResult(armr_natives_commit_package(
                natives_.get(), refs_.get(), files_ ? files_->get() : nullptr,
                JniText(class_type), batch.get(), address_space_, check_elf)
                ? kJniOk : kJniError);
            return true;
        };
    const auto from_reflected = [this](bool field) {
        return [this,field](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"invalid JNI reflected-member environment"); return false;
            }
            const std::lock_guard lock(mutex_);
            if (!(*regs)[1]) { (*regs)[0]=0; return true; }
            const auto local=FindOwnedLocalObjectReferenceLocked((*regs)[1]);
            const auto global=global_object_references_.find((*regs)[1]);
            const bool has_local=local!=object_references_.end();
            if (!has_local && global==global_object_references_.end()) {
                SetError(error,"invalid reflected JNI object");return false;
            }
            const auto member_id=has_local?local->second.method_reference:global->second.method_reference;
            // Both local and global wrappers carry the original member token.
            // A Field is never a Method, even if its token numerically exists.
            const auto type=NormalizeCompatibilityType(has_local?local->second.type:global->second.type);
            if (field ? type!="java/lang/reflect/Field" :
                type!="java/lang/reflect/Method" && type!="java/lang/reflect/Constructor") {
                SetError(error,"reflected JNI member kind mismatch");return false;
            }
            const auto member=(field ? field_references_ : method_references_).find(member_id);
            if (!member) {SetError(error,"stale reflected JNI member");return false;}
            if (backend_) {
                const auto source=BackendReferenceLocked((*regs)[1]);
                std::uint64_t actual=0;
                if (!source || !*source || !member->second.backend ||
                    !backend_->FromReflected(*source,member->second.backend,field,&actual,error) ||
                    actual!=member->second.backend) return false;
            } else if (field) {
                SetError(error,"modeled arbitrary field reflection unavailable");return false;
            }
            (*regs)[0]=member_id; return true;
        };
    };
    const auto to_reflected = [this](bool field) {
        return [this,field](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"invalid JNI reflected-member environment");return false;
            }
            const std::lock_guard lock(mutex_);
            if (!(*regs)[2]) { (*regs)[0]=0; return true; }
            const auto type=ClassTypeLocked((*regs)[1]);
            const auto identity=ReferenceIdentityLocked((*regs)[1]);
            const auto member=(field ? field_references_ : method_references_).find((*regs)[2]);
            const bool is_static=static_cast<std::uint8_t>((*regs)[3])!=0;
            if (!type || !identity || !IsClassReferenceLocked((*regs)[1]) ||
                !member || member->second.class_type!=*type ||
                member->second.is_static!=is_static) {
                SetError(error,"invalid JNI reflected-member class/staticness");return false;
            }
            const std::string_view reflection_type=field ? "Ljava/lang/reflect/Field;" :
                member->second.name=="<init>" ? "Ljava/lang/reflect/Constructor;" :
                "Ljava/lang/reflect/Method;";
            GuestJniBackend::Handle real=0;
            if (backend_) {
                const auto cls=BackendReferenceLocked((*regs)[1]);
                if (!cls || !*cls || !member->second.backend ||
                    !backend_->ToReflected(*cls,member->second.backend,field,is_static,&real,error))
                    return false;
                if (!real) {(*regs)[0]=0;return true;}
            } else if (field || *identity!=member->second.class_identity) {
                SetError(error,"modeled arbitrary field reflection or wrong class unavailable");return false;
            }
            const auto handle=AllocateJniReference(heap_,backend_==nullptr,
                CompatibilityReferenceKind::kObject,reflection_type,{},error);
            if (!handle) {
                if(real){std::string ignored;(void)backend_->DeleteLocalRef(real,&ignored);}
                return false;
            }
            object_references_.emplace(handle,ObjectReference{handle,(*regs)[2],std::string(reflection_type),{},real});
            TrackLocalReferenceLocked(handle);(*regs)[0]=handle;return true;
        };
    };
    const auto from_reflected_method=from_reflected(false);
    const auto to_reflected_method=to_reflected(false);
    const auto unregister_natives =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI UnregisterNatives environment is invalid");
                return false;
            }
            const std::lock_guard lock(mutex_);
            if (backend_ != nullptr) {
                SetError(call_error,
                         "guest JNI UnregisterNatives cannot manage AArch64 "
                         "targets through the desktop JVM");
                return false;
            }
            const std::optional<std::string_view> class_type =
                ClassTypeLocked((*registers)[1]);
            if (!class_type || !IsClassReferenceLocked((*registers)[1])) {
                SetError(call_error,
                         "guest JNI UnregisterNatives class is invalid");
                return false;
            }
            (*registers)[0] = JniResult(armr_natives_remove(
                natives_.get(), JniText(*class_type)) ? kJniOk : kJniError);
            return true;
        };
    const auto get_static_method_id =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI GetStaticMethodID environment is invalid");
                return false;
            }
            std::string name;
            std::string signature;
            if (!ReadGuestText(address_space_, (*registers)[2],
                               "method name", &name, call_error) ||
                !ReadGuestText(address_space_, (*registers)[3],
                               "method signature", &signature,
                               call_error))
                return false;
            const std::lock_guard lock(mutex_);
            if (!IsClassReferenceLocked((*registers)[1]) &&
                !RecoverClassReferenceLocked((*registers)[1])) {
                char detail[192];
                std::snprintf(detail, sizeof(detail),
                              "guest JNI GetStaticMethodID class is invalid "
                              "class=0x%llx name=%s sig=%s",
                              static_cast<unsigned long long>(
                                  (*registers)[1]),
                              name.c_str(), signature.c_str());
                SetError(call_error, detail);
                return false;
            }
            const std::optional<std::uint64_t> class_identity =
                ReferenceIdentityLocked((*registers)[1]);
            const std::optional<std::string_view> class_type =
                ClassTypeLocked((*registers)[1]);
            if (!class_identity || !class_type) return false;
            if (const auto existing = method_references_.id(
                    nullptr, *class_identity, *class_type, name, signature, true)) {
                (*registers)[0] = existing;
                return true;
            }
            GuestJniBackend::Handle backend_method = 0;
            if (backend_ != nullptr) {
                const std::optional<GuestJniBackend::Handle> backend_class =
                    BackendReferenceLocked((*registers)[1]);
                if (!backend_class ||
                    !backend_->GetMethodId(*backend_class, name, signature,
                                           true, &backend_method,
                                           call_error))
                    return false;
                if (backend_method == 0) {
                    (*registers)[0] = 0;
                    return true;
                }
            }
            const auto reference = method_references_.id(
                heap_->get(), *class_identity, *class_type, name, signature,
                true, backend_method);
            if (reference == 0) {
                if (backend_method != 0) {
                    std::string ignored;
                    (void)backend_->DeleteMethod(backend_method, &ignored);
                }
                SetError(call_error,
                         "guest JNI method reference allocation failed");
                return false;
            }
            (*registers)[0] = reference;
            return true;
        };
    const auto get_static_field_id =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI GetStaticFieldID environment is invalid");
                return false;
            }
            std::string name;
            std::string signature;
            if (!ReadGuestText(address_space_, (*registers)[2],
                               "field name", &name, call_error) ||
                !ReadGuestText(address_space_, (*registers)[3],
                               "field signature", &signature,
                               call_error) ||
                !IsFieldSignature(signature)) {
                if (call_error == nullptr || call_error->empty())
                    SetError(call_error,
                             "guest JNI GetStaticFieldID signature is invalid");
                return false;
            }
            const std::lock_guard lock(mutex_);
            std::optional<std::uint64_t> class_identity =
                ReferenceIdentityLocked((*registers)[1]);
            std::optional<std::string_view> class_type =
                ClassTypeLocked((*registers)[1]);
            if ((!class_identity || !class_type ||
                 !IsClassReferenceLocked((*registers)[1])) &&
                !RecoverClassReferenceLocked((*registers)[1])) {
                char detail[192];
                std::snprintf(detail, sizeof(detail),
                              "guest JNI GetStaticFieldID class is invalid "
                              "class=0x%llx name=%s sig=%s",
                              static_cast<unsigned long long>(
                                  (*registers)[1]),
                              name.c_str(), signature.c_str());
                SetError(call_error, detail);
                return false;
            }
            if (!class_identity)
                class_identity = ReferenceIdentityLocked((*registers)[1]);
            if (!class_type) class_type = ClassTypeLocked((*registers)[1]);
            if (!class_identity || !class_type) return false;
            if (const auto existing = field_references_.id(
                    nullptr, *class_identity, *class_type, name, signature, true)) {
                (*registers)[0] = existing;
                return true;
            }
            GuestJniBackend::Handle backend_field = 0;
            if (backend_) {
                const auto source = BackendReferenceLocked((*registers)[1]);
                if (!source || !*source || !backend_->GetFieldId(*source, name, signature,
                        true, &backend_field, call_error)) return false;
                if (!backend_field) { (*registers)[0] = 0; return true; }
            }
            const auto reference = field_references_.id(
                heap_->get(), *class_identity, *class_type, name, signature, true, backend_field);
            if (reference == 0) {
                if (backend_field) {
                    std::string ignored;
                    (void)backend_->DeleteField(backend_field, &ignored);
                }
                SetError(call_error,
                         "guest JNI field reference allocation failed");
                return false;
            }
            (*registers)[0] = reference;
            return true;
        };
    const auto desktop_field_handler = [this](std::uint32_t result, bool write, bool is_static,
            Aarch64ImportRegistry::Registers* regs, std::string* error) {
        const auto member = field_references_.find((*regs)[2]);
        const auto receiver = BackendReferenceLocked((*regs)[1]);
        if (!member || !member->second.backend || member->second.is_static != is_static ||
            !receiver || !*receiver) {
            SetError(error, "invalid desktop JVM field or receiver");
            return false;
        }
        std::uint64_t value = 0;
        if (write) {
            value = result == ARMR_STATIC_FLOAT || result == ARMR_STATIC_DOUBLE
                ? regs->vector[0][0] : (*regs)[3];
            if (result == ARMR_STATIC_FIELD_OBJECT && value) {
                const auto source = BackendReferenceLocked(value);
                if (!source || !*source) {
                    SetError(error, "invalid desktop JVM field object value");
                    return false;
                }
                value = *source;
            }
        }
        std::uint64_t bits = 0;
        if (!backend_->Field({*receiver, member->second.backend, value, result,
                is_static ? 1u : 0u, write ? 1u : 0u}, &bits, error)) return false;
        if (write) { (*regs)[0] = 0; return true; }
        if (result == ARMR_STATIC_FIELD_OBJECT && bits) {
            const auto& type = member->second.signature;
            const auto ref = AllocateJniReference(heap_, false, CompatibilityReferenceKind::kObject,
                type, {}, error);
            if (!ref) {
                std::string ignored;
                (void)backend_->DeleteLocalRef(bits, &ignored);
                return false;
            }
            object_references_.emplace(ref, ObjectReference{ref, 0, type, {}, bits});
            TrackLocalReferenceLocked(ref);
            (*regs)[0] = ref;
        } else if (result == ARMR_STATIC_FLOAT || result == ARMR_STATIC_DOUBLE) {
            regs->vector[0][0] = bits;
            regs->vector[0][1] = 0;
        } else {
            (*regs)[0] = bits;
        }
        return true;
    };
    const auto static_field_handler = [this,desktop_field_handler](std::uint32_t result, bool write=false) {
        return [this,result,write,desktop_field_handler](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"invalid JNI static field environment");
                return false;
            }
            const std::lock_guard lock(mutex_);
            if (backend_) return desktop_field_handler(result,write,true,regs,error);
            if (write) {
                SetError(error,"arbitrary modeled static field writes are unavailable");
                return false;
            }
            const auto kind=result==ARMR_STATIC_FIELD_OBJECT?ARMR_JAVA_STATIC_OBJECT:
                result==ARMR_STATIC_FLOAT?ARMR_JAVA_FLOAT:
                result==ARMR_STATIC_DOUBLE?ARMR_JAVA_DOUBLE:
                result==ARMR_STATIC_LONG?ARMR_JAVA_LONG:
                result==ARMR_STATIC_BOOLEAN?ARMR_JAVA_BOOLEAN:ARMR_JAVA_INT;
            std::uint64_t bits=0;
            std::string type,data;
            const int status=armr_java_static_field(refs_.get(),field_references_.store.get(),
                locals_.get(),(*regs)[1],(*regs)[2],Attachment(),result,&bits,&type,&data,ReceiveJniText);
            if (status <= 0) {
                SetError(error,data.empty()?"unsupported or invalid JNI static field":data);
                return false;
            }
            return FinishJavaReplyLocked(status,kind,bits,type,data,regs,error).value_or(false);
        };
    };
    const auto get_static_object_field = static_field_handler(ARMR_STATIC_FIELD_OBJECT);
    const auto get_static_byte_field = static_field_handler(ARMR_STATIC_BYTE);
    const auto get_static_char_field = static_field_handler(ARMR_STATIC_CHAR);
    const auto get_static_short_field = static_field_handler(ARMR_STATIC_SHORT);
    const auto get_static_int_field = static_field_handler(ARMR_STATIC_INT);
    const auto get_static_long_field = static_field_handler(ARMR_STATIC_LONG);
    const auto get_static_float_field = static_field_handler(ARMR_STATIC_FLOAT);
    const auto get_static_double_field = static_field_handler(ARMR_STATIC_DOUBLE);
    const auto get_field_id =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI GetFieldID environment is invalid");
                return false;
            }
            std::string name;
            std::string signature;
            if (!ReadGuestText(address_space_, (*registers)[2],
                               "field name", &name, call_error) ||
                !ReadGuestText(address_space_, (*registers)[3],
                               "field signature", &signature,
                               call_error) ||
                !IsFieldSignature(signature)) {
                if (call_error == nullptr || call_error->empty())
                    SetError(call_error,
                             "guest JNI GetFieldID signature is invalid");
                return false;
            }
            const std::lock_guard lock(mutex_);
            std::optional<std::uint64_t> class_identity =
                ReferenceIdentityLocked((*registers)[1]);
            std::optional<std::string_view> class_type =
                ClassTypeLocked((*registers)[1]);
            if ((!class_identity || !class_type ||
                 !IsClassReferenceLocked((*registers)[1])) &&
                !RecoverClassReferenceLocked((*registers)[1])) {
                char detail[192];
                std::snprintf(detail, sizeof(detail),
                              "guest JNI GetFieldID class is invalid "
                              "class=0x%llx name=%s sig=%s",
                              static_cast<unsigned long long>(
                                  (*registers)[1]),
                              name.c_str(), signature.c_str());
                SetError(call_error, detail);
                return false;
            }
            if (!class_identity)
                class_identity =
                    ReferenceIdentityLocked((*registers)[1]);
            if (!class_type) class_type = ClassTypeLocked((*registers)[1]);
            if (!class_identity || !class_type) return false;
            if (const auto existing = field_references_.id(
                    nullptr, *class_identity, *class_type, name, signature, false)) {
                (*registers)[0] = existing;
                return true;
            }
            GuestJniBackend::Handle backend_field = 0;
            if (backend_) {
                const auto source = BackendReferenceLocked((*registers)[1]);
                if (!source || !*source || !backend_->GetFieldId(*source, name, signature,
                        false, &backend_field, call_error)) return false;
                if (!backend_field) { (*registers)[0] = 0; return true; }
            }
            const auto reference = field_references_.id(
                heap_->get(), *class_identity, *class_type, name, signature, false, backend_field);
            if (reference == 0) {
                if (backend_field) {
                    std::string ignored;
                    (void)backend_->DeleteField(backend_field, &ignored);
                }
                SetError(call_error,
                         "guest JNI field reference allocation failed");
                return false;
            }
            (*registers)[0] = reference;
            return true;
        };
    const auto instance_field_handler = [this,desktop_field_handler](std::uint32_t result, bool write) {
        return [this,result,write,desktop_field_handler](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"invalid JNI instance field environment");
                return false;
            }
            const std::lock_guard lock(mutex_);
            if (backend_) return desktop_field_handler(result,write,false,regs,error);
            const auto kind=write?ARMR_JAVA_VOID:
                result==ARMR_STATIC_FIELD_OBJECT?ARMR_JAVA_OBJECT:
                result==ARMR_STATIC_FLOAT?ARMR_JAVA_FLOAT:
                result==ARMR_STATIC_DOUBLE?ARMR_JAVA_DOUBLE:
                result==ARMR_STATIC_LONG?ARMR_JAVA_LONG:
                result==ARMR_STATIC_BOOLEAN?ARMR_JAVA_BOOLEAN:ARMR_JAVA_INT;
            const auto input=write && (result==ARMR_STATIC_FLOAT || result==ARMR_STATIC_DOUBLE)
                ? regs->vector[0][0] : (*regs)[3];
            const ArmrJavaRequest request{(*regs)[2],(*regs)[1],input,Attachment(),result};
            std::uint64_t bits=0;std::string type,data;
            const int status=armr_java_instance_field(refs_.get(),field_references_.store.get(),
                locals_.get(),files_?files_->get():nullptr,request,write,&bits,&type,&data,ReceiveJniText);
            if (status <= 0) {
                SetError(error,data.empty()?"unsupported or invalid JNI instance field":data);
                return false;
            }
            return FinishJavaReplyLocked(status,kind,bits,type,data,regs,error).value_or(false);
        };
    };
    const auto get_object_field = instance_field_handler(ARMR_STATIC_FIELD_OBJECT,false);
    const auto get_boolean_field = instance_field_handler(ARMR_STATIC_BOOLEAN,false);
    const auto get_int_field = instance_field_handler(ARMR_STATIC_INT,false);
    const auto get_long_field = instance_field_handler(ARMR_STATIC_LONG,false);
    const auto get_float_field = instance_field_handler(ARMR_STATIC_FLOAT,false);
    const auto get_double_field = instance_field_handler(ARMR_STATIC_DOUBLE,false);
    const auto set_int_field = instance_field_handler(ARMR_STATIC_INT,true);
    const auto set_float_field = instance_field_handler(ARMR_STATIC_FLOAT,true);
    const auto get_method_id =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI GetMethodID environment is invalid");
                return false;
            }
            std::string name;
            std::string signature;
            if (!ReadGuestText(address_space_, (*registers)[2],
                               "method name", &name, call_error) ||
                !ReadGuestText(address_space_, (*registers)[3],
                               "method signature", &signature,
                               call_error))
                return false;
            const std::lock_guard lock(mutex_);
            if (!IsClassReferenceLocked((*registers)[1]) &&
                !RecoverClassReferenceLocked((*registers)[1])) {
                char detail[192];
                std::snprintf(detail, sizeof(detail),
                              "guest JNI GetMethodID class is invalid "
                              "class=0x%llx name=%s sig=%s",
                              static_cast<unsigned long long>(
                                  (*registers)[1]),
                              name.c_str(), signature.c_str());
                SetError(call_error, detail);
                return false;
            }
            const std::optional<std::uint64_t> class_identity =
                ReferenceIdentityLocked((*registers)[1]);
            const std::optional<std::string_view> class_type =
                ClassTypeLocked((*registers)[1]);
            if (!class_identity || !class_type) return false;
            if (JniTraceEnabled())
                std::fprintf(stderr,
                    "ISOMR_CTR_GETMETHOD class=%s name=%s sig=%s\n",
                    std::string(*class_type).c_str(), name.c_str(),
                    signature.c_str());
            if (const auto existing = method_references_.id(
                    nullptr, *class_identity, *class_type, name, signature, false)) {
                (*registers)[0] = existing;
                return true;
            }
            GuestJniBackend::Handle backend_method = 0;
            if (backend_ != nullptr) {
                const std::optional<GuestJniBackend::Handle> backend_class =
                    BackendReferenceLocked((*registers)[1]);
                if (!backend_class ||
                    !backend_->GetMethodId(*backend_class, name, signature,
                                           false, &backend_method,
                                           call_error))
                    return false;
                if (backend_method == 0) {
                    (*registers)[0] = 0;
                    return true;
                }
            }
            const auto reference = method_references_.id(
                heap_->get(), *class_identity, *class_type, name, signature,
                false, backend_method);
            if (reference == 0) {
                if (backend_method != 0) {
                    std::string ignored;
                    (void)backend_->DeleteMethod(backend_method, &ignored);
                }
                SetError(call_error,
                         "guest JNI method reference allocation failed");
                return false;
            }
            RecordHttpObservationEventLocked(
                HttpObservationEventKind::kMethodLookup, *class_type,
                name, signature);
            (*registers)[0] = reference;
            return true;
        };
    const auto exception_clear =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error, "guest JNI environment is invalid");
                return false;
            }
            if (backend_ == nullptr) {
                const std::lock_guard lock(mutex_);
                armr_local_op(locals_.get(), ARMR_LOCAL_CLEAR, Attachment(), 0);
                MirrorPendingExceptionLocked();
            }
            return backend_ == nullptr || backend_->ExceptionClear(call_error);
        };
    const auto throw_new =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error, "guest JNI environment is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                SetError(call_error,
                         "guest JNI ThrowNew is unavailable with an active backend");
                return false;
            }
            std::string message;
            if ((*registers)[2] != 0 &&
                !ReadGuestText(address_space_, (*registers)[2], "throw-new",
                               &message, call_error)) {
                return false;
            }
            const std::lock_guard lock(mutex_);
            const auto type = ClassTypeLocked((*registers)[1]);
            if (!type || !armr_local_throw(locals_.get(), Attachment(),
                                           JniText(*type), JniText(message), 0)) {
                SetError(call_error, "guest JNI ThrowNew class is invalid");
                return false;
            }
            MirrorPendingExceptionLocked();
            std::fprintf(stdout, "ISOMR_CTR_THROWNEW type=%s message=%s\n",
                         std::string(*type).c_str(), message.c_str());
            (*registers)[0] = 0;
            return true;
        };
    const auto throw_throwable =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error, "guest JNI environment is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                SetError(call_error,
                         "guest JNI Throw is unavailable with an active backend");
                return false;
            }
            const std::lock_guard lock(mutex_);
            const auto handle = (*registers)[1];
            const auto local = FindOwnedLocalObjectReferenceLocked(handle);
            const auto global = global_object_references_.find(handle);
            const auto raise = [&](const auto& object) {
                return armr_local_throw(locals_.get(), Attachment(),
                    JniText(object.type), JniText(object.string_value), object.identity);
            };
            if (!(local != object_references_.end() ? raise(local->second)
                  : global != global_object_references_.end() && raise(global->second))) {
                SetError(call_error, "guest JNI Throw object is invalid");
                return false;
            }
            MirrorPendingExceptionLocked();
            (*registers)[0] = 0;
            return true;
        };
    const auto exception_occurred =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI ExceptionOccurred environment is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                SetError(call_error,
                         "guest JNI ExceptionOccurred is unavailable with an active backend");
                return false;
            }
            {
                const std::lock_guard lock(mutex_);
                std::string type;
                std::string message;
                std::uint64_t identity = 0;
                const auto thread = Attachment();
                (*registers)[0] = 0;
                if (!has_pending_thrown_exception()) return true;
                if (!armr_local_exception(locals_.get(), thread, &type, &message,
                                          &identity, ReceiveJniText)) {
                    SetError(call_error, "guest JNI pending exception copy failed");
                    return false;
                }
                // Each query returns a fresh local alias. Deleting that alias
                // must not clear or invalidate the pending throwable.
                const auto reference = AllocateCompatibilityReference(
                    heap_, CompatibilityReferenceKind::kObject, type, message, call_error);
                if (!reference) return false;
                if (!identity) {
                    identity = reference;
                    armr_local_op(locals_.get(), ARMR_LOCAL_BIND, thread, identity);
                }
                object_references_.emplace(reference,
                    ObjectReference{identity, 0, type, message, 0});
                TrackLocalReferenceLocked(reference);
                (*registers)[0] = reference;
                std::fprintf(stdout, "ISOMR_CTR_EXC_OCCURRED ref=0x%llx type=%s\n",
                             static_cast<unsigned long long>(reference), type.c_str());
            }
            return true;
        };
    const auto exception_describe =
        [this](Aarch64ImportRegistry::Registers* regs, std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0]) || backend_) {
                SetError(error, "JNI ExceptionDescribe needs the compatibility VM");
                return false;
            }
            const std::lock_guard lock(mutex_);
            const auto thread = Attachment();
            if (!has_pending_thrown_exception()) return true;
            std::string type, message;
            std::uint64_t identity = 0;
            if (!armr_local_exception(locals_.get(), thread, &type, &message,
                                      &identity, ReceiveJniText)) {
                SetError(error, "cannot describe the guest exception");
                return false;
            }
            // The pure compatibility VM has no Java stack trace to report.
            // Do not let arbitrary guest control characters rewrite host logs.
            const auto visible = [](std::string& value) {
                for (char& ch : value)
                    if (static_cast<unsigned char>(ch) < 32 || ch == 127) ch = ' ';
            };
            visible(type);
            visible(message);
            std::fprintf(stderr, "ARMR_GUEST_EXCEPTION %s: %s\n", type.c_str(), message.c_str());
            // JNI ExceptionDescribe clears the pending exception as a side effect.
            armr_local_op(locals_.get(), ARMR_LOCAL_CLEAR, thread, 0);
            MirrorPendingExceptionLocked();
            return true;
        };
    const auto ensure_local_capacity =
        [this](Aarch64ImportRegistry::Registers* regs, std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0]) || backend_) {
                SetError(error, "JNI EnsureLocalCapacity needs the compatibility VM");
                return false;
            }
            const auto thread = Attachment();
            if (!thread) {
                SetError(error, "JNI EnsureLocalCapacity thread is not attached");
                return false;
            }
            const std::lock_guard lock(mutex_);
            const auto requested = static_cast<std::int32_t>((*regs)[1]);
            if (requested < 0) {
                (*regs)[0] = JniResult(kJniError);
                return true;
            }
            if (!armr_local_op(locals_.get(), ARMR_LOCAL_ENSURE, thread,
                               static_cast<std::uint32_t>(requested))) {
                if (!has_pending_thrown_exception() && !armr_local_throw(
                        locals_.get(), thread, JniText("java/lang/OutOfMemoryError"),
                        JniText("JNI local reference capacity unavailable"), 0)) {
                    SetError(error, "cannot report local reference reservation failure");
                    return false;
                }
                MirrorPendingExceptionLocked();
                (*regs)[0] = JniResult(kJniError);
            } else {
                (*regs)[0] = JniResult(kJniOk);
            }
            return true;
        };
    const auto push_local_frame =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI PushLocalFrame environment is invalid");
                return false;
            }
            const auto thread = Attachment();
            if (!thread) {
                SetError(call_error, "guest JNI PushLocalFrame thread is not attached");
                return false;
            }
            const std::lock_guard lock(mutex_);
            (*registers)[0] = JniResult(armr_local_op(
                locals_.get(), ARMR_LOCAL_PUSH, thread, (*registers)[1])
                ? kJniOk : kJniError);
            return true;
        };
    const auto delete_local_ref =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            ref_op_counts[2].fetch_add(1, std::memory_order_relaxed);
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI DeleteLocalRef environment is invalid");
                return false;
            }
            return DeleteLocalReference((*registers)[1], call_error);
        };
    // The Rust store owns JNI identity, aliases and attachment-local frames.
    // Only real VM calls cross this host bridge; guest handles never expose JVM pointers.
    const auto new_reference = [this](std::uint32_t kind) {
        return [this, kind](Aarch64ImportRegistry::Registers* registers, std::string* error) {
            if (!registers || !IsCurrentEnvironment((*registers)[0])) {
                SetError(error, "guest JNI new reference environment is invalid");
                return false;
            }
            const auto source = (*registers)[1];
            if (!source) { (*registers)[0] = 0; return true; }
            if (kind != 1) ref_op_counts[0].fetch_add(1, std::memory_order_relaxed);
            const std::lock_guard lock(mutex_);
            const auto thread = Attachment();
            GuestJniBackend::Handle backend_ref = 0;
            if (backend_) {
                const auto old = BackendReferenceLocked(source);
                if (!old || !*old) {
                    SetError(error, "guest JNI source reference is unavailable to this thread");
                    return false;
                }
                const bool created = kind == 1 ? backend_->NewLocalRef(*old, &backend_ref, error) :
                    kind == 2 ? backend_->NewGlobalRef(*old, &backend_ref, error) :
                                backend_->NewWeakGlobalRef(*old, &backend_ref, error);
                if (!created) return false;
                if (!backend_ref) { (*registers)[0] = 0; return true; }
            }
            auto reference = armr_jni_alias(refs_.get(), locals_.get(), heap_->get(),
                                            thread, source, kind, backend_ref);
            if (!reference) {
                if (backend_ref) {
                    std::string ignored;
                    if (kind == 1) backend_->DeleteLocalRef(backend_ref, &ignored);
                    else backend_->DeleteGlobalRef(backend_ref, &ignored);
                }
                SetError(error, "guest JNI source is invalid or reference allocation failed");
                return false;
            }
            (*registers)[0] = reference;
            return true;
        };
    };
    const auto direct_buffer = [this](std::uint32_t slot) {
        return [this,slot](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"guest JNI NIO buffer environment is invalid");
                return false;
            }
            // A desktop JVM cannot read a guest VA. Never use NewDirectByteBuffer
            // on the Opt-in backend with a cast of the guest integer.
            if (backend_) { (*regs)[0] = slot == 231 ? UINT64_MAX : 0; return true; }
            const std::lock_guard lock(mutex_);
            (*regs)[0] = armr_jni_direct_buffer(refs_.get(),locals_.get(),heap_->get(),Attachment(),slot,(*regs)[1],(*regs)[2]);
            return true;
        };
    };
    const auto get_object_ref_type =
        [this](Aarch64ImportRegistry::Registers* regs, std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error, "guest JNI GetObjectRefType environment is invalid");
                return false;
            }
            const std::lock_guard lock(mutex_);
            (*regs)[0] = armr_jni_ref_type(refs_.get(), locals_.get(), Attachment(), (*regs)[1]);
            return true;
        };
    const auto delete_global_ref = [this](std::uint32_t kind) {
        return [this, kind](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            const uint64_t dele =
                ref_op_counts[1].fetch_add(1, std::memory_order_relaxed) + 1;
            const uint64_t total =
                dele + ref_op_counts[0].load(std::memory_order_relaxed) +
                ref_op_counts[2].load(std::memory_order_relaxed);
            if (total % 200000 == 0) {
                std::fprintf(stderr,
                             "ISOMR_REF_OPS n=%llu new=%llu dele=%llu "
                             "delloc=%llu\n",
                             static_cast<unsigned long long>(total),
                             static_cast<unsigned long long>(
                                 ref_op_counts[0].load()),
                             static_cast<unsigned long long>(
                                 ref_op_counts[1].load()),
                             static_cast<unsigned long long>(
                                 ref_op_counts[2].load()));
                std::fflush(stderr);
            }
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI DeleteGlobalRef environment is invalid");
                return false;
            }
            const std::uint64_t reference = (*registers)[1];
            if (reference == 0) return true;
            const std::lock_guard lock(mutex_);
            if (armr_jni_ref_type(refs_.get(), locals_.get(), Attachment(), reference) != kind) {
                SetError(call_error, "guest JNI global reference kind mismatch");
                return false;
            }
            const auto object = global_object_references_.find(reference);
            if (object != global_object_references_.end()) {
                const std::uint64_t identity = object->second.identity;
                if (backend_ != nullptr &&
                    !backend_->DeleteGlobalRef(object->second.backend,
                                               call_error))
                    return false;
                if (!heap_->Release(reference, call_error)) return false;
                global_object_references_.erase(object);
                queued_message_arguments_.erase(reference);
                return ReclaimLocked(identity, call_error);
            }
            const auto class_reference =
                global_class_references_.find(reference);
            if (class_reference != global_class_references_.end()) {
                if (backend_ != nullptr &&
                    !backend_->DeleteGlobalRef(class_reference->second.backend,
                                               call_error))
                    return false;
                if (!heap_->Release(reference, call_error)) return false;
                global_class_references_.erase(class_reference);
                return true;
            }
            SetError(call_error,
                     "guest JNI DeleteGlobalRef reference is invalid");
            return false;
        };
    };
    const auto is_same_object =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI IsSameObject environment is invalid");
                return false;
            }
            const std::uint64_t left = (*registers)[1];
            const std::uint64_t right = (*registers)[2];
            const std::lock_guard lock(mutex_);
            const std::optional<std::uint64_t> left_identity =
                ReferenceIdentityLocked(left);
            const std::optional<std::uint64_t> right_identity =
                ReferenceIdentityLocked(right);
            if (!left_identity || !right_identity) {
                SetError(call_error,
                         "guest JNI IsSameObject reference is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                const std::optional<GuestJniBackend::Handle> left_backend =
                    BackendReferenceLocked(left);
                const std::optional<GuestJniBackend::Handle> right_backend =
                    BackendReferenceLocked(right);
                bool same = false;
                if (!left_backend || !right_backend ||
                    !backend_->IsSameObject(*left_backend, *right_backend,
                                            &same, call_error))
                    return false;
                (*registers)[0] = same ? 1 : 0;
            } else {
                (*registers)[0] = *left_identity == *right_identity ? 1 : 0;
            }
            if (call_error != nullptr) {
                const auto describe_reference = [this](std::uint64_t value) {
                    if (value == 0) return std::string("null");
                    if (class_references_.contains(value))
                        return std::string("local-class");
                    if (global_class_references_.contains(value))
                        return std::string("global-class");
                    const auto local_object = object_references_.find(value);
                    if (local_object != object_references_.end())
                        return std::string(
                            IsStringTypeName(local_object->second.type)
                                ? "local-string"
                                : "local-object");
                    const auto global_object =
                        global_object_references_.find(value);
                    if (global_object != global_object_references_.end())
                        return std::string(
                            IsStringTypeName(global_object->second.type)
                                ? "global-string"
                                : "global-object");
                    return std::string("unknown");
                };
                *call_error =
                    "trace:jni-same-left-" +
                    describe_reference(left) +
                    "-right-" +
                    describe_reference(right) + "-handle-" +
                    (left == right ? "same" : "different") + "-result-" +
                    ((*registers)[0] == 0 ? "false" : "true");
            }
            return true;
        };
    const auto get_object_class =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI GetObjectClass environment is invalid");
                return false;
            }
            const std::lock_guard lock(mutex_);
            std::string type;
            const std::optional<std::string_view> object_type =
                ObjectTypeLocked((*registers)[1]);
            if (object_type) {
                type.assign(*object_type);
            } else if (IsClassReferenceLocked((*registers)[1])) {
                type = "Ljava/lang/Class;";
            } else {
                // Untracked object (raw heap block used as thiz by the
                // surface natives): return a generic Object class ref.
                const std::uint64_t generic_class =
                    AllocateCompatibilityReference(
                        heap_, CompatibilityReferenceKind::kClass,
                        "Ljava/lang/Object;", {}, call_error);
                if (generic_class == 0) return false;
                class_references_.emplace(
                    generic_class,
                    ClassReference{generic_class, "Ljava/lang/Object;", 0});
                TrackLocalReferenceLocked(generic_class);
                (*registers)[0] = generic_class;
                return true;
            }
            GuestJniBackend::Handle backend_reference = 0;
            if (backend_ != nullptr) {
                const std::optional<GuestJniBackend::Handle> backend_object =
                    BackendReferenceLocked((*registers)[1]);
                if (!backend_object ||
                    !backend_->GetObjectClass(*backend_object,
                                              &backend_reference,
                                              call_error))
                    return false;
                if (backend_reference == 0) {
                    (*registers)[0] = 0;
                    return true;
                }
            }
            const std::uint64_t reference = AllocateJniReference(
                heap_, backend_ == nullptr, CompatibilityReferenceKind::kClass,
                type, {}, call_error);
            if (reference == 0) {
                if (backend_reference != 0) {
                    std::string ignored;
                    (void)backend_->DeleteLocalRef(backend_reference,
                                                   &ignored);
                }
                SetError(call_error,
                         "guest JNI class reference allocation failed");
                return false;
            }
            class_references_.emplace(
                reference,
                ClassReference{reference, std::move(type),
                               backend_reference});
            TrackLocalReferenceLocked(reference);
            (*registers)[0] = reference;
            return true;
        };
    const auto desktop_constructor =
        [this](Aarch64ImportRegistry::Registers* regs, bool array, std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error, "guest JNI constructor environment is invalid");
                return false;
            }
            const std::lock_guard lock(mutex_);
            const auto method = method_references_.find((*regs)[2]);
            if (method == method_references_.end() || !method->second.backend) {
                SetError(error, "guest JNI constructor method is invalid");
                return false;
            }
            return backend_->Construct(refs_.get(), locals_.get(), heap_->get(), address_space_->get(),
                                       {Attachment(), (*regs)[1], method->second.backend,
                                        (*regs)[3], array ? 1U : 0U}, &(*regs)[0], error);
        };
    const auto try_modeled_constructor =
        [this](Aarch64ImportRegistry::Registers* regs, bool array, std::string* error)
                -> std::optional<bool> {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error, "invalid JNI modeled constructor environment");
                return false;
            }
            const std::lock_guard lock(mutex_);
            std::uint64_t result = 0;
            const auto rc = armr_java_value_new(refs_.get(), locals_.get(), heap_->get(),
                method_references_.store.get(), address_space_->get(), Attachment(),
                (*regs)[1], (*regs)[2], (*regs)[3], array, &result);
            if (rc == 0) return std::nullopt;
            if (rc != 1) {
                SetError(error, "invalid or unsupported JNI modeled constructor");
                return false;
            }
            (*regs)[0] = result;
            return true;
        };
    const auto new_object_v =
        [this, desktop_constructor, try_modeled_constructor](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI NewObjectV environment is invalid");
                return false;
            }
            if (backend_) return desktop_constructor(registers, false, call_error);
            if (const auto geometry = try_modeled_constructor(registers, false, call_error))
                return *geometry;

            if ((*registers)[3] == 0) {
                SetError(call_error,
                         "guest JNI NewObjectV va_list is invalid");
                return false;
            }
            std::array<std::uint8_t, 32> arguments{};
            if (!address_space_->Read((*registers)[3], arguments.data(),
                                      arguments.size())) {
                SetError(call_error,
                         "guest JNI NewObjectV va_list is invalid");
                return false;
            }
            const std::lock_guard lock(mutex_);
            const auto local_class =
                FindOwnedLocalClassReferenceLocked((*registers)[1]);
            const auto global_class =
                global_class_references_.find((*registers)[1]);
            if (local_class == class_references_.end() &&
                global_class == global_class_references_.end()) {
                SetError(call_error,
                         "guest JNI NewObjectV class is invalid");
                return false;
            }
            const std::optional<std::uint64_t> class_identity =
                ReferenceIdentityLocked((*registers)[1]);
            const auto method = method_references_.find((*registers)[2]);
            // A jmethodID is shared across jclass instances of the same
            // class, so match on class_type, not the per-instance identity.
            const std::optional<std::string_view> call_class_type =
                ClassTypeLocked((*registers)[1]);
            const bool class_matches =
                method != method_references_.end() && class_identity &&
                (method->second.class_identity == *class_identity ||
                 (call_class_type &&
                  ReceiverClassMatches(method->second.class_type,
                                       *call_class_type)));
            if (!class_identity || method == method_references_.end() ||
                !class_matches ||
                method->second.is_static ||
                method->second.name != "<init>" ||
                !method->second.signature.starts_with('(') ||
                ReturnType(method->second.signature) != "V") {
                char detail[320];
                std::snprintf(
                    detail, sizeof(detail),
                    "guest JNI NewObjectV constructor is invalid "
                    "class=0x%llx mid=0x%llx class_id=%d method_found=%d "
                    "class_matches=%d is_static=%d name=%s sig=%s "
                    "method_class=%s call_class=%s",
                    static_cast<unsigned long long>((*registers)[1]),
                    static_cast<unsigned long long>((*registers)[2]),
                    class_identity ? 1 : 0,
                    method != method_references_.end() ? 1 : 0,
                    class_matches ? 1 : 0,
                    method != method_references_.end() &&
                            method->second.is_static
                        ? 1
                        : 0,
                    method != method_references_.end()
                        ? method->second.name.c_str()
                        : "?",
                    method != method_references_.end()
                        ? method->second.signature.c_str()
                        : "?",
                    method != method_references_.end()
                        ? method->second.class_type.c_str()
                        : "?",
                    call_class_type ? std::string(*call_class_type).c_str()
                                    : "?");
                SetError(call_error, detail);
                return false;
            }
            const std::string& type =
                local_class != class_references_.end()
                    ? local_class->second.type
                    : global_class->second.type;
            std::array<std::uint64_t, 4> observed_arguments{};
            if (method->second.class_type ==
                    "com/king/http/HttpManager" &&
                method->second.signature == "(JJIZ)V") {
                for (std::size_t index = 0;
                     index < observed_arguments.size(); ++index) {
                    std::string ignored;
                    if (!ReadGuestGeneralArgument(
                            address_space_, (*registers)[3],
                            &observed_arguments[index], &ignored, index)) {
                        observed_arguments = {};
                        break;
                    }
                }
            }
            RecordHttpObservationEventLocked(
                HttpObservationEventKind::kConstructor,
                method->second.class_type, method->second.name,
                method->second.signature, observed_arguments);
            if (NormalizeCompatibilityType(type) == "java/io/File" ||
                NormalizeCompatibilityType(type) == "java/util/Scanner") {
                if (const auto handled = TryJavaCallLocked(
                        ARMR_JAVA_NEW_OBJECT, registers, call_error))
                    return *handled;
            }
            const std::uint64_t reference = AllocateCompatibilityReference(
                heap_, CompatibilityReferenceKind::kObject, type, {},
                call_error);
            if (reference == 0) {
                SetError(call_error,
                         "guest JNI object reference allocation failed");
                return false;
            }
            object_references_.emplace(
                reference,
                ObjectReference{reference, (*registers)[2], type, {}, 0});
            if (NormalizeCompatibilityType(type) == "android/os/Handler" &&
                method->second.signature.find(
                    "Landroid/os/Handler$Callback;") !=
                    std::string::npos) {
                // Unity's SwappyDisplayManager binds a HandlerThread looper
                // Handler with a JNIBridge proxy implementing
                // Handler.Callback; remember it so obtainMessage/sendToTarget
                // can deliver the wakeup to the peer.
                const std::string& sig = method->second.signature;
                std::size_t position = 0;
                std::size_t callback_index = 0;
                bool found_callback = false;
                const std::size_t open = sig.find('(');
                for (std::size_t at = open + 1; at < sig.size() &&
                                               sig[at] != ')'; ++position) {
                    if (sig.compare(
                            at, std::string("Landroid/os/Handler$Callback;")
                                    .size(),
                            "Landroid/os/Handler$Callback;") == 0) {
                        callback_index = position;
                        found_callback = true;
                        break;
                    }
                    // Advance past this argument's type descriptor; every
                    // branch must move `at` forward or the walk spins.
                    while (at < sig.size() && sig[at] == '[') ++at;
                    if (at < sig.size() && sig[at] == 'L') {
                        const std::size_t end = sig.find(';', at);
                        at = end == std::string::npos ? sig.size() : end + 1;
                    } else {
                        ++at;
                    }
                }
                if (found_callback) {
                    std::uint64_t callback = 0;
                    std::string ignored;
                    if (ReadGuestGeneralArgument(address_space_,
                                                 (*registers)[3], &callback,
                                                 &ignored, callback_index) &&
                        callback != 0) {
                        const auto identity =
                            ReferenceIdentityLocked(callback);
                        const auto proxy =
                            identity
                                ? interface_proxies_.find(*identity)
                                : interface_proxies_.end();
                        if (proxy != interface_proxies_.end() && proxy->second.native_handle &&
                            std::ranges::any_of(proxy->second.interfaces, [](const auto& iface) {
                                return NormalizeCompatibilityType(iface) == "android/os/Handler$Callback";
                            })) {
                            handler_callbacks_.emplace(
                                reference, proxy->second.native_handle);
                            if (call_error != nullptr)
                                *call_error =
                                    "trace:jni-handler-bound";
                        } else if (call_error != nullptr)
                            *call_error =
                                "trace:jni-handler-callback-not-proxy";
                    }
                }
            }
            if (NormalizeCompatibilityType(type) ==
                    "com/google/androidgamesdk/ChoreographerCallback" &&
                method->second.signature == "(J)V") {
                // Swappy constructs its frame callback with the native
                // pacer handle; remember it so the launcher can deliver
                // nOnChoreographer(cookie, frameTimeNanos) vsync ticks.
                std::uint64_t cookie = 0;
                std::string ignored;
                if (ReadGuestGeneralArgument(address_space_, (*registers)[3],
                                             &cookie, &ignored, 0) &&
                    cookie != 0) {
                    choreographer_callbacks_.push_back({reference, cookie});
                }
            }
            if (NormalizeCompatibilityType(type) ==
                "android/app/AlertDialog$Builder") {
                alert_dialog_builders_.emplace(
                    reference, AlertDialogBuilderStorage{});
            }
            TrackLocalReferenceLocked(reference);
            (*registers)[0] = reference;
            return true;
        };
    const auto string_slot = [this](std::uint32_t slot) {
        return [this, slot](Aarch64ImportRegistry::Registers* registers,
                            std::string* call_error) {
            if (!registers || !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error, "guest JNI string environment is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                SetError(call_error, "guest JNI string operation is unavailable with an active backend");
                return false;
            }
            const auto input = (*registers)[1];
            const auto argument = (*registers)[2];
            if (slot == kNewStringSlot || slot == kNewStringUtfSlot) {
                std::string value;
                if (!armr_string_new(address_space_->get(), slot, input,
                                     static_cast<std::int32_t>(argument),
                                     &value, ReceiveJniText)) {
                    SetError(call_error, "guest JNI string input is invalid or too long");
                    return false;
                }
                std::uint64_t reference = 0;
                if (!CreateCompatibilityStringReference(value, &reference,
                                                        call_error))
                    return false;
                (*registers)[0] = reference;
                return true;
            }
            const std::lock_guard lock(mutex_);
            if (slot == 220 || slot == 221) {
                const auto status = input ? armr_string_region(
                    refs_.get(), address_space_->get(), locals_.get(), Attachment(), slot, input,
                    static_cast<std::int32_t>(argument), static_cast<std::int32_t>((*registers)[3]), (*registers)[4]) : -2;
                if (status < 0) {
                    const auto type = status == -2 ? "java/lang/NullPointerException" : "java/lang/StringIndexOutOfBoundsException";
                    if (!armr_local_throw(locals_.get(), Attachment(), JniText(type), JniText("Invalid JNI string region"), 0))
                        return false;
                    MirrorPendingExceptionLocked();
                } else if (!status) {
                    SetError(call_error, "invalid guest string reference or region destination"); return false;
                }
                (*registers)[0] = 0;
                return true;
            }
            if (!armr_string_call(refs_.get(), heap_->get(), address_space_->get(),
                                  locals_.get(), Attachment(), slot, input,
                                  argument, &(*registers)[0])) {
                SetError(call_error, "guest JNI string operation failed at slot " +
                                         std::to_string(slot));
                return false;
            }
            return true;
        };
    };
    const auto new_string = string_slot(kNewStringSlot);
    const auto new_string_utf = string_slot(kNewStringUtfSlot);
    const auto get_string_length = string_slot(kGetStringLengthSlot);
    const auto get_string_utf_length = string_slot(kGetStringUtfLengthSlot);
    const auto get_string_chars = string_slot(kGetStringCharsSlot);
    const auto get_string_utf_chars = string_slot(kGetStringUtfCharsSlot);
    const auto release_string_chars = string_slot(kReleaseStringCharsSlot);
    const auto release_string_utf_chars = string_slot(kReleaseStringUtfCharsSlot);
    const auto get_superclass = [this](Aarch64ImportRegistry::Registers* regs,std::string* error) {
        if (!regs || !IsCurrentEnvironment((*regs)[0])) return false;
        const std::lock_guard lock(mutex_);
        const auto child=ClassTypeLocked((*regs)[1]);
        if (!child) {SetError(error,"invalid guest class"); return false;}
        std::string name;
        GuestJniBackend::Handle java=0;
        if (backend_) {
            const auto id=BackendReferenceLocked((*regs)[1]);
            if (!id || !backend_->Superclass(*id,&java,&name,error)) return false;
            if (!java) {(*regs)[0]=0; return true;}
        } else {
            const int status=armr_jni_package_parent(refs_.get(),files_?files_->get():nullptr,JniText(*child),&name,ReceiveJniText);
            if (status<0) {SetError(error,"superclass metadata unavailable for guest class"); return false;}
            if (!status) {(*regs)[0]=0; return true;}
        }
        const auto handle=AllocateJniReference(heap_,backend_==nullptr,CompatibilityReferenceKind::kClass,name,{},error);
        if (!handle) {
            if (java) {std::string ignored; (void)backend_->DeleteLocalRef(java,&ignored);}
            return false;
        }
        class_references_.emplace(handle,ClassReference{handle,std::move(name),java});
        TrackLocalReferenceLocked(handle); (*regs)[0]=handle; return true;
    };
    const auto class_test = [this](bool instance) { return [this,instance](
        Aarch64ImportRegistry::Registers* regs,std::string* error) {
        if (!regs || !IsCurrentEnvironment((*regs)[0])) return false;
        const std::lock_guard lock(mutex_);
        const auto a=(*regs)[1], b=(*regs)[2];
        const auto target=ClassTypeLocked(b);
        if (!target) {SetError(error,"JNI relationship target is not a live class");return false;}
        if (backend_) {
            const auto source=instance && !a ? std::optional<GuestJniBackend::Handle>{0} : BackendReferenceLocked(a);
            const auto dest=BackendReferenceLocked(b);
            if (!source || !dest) {SetError(error,"invalid desktop JVM relationship reference"); return false;}
            return backend_->Relationship(instance,*source,*dest,&(*regs)[0],error);
        }
        if (instance && !a) {(*regs)[0]=1; return true;}
        auto source=instance ? ObjectTypeLocked(a) : ClassTypeLocked(a);
        if (!source && instance && IsClassReferenceLocked(a)) source="java/lang/Class";
        if (!source) {SetError(error,"JNI relationship source is invalid");return false;}
        // Managed objects have no provenance in this native-only VM. Only
        // Class token relations use DEX declaration proof; existing modeled
        // object checks retain the framework/native object hierarchy.
        const int result=instance?armr_jni_assignability(JniText(*source),JniText(*target)):
            armr_jni_package_assignability(refs_.get(),files_?files_->get():nullptr,JniText(*source),JniText(*target));
        if (result<0) {SetError(error,"guest class relationship metadata unavailable");return false;}
        (*regs)[0]=static_cast<std::uint64_t>(result);return true;
    }; };
    const auto is_instance_of=class_test(true);
    // A valid Java operation can complete by raising a pending Throwable.
    // Forged native references still fail dispatch rather than masquerading
    // as Java null or as a type that was never established.
    const auto raise_array_exception_locked =
        [this](Aarch64ImportRegistry::Registers* regs, std::string_view type, std::string_view message) {
            if (!armr_local_throw(locals_.get(), Attachment(), JniText(type), JniText(message), 0))
                return false;
            MirrorPendingExceptionLocked();
            (*regs)[0] = 0;
            return true;
        };
    const auto get_array_length =
        [this, raise_array_exception_locked](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI GetArrayLength environment is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                SetError(call_error,
                         "guest JNI GetArrayLength is unavailable with an active backend");
                return false;
            }
            const std::lock_guard lock(mutex_);
            if (!(*registers)[1])
                return raise_array_exception_locked(registers, "java/lang/NullPointerException", "Null JNI array");

            const std::optional<std::uint64_t> identity =
                ReferenceIdentityLocked((*registers)[1]);
            const std::optional<std::string_view> type =
                ObjectTypeLocked((*registers)[1]);
            const auto length = [&](std::size_t width) {
                return identity ? armr_arrays_length(arrays_.get(), *identity, width)
                                : SIZE_MAX;
            };
            const auto object_length = identity && type
                ? armr_objects_length(arrays_.get(), *identity, JniText(*type))
                : SIZE_MAX;
            const auto width = type ? PrimitiveKind(*type) : 0;
            if (width != 0 && length(width) != SIZE_MAX) {
                (*registers)[0] = length(width);
                return true;
            }
            if (object_length != SIZE_MAX) {
                (*registers)[0] = object_length;
                return true;
            }
            {
                std::ostringstream detail;
                detail << "guest JNI GetArrayLength array is invalid"
                       << " reference=0x" << std::hex << (*registers)[1]
                       << " identity=";
                if (identity)
                    detail << "0x" << *identity;
                else
                    detail << "none";
                detail << " type=";
                if (type)
                    detail << *type;
                else
                    detail << "none";
                detail << " reference-kind=";
                if (object_references_.contains((*registers)[1]))
                    detail << "local-object";
                else if (global_object_references_.contains((*registers)[1]))
                    detail << "global-object";
                else if (class_references_.contains((*registers)[1]))
                    detail << "local-class";
                else if (global_class_references_.contains((*registers)[1]))
                    detail << "global-class";
                else if ((*registers)[1] == 0)
                    detail << "null";
                else
                    detail << "unknown";
                detail << " byte-storage="
                       << (length(1) != SIZE_MAX ? "present" : "absent");
                detail << " int-storage="
                       << (length(4) != SIZE_MAX ? "present"
                                                          : "absent");
                detail << " long-storage="
                       << (length(8) != SIZE_MAX ? "present"
                                                            : "absent");
                detail << " object-storage="
                       << (object_length != SIZE_MAX ? "present"
                                                                : "absent");
                std::uint64_t method_reference = 0;
                const auto local_object =
                    object_references_.find((*registers)[1]);
                if (local_object != object_references_.end())
                    method_reference = local_object->second.method_reference;
                else {
                    const auto global_object =
                        global_object_references_.find((*registers)[1]);
                    if (global_object != global_object_references_.end())
                        method_reference =
                            global_object->second.method_reference;
                }
                if (method_reference != 0) {
                    detail << " method-reference=0x" << method_reference;
                    const auto method = method_references_.find(method_reference);
                    if (method != method_references_.end())
                        detail << " created-by=" << method->second.class_type
                               << "." << method->second.name
                               << method->second.signature;
                }
                SetError(call_error, detail.str());
                return false;
            }
        };
    const auto snapshot_object_array_element_locked =
        [this](std::uint64_t reference,
               std::optional<ObjectArrayElement>* snapshot,
               std::string* call_error) {
            if (snapshot == nullptr) return false;
            if (reference == 0) {
                snapshot->reset();
                return true;
            }
            const std::optional<std::uint64_t> identity =
                ReferenceIdentityLocked(reference);
            if (!identity) {
                SetError(call_error,
                         "guest JNI object-array element reference is invalid");
                return false;
            }
            const auto local_class =
                FindOwnedLocalClassReferenceLocked(reference);
            const auto global_class = global_class_references_.find(reference);
            if (local_class != class_references_.end() ||
                global_class != global_class_references_.end()) {
                const std::string& type =
                    local_class != class_references_.end()
                        ? local_class->second.type
                        : global_class->second.type;
                *snapshot = ObjectArrayElement{true, *identity, 0, type, {}};
                return true;
            }
            const auto local_object =
                FindOwnedLocalObjectReferenceLocked(reference);
            const auto global_object = global_object_references_.find(reference);
            if (local_object == object_references_.end() &&
                global_object == global_object_references_.end()) {
                SetError(call_error,
                         "guest JNI object-array element provenance is invalid");
                return false;
            }
            const bool local = local_object != object_references_.end();
            const std::uint64_t method =
                local ? local_object->second.method_reference
                      : global_object->second.method_reference;
            const std::string& type =
                local ? local_object->second.type : global_object->second.type;
            const std::string& value = local ? local_object->second.string_value
                                             : global_object->second.string_value;
            *snapshot =
                ObjectArrayElement{false, *identity, method, type, value};
            return true;
        };
    const auto new_object_array =
        [this, snapshot_object_array_element_locked, raise_array_exception_locked](
            Aarch64ImportRegistry::Registers* registers,
            std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI NewObjectArray environment is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                SetError(call_error,
                         "guest JNI NewObjectArray is unavailable with an active backend");
                return false;
            }
            const std::int32_t signed_length = static_cast<std::int32_t>(
                static_cast<std::uint32_t>((*registers)[1]));
            const std::lock_guard lock(mutex_);
            const std::optional<std::string_view> class_type =
                ClassTypeLocked((*registers)[2]);
            if (!class_type || !IsClassReferenceLocked((*registers)[2])) {
                SetError(call_error,
                         "guest JNI NewObjectArray element class is invalid");
                return false;
            }
            if (signed_length < 0)
                return raise_array_exception_locked(registers, "java/lang/NegativeArraySizeException", "Negative JNI object array length");
            if (static_cast<std::uint32_t>(signed_length) > kMaximumObjectArrayLength)
                return raise_array_exception_locked(registers, "java/lang/OutOfMemoryError", "JNI object array exceeds supported capacity");
            std::string array_type = "[";
            if (class_type->starts_with('[') ||
                (class_type->starts_with('L') && class_type->ends_with(';')))
                array_type += *class_type;
            else
                array_type += "L" + std::string(*class_type) + ";";
            std::optional<ObjectArrayElement> initial;
            if (!snapshot_object_array_element_locked(
                    (*registers)[3], &initial, call_error))
                return false;
            const auto initial_view = View(initial);
            const int acceptance = armr_objects_accepts(arrays_.get(), 0, JniText(array_type), &initial_view);
            if (acceptance == 0)
                return raise_array_exception_locked(registers, "java/lang/ArrayStoreException", "Incompatible JNI object array initial value");
            if (acceptance != 1) {
                SetError(call_error, "JNI object array element hierarchy unavailable");
                return false;
            }
            const std::uint64_t reference = AllocateCompatibilityReference(
                heap_, CompatibilityReferenceKind::kObject, array_type, {},
                call_error);
            if (reference == 0) return false;
            object_references_.emplace(
                reference,
                ObjectReference{reference, 0, array_type, {}, 0});
            TrackLocalReferenceLocked(reference);
            const auto first = View(initial);
            if (!armr_objects_create(arrays_.get(), reference, JniText(array_type),
                                     static_cast<std::size_t>(signed_length), &first)) {
                if (!DeleteLocalReferenceLocked(reference, call_error)) return false;
                return raise_array_exception_locked(registers, "java/lang/OutOfMemoryError", "JNI object array allocation failed");
            }
            (*registers)[0] = reference;
            return true;
        };
    const auto get_object_array_element =
        [this, raise_array_exception_locked](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI GetObjectArrayElement environment is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                SetError(call_error,
                         "guest JNI GetObjectArrayElement is unavailable with an active backend");
                return false;
            }
            const std::int32_t index = static_cast<std::int32_t>(
                static_cast<std::uint32_t>((*registers)[2]));
            const std::lock_guard lock(mutex_);
            if (!(*registers)[1])
                return raise_array_exception_locked(registers, "java/lang/NullPointerException", "Null JNI object array");
            const auto identity = ReferenceIdentityLocked((*registers)[1]);
            const auto length = identity ? armr_objects_length(arrays_.get(), *identity, {}) : SIZE_MAX;
            if (!identity || length == SIZE_MAX) {
                SetError(call_error, "invalid JNI object array reference");
                return false;
            }
            if (index < 0 || static_cast<std::size_t>(index) >= length)
                return raise_array_exception_locked(registers, "java/lang/ArrayIndexOutOfBoundsException", "JNI object array index out of range");
            std::optional<ObjectArrayElement> element;
            if (!ReadElement(*identity, static_cast<std::size_t>(index), &element)) {
                SetError(call_error, "JNI object array element read failed");
                return false;
            }
            if (!element) {
                (*registers)[0] = 0;
                return true;
            }
            const CompatibilityReferenceKind kind =
                element->is_class
                    ? CompatibilityReferenceKind::kClass
                    : IsStringTypeName(element->type)
                          ? CompatibilityReferenceKind::kString
                          : CompatibilityReferenceKind::kObject;
            const std::uint64_t reference = AllocateCompatibilityReference(
                heap_, kind, element->type, element->string_value,
                call_error);
            if (reference == 0) return false;
            if (element->is_class) {
                class_references_.emplace(
                    reference,
                    ClassReference{element->identity, element->type, 0});
            } else {
                object_references_.emplace(
                    reference,
                    ObjectReference{element->identity,
                                    element->method_reference, element->type,
                                    element->string_value, 0});
            }
            TrackLocalReferenceLocked(reference);
            (*registers)[0] = reference;
            return true;
        };
    const auto set_object_array_element =
        [this, snapshot_object_array_element_locked, raise_array_exception_locked](
            Aarch64ImportRegistry::Registers* registers,
            std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI SetObjectArrayElement environment is invalid");
                return false;
            }
            if (backend_ != nullptr) {
                SetError(call_error,
                         "guest JNI SetObjectArrayElement is unavailable with an active backend");
                return false;
            }
            const std::int32_t index = static_cast<std::int32_t>(
                static_cast<std::uint32_t>((*registers)[2]));
            const std::lock_guard lock(mutex_);
            if (!(*registers)[1])
                return raise_array_exception_locked(registers, "java/lang/NullPointerException", "Null JNI object array");
            const auto identity = ReferenceIdentityLocked((*registers)[1]);
            const auto length = identity ? armr_objects_length(arrays_.get(), *identity, {}) : SIZE_MAX;
            if (!identity || length == SIZE_MAX) {
                SetError(call_error, "invalid JNI object array reference");
                return false;
            }
            if (index < 0 || static_cast<std::size_t>(index) >= length)
                return raise_array_exception_locked(registers, "java/lang/ArrayIndexOutOfBoundsException", "JNI object array index out of range");
            std::optional<ObjectArrayElement> element;
            if (!snapshot_object_array_element_locked(
                    (*registers)[3], &element, call_error))
                return false;
            const auto item = View(element);
            const int acceptance = armr_objects_accepts(arrays_.get(), *identity, {}, &item);
            if (acceptance == 0)
                return raise_array_exception_locked(registers, "java/lang/ArrayStoreException", "Incompatible JNI object array assignment");
            if (acceptance != 1) {
                SetError(call_error, "JNI object array element hierarchy unavailable");
                return false;
            }

            if (!armr_objects_set(arrays_.get(), *identity,
                                  static_cast<std::size_t>(index), &item)) {
                SetError(call_error,
                         "guest JNI SetObjectArrayElement value type is incompatible");
                return false;
            }
            if (!ReclaimLocked(armr_objects_next(arrays_.get()), call_error))
                return false;
            (*registers)[0] = 0;
            return true;
        };
    const auto array_handler = [this](ArmrArrayOp operation, std::size_t kind) {
        return [this, operation, kind](Aarch64ImportRegistry::Registers* registers,
                                        std::string* call_error) {
            if (!registers || !IsCurrentEnvironment((*registers)[0]) || backend_) {
                SetError(call_error, "guest JNI primitive array requires a compatibility environment");
                return false;
            }
            const std::lock_guard lock(mutex_);
            std::uint64_t identity = 0;
            const auto reference = (*registers)[1];
            std::array<std::uint64_t, 3> args{reference, 0, 0};
            const auto throw_java = [&](std::string_view klass, std::string_view message) {
                if (!armr_local_throw(locals_.get(), Attachment(), JniText(klass), JniText(message), 0))
                    return false;
                MirrorPendingExceptionLocked();
                (*registers)[0] = 0;
                return true;
            };
            if (operation == ARMR_ARRAY_NEW && static_cast<std::int32_t>(reference) < 0)
                return throw_java("java/lang/NegativeArraySizeException", "Negative JNI array length");
            if (operation != ARMR_ARRAY_NEW) {
                if (!reference) return throw_java("java/lang/NullPointerException", "Null JNI primitive array");
                const auto object = ReferenceIdentityLocked(reference);
                const auto type = ObjectTypeLocked(reference);
                const auto actual = type ? PrimitiveKind(*type) : 0;
                if (!object || actual == 0 || (kind != 0 && kind != actual)) {
                    SetError(call_error, "guest JNI primitive array reference is invalid");
                    return false;
                }
                identity = *object;
                args = {(*registers)[2], (*registers)[3], (*registers)[4]};
                if (operation == ARMR_ARRAY_READ || operation == ARMR_ARRAY_WRITE) {
                    const auto start = static_cast<std::uint32_t>(args[0]);
                    const auto length = static_cast<std::uint32_t>(args[1]);
                    const auto capacity = armr_arrays_length(arrays_.get(), identity, kind);
                    if (capacity == SIZE_MAX) {
                        SetError(call_error, "JNI array has no matching storage");
                        return false;
                    }
                    if (start > capacity || length > capacity - start)
                        return throw_java("java/lang/ArrayIndexOutOfBoundsException", "JNI array region out of range");
                }
            }
            std::uint64_t value = 0;
            char reason[160]{};
            if (!armr_arrays_call(arrays_.get(), heap_->get(), address_space_->get(),
                                  operation, kind, identity, args.data(), &value,
                                  reason, sizeof(reason))) {
                SetError(call_error, std::string("guest JNI primitive array: ") + reason);
                return false;
            }
            if (operation == ARMR_ARRAY_NEW) {
                const char* descriptor = PrimitiveDescriptor(kind);
                object_references_.emplace(
                    value, ObjectReference{value, 0, descriptor, {}, 0});
                TrackLocalReferenceLocked(value);
            }
            (*registers)[0] = value;
            return true;
        };
    };
    const auto object_handler = [this](bool array_form) {
        return [this, array_form](Aarch64ImportRegistry::Registers* registers, std::string* call_error) {
            if (!registers || !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error, "invalid JNI object environment"); return false;
            }
            const std::lock_guard lock(mutex_);
            const auto method = method_references_.find((*registers)[2]);
            if (method == method_references_.end() || method->second.is_static) {
                SetError(call_error, "invalid JNI object method ID"); return false;
            }
            const auto& signature = method->second.signature;
            const auto& name = method->second.name;
            const auto cls = NormalizeCompatibilityType(method->second.class_type);
            const ArmrJavaRequest request{(*registers)[2], (*registers)[1], (*registers)[3],
                                          Attachment(), ARMR_JAVA_OBJECT};
            if (backend_) {
                // The independent desktop VM has only actual no-argument
                // object forwarding. Its own JNI resolver validates receiver.
                Aarch64VaList va{};
                if (!array_form && !ReadGuestVaList(address_space_, request.args, &va, call_error)) return false;
                if (!signature.starts_with("()") ||
                    (!ReturnType(signature).starts_with("L") && !ReturnType(signature).starts_with("["))) {
                    SetError(call_error, "desktop JVM object call shape is not supported"); return false;
                }
                const auto receiver = BackendReferenceLocked(request.receiver);
                GuestJniBackend::Handle result = 0;
                if (!receiver || !*receiver || !backend_->CallObjectMethod(*receiver,
                      method->second.backend, false, &result, call_error)) return false;
                if (!result) {(*registers)[0] = 0; return true;}
                const auto type = ReturnType(signature);
                const auto ref = AllocateJniReference(heap_, false, CompatibilityReferenceKind::kObject,
                    type, {}, call_error);
                if (!ref) {std::string ignored; backend_->DeleteLocalRef(result, &ignored); return false;}
                object_references_.emplace(ref, ObjectReference{ref, request.method, type, {}, result});
                TrackLocalReferenceLocked(ref);
                (*registers)[0] = ref;
                return true;
            }
            std::uint64_t bits = 0;
            std::string type, data;
            const int status = armr_java_object_call(refs_.get(), method_references_.store.get(),
                locals_.get(), arrays_.get(), heap_->get(), address_space_->get(),
                files_ ? files_->get() : nullptr, request, array_form, &bits,
                &type, &data, ReceiveJniText);
            if (status < 0) {
                std::string ignored; ReclaimLocked(0, &ignored);
                SetError(call_error, data.empty() ? "invalid JNI object call" : data);
                return false;
            }
            RecordHttpObservationEventLocked(HttpObservationEventKind::kObjectCall,
                method->second.class_type, name, signature);
            if (status != ARMR_OBJECT_NATIVE) {
                const auto handled = FinishJavaReplyLocked(status, ARMR_JAVA_OBJECT,
                    bits, type, data, registers, call_error);
                if (handled) return *handled;
                SetError(call_error, "unsupported JNI object call"); return false;
            }
            if (data.size() % sizeof(std::uint64_t) != 0 || data.size() > 255 * sizeof(std::uint64_t)) {
                SetError(call_error, "invalid typed JNI native argument vector"); return false;
            }
            std::vector<std::uint64_t> values(data.size() / sizeof(std::uint64_t));
            if (!values.empty()) std::memcpy(values.data(), data.data(), data.size());
            const auto native = [&]() -> std::optional<bool> {
            if ((cls == "android/content/Context" || cls == "android/content/ContextWrapper" ||
                 cls == "android/view/ContextThemeWrapper" || cls == "android/app/Activity" ||
                 cls == "android/app/NativeActivity" || cls == "android/app/Application" ||
                 cls == "android/app/Service") && name == "getPackageCodePath" &&
                signature == "()Ljava/lang/String;") {
                if (compatibility_.package_code_path.empty()) {
                    SetError(call_error, "No guest package code path configured"); return false;
                }
                return CreateCompatibilityStringReferenceLocked(compatibility_.package_code_path,
                    &(*registers)[0], call_error);
            }
            if (cls == "csdk/glucentralservices/util/AndroidPlatform" &&
                (name == "getFromStringStore" || name == "readSharedProperty") &&
                signature == "(Ljava/lang/String;)Ljava/lang/String;") {
                if (values.size() != 1 || values[0] == 0) {
                    SetError(call_error, "JNI local string-store key is invalid"); return false;
                }
                const auto local = FindOwnedLocalObjectReferenceLocked(values[0]);
                const auto global = global_object_references_.find(values[0]);
                if (local == object_references_.end() && global == global_object_references_.end()) {
                    SetError(call_error, "JNI local string-store key is invalid"); return false;
                }
                const auto key = local != object_references_.end()
                    ? local->second.string_value : global->second.string_value;
                const auto found = compat_string_store_.find(key);
                return CreateCompatibilityStringReferenceLocked(
                    found == compat_string_store_.end() ? std::string_view{} : std::string_view(found->second),
                    &(*registers)[0], call_error);
            }
            if (cls == "android/app/AlertDialog$Builder" &&
                (method->second.name == "setTitle" ||
                 method->second.name == "setMessage") &&
                signature ==
                    "(Ljava/lang/CharSequence;)Landroid/app/AlertDialog$Builder;") {
                const std::optional<std::uint64_t> builder_identity =
                    ReferenceIdentityLocked((*registers)[1]);
                auto builder =
                    builder_identity
                        ? alert_dialog_builders_.find(*builder_identity)
                        : alert_dialog_builders_.end();
                const auto title_reference = values.empty() ? 0 : values[0];
                if (!builder_identity ||
                    builder == alert_dialog_builders_.end() || values.size() != 1) {
                    if (call_error == nullptr || call_error->empty())
                        SetError(call_error,
                                 "guest JNI AlertDialog.Builder text setter state is invalid");
                    return false;
                }
                const auto local_title =
                    FindOwnedLocalObjectReferenceLocked(title_reference);
                const auto global_title =
                    global_object_references_.find(title_reference);
                std::optional<std::string> title =
                    local_title != object_references_.end() &&
                            IsStringTypeName(local_title->second.type)
                        ? std::make_optional(local_title->second.string_value)
                        : global_title != global_object_references_.end() &&
                                  IsStringTypeName(global_title->second.type)
                              ? std::make_optional(global_title->second.string_value)
                              : std::nullopt;
                if (!title) {
                    SetError(call_error,
                             "guest JNI AlertDialog.Builder text value is not a copied String");
                    return false;
                }
                if (!CopyLocalReferenceLocked((*registers)[1], &(*registers)[0], call_error))
                    return false;
                if (method->second.name == "setTitle")
                    builder->second.title = *title;
                else
                    builder->second.message = *title;
                return true;
            }
            if (cls == "com/king/http/HttpManager" &&
                method->second.name == "createTask" &&
                signature ==
                    "(JILjava/lang/String;IZLcom/king/http/HttpHeaders;[B)Lcom/king/http/HttpTask;") {
                const std::optional<std::string_view> receiver_type =
                    ObjectTypeLocked((*registers)[1]);
                if (!receiver_type ||
                    (*receiver_type != "com/king/http/HttpManager" &&
                     NormalizeCompatibilityType(*receiver_type) != "com/king/http/HttpManager")) {
                    SetError(call_error,
                             "guest JNI CallObjectMethodV HttpManager.createTask "
                             "receiver is invalid");
                    return false;
                }
                if (values.size() != 7) {
                    SetError(call_error, "guest JNI HTTP task argument count is invalid");
                    return false;
                }
                const auto& task_arguments = values;
                const auto local_url =
                    FindOwnedLocalObjectReferenceLocked(task_arguments[2]);
                const auto global_url =
                    global_object_references_.find(task_arguments[2]);
                std::optional<std::string> url =
                    local_url != object_references_.end() &&
                            IsStringTypeName(local_url->second.type)
                        ? std::make_optional(local_url->second.string_value)
                        : global_url != global_object_references_.end() &&
                                  IsStringTypeName(global_url->second.type)
                              ? std::make_optional(global_url->second.string_value)
                              : std::nullopt;
                if (!url) {
                    SetError(call_error,
                             "guest JNI CallObjectMethodV HttpManager.createTask "
                             "URL is not a string reference");
                    return false;
                }
                if (task_arguments[4] > 1) {
                    SetError(call_error,
                             "guest JNI CallObjectMethodV HttpManager.createTask "
                             "boolean argument is invalid");
                    return false;
                }
                std::uint64_t headers_identity = 0;
                if (task_arguments[5] != 0) {
                    const std::optional<std::string_view> headers_type =
                        ObjectTypeLocked(task_arguments[5]);
                    const std::optional<std::uint64_t> identity =
                        ReferenceIdentityLocked(task_arguments[5]);
                    if (!identity || !headers_type ||
                        (*headers_type != "com/king/http/HttpHeaders" &&
                         NormalizeCompatibilityType(*headers_type) != "com/king/http/HttpHeaders")) {
                        SetError(call_error,
                                 "guest JNI CallObjectMethodV HttpManager.createTask "
                                 "headers object is invalid");
                        return false;
                    }
                    headers_identity = *identity;
                }
                std::vector<std::uint8_t> body;
                if (task_arguments[6] != 0) {
                    const std::optional<std::string_view> body_type =
                        ObjectTypeLocked(task_arguments[6]);
                    const std::optional<std::uint64_t> identity =
                        ReferenceIdentityLocked(task_arguments[6]);
                    const auto count = identity
                        ? armr_arrays_length(arrays_.get(), *identity, 1) : SIZE_MAX;
                    if (!identity || !body_type || *body_type != "[B" || count == SIZE_MAX) {
                        SetError(call_error,
                                 "guest JNI CallObjectMethodV HttpManager.createTask "
                                 "body is not a byte-array reference");
                        return false;
                    }
                    body.resize(count);
                    if (!armr_arrays_copy(arrays_.get(), *identity, 1,
                                          body.data(), body.size()))
                        return false;
                }
                const std::string return_type =
                    "Lcom/king/http/HttpTask;";
                const std::uint64_t reference = AllocateCompatibilityReference(
                    heap_, CompatibilityReferenceKind::kObject, return_type,
                    {}, call_error);
                if (reference == 0) return false;
                object_references_.emplace(
                    reference,
                    ObjectReference{reference, (*registers)[2], return_type,
                                    {}, 0});
                TrackLocalReferenceLocked(reference);
                http_tasks_.emplace(
                    reference,
                    HttpTaskState{
                        task_arguments[0],
                        static_cast<std::int32_t>(
                            static_cast<std::uint32_t>(task_arguments[1])),
                        *url,
                        static_cast<std::int32_t>(
                            static_cast<std::uint32_t>(task_arguments[3])),
                        task_arguments[4] != 0, headers_identity,
                        std::move(body)});
                RecordHttpLifecycleEventLocked(
                    HttpLifecycleEventKind::kCreateTask,
                    task_arguments[0]);
                (*registers)[0] = reference;
                return true;
            }
            if (cls == "android/os/Handler" && name == "obtainMessage" &&
                signature == "(I)Landroid/os/Message;") {
                const auto handler_id = ReferenceIdentityLocked(request.receiver);
                const auto callback = handler_id ? handler_callbacks_.find(*handler_id) : handler_callbacks_.end();
                if (callback == handler_callbacks_.end() || values.size() != 1 || values[0] != 0) {
                    SetError(call_error, "JNI Handler has no supported registered wakeup callback");
                    return false;
                }
                const auto reference = AllocateCompatibilityReference(heap_,
                    CompatibilityReferenceKind::kObject, "Landroid/os/Message;", {}, call_error);
                if (!reference) return false;
                object_references_.emplace(reference,
                    ObjectReference{reference, request.method, "Landroid/os/Message;", {}, 0});
                TrackLocalReferenceLocked(reference);
                message_callbacks_.emplace(reference, callback->second);
                (*registers)[0] = reference;
                return true;
            }
            // Exact registered game-script methods are a vendor extension,
            // not a framework/provider identity or security override.
            if (scripted_jni_handler_ && !cls.starts_with("java/") &&
                !cls.starts_with("javax/") && !cls.starts_with("android/") &&
                !cls.starts_with("androidx/") && !cls.starts_with("com/google/")) {
                ScriptedJniContext ctx{};
                ctx.kind = "object";
                ctx.class_type = method->second.class_type;
                ctx.name = name;
                ctx.signature = signature;
                ctx.receiver = request.receiver;
                ctx.method_ref = request.method;
                ctx.registers_v = registers;
                ctx.call_error = call_error;
                ctx.jni = this;
                ctx.typed_arguments = values.data();
                ctx.typed_count = values.size();
                ctx.typed_instance_call = true;
                if (call_error) call_error->clear();
                bool handled = scripted_jni_handler_(ctx);
                if (!handled && (!call_error || call_error->empty()) && signature.ends_with(")Ljava/lang/String;")) {
                    ctx.kind = "string";
                    handled = scripted_jni_handler_(ctx);
                }
                if (handled) {
                    if ((*registers)[0] && (*registers)[0] != ctx.last_created_reference) {
                        if (!armr_java_object_result(refs_.get(), method_references_.store.get(),
                                locals_.get(), Attachment(), request.method, (*registers)[0]))
                            return false;
                        return CopyLocalReferenceLocked((*registers)[0], &(*registers)[0], call_error);
                    }
                    if (!armr_java_object_result(refs_.get(), method_references_.store.get(),
                            locals_.get(), Attachment(), request.method, (*registers)[0])) {
                        if ((*registers)[0] && (*registers)[0] == ctx.last_created_reference) {
                            std::string ignored; DeleteLocalReferenceLocked((*registers)[0], &ignored);
                        }
                        SetError(call_error, "scripted JNI object result is incompatible");
                        return false;
                    }
                    return true;
                }
                if (call_error && !call_error->empty()) return false;
            }
            return std::nullopt;
            };
            const auto result = native();
            if (!result || !*result) {
                if (!call_error || call_error->empty())
                    SetError(call_error, "unsupported native JNI object method " + cls + "." + name + signature);
                return false;
            }
            if (!armr_java_object_result(refs_.get(), method_references_.store.get(),
                    locals_.get(), Attachment(), request.method, (*registers)[0])) {
                SetError(call_error, "native JNI object callback returned an invalid reference or class");
                return false;
            }
            return ReclaimLocked(0, call_error);
        };
    };
    const auto call_object_method_v = object_handler(false);
    const auto boolean_handler = [this](bool array_form) {
        return [this, array_form](Aarch64ImportRegistry::Registers* regs, std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error, "invalid JNI boolean environment");
                return false;
            }
            const std::lock_guard lock(mutex_);
            // The optional desktop VM has no instance boolean forwarder.
            // Keep it independent of native compatibility and never invent
            // an answer on the live VM's behalf.
            if (backend_) {
                SetError(error, "desktop JVM CallBooleanMethod is not supported");
                return false;
            }
            std::uint64_t bits = 0, aux = 0;
            std::string type, message;
            const ArmrJavaRequest request{(*regs)[2], (*regs)[1], (*regs)[3], Attachment(),
                                          ARMR_JAVA_BOOLEAN};
            const int status = armr_java_boolean_call(refs_.get(), method_references_.store.get(),
                locals_.get(), arrays_.get(), heap_->get(), address_space_->get(),
                files_ ? files_->get() : nullptr, request, array_form, &bits, &aux,
                &type, &message, ReceiveJniText);
            if (status < 0) {
                SetError(error, message.empty() ? "unsupported or invalid JNI boolean call" : message);
                return false;
            }
            if (!ReclaimLocked(0, error)) return false;
            if (const auto method = method_references_.find(request.method);
                method != method_references_.end()) {
                RecordHttpObservationEventLocked(HttpObservationEventKind::kVoidCall,
                    method->second.class_type, method->second.name, method->second.signature);
            }
            if (status == ARMR_REPLY_SCALAR) {
                if (bits > 1) {
                    SetError(error, "invalid JNI boolean result");
                    return false;
                }
                (*regs)[0] = bits;
                return true;
            }
            if (status == ARMR_REPLY_THROW) {
                if (!armr_local_throw(locals_.get(), Attachment(), JniText(type), JniText(message), 0)) {
                    SetError(error, "cannot raise JNI boolean exception");
                    return false;
                }
                MirrorPendingExceptionLocked();
                (*regs)[0] = 0;
                return true;
            }
            if (status == ARMR_BOOL_NATIVE_POST) {
                // Only native UI/proxy ownership remains here. Rust already
                // checked the method, typed Runnable handle and signed delay.
                const auto identity = ReferenceIdentityLocked(bits);
                const auto proxy = identity ? interface_proxies_.find(*identity) : interface_proxies_.end();
                const bool runnable = proxy != interface_proxies_.end() &&
                    std::ranges::any_of(proxy->second.interfaces, [](const std::string& interface_type) {
                        return NormalizeCompatibilityType(interface_type) == "java/lang/Runnable";
                    });
                constexpr std::size_t kMaximumPendingUiTasks = 1024;
                if (!ObjectTypeLocked(bits) || !identity || !runnable ||
                    pending_ui_tasks_.size() >= kMaximumPendingUiTasks) {
                    SetError(error, "guest JNI Handler.post runnable is invalid or queue is full");
                    return false;
                }
                pending_ui_tasks_.push_back(PendingUiTask{proxy->second.native_handle, UiTaskReadyAt(aux)});
                (*regs)[0] = 1;
                return true;
            }
            SetError(error, "invalid JNI boolean contract response");
            return false;
        };
    };
    const auto call_boolean_method_v = boolean_handler(false);
    const auto integer_handler = [this](bool array_form, ArmrJavaIntegralResult result_type) {
        return [this, array_form, result_type](Aarch64ImportRegistry::Registers* regs,
                                               std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error, "invalid JNI integer environment");
                return false;
            }
            const std::lock_guard lock(mutex_);
            // No native instance integral forwarding implementation exists for
            // the optional desktop JVM. Never answer on that VM's behalf.
            if (backend_) {
                SetError(error, "desktop JVM integral method is not supported");
                return false;
            }
            std::uint64_t bits = 0;
            std::string type, message;
            const ArmrJavaRequest request{(*regs)[2], (*regs)[1], (*regs)[3], Attachment(),
                                          ARMR_JAVA_INT};
            const int status = armr_java_integer_call(refs_.get(), method_references_.store.get(),
                locals_.get(), arrays_.get(), heap_->get(), address_space_->get(),
                files_ ? files_->get() : nullptr, request, array_form, result_type,
                &bits, &type, &message, ReceiveJniText);
            if (status != ARMR_REPLY_SCALAR && status != ARMR_REPLY_THROW) {
                SetError(error, message.empty() ? "unsupported or invalid JNI integer call" : message);
                return false;
            }
            const auto handled = FinishJavaReplyLocked(status, ARMR_JAVA_INT, bits, type,
                                                       message, regs, error);
            return handled.value_or(false);
        };
    };
    const auto call_int_method_v = integer_handler(false, ARMR_RESULT_INT);
    const auto call_byte_method_v = integer_handler(false, ARMR_RESULT_BYTE);
    const auto call_char_method_v = integer_handler(false, ARMR_RESULT_CHAR);
    const auto call_short_method_v = integer_handler(false, ARMR_RESULT_SHORT);
    const auto pop_local_frame =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI PopLocalFrame environment is invalid");
                return false;
            }
            const std::uint64_t result = (*registers)[1];
            const std::optional<std::uint64_t> thread =
                thread_state_ != nullptr
                    ? thread_state_->CurrentErrnoAddress()
                    : std::nullopt;
            if (!thread) {
                SetError(call_error,
                         "guest JNI PopLocalFrame thread is not attached");
                return false;
            }
            std::vector<std::uint64_t> release;
            {
                const std::lock_guard lock(mutex_);
                if (result != 0 && !ReferenceIdentityLocked(result)) {
                    SetError(call_error, "guest JNI PopLocalFrame result is invalid");
                    return false;
                }
                if (!armr_local_refs(locals_.get(), *thread, 1, result, &release,
                                     ReceiveReferences)) {
                    SetError(call_error, "guest JNI PopLocalFrame has no active frame");
                    return false;
                }
            }
            for (const std::uint64_t reference : release) {
                if (!DeleteLocalReference(reference, call_error))
                    return false;
            }
            (*registers)[0] = result;
            return true;
        };
    const auto wide_handler = [this](bool array_form, ArmrJavaCall kind) {
        return [this, array_form, kind](Aarch64ImportRegistry::Registers* regs,
                                        std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error, "invalid JNI wide environment"); return false;
            }
            const std::lock_guard lock(mutex_);
            if (backend_) {
                // The optional desktop JVM has no implemented wide instance
                // forwarding API. Never supply a native compatibility result.
                SetError(error, "desktop JVM wide method is not supported");
                return false;
            }
            const auto method = method_references_.find((*regs)[2]);
            if (method == method_references_.end() || method->second.is_static) {
                SetError(error, "invalid JNI wide method ID"); return false;
            }
            const ArmrJavaRequest request{(*regs)[2], (*regs)[1], (*regs)[3],
                Attachment(), static_cast<std::uint32_t>(kind)};
            std::uint64_t bits = 0;
            std::string type, data;
            const int status = armr_java_wide_call(refs_.get(), method_references_.store.get(),
                locals_.get(), arrays_.get(), heap_->get(), address_space_->get(),
                files_ ? files_->get() : nullptr, request, array_form, &bits,
                &type, &data, ReceiveJniText);
            if (status < 0) {
                std::string ignored; ReclaimLocked(0, &ignored);
                SetError(error, data.empty() ? "invalid or unsupported JNI wide method" : data);
                return false;
            }
            if (status == ARMR_REPLY_SCALAR || status == ARMR_REPLY_THROW) {
                const auto handled = FinishJavaReplyLocked(status, kind, bits, type, data, regs, error);
                return handled.value_or(false);
            }
            if (status != ARMR_WIDE_NATIVE || data.size()%sizeof(std::uint64_t) ||
                data.size()>255*sizeof(std::uint64_t)) {
                SetError(error, "invalid typed JNI wide response"); return false;
            }
            const auto cls = NormalizeCompatibilityType(method->second.class_type);
            const auto& name = method->second.name;
            const auto& sig = method->second.signature;
            if (kind==ARMR_JAVA_FLOAT && cls=="com/king/audio/AudioSessionHandler" &&
                name=="GetHardwareOutputVolume" && sig=="()F") {
                const auto volume=NativeWindowsOutputVolume();
                if (volume) {
                    regs->SetFloatResult(*volume); return ReclaimLocked(0,error);
                }
                type="java/lang/UnsupportedOperationException";
                data="Native audio endpoint volume is unavailable";
                const auto handled=FinishJavaReplyLocked(ARMR_REPLY_THROW,kind,0,type,data,regs,error);
                return handled.value_or(false);
            }
            // Real registered app script only. No flat-file overrides, unknown
            // defaults, invented RAM/display values or external provider state.
            if (scripted_jni_handler_ && !cls.starts_with("java/") && !cls.starts_with("javax/") &&
                !cls.starts_with("android/") && !cls.starts_with("androidx/") &&
                !cls.starts_with("com/google/")) {
                std::vector<std::uint64_t> values(data.size()/sizeof(std::uint64_t));
                if (!values.empty()) std::memcpy(values.data(),data.data(),data.size());
                ScriptedJniContext ctx{};
                ctx.kind=kind==ARMR_JAVA_LONG ? "long" : kind==ARMR_JAVA_FLOAT ? "float" : "double";
                ctx.class_type=method->second.class_type;ctx.name=name;ctx.signature=sig;
                ctx.receiver=request.receiver;ctx.method_ref=request.method;ctx.registers_v=regs;
                ctx.call_error=error;ctx.jni=this;ctx.typed_arguments=values.data();
                ctx.typed_count=values.size();ctx.typed_instance_call=true;
                if (error) error->clear();
                if (scripted_jni_handler_(ctx)) return ReclaimLocked(0,error);
                if (error&&!error->empty()) return false;
            }
            SetError(error,"unsupported native JNI wide method "+cls+"."+name+sig);
            return false;
        };
    };
    const auto call_long_method_v = wide_handler(false, ARMR_JAVA_LONG);
    const auto call_float_method_v = wide_handler(false, ARMR_JAVA_FLOAT);
    const auto call_double_method_v = wide_handler(false, ARMR_JAVA_DOUBLE);
    const auto void_handler = [this](bool array_form) {
        return [this, array_form](Aarch64ImportRegistry::Registers* regs, std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error, "invalid JNI void environment"); return false;
            }
            const std::lock_guard lock(mutex_);
            const auto method = method_references_.find((*regs)[2]);
            if (method == method_references_.end() || method->second.is_static) {
                SetError(error, "invalid JNI void method ID"); return false;
            }
            const auto cls = NormalizeCompatibilityType(method->second.class_type);
            const auto& name = method->second.name;
            const auto& sig = method->second.signature;
            const ArmrJavaRequest request{(*regs)[2], (*regs)[1], (*regs)[3], Attachment(), ARMR_JAVA_VOID};
            if (backend_) {
                // The separate real desktop backend forwards only actual
                // supported no-argument void calls, never native stubs.
                const auto receiver = BackendReferenceLocked(request.receiver);
                Aarch64VaList va{};
                if (!array_form && !ReadGuestVaList(address_space_, request.args, &va, error)) return false;
                if (sig != "()V" || !receiver || !*receiver || !method->second.backend ||
                    !backend_->CallVoidMethod(*receiver, method->second.backend, error))
                    return false;
                (*regs)[0] = 0;
                return true;
            }
            std::uint64_t bits = 0;
            std::string type, data;
            const int status = armr_java_void_call(refs_.get(), method_references_.store.get(),
                locals_.get(), arrays_.get(), heap_->get(), address_space_->get(),
                files_ ? files_->get() : nullptr, request, array_form, &bits,
                &type, &data, ReceiveJniText);
            if (status < 0) {
                std::string ignored; ReclaimLocked(0, &ignored);
                SetError(error, data.empty() ? "invalid JNI void call" : data);
                return false;
            }
            RecordHttpObservationEventLocked(HttpObservationEventKind::kVoidCall,
                method->second.class_type, name, sig);
            if (status != ARMR_VOID_NATIVE) {
                const auto handled = FinishJavaReplyLocked(status, ARMR_JAVA_VOID,
                    bits, type, data, regs, error);
                if (handled) return *handled;
                SetError(error, "unsupported JNI void method"); return false;
            }
            if (data.size() % sizeof(std::uint64_t) || data.size() > 255 * sizeof(std::uint64_t)) {
                SetError(error, "invalid typed JNI native argument vector"); return false;
            }
            std::vector<std::uint64_t> values(data.size()/sizeof(std::uint64_t));
            if (!values.empty()) std::memcpy(values.data(),data.data(),data.size());
            const auto arg = [&](std::size_t i){return values.at(i);};
            const auto finish = [&](){
                (*regs)[0]=0;
                if (error) *error = "trace:jni-call-void-" + cls + "." + name + sig;
                return ReclaimLocked(0,error);
            };
            const auto fail = [&](const char* message){SetError(error,message);return false;};
            const auto copy_string = [&](std::uint64_t handle)->std::optional<std::string>{
                const auto local=FindOwnedLocalObjectReferenceLocked(handle);
                if (local!=object_references_.end() && IsStringTypeName(local->second.type))
                    return local->second.string_value;
                const auto global=global_object_references_.find(handle);
                if (global!=global_object_references_.end() && IsStringTypeName(global->second.type))
                    return global->second.string_value;
                return std::nullopt;
            };
            const auto proxy_handle = [&](std::uint64_t handle,std::string_view expected)->std::optional<std::uint64_t>{
                const auto identity=ReferenceIdentityLocked(handle);
                const auto proxy=identity?interface_proxies_.find(*identity):interface_proxies_.end();
                if (proxy==interface_proxies_.end() || !proxy->second.native_handle ||
                    !std::ranges::any_of(proxy->second.interfaces,
                    [&](const auto& iface){return NormalizeCompatibilityType(iface)==expected;}))
                    return std::nullopt;
                return proxy->second.native_handle;
            };
            const auto jint = [&](std::size_t i){return static_cast<std::int32_t>(static_cast<std::uint32_t>(arg(i)));};
            constexpr std::size_t kQueueLimit=1024;
            // Only concrete local host state/registered callbacks are
            // dispatched here. Every argument was checked and narrowed in
            // Rust before crossing this boundary.
            if (cls=="com/king/usdk/popupguard/internal/PopupDialog" && name=="showNativeDialog" &&
                 sig=="(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZJ)V") {
                const auto message=copy_string(arg(0)), title=copy_string(arg(1)), button=copy_string(arg(2));
                if (!message||!title||!button) return fail("PopupDialog text arguments are invalid");
                if (arg(3)>1) return fail("PopupDialog boolean argument is invalid");
                if (!QueuePopupDialogRequestLocked(PopupDialogRequest{0,*message,*title,*button,arg(3)!=0,arg(4)},error))
                    return false;
                return finish();
            }
            if (cls=="java/lang/Thread" && name=="setName" && sig=="(Ljava/lang/String;)V") {
                const auto value=copy_string(arg(0));
                if (!value) return fail("Thread.setName argument is not a string reference");
                if (!thread_state_ || thread_state_->SetCurrentJavaThreadName(*value,error)!=0) return false;
                return finish();
            }
            if (cls=="com/king/core/HapticManager") {
                if (name=="setHapticsInExternalDisplayEnabled" && sig=="(Z)V") {
                    if (arg(0)>1) return fail("haptics argument is not boolean");
                    haptics_in_external_display_enabled_=arg(0)!=0; return finish();
                }
                if (name=="vibrate" && sig=="(I)V") {
                    if (jint(0)<0) return fail("negative haptic duration");
                    // Record the local request, no hardware vibrator claim.
                    ++haptics_vibrate_requests_; return finish();
                }
            }
            // View.setKeepScreenOn is the Android API. Activity's historical
            // profile bridge is retained as an exact compatibility extension,
            // never an arbitrary app subclass match. This is a local host-window
            // request flag, not a claim of OS power policy or display control.
            if ((cls=="android/view/View" || cls=="android/app/Activity" ||
                 cls=="android/app/NativeActivity") &&
                name=="setKeepScreenOn" && sig=="(Z)V") {
                if (arg(0)>1) return fail("keep-screen-on argument is not boolean");
                keep_screen_on_=arg(0)!=0; return finish();
            }
            if (cls=="android/app/Activity" || cls=="android/app/NativeActivity") {
                if(name=="onStartupLoadingFinished" && sig=="()V") {
                    startup_loading_finished_=true; return finish();
                }
                if(name=="initializeInputMapProvider" && sig=="()V") {
                    input_map_provider_initialized_=true; return finish();
                }
                if(name=="runOnUiThread" && sig=="(Ljava/lang/Runnable;)V") {
                    const auto proxy=proxy_handle(arg(0),"java/lang/Runnable");
                    if (!proxy||pending_ui_tasks_.size()>=kQueueLimit)
                        return fail("Activity.runOnUiThread runnable is invalid or queue is full");
                    pending_ui_tasks_.push_back(PendingUiTask{*proxy,UiTaskReadyAt(0)});
                    return finish();
                }
            }
            if (cls=="com/king/core/AppNotRespondingTaskProcessor") {
                if (name=="scheduleTaskOnUiThread" && sig=="()V") {
                    app_not_responding_ui_task_requested_=true; return finish();
                }
                if (name=="setActive" && sig=="(Z)V") {
                    if(arg(0)>1) return fail("setActive argument is not boolean");
                    app_not_responding_task_processor_active_=arg(0)!=0; return finish();
                }
            }
            // These SDK-facing states are local request/correlation metadata.
            // No external service, connection, delivery or permission is
            // fabricated; exact disconnect/cancel clears only local state.
            if(cls=="com/king/abm/internal/AdsPlatformAbstraction") {
                if(name=="setActivity" && sig=="(Landroid/app/Activity;)V") {
                    if (!arg(0)) {ads_platform_activity_identity_.reset(); return finish();}
                    const auto id=ReferenceIdentityLocked(arg(0));
                    if(!id) return fail("setActivity argument is invalid");
                    ads_platform_activity_identity_=*id; return finish();
                }
                if(name=="initNetworkListener" && sig=="(J)V") {
                    if(!arg(0)) return fail("initNetworkListener pointer is invalid");
                    ads_network_listener_native_pointer_=arg(0); return finish();
                }
                if(name=="uninit" && sig=="()V") {
                    ads_platform_activity_identity_.reset(); ads_network_listener_native_pointer_.reset(); return finish();
                }
            }
            if(cls=="com/king/abm/internal/Http" && name=="resetHttpInstance" && sig=="()V") {
                ads_http_reset_requested_=true; return finish();
            }
            if(cls=="com/king/google/billing/GoogleBillingLibGlue" && sig=="()V" &&
                (name=="connect"||name=="disconnect")) {
                google_billing_connect_requested_=name=="connect"; return finish();
            }
            if(cls=="com/king/usdk/facebook/sdk/FacebookSdkWrapper" && name=="tearDown" && sig=="(J)V") {
                facebook_sdk_teardown_requested_=true; return finish();
            }
            if(cls=="com/king/usdk/braze/BrazeAndroidModule") {
                if(name=="configure" && sig=="(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;Ljava/lang/String;ZIZI)V") {
                    BrazeConfiguration config{};
                    constexpr std::array<std::size_t,5> string_indices{0,1,2,4,5};
                    for(std::size_t i=0;i<string_indices.size();++i) config.string_present[i]=arg(string_indices[i])!=0;
                    if(arg(6)>1||arg(8)>1) return fail("Braze.configure boolean argument is invalid");
                    config.session_timeout=jint(3); config.location_enabled=arg(6)!=0;
                    config.trigger_interval=jint(7); config.logging_enabled=arg(8)!=0; config.log_level=jint(9);
                    braze_configuration_=std::move(config); return finish();
                }
                if(name=="disconnectFromNativeSide" && sig=="()V") {
                    braze_configuration_.reset(); return finish();
                }
            }
            if(cls=="com/king/usdk/notificationtokenprovider/NotificationTokenProviderModule" &&
                name=="disconnectFromNativeSide" && sig=="()V") {
                notification_token_provider_disconnected_=true; return finish();
            }
            const bool push=cls=="com/king/usdk/braze/pushnotification/NotificationModule";
            const bool local=cls=="com/king/usdk/localnotification/LocalNotificationModule";
            if((push||local)&&sig=="()V") {
                if(name=="cancelAllNotifications") {
                    if(push) notification_cancel_all_requested_=true;
                    else local_notification_cancel_all_requested_=true;
                    return finish();
                }
                if(name=="disconnectFromNativeSide") {
                    if(push) notification_cancel_all_requested_=false;
                    else {local_notification_cancel_all_requested_=false; local_notification_schedule_.reset();}
                    return finish();
                }
            }
            if(local&&name=="scheduleLocalNotification" &&
               sig=="(IJLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)V") {
                LocalNotificationSchedule schedule{}; schedule.first_integer=jint(0);
                schedule.long_value=static_cast<std::int64_t>(arg(1));
                for(std::size_t i=0;i<schedule.string_present.size();++i) schedule.string_present[i]=arg(i+2)!=0;
                schedule.final_integer=jint(9); local_notification_schedule_=schedule; return finish();
            }
            if(cls=="com/king/http/HttpManager") {
                if(name=="addHeader" && sig=="(Lcom/king/http/HttpHeaders;Ljava/lang/String;Ljava/lang/String;)V") {
                    const auto id=ReferenceIdentityLocked(arg(0));
                    if(!arg(0)||!id) return fail("HttpManager.addHeader headers object is invalid");
                    const auto header=copy_string(arg(1)),value=copy_string(arg(2));
                    if(!header||!value) return fail("HttpManager.addHeader name or value is not a string reference");
                    http_headers_.push_back(HttpHeaderEntry{*id,*header,*value}); return finish();
                }
                if(name=="executeTask" && sig=="(Lcom/king/http/HttpTask;)V") {
                    const auto id=ReferenceIdentityLocked(arg(0));
                    auto task=id?http_tasks_.find(*id):http_tasks_.end();
                    if(task==http_tasks_.end()) return fail("HttpManager.executeTask task object is invalid");
                    task->second.execution_requested=true;
                    RecordHttpLifecycleEventLocked(HttpLifecycleEventKind::kExecuteTask,task->second.request_id);
                    return finish();
                }
                if(name=="cancelTask" && sig=="(J)V") {
                    last_http_cancel_request_id_=arg(0);
                    RecordHttpLifecycleEventLocked(HttpLifecycleEventKind::kCancelTask,arg(0));
                    return finish();
                }
                if(name=="shutDown" && sig=="()V") {
                    http_headers_.clear();http_tasks_.clear();last_http_cancel_request_id_.reset();return finish();
                }
            }
            if(cls=="com/king/device/DeviceImpl" && sig=="()V") {
                if(name=="start"){device_impl_started_=true;return finish();}
                if(name=="stop"){device_impl_started_=false;return finish();}
                if(name=="getScreenInfo"){device_screen_info_requested_=true;return finish();}
            }
            if(!compatibility_.splash_removal_class.empty() &&
               cls==NormalizeCompatibilityType(compatibility_.splash_removal_class) &&
               name=="removeSplashScreen" && sig=="()V") {
                platform_splash_visible_=false; return finish();
            }
            if(cls=="com/ea/nimble/ILog" && name=="writeWithTitle" &&
               sig=="(ILjava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)V") {
                const auto tag=copy_string(arg(1)),message=copy_string(arg(2));
                if(!tag||!message) return fail("Nimble log message is invalid");
                // Normal local app logging, with a bounded diagnostic prefix.
                static std::atomic<unsigned> log_count{0};
                if(log_count.fetch_add(1,std::memory_order_relaxed)<400)
                    std::fprintf(stderr,"ISOMR_NIMBLE_LOG tag=%.128s %.1024s\n",tag->c_str(),message->c_str());
                return finish();
            }
            if(cls=="csdk/glucentralservices/util/AndroidPlatform") {
                if(name=="setToStringStore" && sig=="(Ljava/lang/String;Ljava/lang/String;)V") {
                    const auto key=copy_string(arg(0)),value=copy_string(arg(1));
                    if(!key||!value) return fail("JNI local string-store input is invalid");
                    compat_string_store_[*key]=*value;return finish();
                }
                if(name=="scheduleEvent" && sig=="(JJ)V") {
                    if(pending_scheduled_events_.size()>=kQueueLimit)
                        return fail("native timer queue is full");
                    pending_scheduled_events_.push_back({arg(0),arg(1)});return finish();
                }
            }
            if(cls=="android/view/Choreographer" && name=="postFrameCallback" &&
               sig=="(Landroid/view/Choreographer$FrameCallback;)V") {
                const auto proxy=proxy_handle(arg(0),"android/view/Choreographer$FrameCallback");
                if(!proxy||pending_frame_callbacks_.size()>=4096)
                    return fail("Choreographer callback is invalid or queue is full");
                pending_frame_callbacks_.push_back({arg(0),*proxy});return finish();
            }
            if(cls=="android/hardware/display/DisplayManager" && name=="registerDisplayListener" &&
               sig=="(Landroid/hardware/display/DisplayManager$DisplayListener;Landroid/os/Handler;)V") {
                const auto proxy=proxy_handle(arg(0),"android/hardware/display/DisplayManager$DisplayListener");
                if(!proxy||display_listeners_.size()>=kQueueLimit)
                    return fail("DisplayManager listener is invalid or queue is full");
                // Only the existing no-Handler native notification path.
                if(arg(1)!=0) return fail("DisplayManager custom Handler is unsupported");
                display_listeners_.push_back({arg(0),*proxy});return finish();
            }
            if(cls=="com/google/android/ump/ConsentInformation" && name=="requestConsentInfoUpdate" &&
               sig=="(Landroid/app/Activity;Lcom/google/android/ump/ConsentRequestParameters;Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener;Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener;)V") {
                constexpr std::string_view success_type="com/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener";
                constexpr std::string_view failure_type="com/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener";
                if(arg(2)&&!proxy_handle(arg(2),success_type))
                    return fail("invalid consent success listener reference");
                const auto failure=proxy_handle(arg(3),failure_type);
                if(!failure||pending_ui_tasks_.size()>=kQueueLimit) {
                    if(!armr_local_throw(locals_.get(),Attachment(),JniText("java/lang/UnsupportedOperationException"),
                            JniText("No consent service or available failure callback"),0))
                        return fail("could not record unavailable consent service");
                    MirrorPendingExceptionLocked();return finish();
                }
                // The immutable offline diagnostic outlives the requesting
                // frame. No success callback or advertising consent.
                if(!offline_consent_error_) {
                    constexpr std::string_view ty="Lcom/google/android/ump/FormError;";
                    const auto ref=AllocateCompatibilityReference(heap_,CompatibilityReferenceKind::kObject,ty,{},error);
                    if(!ref) return false;
                    global_object_references_.emplace(ref,GlobalObjectReference{ref,0,std::string(ty),{},0});
                    offline_consent_error_=ref;
                }
                PendingUiTask task{};
                task.native_handle=*failure;task.ready_at=UiTaskReadyAt(0);
                task.dispatch_class=std::string(failure_type);
                task.dispatch_name="onConsentInfoUpdateFailure";
                task.dispatch_signature="(Lcom/google/android/ump/FormError;)V";
                task.argument_reference=offline_consent_error_;
                pending_ui_tasks_.push_back(std::move(task));return finish();
            }
            if(cls=="android/os/Message" && name=="sendToTarget" && sig=="()V") {
                const auto id=ReferenceIdentityLocked(request.receiver);
                const auto callback=id?message_callbacks_.find(*id):message_callbacks_.end();
                if(callback==message_callbacks_.end()||pending_ui_tasks_.size()>=kQueueLimit)
                    return fail("Message has no registered target or queue is full");
                for(auto retained : queued_message_arguments_) {
                    if(ReferenceIdentityLocked(retained)==id)
                        return fail("Message already has a pending delivery");
                }
                PendingUiTask task{};task.native_handle=callback->second;task.ready_at=UiTaskReadyAt(0);
                task.dispatch_class="android/os/Handler$Callback";task.dispatch_name="handleMessage";
                task.dispatch_signature="(Landroid/os/Message;)Z";
                try {
                    pending_ui_tasks_.reserve(pending_ui_tasks_.size()+1);
                    queued_message_arguments_.reserve(queued_message_arguments_.size()+1);
                } catch(...) {return fail("could not reserve queued Message state");}
                const auto retained=armr_jni_alias(refs_.get(),locals_.get(),heap_->get(),
                    Attachment(),request.receiver,2,0);
                if(!retained) return fail("could not retain queued Message");
                task.argument_reference=retained;
                try {
                    queued_message_arguments_.insert(retained);
                    pending_ui_tasks_.push_back(std::move(task));
                } catch(...) {
                    queued_message_arguments_.erase(retained);
                    const auto ref=global_object_references_.find(retained);
                    std::string ignored;
                    if(ref!=global_object_references_.end() && heap_->Release(retained,&ignored)) {
                        global_object_references_.erase(ref); ReclaimLocked(*id,&ignored);
                    }
                    return fail("could not queue retained Message");
                }
                return finish();
            }
            if(scripted_jni_handler_ && !cls.starts_with("java/") && !cls.starts_with("javax/") &&
               !cls.starts_with("android/") && !cls.starts_with("androidx/") && !cls.starts_with("com/google/")) {
                ScriptedJniContext ctx{};
                ctx.kind="void";ctx.class_type=method->second.class_type;
                ctx.name=name;ctx.signature=sig;ctx.receiver=request.receiver;ctx.method_ref=request.method;
                ctx.registers_v=regs;ctx.call_error=error;ctx.jni=this;
                ctx.typed_arguments=values.data();ctx.typed_count=values.size();ctx.typed_instance_call=true;
                if(error) error->clear();
                if(scripted_jni_handler_(ctx)) return finish();
                if(error&&!error->empty()) return false;
            }
            SetError(error,"unsupported native JNI void method "+cls+"."+name+sig);
            return false;
        };
    };
    const auto call_void_method_v = void_handler(false);
    const auto static_object_handler = [this](bool array_form) {
        return [this,array_form](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"invalid JNI static object environment"); return false;
            }
            const std::lock_guard lock(mutex_);
            const auto method=method_references_.find((*regs)[2]);
            if(method==method_references_.end() || !method->second.is_static) {
                SetError(error,"invalid JNI static object method ID");return false;
            }
            const ArmrJavaRequest request{(*regs)[2],(*regs)[1],(*regs)[3],
                Attachment(),ARMR_JAVA_STATIC_OBJECT};
            const auto cls=NormalizeCompatibilityType(method->second.class_type);
            const auto& name=method->second.name;
            const auto& sig=method->second.signature;
            if(backend_) {
                // Independent real JVM: only its implemented no-argument
                // forwarder. Never match separate class loaders by name.
                const auto identity=ReferenceIdentityLocked(request.receiver);
                const auto backend_class=BackendReferenceLocked(request.receiver);
                const auto ty=ReturnType(sig);
                Aarch64VaList va{};
                if (!array_form && !ReadGuestVaList(address_space_, request.args, &va, error)) return false;
                if(!IsClassReferenceLocked(request.receiver)||!identity||
                    *identity!=method->second.class_identity||!backend_class||!*backend_class||
                    !method->second.backend||!sig.starts_with("()")||
                    (!ty.starts_with("L")&&!ty.starts_with("["))) {
                    SetError(error,"desktop JVM static object call shape/class is invalid");return false;
                }
                GuestJniBackend::Handle result=0;
                if(!backend_->CallObjectMethod(*backend_class,method->second.backend,true,&result,error))return false;
                if(!result){(*regs)[0]=0;return true;}
                const auto reference=AllocateJniReference(heap_,false,CompatibilityReferenceKind::kObject,ty,{},error);
                if(!reference){std::string ignored;backend_->DeleteLocalRef(result,&ignored);return false;}
                object_references_.emplace(reference,ObjectReference{reference,request.method,ty,{},result});
                TrackLocalReferenceLocked(reference);(*regs)[0]=reference;return true;
            }
            std::uint64_t bits=0;
            std::string type,data;
            const int status=armr_java_static_object_call(refs_.get(),method_references_.store.get(),
                locals_.get(),arrays_.get(),heap_->get(),address_space_->get(),
                files_?files_->get():nullptr,request,array_form,&bits,&type,&data,ReceiveJniText);
            if(status<0){
                std::string ignored;ReclaimLocked(0,&ignored);
                SetError(error,data.empty()?"invalid JNI static object call":data);return false;
            }
            if(status!=ARMR_STATIC_OBJECT_NATIVE){
                const auto handled=FinishJavaReplyLocked(status,ARMR_JAVA_STATIC_OBJECT,bits,type,data,regs,error);
                return handled.value_or(false);
            }
            if(data.size()%sizeof(std::uint64_t)||data.size()>255*sizeof(std::uint64_t)){
                SetError(error,"invalid typed JNI static object argument vector");return false;
            }
            std::vector<std::uint64_t> values(data.size()/sizeof(std::uint64_t));
            if(!values.empty())std::memcpy(values.data(),data.data(),data.size());
            // Rust proves the exact interface/array and attached handles;
            // the host owns the actual proxy callback correlation table.
            const auto make_proxy=[&](std::uint64_t handle,std::vector<std::string> interfaces){
                if(!handle||interfaces.empty()){SetError(error,"invalid proxy arguments");return false;}
                std::string proxy_type="L"+NormalizeCompatibilityType(interfaces.front())+";";
                const auto reference=AllocateCompatibilityReference(heap_,CompatibilityReferenceKind::kObject,proxy_type,{},error);
                if(!reference)return false;
                object_references_.emplace(reference,ObjectReference{reference,request.method,proxy_type,{},0});
                TrackLocalReferenceLocked(reference);
                try {
                    interface_proxies_.emplace(reference,InterfaceProxyStorage{handle,std::move(interfaces)});
                } catch(...) {
                    std::string ignored;DeleteLocalReferenceLocked(reference,&ignored);
                    SetError(error,"native proxy state allocation failed");return false;
                }
                (*regs)[0]=reference;return true;
            };
            if(cls=="bitter/jnibridge/JNIBridge" && name=="newInterfaceProxy" &&
                sig=="(J[Ljava/lang/Class;)Ljava/lang/Object;" && values.size()==2){
                const auto identity=ReferenceIdentityLocked(values[1]);
                const auto count=identity?armr_objects_length(arrays_.get(),*identity,JniText("[Ljava/lang/Class;")):SIZE_MAX;
                if(!identity||!count||count>64){SetError(error,"invalid native proxy interface array");return false;}
                std::vector<std::string> interfaces;
                try {
                    interfaces.reserve(count);
                    for(std::size_t i=0;i<count;++i){
                        std::optional<ObjectArrayElement> element;
                        if(!ReadElement(*identity,i,&element)||!element||!element->is_class){
                            SetError(error,"invalid native proxy interface entry");return false;
                        }
                        interfaces.push_back(NormalizeCompatibilityType(element->type));
                    }
                } catch(...) {SetError(error,"native proxy interface storage failed");return false;}
                return make_proxy(values[0],std::move(interfaces));
            }
            if(cls=="com/unity3d/player/ReflectionHelper"&&name=="newProxyInstance"&&
                sig=="(Lcom/unity3d/player/UnityPlayer;JLjava/lang/Class;)Ljava/lang/Object;"&&values.size()==3){
                const auto iface=ClassTypeLocked(values[2]);
                if(!iface){SetError(error,"invalid native proxy interface token");return false;}
                return make_proxy(values[1],{NormalizeCompatibilityType(*iface)});
            }
            // No arbitrary static object/profile placeholders. Only an exact
            // registered app script can supply an explicit local result.
            if(scripted_jni_handler_&&!cls.starts_with("java/")&&!cls.starts_with("javax/")&&
                !cls.starts_with("android/")&&!cls.starts_with("androidx/")&&!cls.starts_with("com/google/")){
                ScriptedJniContext ctx{};
                ctx.kind="static-object";ctx.class_type=method->second.class_type;
                ctx.name=name;ctx.signature=sig;ctx.receiver=request.receiver;ctx.method_ref=request.method;
                ctx.registers_v=regs;ctx.call_error=error;ctx.jni=this;
                ctx.typed_arguments=values.data();ctx.typed_count=values.size();ctx.typed_instance_call=true;
                if(error)error->clear();
                bool handled=scripted_jni_handler_(ctx);
                if(!handled&&(!error||error->empty())&&sig.ends_with(")Ljava/lang/String;")){
                    ctx.kind="static-string";handled=scripted_jni_handler_(ctx);
                }
                if(handled){
                    if(!armr_java_static_object_result(refs_.get(),method_references_.store.get(),
                        locals_.get(),files_?files_->get():nullptr,Attachment(),request.method,(*regs)[0])){
                        if(ctx.last_created_reference){std::string ignored;DeleteLocalReferenceLocked(ctx.last_created_reference,&ignored);}
                        SetError(error,"static script returned invalid reference type or ownership");return false;
                    }
                    if((*regs)[0]&&(*regs)[0]!=ctx.last_created_reference)
                        return CopyLocalReferenceLocked((*regs)[0],&(*regs)[0],error);
                    return ReclaimLocked(0,error);
                }
                if(error&&!error->empty())return false;
            }
            SetError(error,"unsupported native JNI static object method "+cls+"."+name+sig);
            return false;
        };
    };
    const auto call_static_object_method_v=static_object_handler(false);
    const auto static_scalar_handler = [this](bool array_form, ArmrJavaStaticResult result) {
        return [this,array_form,result](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if(!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"invalid JNI static scalar environment");return false;
            }
            const std::lock_guard lock(mutex_);
            if(backend_) {
                SetError(error,"desktop JVM static primitive forwarding is unavailable");return false;
            }
            const auto member=method_references_.find((*regs)[2]);
            if(member==method_references_.end() || !member->second.is_static) {
                SetError(error,"invalid JNI static primitive method ID");return false;
            }
            const ArmrJavaRequest request{(*regs)[2],(*regs)[1],(*regs)[3],Attachment(),ARMR_JAVA_STATIC_OBJECT};
            const auto kind=result==ARMR_STATIC_FLOAT?ARMR_JAVA_FLOAT:
                result==ARMR_STATIC_DOUBLE?ARMR_JAVA_DOUBLE:
                result==ARMR_STATIC_LONG?ARMR_JAVA_LONG:
                result==ARMR_STATIC_BOOLEAN?ARMR_JAVA_BOOLEAN:ARMR_JAVA_INT;
            std::uint64_t bits=0;
            std::string type,data;
            const int status=armr_java_static_scalar_call(refs_.get(),method_references_.store.get(),
                locals_.get(),address_space_->get(),files_?files_->get():nullptr,request,array_form,
                static_cast<std::uint32_t>(result),&bits,&type,&data,ReceiveJniText);
            if(status<0) {
                SetError(error,data.empty()?"invalid JNI static primitive call":data);return false;
            }
            if(status==ARMR_REPLY_SCALAR || status==ARMR_REPLY_THROW) {
                const auto handled=FinishJavaReplyLocked(status,kind,bits,type,data,regs,error);
                return handled.value_or(false);
            }
            if(status!=ARMR_STATIC_SCALAR_NATIVE || data.size()%sizeof(std::uint64_t) ||
               data.size()>255*sizeof(std::uint64_t)) {
                SetError(error,"invalid typed JNI static primitive response");return false;
            }
            const auto cls=NormalizeCompatibilityType(member->second.class_type);
            const auto& name=member->second.name;
            const auto& sig=member->second.signature;
            // The only remaining fallback is a trusted exact local scripted
            // app callback, not wildcard metadata or a fabricated provider.
            if(scripted_jni_handler_&&!cls.starts_with("java/")&&!cls.starts_with("javax/")&&
               !cls.starts_with("android/")&&!cls.starts_with("androidx/")&&!cls.starts_with("com/google/")){
                constexpr std::array labels{"static-boolean","static-byte","static-char","static-short",
                                             "static-int","static-long","static-float","static-double"};
                std::vector<std::uint64_t> values(data.size()/sizeof(std::uint64_t));
                if(!values.empty())std::memcpy(values.data(),data.data(),data.size());
                ScriptedJniContext ctx{};
                ctx.kind=labels.at(static_cast<std::size_t>(result));
                ctx.class_type=member->second.class_type;ctx.name=name;ctx.signature=sig;
                ctx.receiver=request.receiver;ctx.method_ref=request.method;ctx.registers_v=regs;
                ctx.call_error=error;ctx.jni=this;ctx.typed_arguments=values.data();
                ctx.typed_count=values.size();ctx.typed_instance_call=true;
                if(error)error->clear();
                if(scripted_jni_handler_(ctx))return ReclaimLocked(0,error);
                if(error&&!error->empty())return false;
            }
            SetError(error,"unsupported native JNI static primitive method "+cls+"."+name+sig);
            return false;
        };
    };
    const auto call_static_boolean_method_v = static_scalar_handler(false, ARMR_STATIC_BOOLEAN);
    const auto call_static_byte_method_v = static_scalar_handler(false, ARMR_STATIC_BYTE);
    const auto call_static_char_method_v = static_scalar_handler(false, ARMR_STATIC_CHAR);
    const auto call_static_short_method_v = static_scalar_handler(false, ARMR_STATIC_SHORT);
    const auto call_static_int_method_v = static_scalar_handler(false, ARMR_STATIC_INT);
    const auto call_static_long_method_v = static_scalar_handler(false, ARMR_STATIC_LONG);
    const auto call_static_float_method_v = static_scalar_handler(false, ARMR_STATIC_FLOAT);
    const auto call_static_double_method_v = static_scalar_handler(false, ARMR_STATIC_DOUBLE);
    const auto static_void_handler=[this](bool array_form) {
        return [this,array_form](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if(!regs||!IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"invalid JNI static void environment");return false;
            }
            const std::lock_guard lock(mutex_);
            if(backend_) {
                SetError(error,"desktop JVM static void forwarding is unavailable");return false;
            }
            const auto member=method_references_.find((*regs)[2]);
            if(member==method_references_.end()||!member->second.is_static) {
                SetError(error,"invalid JNI static void method ID");return false;
            }
            const auto cls=NormalizeCompatibilityType(member->second.class_type);
            const auto& name=member->second.name;
            const auto& sig=member->second.signature;
            const ArmrJavaRequest request{(*regs)[2],(*regs)[1],(*regs)[3],Attachment(),ARMR_JAVA_STATIC_OBJECT};
            std::uint64_t bits=0;
            std::string type,data;
            const auto status=armr_java_static_void_call(refs_.get(),method_references_.store.get(),
                locals_.get(),arrays_.get(),address_space_->get(),files_?files_->get():nullptr,request,array_form,
                &bits,&type,&data,ReceiveJniText);
            if(status<0){SetError(error,data.empty()?"invalid JNI static void call":data);return false;}
            if(status==ARMR_REPLY_THROW || status==ARMR_REPLY_SCALAR) {
                const auto handled=FinishJavaReplyLocked(status,ARMR_JAVA_VOID,bits,type,data,regs,error);
                return handled.value_or(false);
            }
            if(status!=ARMR_STATIC_VOID_NATIVE||data.size()%sizeof(std::uint64_t)||
               data.size()>255*sizeof(std::uint64_t)){
                SetError(error,"invalid typed JNI static void response");return false;
            }
            std::vector<std::uint64_t> values(data.size()/sizeof(std::uint64_t));
            if(!values.empty())std::memcpy(values.data(),data.data(),data.size());
            const auto arg=[&](std::size_t n){return values.at(n);};
            const auto jint=[&](std::size_t n){return static_cast<std::int32_t>(static_cast<std::uint32_t>(arg(n)));};
            const auto finish=[&](){
                (*regs)[0]=0;
                if(error)*error="trace:jni-call-static-void-"+cls+"."+name+sig;
                return ReclaimLocked(0,error);
            };
            const auto fail=[&](const char* message){SetError(error,message);return false;};
            const auto copy_string=[&](std::uint64_t handle)->std::optional<std::string>{
                const auto local=FindOwnedLocalObjectReferenceLocked(handle);
                if(local!=object_references_.end()&&IsStringTypeName(local->second.type))
                    return local->second.string_value;
                const auto global=global_object_references_.find(handle);
                if(global!=global_object_references_.end()&&IsStringTypeName(global->second.type))
                    return global->second.string_value;
                return std::nullopt;
            };
            // Real host effects only. The Rust parser validated the exact
            // signature, live class/argument references and primitive widths.
            if(cls=="android/os/Process"&&name=="setThreadPriority"&&(sig=="(II)V"||sig=="(I)V")) {
                if(!thread_state_)return fail("guest JNI thread priority target unavailable");
                const auto tid=sig=="(I)V"?thread_state_->CurrentGuestThreadId().value_or(0):
                    (jint(0)>0?static_cast<std::uint32_t>(jint(0)):0);
                const auto priority=jint(sig=="(I)V"?0:1);
                if(!tid)return fail("guest JNI Android Process thread priority target is invalid");
                if(priority< -20||priority>19)return fail("guest JNI Android Process thread priority is outside the Android nice range");
                std::string reason;
                if(!thread_state_->SetGuestThreadNice(tid,priority,&reason)) {
                    SetError(error,"guest JNI Android Process thread priority update failed: "+reason);return false;
                }
                return finish();
            }
            if(cls=="com/ea/EAThread/EAThread"&&name=="setCurrentThreadName"&&sig=="(Ljava/lang/String;)V"){
                const auto text=copy_string(arg(0));
                if(!text||!thread_state_||text->find('\0')!=std::string::npos)
                    return fail("native thread name unavailable");
                if(thread_state_->SetCurrentJavaThreadName(*text,error)!=0)return false;
                return finish();
            }
            if(cls=="com/king/core/GameLib") {
                if((name=="updateAllowedScreenOrientations"||name=="initAllowedScreenOrientations")&&sig=="(ZZZZ)V") {
                    allowed_screen_orientations_=std::array<std::uint8_t,4>{
                        static_cast<std::uint8_t>(arg(0)),static_cast<std::uint8_t>(arg(1)),
                        static_cast<std::uint8_t>(arg(2)),static_cast<std::uint8_t>(arg(3))};
                    return finish();
                }
                if(name=="setupPlatform"&&sig=="(IIIII)V") {
                    platform_setup_=std::array<std::int32_t,5>{jint(0),jint(1),jint(2),jint(3),jint(4)};
                    return finish();
                }
            }
            if(cls=="com/ff/basesdk/activity/bridge/FFBaseSdkActivityBridge"&&name=="init"&&sig=="()V"){
                // Local bridge state, not an external SDK connection.
                ff_base_sdk_initialized_=true;return finish();
            }
            if(cls=="com/king/usdk/adinfo/AdvertisingId") {
                if(name=="registerNativePtr"&&sig=="(J)V"){
                    advertising_id_native_pointer_=arg(0);return finish();
                }
                if(name=="unregisterNativePtr"&&sig=="()V"){
                    advertising_id_native_pointer_.reset();return finish();
                }
                if((name=="requestAdvertisingInfo"||name=="requestAppSetId")&&sig=="(Landroid/app/Activity;)V"){
                    // Retain only the local request; real availability remains
                    // false through Rust's static primitive contract.
                    advertising_info_requested_=true;return finish();
                }
            }
            if(cls=="com/king/usdk/kdid/AnalyticsReceiver"&&name=="getValue"&&
               sig=="(Ljava/lang/String;Landroid/app/Activity;)V"){
                const auto key=copy_string(arg(0));
                if(!key)return fail("AnalyticsReceiver key is not a string reference");
                if(!QueueAnalyticsValueRequestLocked(*key,error))return false;
                analytics_value_key_=*key;return finish();
            }
            if(cls=="com/king/usdk/privacyagecompliance/UsdkAgeSignals"&&name=="request"&&
               sig=="(Landroid/content/Context;JJJ)V"){
                // The existing owner drains this as an explicit unavailable
                // error; no age/compliance success is synthesized.
                if(!QueueAgeSignalsRequestLocked(arg(1),arg(2),arg(3),error))return false;
                return finish();
            }
            if(cls=="com/king/firebaseanalytics/FirebaseAnalyticsManager"){
                // Local configuration only, never external analytics I/O.
                if(name=="init"&&sig=="(Landroid/app/Activity;JJZ)V"){
                    firebase_analytics_configuration_=std::array<std::uint64_t,3>{arg(1),arg(2),arg(3)};return finish();
                }
                if(name=="setCollectionEnabled"&&sig=="(Z)V"){
                    firebase_analytics_collection_enabled_=arg(0)!=0;return finish();
                }
                if(name=="disconnectFromNativeSide"&&sig=="()V"){
                    firebase_analytics_configuration_.reset();firebase_analytics_collection_enabled_.reset();return finish();
                }
            }
            if(cls=="com/king/usdk/adinfo/ReferrerProvider"){
                if(name=="startFetch"&&sig=="(Landroid/app/Activity;J)V"){
                    // Opaque local correlation only, no Play response.
                    referrer_fetch_native_pointer_=arg(1);return finish();
                }
                if(name=="clearUserData"&&sig=="()V"){
                    referrer_fetch_native_pointer_.reset();return finish();
                }
            }
            if(cls=="com/king/lifecycletracking/WebViewHelper"&&name=="getUserAgent"&&
               sig=="(Landroid/app/Activity;J)V"){
                web_view_user_agent_native_pointer_=arg(1);return finish();
            }
            if(cls=="com/king/core/UncaughtExceptionWriter"&&name=="setBuildId"&&
               sig=="(Ljava/lang/String;)V"){
                const auto id=copy_string(arg(0));
                if(!id)return fail("guest JNI build id is not a string reference");
                uncaught_exception_build_id_=*id;return finish();
            }
            if(cls=="com/popcap/pcsp/NetworkerJNI"&&name=="HttpGet"&&sig=="(Ljava/lang/String;J)V"){
                const auto url=copy_string(arg(0));
                if(!url||!arg(1)||pending_networker_completions_.size()>=1024)
                    return fail("native offline HTTP request correlation invalid or full");
                // The game owner's real local callback reports failure, not
                // a remote request or a fabricated response.
                pending_networker_completions_.push_back(arg(1));return finish();
            }
            if(scripted_jni_handler_&&!cls.starts_with("java/")&&!cls.starts_with("javax/")&&
               !cls.starts_with("android/")&&!cls.starts_with("androidx/")&&!cls.starts_with("com/google/")){
                ScriptedJniContext ctx{};
                ctx.kind="static-void";ctx.class_type=member->second.class_type;ctx.name=name;
                ctx.signature=sig;ctx.receiver=request.receiver;ctx.method_ref=request.method;
                ctx.registers_v=regs;ctx.call_error=error;ctx.jni=this;
                ctx.typed_arguments=values.data();ctx.typed_count=values.size();ctx.typed_instance_call=true;
                if(error)error->clear();
                if(scripted_jni_handler_(ctx))return finish();
                if(error&&!error->empty())return false;
            }
            SetError(error,"unsupported native JNI static void method "+cls+"."+name+sig);
            return false;
        };
    };
    const auto call_static_void_method_v=static_void_handler(false);
    const auto alloc_object = [this](Aarch64ImportRegistry::Registers* regs,std::string* error) {
        if (!regs || !IsCurrentEnvironment((*regs)[0])) {
            SetError(error,"invalid JNI AllocObject environment");return false;
        }
        const std::lock_guard lock(mutex_);
        if (backend_) {SetError(error,"desktop JVM AllocObject forwarding unavailable");return false;}
        std::uint64_t bits=0;std::string type,data;
        const auto status=armr_java_alloc_object(refs_.get(),locals_.get(),heap_->get(),
            Attachment(),(*regs)[1],&bits,&type,&data,ReceiveJniText);
        return FinishJavaReplyLocked(status,ARMR_JAVA_OBJECT,bits,type,data,regs,error).value_or(false);
    };
    // Explicit class/method identity and all result semantics are Rust-owned.
    // The direct form has four leading GP arguments, unlike the ordinary
    // virtual method family; preserve x4-x7 and real SIMD/stack saves.
    const auto nonvirtual_handler = [this](std::uint32_t result,std::uint32_t form) {
        return [this,result,form](Aarch64ImportRegistry::Registers* regs,std::string* error) {
            if (!regs || !IsCurrentEnvironment((*regs)[0])) {
                SetError(error,"invalid nonvirtual JNI environment");return false;
            }
            const auto execute=[this,result,form,error](Aarch64ImportRegistry::Registers* call) {
                const std::lock_guard lock(mutex_);
                if (backend_) {SetError(error,"desktop JVM nonvirtual forwarding unavailable");return false;}
                const auto kind=result==ARMR_NONVIRTUAL_OBJECT?ARMR_JAVA_OBJECT:
                    result==ARMR_NONVIRTUAL_BOOLEAN?ARMR_JAVA_BOOLEAN:
                    result==ARMR_NONVIRTUAL_LONG?ARMR_JAVA_LONG:
                    result==ARMR_NONVIRTUAL_FLOAT?ARMR_JAVA_FLOAT:
                    result==ARMR_NONVIRTUAL_DOUBLE?ARMR_JAVA_DOUBLE:
                    result==ARMR_NONVIRTUAL_VOID?ARMR_JAVA_VOID:ARMR_JAVA_INT;
                const ArmrJavaRequest request{(*call)[3],(*call)[1],(*call)[4],Attachment(),result};
                std::uint64_t bits=0;std::string type,data;
                const int status=armr_java_nonvirtual_call(refs_.get(),method_references_.store.get(),
                    locals_.get(),arrays_.get(),heap_->get(),address_space_->get(),
                    files_?files_->get():nullptr,request,(*call)[2],form==2,&bits,
                    &type,&data,ReceiveJniText);
                return FinishJavaReplyLocked(status,kind,bits,type,data,call,error).value_or(false);
            };
            if (form!=0) return execute(regs);
            ArmrJavaSavedArgs saved{};
            std::copy_n(regs->general.begin()+4,4,saved.general);
            static_assert(sizeof(saved.vector)==sizeof(regs->vector));
            std::memcpy(saved.vector,regs->vector.data(),sizeof(saved.vector));
            auto invoke=[&](std::uint64_t frame)->int {
                auto sub=*regs;sub[4]=frame;
                if (!execute(&sub))return 0;
                (*regs)[0]=sub[0];regs->vector[0]=sub.vector[0];return 1;
            };
            const auto trampoline=[](void* user,std::uint64_t frame) noexcept ->int {
                try{return (*static_cast<decltype(invoke)*>(user))(frame);}catch(...){return -2;}
            };
            const auto status=armr_java_with_args_count(heap_->get(),regs->stack_pointer,&saved,4,&invoke,trampoline);
            if (status<0) {SetError(error,"nonvirtual JNI argument frame failed");return false;}
            return status!=0;
        };
    };
    // Rust owns one scoped guest frame for A/direct calls. No JNI mutex
    // or guest-heap guard spans the V handler: nested calls allocate their
    // own frames and a caller's jvalue[]/overflow stack is only borrowed.
    const auto adapt_arguments =
        [this](const auto& v_handler, std::string_view label, bool variadic) {
            return [this, v_handler, label, variadic](
                       Aarch64ImportRegistry::Registers* registers,
                       std::string* call_error) {
                if (registers == nullptr || !IsCurrentEnvironment((*registers)[0])) {
                    SetError(call_error, "guest JNI " + std::string(label) +
                                             " environment is invalid");
                    return false;
                }
                ArmrJavaSavedArgs saved;
                if (variadic) {
                    std::copy_n(registers->general.begin() + 3, 5, saved.general);
                    static_assert(sizeof(saved.vector) == sizeof(registers->vector));
                    std::memcpy(saved.vector, registers->vector.data(), sizeof(saved.vector));
                }
                auto invoke = [&](std::uint64_t frame) -> int {
                    auto sub = *registers;
                    sub[3] = frame;
                    if (!v_handler(&sub, call_error)) return 0;
                    (*registers)[0] = sub[0];
                    registers->vector[0] = sub.vector[0];
                    return 1;
                };
                const auto trampoline = [](void* user, std::uint64_t frame) noexcept -> int {
                    try {
                        return (*static_cast<decltype(invoke)*>(user))(frame);
                    } catch (...) {
                        // Do not let a C++ exception cross the Rust C ABI.
                        return -2;
                    }
                };
                const int status = armr_java_with_args(
                    heap_->get(), variadic ? registers->stack_pointer : (*registers)[3],
                    variadic ? &saved : nullptr, &invoke, trampoline);
                if (status < 0) {
                    SetError(call_error, "guest JNI " + std::string(label) +
                                (status == -2 ? " V handler threw" : " argument frame failed"));
                    return false;
                }
                return status != 0;
            };
        };
    const auto adapt_to_direct = [&](const auto& handler, std::string_view label) {
        return adapt_arguments(handler, label, true);
    };
    const auto adapt_to_a = [&](const auto& handler, std::string_view label) {
        return adapt_arguments(handler, label, false);
    };
    const auto call_static_boolean_method_a = static_scalar_handler(true, ARMR_STATIC_BOOLEAN);
    const auto call_static_boolean_method = adapt_to_direct(call_static_boolean_method_v, "CallStaticBooleanMethod");
    const auto call_static_byte_method_a = static_scalar_handler(true, ARMR_STATIC_BYTE);
    const auto call_static_byte_method = adapt_to_direct(call_static_byte_method_v, "CallStaticByteMethod");
    const auto call_static_char_method_a = static_scalar_handler(true, ARMR_STATIC_CHAR);
    const auto call_static_char_method = adapt_to_direct(call_static_char_method_v, "CallStaticCharMethod");
    const auto call_static_short_method_a = static_scalar_handler(true, ARMR_STATIC_SHORT);
    const auto call_static_short_method = adapt_to_direct(call_static_short_method_v, "CallStaticShortMethod");
    const auto call_static_int_method_a = static_scalar_handler(true, ARMR_STATIC_INT);
    const auto call_static_int_method = adapt_to_direct(call_static_int_method_v, "CallStaticIntMethod");
    const auto call_static_long_method_a = static_scalar_handler(true, ARMR_STATIC_LONG);
    const auto call_static_long_method = adapt_to_direct(call_static_long_method_v, "CallStaticLongMethod");
    const auto call_static_float_method_a = static_scalar_handler(true, ARMR_STATIC_FLOAT);
    const auto call_static_float_method = adapt_to_direct(call_static_float_method_v, "CallStaticFloatMethod");
    const auto call_static_double_method_a = static_scalar_handler(true, ARMR_STATIC_DOUBLE);
    const auto call_static_double_method = adapt_to_direct(call_static_double_method_v, "CallStaticDoubleMethod");
    const auto call_object_method_a = object_handler(true);
    const auto call_static_object_method_a = static_object_handler(true);
    const auto call_static_void_method_a = static_void_handler(true);
    const auto call_object_method =
        adapt_to_direct(call_object_method_v, "CallObjectMethod");
    const auto call_boolean_method =
        adapt_to_direct(call_boolean_method_v, "CallBooleanMethod");
    const auto call_boolean_method_a = boolean_handler(true);
    const auto call_byte_method =
        adapt_to_direct(call_byte_method_v, "CallByteMethod");
    const auto call_byte_method_a = integer_handler(true, ARMR_RESULT_BYTE);
    const auto call_char_method =
        adapt_to_direct(call_char_method_v, "CallCharMethod");
    const auto call_char_method_a = integer_handler(true, ARMR_RESULT_CHAR);
    const auto call_short_method =
        adapt_to_direct(call_short_method_v, "CallShortMethod");
    const auto call_short_method_a = integer_handler(true, ARMR_RESULT_SHORT);
    const auto call_int_method =
        adapt_to_direct(call_int_method_v, "CallIntMethod");
    const auto call_int_method_a = integer_handler(true, ARMR_RESULT_INT);
    const auto call_long_method =
        adapt_to_direct(call_long_method_v, "CallLongMethod");
    const auto call_long_method_a =
        wide_handler(true, ARMR_JAVA_LONG);
    const auto call_float_method =
        adapt_to_direct(call_float_method_v, "CallFloatMethod");
    const auto call_float_method_a = wide_handler(true, ARMR_JAVA_FLOAT);
    const auto call_double_method =
        adapt_to_direct(call_double_method_v, "CallDoubleMethod");
    const auto call_double_method_a =
        wide_handler(true, ARMR_JAVA_DOUBLE);
    const auto call_void_method =
        adapt_to_direct(call_void_method_v, "CallVoidMethod");
    const auto call_void_method_a = void_handler(true);
    const auto call_static_object_method =
        adapt_to_direct(call_static_object_method_v, "CallStaticObjectMethod");
    const auto call_static_void_method =
        adapt_to_direct(call_static_void_method_v, "CallStaticVoidMethod");
    const auto fatal_error =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error,
                         "guest JNI FatalError environment is invalid");
                return false;
            }
            std::string message;
            if (!ReadGuestText(address_space_, (*registers)[1],
                               "FatalError message", &message,
                               call_error))
                return false;
            SetError(call_error,
                     "guest JNI FatalError: " + std::move(message));
            return false;
        };
    const auto get_java_vm =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0]) ||
                !WriteGuestPointer((*registers)[1], vm_address(),
                                   call_error))
                return false;
            (*registers)[0] = JniResult(kJniOk);
            return true;
        };
    const auto monitor = [this](bool enter) {
        return [this, enter](Aarch64ImportRegistry::Registers* registers,
                            std::string* error) {
            if (!registers || !IsCurrentEnvironment((*registers)[0])) {
                SetError(error, "guest JNI monitor environment is invalid");
                return false;
            }
            if (backend_) {
                SetError(error, "desktop JNI monitor bridge is unavailable");
                return false;
            }
            std::unique_lock lock(mutex_);
            const auto thread = Attachment();
            const auto fail = [&](std::string_view type, std::string_view message) {
                if (!armr_local_throw(locals_.get(), thread, JniText(type), JniText(message), 0))
                    return false;
                (*registers)[0] = JniResult(kJniError);
                return true;
            };
            const auto reference = (*registers)[1];
            if (!reference)
                return fail("java/lang/NullPointerException", "null JNI monitor");
            const auto identity = ReferenceIdentityLocked(reference);
            if (!thread || !identity || !*identity) {
                SetError(error, "guest JNI monitor reference is invalid or foreign");
                return false;
            }
            if (!enter) {
                const auto result = armr_monitor_exit(monitors_.get(), *identity, thread);
                if (result == ARMR_MONITOR_NOT_OWNER)
                    return fail("java/lang/IllegalMonitorStateException", "JNI monitor not owned");
                if (result != ARMR_MONITOR_ACQUIRED) return false;
                (*registers)[0] = JniResult(kJniOk);
                return ReclaimLocked(*identity, error);
            }
            if (monitor_canceled_ && monitor_canceled_()) {
                SetError(error, "guest JNI monitor canceled for process exit");
                return false;
            }
            auto result = armr_monitor_enter(monitors_.get(), *identity, thread);
            if (result == ARMR_MONITOR_LIMIT)
                return fail("java/lang/OutOfMemoryError", "JNI monitor limit");
            if (result == ARMR_MONITOR_WAITING) {
                std::fprintf(stderr, "ISOMR_JNI_MONITOR waiting\n");
                // Enrollment retains identity while another thread changes its
                // aliases. Never take a blocking monitor with mutex_ held.
                lock.unlock();
                while (result == ARMR_MONITOR_WAITING &&
                       !(monitor_canceled_ && monitor_canceled_()))
                    result = armr_monitor_wait(monitors_.get(), *identity, thread);
                lock.lock();
                if (monitor_canceled_ && monitor_canceled_()) {
                    armr_monitor_abandon(monitors_.get(), *identity, thread);
                    if (!ReclaimLocked(*identity, error)) return false;
                    SetError(error, "guest JNI monitor canceled for process exit");
                    return false;
                }
            }
            if (result != ARMR_MONITOR_ACQUIRED) {
                armr_monitor_abandon(monitors_.get(), *identity, thread);
                if (!ReclaimLocked(*identity, error)) return false;
                SetError(error, "guest JNI monitor acquisition failed");
                return false;
            }
            (*registers)[0] = JniResult(kJniOk);
            return true;
        };
    };
    const auto exception_check =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr ||
                !IsCurrentEnvironment((*registers)[0])) {
                SetError(call_error, "guest JNI environment is invalid");
                return false;
            }
            bool pending = false;
            if (backend_ != nullptr) {
                if (!backend_->ExceptionCheck(&pending, call_error))
                    return false;
            } else {
                const std::lock_guard lock(mutex_);
                pending = has_pending_thrown_exception();
            }
            (*registers)[0] = pending ? 1 : 0;
            return true;
        };
    const auto vm_destroy =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr || !IsVmAddress((*registers)[0])) {
                SetError(call_error, "guest JavaVM is invalid");
                return false;
            }
            (*registers)[0] = JniResult(kJniError);
            return true;
        };
    const auto vm_attach =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr || !IsVmAddress((*registers)[0])) {
                SetError(call_error, "guest JavaVM is invalid");
                return false;
            }
            const auto out = (*registers)[1];
            if (!out || !address_space_ || !address_space_->IsWritableRange(out, sizeof(std::uint64_t))) {
                SetError(call_error, "guest JNI output pointer is invalid");
                return false;
            }
            const auto existing = CurrentEnvironmentAddress();
            if (!existing && !AttachCurrentThread(call_error)) return false;
            const auto env = existing ? existing : CurrentEnvironmentAddress();
            if (!env || !WriteGuestPointer(out, *env, call_error)) {
                // A guest mapping can change between preflight and publication.
                // Undo only the attachment created for this invocation.
                if (!existing) {
                    std::string ignored;
                    (void)DetachCurrentThread(&ignored);
                }
                return false;
            }
            (*registers)[0] = JniResult(kJniOk);
            return true;
        };
    const auto vm_detach =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr || !IsVmAddress((*registers)[0])) {
                SetError(call_error, "guest JavaVM is invalid");
                return false;
            }
            if (!CurrentEnvironmentAddress()) {
                (*registers)[0] = JniResult(kJniDetached);
                return true;
            }
            if (!DetachCurrentThread(call_error)) return false;
            (*registers)[0] = JniResult(kJniOk);
            return true;
        };
    const auto vm_get_env =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* call_error) {
            if (registers == nullptr || !IsVmAddress((*registers)[0])) {
                SetError(call_error, "guest JavaVM is invalid");
                return false;
            }
            if (!IsSupportedVersion((*registers)[2])) {
                if (!WriteGuestPointer((*registers)[1], 0, call_error))
                    return false;
                (*registers)[0] = JniResult(kJniVersionError);
                return true;
            }
            const std::optional<std::uint64_t> environment =
                CurrentEnvironmentAddress();
            if (!WriteGuestPointer((*registers)[1], environment.value_or(0),
                                   call_error))
                return false;
            (*registers)[0] = JniResult(environment ? kJniOk : kJniDetached);
            return true;
        };

    const auto android_target_sdk = [this](Aarch64ImportRegistry::Registers* regs,
                                           std::string* error) {
        // This is a process-level NDK function, not a Java call. No JNIEnv
        // argument or thread attachment is required to know a target SDK.
        if (!regs) {
            SetError(error, "android_get_application_target_sdk_version has no registers");
            return false;
        }
        const std::lock_guard lock(mutex_);
        (*regs)[0] = static_cast<std::uint32_t>(armr_java_target_sdk(
            refs_.get(), files_ ? files_->get() : nullptr));
        return true;
    };
    if (!imports->Register("__isomr_jni_get_byte_field", instance_field_handler(ARMR_STATIC_BYTE, false), error) ||
        !imports->Register("__isomr_jni_get_char_field", instance_field_handler(ARMR_STATIC_CHAR, false), error) ||
        !imports->Register("__isomr_jni_get_short_field", instance_field_handler(ARMR_STATIC_SHORT, false), error) ||
        !imports->Register("__isomr_jni_set_object_field", instance_field_handler(ARMR_STATIC_FIELD_OBJECT, true), error) ||
        !imports->Register("__isomr_jni_set_boolean_field", instance_field_handler(ARMR_STATIC_BOOLEAN, true), error) ||
        !imports->Register("__isomr_jni_set_byte_field", instance_field_handler(ARMR_STATIC_BYTE, true), error) ||
        !imports->Register("__isomr_jni_set_char_field", instance_field_handler(ARMR_STATIC_CHAR, true), error) ||
        !imports->Register("__isomr_jni_set_short_field", instance_field_handler(ARMR_STATIC_SHORT, true), error) ||
        !imports->Register("__isomr_jni_set_long_field", instance_field_handler(ARMR_STATIC_LONG, true), error) ||
        !imports->Register("__isomr_jni_set_double_field", instance_field_handler(ARMR_STATIC_DOUBLE, true), error) ||
        !imports->Register("__isomr_jni_get_static_boolean_field", static_field_handler(ARMR_STATIC_BOOLEAN, false), error) ||
        !imports->Register("__isomr_jni_set_static_object_field", static_field_handler(ARMR_STATIC_FIELD_OBJECT, true), error) ||
        !imports->Register("__isomr_jni_set_static_boolean_field", static_field_handler(ARMR_STATIC_BOOLEAN, true), error) ||
        !imports->Register("__isomr_jni_set_static_byte_field", static_field_handler(ARMR_STATIC_BYTE, true), error) ||
        !imports->Register("__isomr_jni_set_static_char_field", static_field_handler(ARMR_STATIC_CHAR, true), error) ||
        !imports->Register("__isomr_jni_set_static_short_field", static_field_handler(ARMR_STATIC_SHORT, true), error) ||
        !imports->Register("__isomr_jni_set_static_int_field", static_field_handler(ARMR_STATIC_INT, true), error) ||
        !imports->Register("__isomr_jni_set_static_long_field", static_field_handler(ARMR_STATIC_LONG, true), error) ||
        !imports->Register("__isomr_jni_set_static_float_field", static_field_handler(ARMR_STATIC_FLOAT, true), error) ||
        !imports->Register("__isomr_jni_set_static_double_field", static_field_handler(ARMR_STATIC_DOUBLE, true), error) ||
        !imports->Register("__isomr_jni_alloc_object", alloc_object, error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_object_method", nonvirtual_handler(0, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_object_method_v", nonvirtual_handler(0, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_object_method_a", nonvirtual_handler(0, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_boolean_method", nonvirtual_handler(1, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_boolean_method_v", nonvirtual_handler(1, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_boolean_method_a", nonvirtual_handler(1, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_byte_method", nonvirtual_handler(2, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_byte_method_v", nonvirtual_handler(2, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_byte_method_a", nonvirtual_handler(2, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_char_method", nonvirtual_handler(3, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_char_method_v", nonvirtual_handler(3, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_char_method_a", nonvirtual_handler(3, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_short_method", nonvirtual_handler(4, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_short_method_v", nonvirtual_handler(4, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_short_method_a", nonvirtual_handler(4, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_int_method", nonvirtual_handler(5, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_int_method_v", nonvirtual_handler(5, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_int_method_a", nonvirtual_handler(5, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_long_method", nonvirtual_handler(6, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_long_method_v", nonvirtual_handler(6, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_long_method_a", nonvirtual_handler(6, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_float_method", nonvirtual_handler(7, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_float_method_v", nonvirtual_handler(7, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_float_method_a", nonvirtual_handler(7, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_double_method", nonvirtual_handler(8, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_double_method_v", nonvirtual_handler(8, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_double_method_a", nonvirtual_handler(8, 2), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_void_method", nonvirtual_handler(9, 0), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_void_method_v", nonvirtual_handler(9, 1), error) ||
        !imports->Register("__isomr_jni_call_nonvirtual_void_method_a", nonvirtual_handler(9, 2), error) ||
        !imports->Register("android_get_application_target_sdk_version", android_target_sdk, error) ||
        !imports->Register(std::string(kGetVersion), get_version, error) ||
        !imports->Register(std::string(kFindClass), find_class, error) ||
        !imports->Register("__isomr_jni_get_superclass", get_superclass, error) ||
        !imports->Register("__isomr_jni_is_assignable_from", class_test(false), error) ||
        !imports->Register("__isomr_jni_from_reflected_field", from_reflected(true), error) ||
        !imports->Register("__isomr_jni_to_reflected_field", to_reflected(true), error) ||
        !imports->Register(std::string(kFromReflectedMethod),
                           from_reflected_method, error) ||
        !imports->Register(std::string(kToReflectedMethod),
                           to_reflected_method, error) ||
        !imports->Register(std::string(kGetStaticMethodId),
                           get_static_method_id, error) ||
        !imports->Register(std::string(kGetStaticFieldId),
                           get_static_field_id, error) ||
        !imports->Register(std::string(kGetStaticObjectField),
                           get_static_object_field, error) ||
        !imports->Register(std::string(kGetStaticByteField), get_static_byte_field, error) ||
        !imports->Register(std::string(kGetStaticCharField), get_static_char_field, error) ||
        !imports->Register(std::string(kGetStaticShortField), get_static_short_field, error) ||
        !imports->Register(std::string(kGetStaticIntField), get_static_int_field, error) ||
        !imports->Register(std::string(kGetStaticLongField), get_static_long_field, error) ||
        !imports->Register(std::string(kGetStaticFloatField), get_static_float_field, error) ||
        !imports->Register(std::string(kGetStaticDoubleField), get_static_double_field, error) ||
        !imports->Register(std::string(kGetMethodId), get_method_id,
                           error) ||
        !imports->Register(std::string(kGetFieldId), get_field_id,
                           error) ||
        !imports->Register(std::string(kGetObjectField), get_object_field, error) ||
        !imports->Register(std::string(kGetBooleanField), get_boolean_field, error) ||
        !imports->Register(std::string(kGetIntField), get_int_field,
                           error) ||
        !imports->Register(std::string(kGetLongField), get_long_field,
                           error) ||
        !imports->Register(std::string(kGetFloatField), get_float_field,
                           error) ||
        !imports->Register(std::string(kSetIntField), set_int_field, error) ||
        !imports->Register(std::string(kSetFloatField), set_float_field, error) ||
        !imports->Register(std::string(kGetDoubleField), get_double_field,
                           error) ||
        !imports->Register(std::string(kNewObject),
                           adapt_to_direct(new_object_v, "NewObject"),
                           error) ||
        !imports->Register(std::string(kNewObjectV), new_object_v,
                           error) ||
        !imports->Register(std::string(kNewObjectA),
                           [this, compat = adapt_to_a(new_object_v, "NewObjectA"),
                            desktop_constructor, try_modeled_constructor](auto* regs, auto* err) {
                               // jvalue[] float bits are not C-promoted doubles.
                               if (backend_) return desktop_constructor(regs, true, err);
                               if (const auto geometry = try_modeled_constructor(regs, true, err))
                                   return *geometry;
                               return compat(regs, err);
                           }, error) ||
        !imports->Register(std::string(kNewString), new_string, error) ||
        !imports->Register(std::string(kGetStringLength), get_string_length,
                           error) ||
        !imports->Register(std::string(kGetStringChars), get_string_chars,
                           error) ||
        !imports->Register(std::string(kReleaseStringChars),
                           release_string_chars, error) ||
        !imports->Register(std::string(kNewStringUtf), new_string_utf,
                            error) ||
        !imports->Register(std::string(kGetStringUtfLength),
                           get_string_utf_length, error) ||
        !imports->Register(std::string(kGetStringUtfChars),
                           get_string_utf_chars, error) ||
        !imports->Register(std::string(kReleaseStringUtfChars),
                           release_string_utf_chars, error) ||
        !imports->Register("__isomr_jni_get_string_region", string_slot(220), error) ||
        !imports->Register("__isomr_jni_get_string_utf_region", string_slot(221), error) ||
        !imports->Register("__isomr_jni_get_string_critical", string_slot(224), error) ||
        !imports->Register("__isomr_jni_release_string_critical", string_slot(225), error) ||
        !imports->Register(std::string(kGetArrayLength), get_array_length,
                           error) ||
        !imports->Register(std::string(kNewObjectArray), new_object_array,
                           error) ||
        !imports->Register(std::string(kGetObjectArrayElement),
                           get_object_array_element, error) ||
        !imports->Register(std::string(kSetObjectArrayElement),
                           set_object_array_element, error) ||
        !imports->Register("__isomr_jni_new_boolean_array", array_handler(ARMR_ARRAY_NEW, ARMR_ARRAY_BOOLEAN), error) ||
        !imports->Register("__isomr_jni_new_char_array", array_handler(ARMR_ARRAY_NEW, ARMR_ARRAY_CHAR), error) ||
        !imports->Register("__isomr_jni_new_short_array", array_handler(ARMR_ARRAY_NEW, ARMR_ARRAY_SHORT), error) ||
        !imports->Register("__isomr_jni_new_float_array", array_handler(ARMR_ARRAY_NEW, ARMR_ARRAY_FLOAT), error) ||
        !imports->Register("__isomr_jni_new_double_array", array_handler(ARMR_ARRAY_NEW, ARMR_ARRAY_DOUBLE), error) ||
        !imports->Register("__isomr_jni_get_boolean_array_elements", array_handler(ARMR_ARRAY_GET, ARMR_ARRAY_BOOLEAN), error) ||
        !imports->Register("__isomr_jni_get_char_array_elements", array_handler(ARMR_ARRAY_GET, ARMR_ARRAY_CHAR), error) ||
        !imports->Register("__isomr_jni_get_short_array_elements", array_handler(ARMR_ARRAY_GET, ARMR_ARRAY_SHORT), error) ||
        !imports->Register("__isomr_jni_get_float_array_elements", array_handler(ARMR_ARRAY_GET, ARMR_ARRAY_FLOAT), error) ||
        !imports->Register("__isomr_jni_get_double_array_elements", array_handler(ARMR_ARRAY_GET, ARMR_ARRAY_DOUBLE), error) ||
        !imports->Register("__isomr_jni_release_boolean_array_elements", array_handler(ARMR_ARRAY_RELEASE, ARMR_ARRAY_BOOLEAN), error) ||
        !imports->Register("__isomr_jni_release_char_array_elements", array_handler(ARMR_ARRAY_RELEASE, ARMR_ARRAY_CHAR), error) ||
        !imports->Register("__isomr_jni_release_short_array_elements", array_handler(ARMR_ARRAY_RELEASE, ARMR_ARRAY_SHORT), error) ||
        !imports->Register("__isomr_jni_release_float_array_elements", array_handler(ARMR_ARRAY_RELEASE, ARMR_ARRAY_FLOAT), error) ||
        !imports->Register("__isomr_jni_release_double_array_elements", array_handler(ARMR_ARRAY_RELEASE, ARMR_ARRAY_DOUBLE), error) ||
        !imports->Register("__isomr_jni_get_boolean_array_region", array_handler(ARMR_ARRAY_READ, ARMR_ARRAY_BOOLEAN), error) ||
        !imports->Register("__isomr_jni_get_char_array_region", array_handler(ARMR_ARRAY_READ, ARMR_ARRAY_CHAR), error) ||
        !imports->Register("__isomr_jni_get_short_array_region", array_handler(ARMR_ARRAY_READ, ARMR_ARRAY_SHORT), error) ||
        !imports->Register("__isomr_jni_get_float_array_region", array_handler(ARMR_ARRAY_READ, ARMR_ARRAY_FLOAT), error) ||
        !imports->Register("__isomr_jni_get_double_array_region", array_handler(ARMR_ARRAY_READ, ARMR_ARRAY_DOUBLE), error) ||
        !imports->Register("__isomr_jni_set_boolean_array_region", array_handler(ARMR_ARRAY_WRITE, ARMR_ARRAY_BOOLEAN), error) ||
        !imports->Register("__isomr_jni_set_char_array_region", array_handler(ARMR_ARRAY_WRITE, ARMR_ARRAY_CHAR), error) ||
        !imports->Register("__isomr_jni_set_short_array_region", array_handler(ARMR_ARRAY_WRITE, ARMR_ARRAY_SHORT), error) ||
        !imports->Register("__isomr_jni_set_float_array_region", array_handler(ARMR_ARRAY_WRITE, ARMR_ARRAY_FLOAT), error) ||
        !imports->Register("__isomr_jni_set_double_array_region", array_handler(ARMR_ARRAY_WRITE, ARMR_ARRAY_DOUBLE), error) ||
        !imports->Register(std::string(kNewByteArray),
                           array_handler(ARMR_ARRAY_NEW, 1), error) ||
        !imports->Register(std::string(kNewIntArray),
                           array_handler(ARMR_ARRAY_NEW, 4), error) ||
        !imports->Register(std::string(kNewLongArray),
                           array_handler(ARMR_ARRAY_NEW, 8), error) ||
        !imports->Register(std::string(kGetPrimitiveArrayCritical),
                           array_handler(ARMR_ARRAY_GET, 0), error) ||
        !imports->Register(std::string(kReleasePrimitiveArrayCritical),
                           array_handler(ARMR_ARRAY_RELEASE, 0), error) ||
        !imports->Register(std::string(kGetByteArrayElements),
                           array_handler(ARMR_ARRAY_GET, 1), error) ||
        !imports->Register(std::string(kGetIntArrayElements),
                           array_handler(ARMR_ARRAY_GET, 4), error) ||
        !imports->Register(std::string(kGetLongArrayElements),
                           array_handler(ARMR_ARRAY_GET, 8), error) ||
        !imports->Register(std::string(kReleaseByteArrayElements),
                           array_handler(ARMR_ARRAY_RELEASE, 1), error) ||
        !imports->Register(std::string(kReleaseIntArrayElements),
                           array_handler(ARMR_ARRAY_RELEASE, 4), error) ||
        !imports->Register(std::string(kReleaseLongArrayElements),
                           array_handler(ARMR_ARRAY_RELEASE, 8), error) ||
        !imports->Register(std::string(kGetByteArrayRegion),
                           array_handler(ARMR_ARRAY_READ, 1), error) ||
        !imports->Register(std::string(kGetIntArrayRegion),
                           array_handler(ARMR_ARRAY_READ, 4), error) ||
        !imports->Register(std::string(kGetLongArrayRegion),
                           array_handler(ARMR_ARRAY_READ, 8), error) ||
        !imports->Register(std::string(kSetByteArrayRegion),
                           array_handler(ARMR_ARRAY_WRITE, 1), error) ||
        !imports->Register(std::string(kSetIntArrayRegion),
                           array_handler(ARMR_ARRAY_WRITE, 4), error) ||
        !imports->Register(std::string(kSetLongArrayRegion),
                           array_handler(ARMR_ARRAY_WRITE, 8), error) ||
        !imports->Register(std::string(kCallObjectMethodV),
                           call_object_method_v, error) ||
        !imports->Register(std::string(kCallObjectMethodA),
                           call_object_method_a, error) ||
        !imports->Register(std::string(kCallObjectMethod),
                           call_object_method, error) ||
        !imports->Register(std::string(kCallBooleanMethod),
                           call_boolean_method, error) ||
        !imports->Register(std::string(kCallBooleanMethodV),
                           call_boolean_method_v, error) ||
        !imports->Register(std::string(kCallBooleanMethodA),
                           call_boolean_method_a, error) ||
        !imports->Register(std::string(kCallByteMethod),
                           call_byte_method, error) ||
        !imports->Register(std::string(kCallByteMethodV),
                           call_byte_method_v, error) ||
        !imports->Register(std::string(kCallByteMethodA),
                           call_byte_method_a, error) ||
        !imports->Register(std::string(kCallCharMethod),
                           call_char_method, error) ||
        !imports->Register(std::string(kCallCharMethodV),
                           call_char_method_v, error) ||
        !imports->Register(std::string(kCallCharMethodA),
                           call_char_method_a, error) ||
        !imports->Register(std::string(kCallShortMethod),
                           call_short_method, error) ||
        !imports->Register(std::string(kCallShortMethodV),
                           call_short_method_v, error) ||
        !imports->Register(std::string(kCallShortMethodA),
                           call_short_method_a, error) ||
        !imports->Register(std::string(kCallIntMethod),
                           call_int_method, error) ||
        !imports->Register(std::string(kCallIntMethodV),
                           call_int_method_v, error) ||
        !imports->Register(std::string(kCallIntMethodA),
                           call_int_method_a, error) ||
        !imports->Register(std::string(kCallLongMethod),
                           call_long_method, error) ||
        !imports->Register(std::string(kCallLongMethodV),
                           call_long_method_v, error) ||
        !imports->Register(std::string(kCallLongMethodA),
                           call_long_method_a, error) ||
        !imports->Register(std::string(kCallFloatMethod),
                           call_float_method, error) ||
        !imports->Register(std::string(kCallFloatMethodV),
                           call_float_method_v, error) ||
        !imports->Register(std::string(kCallFloatMethodA),
                           call_float_method_a, error) ||
        !imports->Register(std::string(kCallDoubleMethod),
                           call_double_method, error) ||
        !imports->Register(std::string(kCallDoubleMethodV),
                           call_double_method_v, error) ||
        !imports->Register(std::string(kCallDoubleMethodA),
                           call_double_method_a, error) ||
        !imports->Register(std::string(kCallVoidMethod),
                           call_void_method, error) ||
        !imports->Register(std::string(kCallVoidMethodV),
                           call_void_method_v, error) ||
        !imports->Register(std::string(kCallVoidMethodA),
                           call_void_method_a, error) ||
        !imports->Register(std::string(kDeleteLocalRef), delete_local_ref,
                           error) ||
        !imports->Register(std::string(kIsSameObject), is_same_object,
                           error) ||
        !imports->Register(std::string(kNewLocalRef), new_reference(1),
                           error) ||
        !imports->Register(std::string(kGetObjectClass), get_object_class,
                           error) ||
        !imports->Register(std::string(kIsInstanceOf), is_instance_of,
                           error) ||
        !imports->Register(std::string(kNewGlobalRef), new_reference(2),
                           error) ||
        !imports->Register(std::string(kDeleteGlobalRef), delete_global_ref(2),
                           error) ||
        !imports->Register("__isomr_jni_new_direct_byte_buffer", direct_buffer(229), error) ||
        !imports->Register("__isomr_jni_get_direct_buffer_address", direct_buffer(230), error) ||
        !imports->Register("__isomr_jni_get_direct_buffer_capacity", direct_buffer(231), error) ||
        !imports->Register("__isomr_jni_get_object_ref_type", get_object_ref_type, error) ||
        !imports->Register(std::string(kNewWeakGlobalRef), new_reference(3), error) ||
        !imports->Register(std::string(kDeleteWeakGlobalRef), delete_global_ref(3), error) ||
        !imports->Register(std::string(kCallStaticObjectMethod),
                           call_static_object_method, error) ||
        !imports->Register(std::string(kCallStaticObjectMethodV),
                           call_static_object_method_v, error) ||
        !imports->Register(std::string(kCallStaticObjectMethodA),
                           call_static_object_method_a, error) ||
        !imports->Register(std::string(kCallStaticBooleanMethod),
                           call_static_boolean_method, error) ||
        !imports->Register(std::string(kCallStaticBooleanMethodV),
                           call_static_boolean_method_v, error) ||
        !imports->Register(std::string(kCallStaticBooleanMethodA),
                           call_static_boolean_method_a, error) ||
        !imports->Register(std::string(kCallStaticByteMethod),
                           call_static_byte_method, error) ||
        !imports->Register(std::string(kCallStaticByteMethodV),
                           call_static_byte_method_v, error) ||
        !imports->Register(std::string(kCallStaticByteMethodA),
                           call_static_byte_method_a, error) ||
        !imports->Register(std::string(kCallStaticCharMethod),
                           call_static_char_method, error) ||
        !imports->Register(std::string(kCallStaticCharMethodV),
                           call_static_char_method_v, error) ||
        !imports->Register(std::string(kCallStaticCharMethodA),
                           call_static_char_method_a, error) ||
        !imports->Register(std::string(kCallStaticShortMethod),
                           call_static_short_method, error) ||
        !imports->Register(std::string(kCallStaticShortMethodV),
                           call_static_short_method_v, error) ||
        !imports->Register(std::string(kCallStaticShortMethodA),
                           call_static_short_method_a, error) ||
        !imports->Register(std::string(kCallStaticIntMethod),
                           call_static_int_method, error) ||
        !imports->Register(std::string(kCallStaticIntMethodV),
                           call_static_int_method_v, error) ||
        !imports->Register(std::string(kCallStaticIntMethodA),
                           call_static_int_method_a, error) ||
        !imports->Register(std::string(kCallStaticLongMethod),
                           call_static_long_method, error) ||
        !imports->Register(std::string(kCallStaticLongMethodV),
                           call_static_long_method_v, error) ||
        !imports->Register(std::string(kCallStaticLongMethodA),
                           call_static_long_method_a, error) ||
        !imports->Register(std::string(kCallStaticFloatMethod),
                           call_static_float_method, error) ||
        !imports->Register(std::string(kCallStaticFloatMethodV),
                           call_static_float_method_v, error) ||
        !imports->Register(std::string(kCallStaticFloatMethodA),
                           call_static_float_method_a, error) ||
        !imports->Register(std::string(kCallStaticDoubleMethod),
                           call_static_double_method, error) ||
        !imports->Register(std::string(kCallStaticDoubleMethodV),
                           call_static_double_method_v, error) ||
        !imports->Register(std::string(kCallStaticDoubleMethodA),
                           call_static_double_method_a, error) ||
        !imports->Register(std::string(kCallStaticVoidMethod),
                           call_static_void_method, error) ||
        !imports->Register(std::string(kCallStaticVoidMethodV),
                           call_static_void_method_v, error) ||
        !imports->Register(std::string(kCallStaticVoidMethodA),
                           call_static_void_method_a, error) ||
        !imports->Register(std::string(kExceptionOccurred),
                           exception_occurred, error) ||
        !imports->Register(std::string(kExceptionDescribe), exception_describe, error) ||
        !imports->Register(std::string(kEnsureLocalCapacity), ensure_local_capacity, error) ||
        !imports->Register(std::string(kExceptionClear), exception_clear,
                           error) ||
        !imports->Register(std::string(kThrowNew), throw_new, error) ||
        !imports->Register(std::string(kThrowThrowable), throw_throwable,
                           error) ||
        !imports->Register(std::string(kFatalError), fatal_error, error) ||
        !imports->Register(std::string(kPushLocalFrame), push_local_frame,
                           error) ||
        !imports->Register(std::string(kPopLocalFrame), pop_local_frame,
                           error) ||
        !imports->Register(std::string(kRegisterNatives), register_natives,
                           error) ||
        !imports->Register(std::string(kUnregisterNatives),
                           unregister_natives, error) ||
        !imports->Register(std::string(kMonitorEnter), monitor(true), error) ||
        !imports->Register(std::string(kMonitorExit), monitor(false), error) ||
        !imports->Register(std::string(kGetJavaVm), get_java_vm, error) ||
        !((backend_ == nullptr &&
           [] {
               // Opt-in: measurements show CTR's load phases run FASTER
               // through the serialized host dispatch (SVC yields pace the
               // JNI-mutex handoff), so the inline stub stays off unless
               // ARMR_INLINE_EXC=1 is set for experiments.
               return host::EnvFlag("ARMR_INLINE_EXC");
           }())
              ? imports->RegisterInlineStub(
                    std::string(kExceptionCheck),
                    0x39402000U /* ldrb w0, [x0, #8] = env exception flag */,
                    0xd65f03c0U /* ret */, error)
              : imports->Register(std::string(kExceptionCheck),
                                  exception_check, error)) ||
        !imports->Register(std::string(kVmDestroy), vm_destroy, error) ||
        !imports->Register(std::string(kVmAttach), vm_attach, error) ||
        !imports->Register(std::string(kVmDetach), vm_detach, error) ||
        !imports->Register(std::string(kVmGetEnv), vm_get_env, error) ||
        !imports->Register(std::string(kVmAttachDaemon), vm_attach, error))
        return false;
    for (std::size_t slot = 4; slot < kEnvironmentSlotCount; ++slot) {
        std::string name;
        const int kind = armr_jni_slot(false, slot, &name, ReceiveJniText);
        if (kind == ARMR_JNI_IMPLEMENTED) continue;
        if (kind != ARMR_JNI_UNSUPPORTED) {
            SetError(error, "guest JNI environment slot lookup failed");
            return false;
        }
        if (!imports->Register(
                name,
                [this, slot](Aarch64ImportRegistry::Registers* registers,
                       std::string* call_error) {
                    if (registers != nullptr && slot >= 114 && slot <= 143) {
                        const std::lock_guard lock(mutex_);
                        const auto method =
                            method_references_.find((*registers)[2]);
                        const std::optional<std::string_view> class_type =
                            ClassTypeLocked((*registers)[1]);
                        if (method != method_references_.end()) {
                            SetError(call_error,
                                     "guest JNI environment slot " +
                                         std::to_string(slot) +
                                         " for class " +
                                         std::string(class_type.value_or(
                                             "<unknown>")) +
                                         " method " + method->second.name +
                                         " signature " +
                                         method->second.signature +
                                         " is not implemented");
                            return false;
                        }
                    }
                    if (registers != nullptr && slot >= 145 && slot <= 153) {
                        const std::lock_guard lock(mutex_);
                        const auto field =
                            field_references_.find((*registers)[2]);
                        if (field != field_references_.end()) {
                            SetError(call_error,
                                     "guest JNI environment slot " +
                                         std::to_string(slot) +
                                         " for static field " +
                                         field->second.name + " signature " +
                                         field->second.signature +
                                         " is not implemented");
                            return false;
                        }
                    }
                    if (registers != nullptr && slot >= 95 && slot <= 103) {
                        const std::lock_guard lock(mutex_);
                        const auto field =
                            field_references_.find((*registers)[2]);
                        if (field != field_references_.end()) {
                            SetError(call_error,
                                     "guest JNI environment slot " +
                                         std::to_string(slot) +
                                         " for instance field " +
                                         field->second.name + " signature " +
                                         field->second.signature +
                                         " is not implemented");
                            return false;
                        }
                    }
                    SetError(call_error,
                             "guest JNI environment slot " +
                                 std::to_string(slot) +
                                 " is not implemented");
                    return false;
                },
                error))
            return false;
    }
    return true;
}

bool GuestJni::Initialize(const Aarch64ImportRegistry& imports,
                          std::string* error) {
    if (initialization_attempted_) {
        SetError(error, initialized_ ? "guest JNI is already initialized"
                                     : "guest JNI initialization failed");
        return false;
    }
    initialization_attempted_ = true;
    if (!registration_attempted_ || !imports.sealed()) {
        SetError(error, "guest JNI imports are not sealed");
        return false;
    }
    vm_tables_ = armr_jni_vm_create(heap_ ? heap_->get() : nullptr, imports.get());
    if (!vm_tables_) {
        SetError(error, "guest JNI VM or environment table initialization failed");
        return false;
    }
    imports_ = &imports;
    initialized_ = true;
    return true;
}

void GuestJni::TrackLocalReferenceLocked(std::uint64_t reference) {
    if (reference == 0 || thread_state_ == nullptr) return;
    const std::optional<std::uint64_t> thread =
        thread_state_->CurrentErrnoAddress();
    if (!thread) return;
    if (!HasEnvironmentLocked(*thread)) return;
    armr_local_op(locals_.get(), ARMR_LOCAL_TRACK, *thread, reference);
}

void GuestJni::ForgetLocalReferenceLocked(std::uint64_t reference) {
    armr_local_op(locals_.get(), ARMR_LOCAL_FORGET, 0, reference);
}

void GuestJni::EnsureStubArrayStorageLocked(std::uint64_t reference,
                                            const std::string& return_type) {
    if (const auto width = PrimitiveKind(return_type)) {
        (void)armr_arrays_input(arrays_.get(), reference, width, nullptr, 0, 0);
    } else if (return_type.starts_with("[L") ||
               return_type.starts_with("[[")) {
        const ArmrElement empty{};
        (void)armr_objects_create(arrays_.get(), reference, JniText(return_type),
                                  0, &empty);
    }
}

bool GuestJni::CurrentThreadOwnsLocalReferenceLocked(
    std::uint64_t reference) const {
    const auto thread = Attachment();
    return thread != 0 && HasEnvironmentLocked(thread) &&
           armr_local_op(locals_.get(), ARMR_LOCAL_OWNER, 0, reference) == thread;
}

bool GuestJni::DeleteLocalReferenceLocked(std::uint64_t reference,
                                          std::string* error) {
    const auto object = object_references_.find(reference);
    if (object != object_references_.end()) {
        const std::uint64_t identity = object->second.identity;
        if (backend_ != nullptr &&
            !backend_->DeleteLocalRef(object->second.backend, error))
            return false;
        // Compat objects are pinned heap blocks the guest may still hold by
        // raw address (il2cpp field writes, retained builder chains). ART's
        // IndirectRefTable delete only drops the ref entry — the object
        // itself is GC-managed. Releasing the block here turns benign
        // stale writes into invalid-range faults, so drop the map entry but
        // leave the storage mapped; the block is reclaimed at Shutdown.
        if (backend_ != nullptr && !heap_->Release(reference, error))
            return false;
        object_references_.erase(object, backend_ == nullptr);
        ForgetLocalReferenceLocked(reference);
        return ReclaimLocked(identity, error);
    }
    const auto class_reference = class_references_.find(reference);
    if (class_reference != class_references_.end()) {
        if (backend_ != nullptr &&
            !backend_->DeleteLocalRef(class_reference->second.backend,
                                      error))
            return false;
        if (backend_ != nullptr && !heap_->Release(reference, error))
            return false;
        class_references_.erase(class_reference, backend_ == nullptr);
        ForgetLocalReferenceLocked(reference);
        return true;
    }
    SetError(error, "guest JNI DeleteLocalRef reference is invalid");
    return false;
}

bool GuestJni::DeleteLocalReference(std::uint64_t reference,
                                    std::string* error) {
    if (reference == 0) return true;
    const std::lock_guard lock(mutex_);
    // Unity's main/render split and StringBuilder traffic hand local refs
    // across attached JNI threads; a still-registered ref may be dropped by
    // whichever thread releases it, not only its creator. il2cpp reflection
    // cleanup also double-deletes (e.g. a reflected Method object is dropped
    // both as a call result and as a cached arg), which ART's
    // IndirectRefTable tolerates as a no-op. Match that: an untracked ref is
    // a traced success, not a hard failure.
    if (!armr_local_op(locals_.get(), ARMR_LOCAL_OWNER, 0, reference) &&
        !object_references_.contains(reference) &&
        !class_references_.contains(reference)) {
        if (armr_refs_query(refs_.get(), ARMR_REF_DELETED, 0, reference)) {
            SetError(error,
                     "guest JNI DeleteLocalRef reference is invalid");
            return false;
        }
        if (error != nullptr) {
            char detail[96];
            std::snprintf(detail, sizeof(detail),
                          "trace:jni-dellocalref-stale-0x%llx",
                          static_cast<unsigned long long>(reference));
            *error = detail;
        }
        return true;
    }
    return DeleteLocalReferenceLocked(reference, error);
}

bool GuestJni::HasEnvironmentLocked(std::uint64_t thread) const {
    return thread != 0 && armr_jni_env_get(vm_tables_, thread) != 0;
}

bool GuestJni::AttachCurrentThread(std::string* error) {
    const std::optional<std::uint64_t> handle =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (!handle) {
        SetError(error, "guest JNI thread is not attached to the runtime");
        return false;
    }
    const std::lock_guard lock(mutex_);
    if (!initialized_) {
        SetError(error, "guest JNI is not initialized");
        return false;
    }
    if (HasEnvironmentLocked(*handle)) return true;
    if (backend_ != nullptr && !backend_->AttachCurrentThread(error))
        return false;
    if (armr_jni_env_attach(vm_tables_, heap_->get(), *handle) != 0) return true;
    SetError(error, "guest JNI environment allocation failed");
    if (backend_ != nullptr) {
        std::string ignored;
        (void)backend_->DetachCurrentThread(&ignored);
    }
    return false;
}

bool GuestJni::DetachCurrentThread(std::string* error) {
    const std::optional<std::uint64_t> handle =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (!handle) {
        SetError(error, "guest JNI thread is not attached to the runtime");
        return false;
    }
    const std::lock_guard lock(mutex_);
    if (!initialized_) {
        SetError(error, "guest JNI is not initialized");
        return false;
    }
    if (!HasEnvironmentLocked(*handle)) {
        SetError(error, "guest JNI environment is not attached");
        return false;
    }
    while (const auto id = armr_monitor_detach_one(monitors_.get(), *handle)) {
        if (!ReclaimLocked(id, error)) return false;
    }
    std::vector<std::uint64_t> owned_references;
    if (!armr_local_refs(locals_.get(), *handle, 0, 0, &owned_references,
                         ReceiveReferences)) {
        SetError(error, "guest JNI local reference enumeration failed");
        return false;
    }
    for (const std::uint64_t reference : owned_references) {
        if (!DeleteLocalReferenceLocked(reference, error)) return false;
    }
    if (backend_ != nullptr && !backend_->DetachCurrentThread(error))
        return false;
    if (!armr_jni_env_detach(vm_tables_, heap_->get(), *handle)) {
        SetError(error, "guest JNI environment release failed");
        return false;
    }
    armr_local_op(locals_.get(), ARMR_LOCAL_DETACH, *handle, 0);
    armr_java_thread_detach(refs_.get(), *handle);
    return true;
}

std::size_t GuestJni::LoadCompatOverrides(const std::string& path,
                                          std::string* error, bool offline_only) {
    if (offline_only && backend_ != nullptr) return 0;
    char message[256]{};
    const auto count = armr_policy_load(policy_.get(), JniText(path),
                                        message, sizeof(message));
    if (*message) SetError(error, message);
    if (count)
        std::fprintf(stdout, "ISOMR_COMPAT_OVERRIDES count=%zu path=%s\n",
                     count, path.c_str());
    return count;
}

bool GuestJni::CopyLocalReferenceLocked(std::uint64_t source, std::uint64_t* out,
                                        std::string* call_error) {
    // Only called by compatibility framework dispatch, under the same JNI lock.
    const auto alias = armr_jni_alias(refs_.get(), locals_.get(), heap_->get(),
                                      Attachment(), source, 1, 0);
    if (!alias) {
        SetError(call_error, "guest JNI compatibility alias creation failed");
        return false;
    }
    *out = alias;
    return true;
}

std::optional<bool> GuestJni::TryJavaCallLocked(
    ArmrJavaCall kind, Aarch64ImportRegistry::Registers* registers,
    std::string* error) {
    if (backend_) return std::nullopt;
    std::uint64_t bits = 0;
    std::string text;
    std::string type;
    const ArmrJavaRequest request{(*registers)[2], (*registers)[1], (*registers)[3],
                                  Attachment(), static_cast<std::uint32_t>(kind)};
    auto reply = armr_java_resource_call(refs_.get(), method_references_.store.get(),
        locals_.get(), arrays_.get(), heap_->get(), address_space_->get(),
        files_ ? files_->get() : nullptr, request, &bits, &type, &text, ReceiveJniText);
    if (reply == ARMR_REPLY_UNMATCHED) {
        reply = armr_java_call(refs_.get(), method_references_.store.get(), locals_.get(),
            address_space_->get(), files_ ? files_->get() : nullptr, request,
            &bits, &type, &text, ReceiveJniText);
    }
    return FinishJavaReplyLocked(reply, kind, bits, type, text, registers, error);
}

std::optional<bool> GuestJni::FinishJavaReplyLocked(int reply, ArmrJavaCall kind,
    uint64_t bits, std::string& type, std::string& text,
    Aarch64ImportRegistry::Registers* registers, std::string* error) {
    // Intent replacement may release hidden strong aliases. Drain them
    // before exposing a return value, including the failed-allocation path.
    if (reply != ARMR_REPLY_UNMATCHED && !ReclaimLocked(0, error)) return false;
    switch (reply) {
        case 0:
            return std::nullopt;
        case 1:
            if (kind == ARMR_JAVA_FLOAT)
                registers->vector[0] = {static_cast<std::uint32_t>(bits), 0};
            else if (kind == ARMR_JAVA_DOUBLE)
                registers->vector[0] = {bits, 0};
            else
                (*registers)[0] = bits;
            return true;
        case 2:
            return CreateCompatibilityStringReferenceLocked(
                text, &(*registers)[0], error);
        case ARMR_REPLY_LOCAL_ALIAS:
            return CopyLocalReferenceLocked(bits, &(*registers)[0], error);
        case ARMR_REPLY_BUNDLE_SNAPSHOT:
        case ARMR_REPLY_PREFERENCE_OBJECT:
        case 3:
        case 4: {
            if (reply == 4) type = "[I";
            if (reply == ARMR_REPLY_BUNDLE_SNAPSHOT) type = "Landroid/os/Bundle;";
            if (reply == ARMR_REPLY_PREFERENCE_OBJECT && text.size() != 4) {
                SetError(error, "invalid preference snapshot selector"); return false;
            }
            const auto value = (reply == 4 || reply == ARMR_REPLY_PREFERENCE_OBJECT) ?
                std::string_view{} : std::string_view(text);
            const auto ref = AllocateCompatibilityReference(
                heap_, CompatibilityReferenceKind::kObject, type, value, error);
            if (!ref) return false;
            object_references_.emplace(
                ref, ObjectReference{ref, 0, type, std::string(value), 0});
            TrackLocalReferenceLocked(ref);
            if (reply == ARMR_REPLY_PREFERENCE_OBJECT &&
                !armr_preferences_bind(refs_.get(), bits, ref, JniText(text))) {
                DeleteLocalReferenceLocked(ref, error);
                SetError(error, "JNI preference snapshot binding failed");
                return false;
            }
            if (reply == ARMR_REPLY_BUNDLE_SNAPSHOT && !armr_bundle_snapshot(refs_.get(), bits, ref)) {
                DeleteLocalReferenceLocked(ref, error);
                SetError(error, "JNI Bundle snapshot failed");
                return false;
            }
            if (reply == 4 && !armr_arrays_input(arrays_.get(), ref, 4,
                                                text.data(), text.size(), 0)) {
                DeleteLocalReferenceLocked(ref, error);
                SetError(error, "guest JNI int array storage failed");
                return false;
            }
            (*registers)[0] = ref;
            return true;
        }
        case ARMR_REPLY_THROW:
            if (!armr_local_throw(locals_.get(), Attachment(),
                                  JniText(type), JniText(text), 0)) {
                SetError(error, "guest JNI pending exception creation failed");
                return false;
            }
            MirrorPendingExceptionLocked();
            (*registers)[0] = 0;
            if (kind == ARMR_JAVA_FLOAT || kind == ARMR_JAVA_DOUBLE)
                registers->vector[0] = {};
            return true;
        default:
            SetError(error, text.empty() ? "JNI class dispatch failed" : text);
            return false;
    }
}

bool GuestJni::ApplyCompatOverride(
    const char* kind, const std::string& class_type,
    const std::string& name, const std::string& signature, void* registers_v,
    std::string* call_error) {
    auto* registers =
        static_cast<Aarch64ImportRegistry::Registers*>(registers_v);
    std::uint64_t bits = 0;
    std::string value;
    const int result = armr_policy_find(
        policy_.get(), JniText(kind), JniText(class_type), JniText(name),
        JniText(signature), &bits, &value, ReceiveJniText);
    if (result < 0) {
        SetError(call_error, "JNI policy lookup failed");
        return false;
    }
    if (result == 1) {
        (*registers)[0] = bits;
        return true;
    }
    if (result == 2) {
        registers->vector[0] = {bits, 0};
        return true;
    }
    if (result == 3)
        return CreateCompatibilityStringReferenceLocked(
            value, &(*registers)[0], call_error);
    if (result == 4 || result == 5) {
        if (value.empty()) value = ReturnType(signature);
        if (value.empty() || value == "V") {
            (*registers)[0] = 0;
            return true;
        }
        if (!value.starts_with("[") &&
            !(value.starts_with("L") && value.ends_with(";")))
            value = "L" + value + ";";
        const auto reference = AllocateCompatibilityReference(
            heap_, CompatibilityReferenceKind::kObject, value, {}, call_error);
        if (!reference) return false;
        object_references_.emplace(
            reference, ObjectReference{reference, 0, value, {}, 0});
        TrackLocalReferenceLocked(reference);
        EnsureStubArrayStorageLocked(reference, value);
        (*registers)[0] = reference;
        return true;
    }
    // No flat-file override matched: consult the per-game script (mutex_ is
    // held, so the handler only uses the context's locked ops).
    if (scripted_jni_handler_) {
        ScriptedJniContext context{};
        context.kind = kind;
        context.class_type = class_type;
        context.name = name;
        context.signature = signature;
        context.receiver = (*registers)[1];
        context.method_ref = (*registers)[2];
        context.args_source = (*registers)[3];
        context.registers_v = registers;
        context.call_error = call_error;
        context.jni = this;
        if (scripted_jni_handler_(context)) return true;
        if (call_error != nullptr && !call_error->empty()) return false;
    }
    return false;
}

bool GuestJni::CreateCompatibilityClassReference(
    std::string_view type, std::uint64_t* reference, std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::lock_guard lock(mutex_);
    if (backend_ != nullptr) {
        SetError(error,
                 "compatibility class references are unavailable with a desktop JVM backend");
        return false;
    }
    const std::optional<std::uint64_t> thread =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (!initialized_ || !thread || !HasEnvironmentLocked(*thread) ||
        reference == nullptr ||
        !IsBoundedMetadata(type, 1024)) {
        SetError(error, "compatibility class reference type is invalid");
        return false;
    }
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kClass, type, {}, error);
    if (allocation == 0) {
        SetError(error, "compatibility class reference allocation failed");
        return false;
    }
    class_references_.emplace(
        allocation, ClassReference{allocation, std::string(type), 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityTypedObjectReference(
    std::string_view type, std::uint64_t* reference, std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::lock_guard lock(mutex_);
    if (backend_ != nullptr) {
        SetError(error,
                 "compatibility object references are unavailable with a desktop JVM backend");
        return false;
    }
    const std::optional<std::uint64_t> thread =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (!initialized_ || !thread || !HasEnvironmentLocked(*thread) ||
        reference == nullptr ||
        !IsBoundedMetadata(type, 1024)) {
        SetError(error, "compatibility object reference type is invalid");
        return false;
    }
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, type, {}, error);
    if (allocation == 0) {
        SetError(error, "compatibility object reference allocation failed");
        return false;
    }
    object_references_.emplace(
        allocation,
        ObjectReference{allocation, 0, std::string(type), {}, 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityTypedObjectReferenceLocked(
    std::string_view type, std::uint64_t* reference, std::string* error) {
    if (reference != nullptr) *reference = 0;
    if (backend_ != nullptr) {
        SetError(error,
                 "compatibility object references are unavailable with a desktop JVM backend");
        return false;
    }
    const std::optional<std::uint64_t> thread =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (!initialized_ || !thread || !HasEnvironmentLocked(*thread) ||
        reference == nullptr || !IsBoundedMetadata(type, 1024)) {
        SetError(error, "compatibility object reference type is invalid");
        return false;
    }
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, type, {}, error);
    if (allocation == 0) {
        SetError(error, "compatibility object reference allocation failed");
        return false;
    }
    object_references_.emplace(
        allocation,
        ObjectReference{allocation, 0, std::string(type), {}, 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

// ---- ScriptedJniContext (locked-context helpers for game scripts) --------

void GuestJni::set_scripted_jni_handler(
    std::function<bool(ScriptedJniContext&)> handler) {
    scripted_jni_handler_ = std::move(handler);
}

std::optional<std::uint64_t> ScriptedJniContext::FileSize(
    std::string_view path) const {
    std::uint64_t size = 0;
    if (!jni->files_ ||
        !armr_jni_file_size(jni->files_->get(), JniText(path), &size))
        return std::nullopt;
    return size;
}

bool ScriptedJniContext::SetLongs(std::uint64_t ref,
                                  const std::uint64_t* values,
                                  std::size_t count) {
    const auto id = jni->ReferenceIdentityLocked(ref);
    if (!id) return false;
    const auto length = armr_arrays_length(jni->arrays_.get(), *id, 8);
    return length != SIZE_MAX && count <= length &&
           armr_arrays_input(jni->arrays_.get(), *id, 8, values, count * 8, 1);
}

bool ScriptedJniContext::Arg(std::size_t index, std::uint64_t* value,
                             std::string* error) const {
    if (typed_instance_call) {
        if (!value || index >= typed_count) {
            SetError(error, "scripted JNI argument is outside the validated signature");
            return false;
        }
        *value = typed_arguments[index];
        return true;
    }
    if (jni == nullptr || args_source == 0) {
        SetError(error, "scripted jni call has no argument source");
        return false;
    }
    return ReadGuestGeneralArgument(jni->address_space_, args_source, value,
                                    error, index);
}

void ScriptedJniContext::SetResult(std::uint64_t value) {
    auto* registers =
        static_cast<Aarch64ImportRegistry::Registers*>(registers_v);
    (*registers)[0] = value;
}

void ScriptedJniContext::SetFloatResult(float value) {
    auto* registers =
        static_cast<Aarch64ImportRegistry::Registers*>(registers_v);
    registers->SetFloatResult(value);
}

void ScriptedJniContext::SetDoubleResult(double value) {
    auto* registers =
        static_cast<Aarch64ImportRegistry::Registers*>(registers_v);
    registers->vector[0] = {};
    registers->vector[0][0] = std::bit_cast<std::uint64_t>(value);
}

bool ScriptedJniContext::CreateString(std::string_view value,
                                      std::uint64_t* reference,
                                      std::string* error) {
    const bool created = jni->CreateCompatibilityStringReferenceLocked(value, reference, error);
    if (created && typed_instance_call) last_created_reference = *reference;
    return created;
}

bool ScriptedJniContext::CreateObject(std::string_view type,
                                      std::uint64_t* reference,
                                      std::string* error) {
    const bool created = jni->CreateCompatibilityTypedObjectReferenceLocked(type, reference, error);
    if (created && typed_instance_call) last_created_reference = *reference;
    return created;
}

bool ScriptedJniContext::ReadString(std::uint64_t reference,
                                    std::string* value,
                                    std::string* error) const {
    const auto local = jni->object_references_.find(reference);
    if (local != jni->object_references_.end()) {
        *value = local->second.string_value;
        return true;
    }
    const auto global = jni->global_object_references_.find(reference);
    if (global != jni->global_object_references_.end()) {
        *value = global->second.string_value;
        return true;
    }
    SetError(error, "scripted jni string read: reference is untracked");
    return false;
}

bool ScriptedJniContext::WriteObjectString(std::uint64_t reference,
                                           std::string_view value,
                                           std::string* error) {
    if (armr_refs_write(jni->refs_.get(), reference, ARMR_TEXT_SET, JniText(value)))
        return true;
    SetError(error, "scripted jni string write: reference is untracked");
    return false;
}

std::optional<std::string> ScriptedJniContext::ObjectType(
    std::uint64_t reference) const {
    const auto local = jni->object_references_.find(reference);
    if (local != jni->object_references_.end()) return local->second.type;
    const auto global = jni->global_object_references_.find(reference);
    if (global != jni->global_object_references_.end())
        return global->second.type;
    const auto local_class = jni->class_references_.find(reference);
    if (local_class != jni->class_references_.end())
        return local_class->second.type;
    const auto global_class = jni->global_class_references_.find(reference);
    if (global_class != jni->global_class_references_.end())
        return global_class->second.type;
    return std::nullopt;
}

bool GuestJni::CreateCompatibilityStringReferenceLocked(
    std::string_view value, std::uint64_t* reference, std::string* error) {
    if (reference != nullptr) *reference = 0;
    if (backend_ != nullptr) {
        SetError(error,
                 "compatibility string references are unavailable with a desktop JVM backend");
        return false;
    }
    const std::optional<std::uint64_t> thread =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (!initialized_ || !thread || !HasEnvironmentLocked(*thread) ||
        reference == nullptr || value.find('\0') != std::string_view::npos ||
        // Short byte strings retain the existing deferred decoding contract.
        // Larger canonical strings must fit the UTF-16 unit limit.
        (value.size() > 4096 &&
         !armr_jni_decode(JniText(value), nullptr))) {
        SetError(error, "compatibility string reference value is invalid");
        return false;
    }
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kString, "Ljava/lang/String;",
        value, error);
    if (allocation == 0) {
        SetError(error, "compatibility string reference allocation failed");
        return false;
    }
    object_references_.emplace(
        allocation,
        ObjectReference{allocation, 0, "Ljava/lang/String;",
                        std::string(value), 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityStringReference(
    std::string_view value, std::uint64_t* reference, std::string* error) {
    const std::lock_guard lock(mutex_);
    return CreateCompatibilityStringReferenceLocked(value, reference, error);
}

bool GuestJni::CreateCompatibilityReflectedMethodReference(
    std::uint64_t declaring_class_reference, std::string_view name,
    std::string_view signature, std::uint64_t* reference,
    std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::lock_guard lock(mutex_);
    const std::optional<std::uint64_t> class_identity =
        ReferenceIdentityLocked(declaring_class_reference);
    const std::optional<std::string_view> class_type =
        ClassTypeLocked(declaring_class_reference);
    const std::optional<std::uint64_t> thread =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (backend_ != nullptr || !initialized_ || !thread ||
        !HasEnvironmentLocked(*thread) || reference == nullptr ||
        !class_identity || !class_type ||
        !IsClassReferenceLocked(declaring_class_reference) ||
        !IsBoundedMetadata(name, 1024) || !IsMethodSignature(signature)) {
        SetError(error,
                 "compatibility reflected method arguments are invalid");
        return false;
    }
    const auto existing = method_references_.id(
        nullptr, *class_identity, *class_type, name, signature, false);
    const auto method_reference = existing ? existing : method_references_.id(
        heap_->get(), *class_identity, *class_type, name, signature, false);
    if (!method_reference) {
        SetError(error, "compatibility reflected method id allocation failed");
        return false;
    }
    constexpr std::string_view kMethodType =
        "Ljava/lang/reflect/Method;";
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, kMethodType, {}, error);
    if (allocation == 0) {
        if (!existing)
            armr_member_remove(method_references_.store.get(), heap_->get(),
                               method_reference);
        SetError(error,
                 "compatibility reflected method object allocation failed");
        return false;
    }
    object_references_.emplace(
        allocation,
        ObjectReference{allocation, method_reference,
                        std::string(kMethodType), {}, 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityEmptyObjectArrayReference(
    std::uint64_t* reference, std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::lock_guard lock(mutex_);
    const std::optional<std::uint64_t> thread =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (backend_ != nullptr || !initialized_ || !thread ||
        !HasEnvironmentLocked(*thread) || reference == nullptr) {
        SetError(error,
                 "compatibility empty object array arguments are invalid");
        return false;
    }
    constexpr std::string_view kArrayType = "[Ljava/lang/Object;";
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, kArrayType, {}, error);
    if (allocation == 0) {
        SetError(error,
                 "compatibility empty object array allocation failed");
        return false;
    }
    object_references_.emplace(
        allocation,
        ObjectReference{allocation, 0, std::string(kArrayType), {}, 0});
    const auto first = ArmrElement{};
    if (!armr_objects_create(arrays_.get(), allocation, JniText(kArrayType),
                             0, &first))
        return false;
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilitySingleObjectArrayReference(
    std::uint64_t element, std::uint64_t* reference, std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::lock_guard lock(mutex_);
    const std::optional<std::uint64_t> thread =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (backend_ != nullptr || !initialized_ || !thread ||
        !HasEnvironmentLocked(*thread) || reference == nullptr) {
        SetError(error,
                 "compatibility object array arguments are invalid");
        return false;
    }
    constexpr std::string_view kArrayType = "[Ljava/lang/Object;";
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, kArrayType, {}, error);
    if (allocation == 0) {
        SetError(error,
                 "compatibility object array allocation failed");
        return false;
    }
    object_references_.emplace(
        allocation,
        ObjectReference{allocation, 0, std::string(kArrayType), {}, 0});
    std::optional<ObjectArrayElement> snapshot;
    const std::optional<std::uint64_t> element_identity =
        ReferenceIdentityLocked(element);
    if (element != 0 && element_identity) {
        const auto local_object =
            FindOwnedLocalObjectReferenceLocked(element);
        const auto global_object =
            global_object_references_.find(element);
        const bool local = local_object != object_references_.end();
        if (local || global_object != global_object_references_.end()) {
            const std::uint64_t method =
                local ? local_object->second.method_reference
                      : global_object->second.method_reference;
            const std::string& type =
                local ? local_object->second.type
                      : global_object->second.type;
            const std::string& value =
                local ? local_object->second.string_value
                      : global_object->second.string_value;
            snapshot = ObjectArrayElement{false, *element_identity, method,
                                          type, value};
        }
    }
    const auto first = View(snapshot);
    if (!armr_objects_create(arrays_.get(), allocation, JniText(kArrayType),
                             1, &first))
        return false;
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityLongReference(
    std::int64_t value, std::uint64_t* reference, std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::lock_guard lock(mutex_);
    const std::optional<std::uint64_t> thread =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (backend_ != nullptr || !initialized_ || !thread ||
        !HasEnvironmentLocked(*thread) || reference == nullptr) {
        SetError(error, "compatibility Long arguments are invalid");
        return false;
    }
    // Mirrors the Long.valueOf dispatch: the decimal value lives in the
    // reference's string storage so longValue()/toString() read it back.
    const std::string decimal = std::to_string(value);
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, "Ljava/lang/Long;",
        decimal, error);
    if (allocation == 0) {
        SetError(error, "compatibility Long allocation failed");
        return false;
    }
    object_references_.emplace(
        allocation,
        ObjectReference{allocation, 0, "Ljava/lang/Long;", decimal, 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityLongArrayReference(
    std::vector<std::uint64_t> elements, std::uint64_t* reference,
    std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, "[J", {}, error);
    if (allocation == 0) {
        SetError(error, "compatibility long array allocation failed");
        return false;
    }
    const std::lock_guard lock(mutex_);
    if (!armr_arrays_input(arrays_.get(), allocation, 8, elements.data(),
                           elements.size() * sizeof(elements[0]), 0)) {
        std::string ignored;
        (void)heap_->Release(allocation, &ignored);
        SetError(error, "compatibility primitive array storage failed");
        return false;
    }
    object_references_.emplace(
        allocation, ObjectReference{allocation, 0, "[J", {}, 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityIntArrayReference(
    std::vector<std::uint32_t> elements, std::uint64_t* reference,
    std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, "[I", {}, error);
    if (allocation == 0) {
        SetError(error, "compatibility int array allocation failed");
        return false;
    }
    const std::lock_guard lock(mutex_);
    if (!armr_arrays_input(arrays_.get(), allocation, 4, elements.data(),
                           elements.size() * sizeof(elements[0]), 0)) {
        std::string ignored;
        (void)heap_->Release(allocation, &ignored);
        SetError(error, "compatibility primitive array storage failed");
        return false;
    }
    object_references_.emplace(
        allocation, ObjectReference{allocation, 0, "[I", {}, 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityByteArrayReference(
    std::vector<std::uint8_t> elements, std::uint64_t* reference,
    std::string* error) {
    if (reference != nullptr) *reference = 0;
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject, "[B", {}, error);
    if (allocation == 0) {
        SetError(error, "compatibility byte array allocation failed");
        return false;
    }
    const std::lock_guard lock(mutex_);
    if (!armr_arrays_input(arrays_.get(), allocation, 1, elements.data(),
                           elements.size() * sizeof(elements[0]), 0)) {
        std::string ignored;
        (void)heap_->Release(allocation, &ignored);
        SetError(error, "compatibility primitive array storage failed");
        return false;
    }
    object_references_.emplace(
        allocation, ObjectReference{allocation, 0, "[B", {}, 0});
    TrackLocalReferenceLocked(allocation);
    *reference = allocation;
    return true;
}

bool GuestJni::CreateCompatibilityMotionEventReference(
    int action, float x, float y, std::int64_t event_time_ms,
    std::uint64_t* reference, std::string* error) {
    if (!reference) return false;
    *reference = 0;
    const std::uint64_t allocation = AllocateCompatibilityReference(
        heap_, CompatibilityReferenceKind::kObject,
        "android/view/MotionEvent", {}, error);
    if (allocation == 0) {
        SetError(error, "compatibility MotionEvent allocation failed");
        return false;
    }
    const std::lock_guard lock(mutex_);
    object_references_.emplace(
        allocation,
        ObjectReference{allocation, 0, "android/view/MotionEvent", {}, 0});
    TrackLocalReferenceLocked(allocation);
    if (!armr_motion_set(refs_.get(), allocation, 0, action, x, y, event_time_ms)) {
        DeleteLocalReferenceLocked(allocation, error);
        SetError(error, "guest JNI MotionEvent storage failed");
        return false;
    }
    *reference = allocation;
    return true;
}

bool GuestJni::ReleaseCompatibilityLocalReference(
    std::uint64_t reference, std::string* error) {
    {
        const std::lock_guard lock(mutex_);
        if (backend_ != nullptr) {
            SetError(error,
                     "compatibility local reference release is unavailable with a desktop JVM backend");
            return false;
        }
        if (!initialized_ || reference == 0) {
            SetError(error, "compatibility local reference is invalid");
            return false;
        }
    }
    return DeleteLocalReference(reference, error);
}

ArmrElement GuestJni::View(const std::optional<ObjectArrayElement>& element) {
    if (!element) return {};
    return {element->identity, element->method_reference,
            element->is_class ? 1 : 0, JniText(element->type),
            JniText(element->string_value)};
}

bool GuestJni::ReadElement(std::uint64_t id, std::size_t index,
                           std::optional<ObjectArrayElement>* out) const {
    ArmrElement view{};
    ObjectArrayElement item{};
    if (!armr_objects_get(arrays_.get(), id, index, &view, &item.type,
                          &item.string_value, ReceiveJniText))
        return false;
    out->reset();
    if (view.identity) {
        item.identity = view.identity;
        item.method_reference = view.method;
        item.is_class = view.is_class != 0;
        *out = std::move(item);
    }
    return true;
}

bool GuestJni::ReclaimLocked(std::uint64_t identity, std::string* error) {
    // Arrays and retained framework references can release more identities.
    // Drain iteratively so guest object graphs cannot consume the host stack.
    for (;;) {
        if (identity && !armr_monitor_retains(monitors_.get(), identity) &&
            !armr_objects_retained(arrays_.get(), identity) &&
            armr_refs_remove(refs_.get(), ARMR_RECLAIM, identity, 0) &&
            IdentityHasAttachmentsLocked(identity)) {
            if (!EraseIdentityAttachmentsLocked(identity, error)) return false;
        }
        // A framework owner has dropped a hidden global alias. Follow the
        // same release and identity checks as an explicit DeleteGlobalRef,
        // but no desktop JNI ref is involved.
        if (const auto retained = armr_refs_next_retained(refs_.get())) {
            const auto object = global_object_references_.find(retained);
            if (object == global_object_references_.end()) {
                SetError(error, "guest JNI retained framework reference missing");
                return false;
            }
            identity = object->second.identity;
            if (!heap_->Release(retained, error)) return false;
            global_object_references_.erase(object);
            continue;
        }
        identity = armr_objects_next(arrays_.get());
        if (!identity) break;
    }
    return true;
}

bool GuestJni::IdentityHasAttachmentsLocked(std::uint64_t identity) const {
    return armr_arrays_length(arrays_.get(), identity, 0) != SIZE_MAX ||
           armr_objects_length(arrays_.get(), identity, {}) != SIZE_MAX ||
           http_tasks_.contains(identity) ||
           interface_proxies_.contains(identity) ||
           alert_dialog_builders_.contains(identity) ||
           handler_callbacks_.contains(identity) ||
           message_callbacks_.contains(identity) ||
           std::any_of(choreographer_callbacks_.begin(),
                       choreographer_callbacks_.end(),
                       [identity](const auto& entry) {
                           return entry.first == identity;
                       }) ||
           std::any_of(display_listeners_.begin(), display_listeners_.end(),
                       [identity](const auto& entry) {
                           return entry.first == identity;
                       });
}

bool GuestJni::EraseIdentityAttachmentsLocked(std::uint64_t identity,
                                              std::string* error) {
    if (identity != 0 && !armr_arrays_remove(arrays_.get(), heap_->get(), identity)) {
        SetError(error, "guest JNI primitive array cleanup failed");
        return false;
    }
    armr_objects_remove(arrays_.get(), identity);
    http_tasks_.erase(identity);
    interface_proxies_.erase(identity);
    alert_dialog_builders_.erase(identity);
    handler_callbacks_.erase(identity);
    message_callbacks_.erase(identity);
    std::erase_if(choreographer_callbacks_,
                  [identity](const auto& entry) {
                      return entry.first == identity;
                  });
    std::erase_if(display_listeners_, [identity](const auto& entry) {
        return entry.first == identity;
    });
    return true;
}

bool GuestJni::Shutdown(std::string* error) {
    const std::lock_guard lock(mutex_);
    if (!initialized_) {
        SetError(error, "guest JNI is not initialized");
        return false;
    }
    if (armr_jni_env_count(vm_tables_) != 0) {
        SetError(error, "guest JNI still has attached environments");
        return false;
    }
    if (!armr_monitors_empty(monitors_.get())) {
        SetError(error, "guest JNI monitors still owned or contended");
        return false;
    }
    if (!armr_arrays_remove(arrays_.get(), heap_->get(), 0)) {
        SetError(error, "guest JNI primitive array shutdown failed");
        return false;
    }
    if (!armr_string_clear(refs_.get(), heap_->get())) {
        SetError(error, "guest JNI string buffer shutdown failed");
        return false;
    }
    armr_objects_remove(arrays_.get(), 0);
    interface_proxies_.clear();
    pending_ui_tasks_.clear();
    handler_callbacks_.clear();
    message_callbacks_.clear();
    queued_message_arguments_.clear();
    alert_dialog_builders_.clear();
    armr_local_op(locals_.get(), ARMR_LOCAL_DETACH, 0, 0);
    if (!armr_natives_remove(natives_.get(), {})) {
        SetError(error, "guest JNI native registry reset failed");
        return false;
    }
    const auto drain = [this, error](auto& table, ArmrRefKind kind, bool global) {
        while (const auto ref = armr_refs_query(refs_.get(), ARMR_REF_FIRST, kind, 0)) {
            const auto record = table.find(ref);
            if (!record) return false;
            if (backend_ && record->second.backend) {
                const bool ok = global
                    ? backend_->DeleteGlobalRef(record->second.backend, error)
                    : backend_->DeleteLocalRef(record->second.backend, error);
                if (!ok) return false;
                armr_refs_clear_backend(refs_.get(), kind, ref);
            }
            if (!heap_->Release(ref, error)) return false;
            table.erase(record);
        }
        return true;
    };
    if (!drain(global_object_references_, ARMR_GLOBAL_OBJECT, true) ||
        !drain(global_class_references_, ARMR_GLOBAL_CLASS, true) ||
        !drain(object_references_, ARMR_LOCAL_OBJECT, false))
        return false;
    offline_consent_error_ = 0;
    for (const auto* table : {&field_references_, &method_references_}) {
        auto* store = table->store.get();
        while (const auto id = armr_member_first(store)) {
            ArmrMemberView member{};
            if (!armr_member_get(store, id, &member)) return false;
            if (backend_ && member.backend) {
                const bool deleted = table == &field_references_
                    ? backend_->DeleteField(member.backend, error)
                    : backend_->DeleteMethod(member.backend, error);
                if (!deleted) return false;
            }
            if (!armr_member_remove(store, heap_->get(), id)) {
                SetError(error, "guest JNI member release failed");
                return false;
            }
        }
    }
    if (!drain(class_references_, ARMR_LOCAL_CLASS, false)) return false;
    while (const auto block = armr_refs_query(refs_.get(), ARMR_REF_PINNED, 0, 0)) {
        if (!heap_->Release(block, error) ||
            !armr_refs_remove(refs_.get(), ARMR_UNPIN, block, 0))
            return false;
    }
    if (!armr_refs_remove(refs_.get(), ARMR_RESET_REFS, 0, 0)) return false;
    uncaught_exception_build_id_.clear();
    allowed_screen_orientations_.reset();
    platform_setup_.reset();
    advertising_id_native_pointer_.reset();
    advertising_info_requested_ = false;
    analytics_value_key_.reset();
    pending_analytics_value_requests_.clear();
    analytics_value_request_sequence_ = 0;
    pending_age_signals_requests_.clear();
    age_signals_request_sequence_ = 0;
    pending_popup_dialog_requests_.clear();
    popup_dialog_request_sequence_ = 0;
    firebase_analytics_configuration_.reset();
    firebase_analytics_collection_enabled_.reset();
    referrer_fetch_native_pointer_.reset();
    web_view_user_agent_native_pointer_.reset();
    http_headers_.clear();
    http_tasks_.clear();
    last_http_cancel_request_id_.reset();
    http_lifecycle_events_.fill({});
    http_lifecycle_event_count_ = 0;
    http_lifecycle_event_next_ = 0;
    http_lifecycle_event_sequence_ = 0;
    http_observation_events_.fill({});
    http_observation_event_count_ = 0;
    http_observation_event_next_ = 0;
    http_observation_event_sequence_ = 0;
    http_observation_owner_thread_hash_ = 0;
    device_impl_started_ = false;
    device_screen_info_requested_ = false;
    platform_splash_visible_.reset();
    haptics_in_external_display_enabled_.reset();
    haptics_vibrate_requests_ = 0;
    armr_local_op(locals_.get(), ARMR_LOCAL_CLEAR, Attachment(), 0);
    keep_screen_on_.reset();
    startup_loading_finished_ = false;
    input_map_provider_initialized_ = false;
    app_not_responding_ui_task_requested_ = false;
    app_not_responding_task_processor_active_ = false;
    ads_platform_activity_identity_.reset();
    ads_network_listener_native_pointer_.reset();
    google_billing_connect_requested_ = false;
    facebook_sdk_teardown_requested_ = false;
    ads_http_reset_requested_ = false;
    braze_configuration_.reset();
    notification_token_provider_disconnected_ = false;
    notification_cancel_all_requested_ = false;
    local_notification_cancel_all_requested_ = false;
    local_notification_schedule_.reset();
    ff_base_sdk_initialized_ = false;
    if (!armr_jni_vm_stop(vm_tables_, heap_->get())) {
        SetError(error, "guest JNI VM table release failed");
        return false;
    }
    imports_ = nullptr;
    initialized_ = false;
    return true;
}

std::uint64_t GuestJni::vm_address() const {
    const std::lock_guard lock(mutex_);
    return armr_jni_env_get(vm_tables_, 0);
}

std::size_t GuestJni::registered_native_count() const {
    const std::lock_guard lock(mutex_);
    return armr_natives_list(natives_.get(), nullptr, 0);
}

std::vector<GuestJni::RegisteredNativeDescriptor>
GuestJni::RegisteredNativesForClass(std::string_view class_type) const {
    auto descriptors = AllRegisteredNatives();
    std::erase_if(descriptors, [&](const auto& d) {
        return !ReceiverClassMatches(d.class_type, class_type);
    });
    return descriptors;
}

std::vector<GuestJni::RegisteredNativeDescriptor>
GuestJni::AllRegisteredNatives() const {
    const std::lock_guard lock(mutex_);
    std::vector<ArmrNativeRegistrationView> views(
        armr_natives_list_proven(natives_.get(), nullptr, 0));
    if (armr_natives_list_proven(natives_.get(), views.data(), views.size()) !=
        views.size()) return {};
    std::vector<RegisteredNativeDescriptor> descriptors;
    descriptors.reserve(views.size());
    for (const auto& view : views) {
        const auto& entry = view.descriptor;
        descriptors.push_back(RegisteredNativeDescriptor{
            std::string(entry.type.data, entry.type.length),
            std::string(entry.name.data, entry.name.length),
            std::string(entry.signature.data, entry.signature.length),
            view.package.length ? std::string(view.package.data, view.package.length) : std::string{},
            view.declared_static < 0 ? std::nullopt : std::optional<bool>{view.declared_static != 0}});
    }
    return descriptors;
}

std::optional<GuestJni::RegisteredNativeHandle>
GuestJni::FindRegisteredNative(std::string_view class_type,
                               std::string_view name,
                               std::string_view signature) const {
    const std::lock_guard lock(mutex_);
    RegisteredNativeHandle handle{};
    handle.id = armr_natives_find(natives_.get(),
        {JniText(class_type), JniText(name), JniText(signature)},
        &handle.generation);
    if (!handle.id) return std::nullopt;
    return handle;
}

std::optional<std::uint64_t> GuestJni::FindRegisteredNativeFunction(
    std::string_view class_type, std::string_view name,
    std::string_view signature) const {
    const auto handle =
        FindRegisteredNative(class_type, name, signature);
    if (!handle) return std::nullopt;
    std::uint64_t function = 0;
    if (!ResolveRegisteredNativeTarget(*handle, &function, nullptr))
        return std::nullopt;
    return function;
}

bool GuestJni::ResolveRegisteredNativeTarget(RegisteredNativeHandle handle,
                                             std::uint64_t* function,
                                             std::string* error) const {
    const std::lock_guard lock(mutex_);
    const auto pc = armr_natives_resolve(
        natives_.get(), handle.id, handle.generation);
    if (!function || !pc) {
        SetError(error,
                 "registered guest JNI native handle is stale or invalid");
        return false;
    }
    if (armr_natives_dex_proven(natives_.get(), handle.id, handle.generation) &&
        (!address_space_ || !address_space_->IsElfCodeAddress(pc))) {
        SetError(error, "DEX-proven guest native target no longer has loaded ELF code");
        return false;
    }
    *function = pc;
    return true;
}

bool GuestJni::ResolveRegisteredNativeProven(
    RegisteredNativeHandle handle,
    std::string_view class_type, std::string_view name,
    std::string_view signature, std::string_view proof_package,
    ResolvedRegisteredNative* resolved, std::string* error) const {
    const std::lock_guard lock(mutex_);
    if (resolved != nullptr) *resolved = ResolvedRegisteredNative{};
    ArmrNativeProvenResolution native{};
    if (resolved == nullptr || handle.id == 0 || handle.generation == 0 ||
        proof_package.empty() ||
        !armr_natives_resolve_proven(
            natives_.get(), handle.id, handle.generation,
            ArmrNativeDescriptor{JniText(class_type), JniText(name),
                                 JniText(signature)},
            JniText(proof_package), &native) ||
        native.pc == 0 || native.pc % 4 != 0 ||
        (native.declared_static != 0 && native.declared_static != 1) ||
        address_space_ == nullptr ||
        !address_space_->IsElfCodeAddress(native.pc)) {
        SetError(error,
                 "proven registered guest JNI native is unavailable or unverified");
        return false;
    }
    resolved->function = native.pc;
    resolved->declared_static = native.declared_static != 0;
    return true;
}

std::optional<std::uint64_t> GuestJni::CurrentEnvironmentAddress() const {
    const std::optional<std::uint64_t> handle =
        thread_state_ != nullptr ? thread_state_->CurrentErrnoAddress()
                                 : std::nullopt;
    if (!handle) return std::nullopt;
    const std::lock_guard lock(mutex_);
    const auto env = armr_jni_env_get(vm_tables_, *handle);
    return env ? std::optional<std::uint64_t>(env) : std::nullopt;
}

void GuestJni::MirrorPendingExceptionLocked() {
    // Caller must hold mutex_. Publishes the attachment pending flag into
    // the calling thread's env-block spare slot for the inline
    // ExceptionCheck cell. A thread with no env yet (or an unattached host
    // thread) simply has nothing to mirror.
    if (backend_ != nullptr || thread_state_ == nullptr) return;
    const std::optional<std::uint64_t> handle =
        thread_state_->CurrentErrnoAddress();
    if (!handle) return;
    const auto env = armr_jni_env_get(vm_tables_, *handle);
    if (env != 0) {
        const std::uint8_t flag = has_pending_thrown_exception() ? 1 : 0;
        (void)heap_->Write(env + 8, &flag, sizeof(flag));
    }
}

std::size_t GuestJni::environment_count() const {
    const std::lock_guard lock(mutex_);
    return armr_jni_env_count(vm_tables_);
}

std::size_t GuestJni::class_reference_count() const {
    const std::lock_guard lock(mutex_);
    return class_references_.size();
}

std::size_t GuestJni::method_reference_count() const {
    const std::lock_guard lock(mutex_);
    return method_references_.size();
}

std::size_t GuestJni::field_reference_count() const {
    const std::lock_guard lock(mutex_);
    return field_references_.size();
}

std::size_t GuestJni::object_reference_count() const {
    const std::lock_guard lock(mutex_);
    return object_references_.size();
}

std::size_t GuestJni::global_reference_count() const {
    const std::lock_guard lock(mutex_);
    return global_class_references_.size() +
           global_object_references_.size();
}

std::size_t GuestJni::string_character_buffer_count() const {
    const std::lock_guard lock(mutex_);
    return armr_string_count(refs_.get(), 0);
}

std::size_t GuestJni::string_utf_character_buffer_count() const {
    const std::lock_guard lock(mutex_);
    return armr_string_count(refs_.get(), 1);
}

std::size_t GuestJni::byte_array_count() const {
    const std::lock_guard lock(mutex_);
    return armr_arrays_count(arrays_.get(), 1, 0);
}

std::size_t GuestJni::byte_array_buffer_count() const {
    const std::lock_guard lock(mutex_);
    return armr_arrays_count(arrays_.get(), 1, 1);
}

std::size_t GuestJni::object_array_count() const {
    const std::lock_guard lock(mutex_);
    return armr_objects_count(arrays_.get());
}

std::string GuestJni::uncaught_exception_build_id() const {
    const std::lock_guard lock(mutex_);
    return uncaught_exception_build_id_;
}

std::optional<std::array<std::uint8_t, 4>>
GuestJni::allowed_screen_orientations() const {
    const std::lock_guard lock(mutex_);
    return allowed_screen_orientations_;
}

std::optional<std::array<std::int32_t, 5>>
GuestJni::platform_setup() const {
    const std::lock_guard lock(mutex_);
    return platform_setup_;
}

std::optional<std::uint64_t>
GuestJni::advertising_id_native_pointer() const {
    const std::lock_guard lock(mutex_);
    return advertising_id_native_pointer_;
}

bool GuestJni::advertising_info_requested() const {
    const std::lock_guard lock(mutex_);
    return advertising_info_requested_;
}

std::optional<std::string> GuestJni::analytics_value_key() const {
    const std::lock_guard lock(mutex_);
    return analytics_value_key_;
}

std::size_t GuestJni::pending_analytics_value_request_count() const {
    const std::lock_guard lock(mutex_);
    return pending_analytics_value_requests_.size();
}

std::optional<GuestJni::AnalyticsValueRequest>
GuestJni::NextPendingAnalyticsValueRequest() const {
    const std::lock_guard lock(mutex_);
    if (pending_analytics_value_requests_.empty()) return std::nullopt;
    return pending_analytics_value_requests_.front();
}

bool GuestJni::AcknowledgeAnalyticsValueRequest(
    std::uint64_t sequence, std::string* error) {
    const std::lock_guard lock(mutex_);
    if (pending_analytics_value_requests_.empty() ||
        pending_analytics_value_requests_.front().sequence != sequence) {
        SetError(error,
                 "guest JNI AnalyticsReceiver request acknowledgement "
                 "is out of order");
        return false;
    }
    pending_analytics_value_requests_.erase(
        pending_analytics_value_requests_.begin());
    return true;
}

std::vector<GuestJni::AnalyticsValueRequest>
GuestJni::TakePendingAnalyticsValueRequests() {
    const std::lock_guard lock(mutex_);
    std::vector<AnalyticsValueRequest> requests;
    requests.swap(pending_analytics_value_requests_);
    return requests;
}

std::size_t GuestJni::pending_age_signals_request_count() const {
    const std::lock_guard lock(mutex_);
    return pending_age_signals_requests_.size();
}

std::optional<GuestJni::AgeSignalsRequest>
GuestJni::NextPendingAgeSignalsRequest() const {
    const std::lock_guard lock(mutex_);
    if (pending_age_signals_requests_.empty()) return std::nullopt;
    return pending_age_signals_requests_.front();
}

bool GuestJni::AcknowledgeAgeSignalsRequest(
    std::uint64_t sequence, std::string* error) {
    const std::lock_guard lock(mutex_);
    if (pending_age_signals_requests_.empty() ||
        pending_age_signals_requests_.front().sequence != sequence) {
        SetError(error,
                 "guest JNI Age Signals request acknowledgement is out of "
                 "order");
        return false;
    }
    pending_age_signals_requests_.erase(
        pending_age_signals_requests_.begin());
    return true;
}

std::vector<GuestJni::AgeSignalsRequest>
GuestJni::TakePendingAgeSignalsRequests() {
    const std::lock_guard lock(mutex_);
    std::vector<AgeSignalsRequest> requests;
    requests.swap(pending_age_signals_requests_);
    return requests;
}

std::size_t GuestJni::pending_popup_dialog_request_count() const {
    const std::lock_guard lock(mutex_);
    return pending_popup_dialog_requests_.size();
}

std::optional<GuestJni::PopupDialogRequest>
GuestJni::NextPendingPopupDialogRequest() const {
    const std::lock_guard lock(mutex_);
    if (pending_popup_dialog_requests_.empty()) return std::nullopt;
    return pending_popup_dialog_requests_.front();
}

bool GuestJni::AcknowledgePopupDialogRequest(
    std::uint64_t sequence, std::string* error) {
    const std::lock_guard lock(mutex_);
    if (pending_popup_dialog_requests_.empty() ||
        pending_popup_dialog_requests_.front().sequence != sequence) {
        SetError(error,
                 "guest JNI PopupDialog request acknowledgement is out of "
                 "order");
        return false;
    }
    pending_popup_dialog_requests_.erase(
        pending_popup_dialog_requests_.begin());
    return true;
}

std::vector<GuestJni::PopupDialogRequest>
GuestJni::TakePendingPopupDialogRequests() {
    const std::lock_guard lock(mutex_);
    std::vector<PopupDialogRequest> requests;
    requests.swap(pending_popup_dialog_requests_);
    return requests;
}

std::optional<std::array<std::uint64_t, 3>>
GuestJni::firebase_analytics_configuration() const {
    const std::lock_guard lock(mutex_);
    return firebase_analytics_configuration_;
}

std::optional<bool> GuestJni::firebase_analytics_collection_enabled() const {
    const std::lock_guard lock(mutex_);
    return firebase_analytics_collection_enabled_;
}

std::optional<std::uint64_t> GuestJni::referrer_fetch_native_pointer() const {
    const std::lock_guard lock(mutex_);
    return referrer_fetch_native_pointer_;
}

std::optional<std::uint64_t>
GuestJni::web_view_user_agent_native_pointer() const {
    const std::lock_guard lock(mutex_);
    return web_view_user_agent_native_pointer_;
}

std::size_t GuestJni::http_header_count() const {
    const std::lock_guard lock(mutex_);
    return http_headers_.size();
}

std::optional<std::array<std::string, 2>>
GuestJni::last_http_header() const {
    const std::lock_guard lock(mutex_);
    if (http_headers_.empty()) return std::nullopt;
    return std::array<std::string, 2>{http_headers_.back().name,
                                      http_headers_.back().value};
}

std::size_t GuestJni::http_task_count() const {
    const std::lock_guard lock(mutex_);
    return http_tasks_.size();
}

std::optional<std::array<std::uint64_t, 5>>
GuestJni::http_task_configuration(std::uint64_t reference) const {
    const std::lock_guard lock(mutex_);
    const std::optional<std::uint64_t> identity =
        ReferenceIdentityLocked(reference);
    if (!identity) return std::nullopt;
    const auto task = http_tasks_.find(*identity);
    if (task == http_tasks_.end()) return std::nullopt;
    return std::array<std::uint64_t, 5>{
        task->second.request_id,
        static_cast<std::uint32_t>(task->second.method),
        static_cast<std::uint32_t>(task->second.option),
        task->second.flag ? 1ULL : 0ULL,
        task->second.body.size()};
}

std::optional<std::string> GuestJni::http_task_url(
    std::uint64_t reference) const {
    const std::lock_guard lock(mutex_);
    const std::optional<std::uint64_t> identity =
        ReferenceIdentityLocked(reference);
    if (!identity) return std::nullopt;
    const auto task = http_tasks_.find(*identity);
    return task != http_tasks_.end()
               ? std::optional<std::string>(task->second.url)
               : std::nullopt;
}

std::optional<bool> GuestJni::http_task_execution_requested(
    std::uint64_t reference) const {
    const std::lock_guard lock(mutex_);
    const std::optional<std::uint64_t> identity =
        ReferenceIdentityLocked(reference);
    if (!identity) return std::nullopt;
    const auto task = http_tasks_.find(*identity);
    return task != http_tasks_.end()
               ? std::optional<bool>(task->second.execution_requested)
               : std::nullopt;
}

std::optional<std::uint64_t> GuestJni::last_http_cancel_request_id() const {
    const std::lock_guard lock(mutex_);
    return last_http_cancel_request_id_;
}

void GuestJni::ResetHttpLifecycleEvents() {
    const std::lock_guard lock(mutex_);
    http_lifecycle_events_.fill({});
    http_lifecycle_event_count_ = 0;
    http_lifecycle_event_next_ = 0;
    http_lifecycle_event_sequence_ = 0;
}

std::vector<GuestJni::HttpLifecycleEvent>
GuestJni::http_lifecycle_events() const {
    const std::lock_guard lock(mutex_);
    std::vector<HttpLifecycleEvent> events;
    events.reserve(http_lifecycle_event_count_);
    const std::size_t first =
        (http_lifecycle_event_next_ + kHttpLifecycleEventCapacity -
         http_lifecycle_event_count_) %
        kHttpLifecycleEventCapacity;
    for (std::size_t offset = 0; offset < http_lifecycle_event_count_;
         ++offset) {
        events.push_back(http_lifecycle_events_[
            (first + offset) % kHttpLifecycleEventCapacity]);
    }
    return events;
}

void GuestJni::RecordHttpLifecycleEventLocked(
    HttpLifecycleEventKind kind, std::uint64_t request_id) {
    http_lifecycle_events_[http_lifecycle_event_next_] = HttpLifecycleEvent{
        kind, request_id, ++http_lifecycle_event_sequence_,
        static_cast<std::uint64_t>(
            std::hash<std::thread::id>{}(std::this_thread::get_id()))};
    http_lifecycle_event_next_ =
        (http_lifecycle_event_next_ + 1) % kHttpLifecycleEventCapacity;
    if (http_lifecycle_event_count_ < kHttpLifecycleEventCapacity)
        ++http_lifecycle_event_count_;
}

void GuestJni::ResetHttpObservationEvents() {
    const std::lock_guard lock(mutex_);
    http_observation_events_.fill({});
    http_observation_event_count_ = 0;
    http_observation_event_next_ = 0;
    http_observation_event_sequence_ = 0;
    http_observation_owner_thread_hash_ =
        static_cast<std::uint64_t>(
            std::hash<std::thread::id>{}(std::this_thread::get_id()));
}

std::vector<GuestJni::HttpObservationEvent>
GuestJni::http_observation_events() const {
    const std::lock_guard lock(mutex_);
    std::vector<HttpObservationEvent> events;
    events.reserve(http_observation_event_count_);
    const std::size_t first =
        (http_observation_event_next_ + kHttpObservationEventCapacity -
         http_observation_event_count_) %
        kHttpObservationEventCapacity;
    for (std::size_t offset = 0;
         offset < http_observation_event_count_; ++offset) {
        events.push_back(http_observation_events_[
            (first + offset) % kHttpObservationEventCapacity]);
    }
    return events;
}

void GuestJni::RecordHttpObservationEventLocked(
    HttpObservationEventKind kind, std::string_view class_name,
    std::string_view method_name, std::string_view signature,
    std::array<std::uint64_t, 4> arguments) {
    if (!class_name.starts_with("com/king/http/") &&
        !class_name.starts_with("Lcom/king/http/"))
        return;
    const std::uint64_t thread_hash =
        static_cast<std::uint64_t>(
            std::hash<std::thread::id>{}(std::this_thread::get_id()));
    http_observation_events_[http_observation_event_next_] =
        HttpObservationEvent{kind,
                             ++http_observation_event_sequence_,
                             thread_hash,
                             thread_hash ==
                                 http_observation_owner_thread_hash_,
                             std::string(class_name),
                             std::string(method_name),
                             std::string(signature),
                             arguments};
    http_observation_event_next_ =
        (http_observation_event_next_ + 1) %
        kHttpObservationEventCapacity;
    if (http_observation_event_count_ < kHttpObservationEventCapacity)
        ++http_observation_event_count_;
}

bool GuestJni::QueueAnalyticsValueRequestLocked(std::string key,
                                                 std::string* error) {
    constexpr std::size_t kMaximumAnalyticsKeySize = 4096;
    if (key.size() > kMaximumAnalyticsKeySize ||
        key.find('\0') != std::string::npos) {
        SetError(error,
                 "guest JNI AnalyticsReceiver key exceeds the copied-key contract");
        return false;
    }
    if (pending_analytics_value_requests_.size() >=
        kAnalyticsValueRequestCapacity) {
        SetError(error,
                 "guest JNI AnalyticsReceiver request queue is full");
        return false;
    }
    if (analytics_value_request_sequence_ ==
        std::numeric_limits<std::uint64_t>::max()) {
        SetError(error,
                 "guest JNI AnalyticsReceiver request sequence is exhausted");
        return false;
    }
    pending_analytics_value_requests_.push_back(
        AnalyticsValueRequest{++analytics_value_request_sequence_,
                              std::move(key)});
    return true;
}

bool GuestJni::QueueAgeSignalsRequestLocked(
    std::uint64_t first_callback_handle, std::uint64_t debug_scenario,
    std::uint64_t second_callback_handle, std::string* error) {
    if (pending_age_signals_requests_.size() >=
        kAgeSignalsRequestCapacity) {
        SetError(error, "guest JNI Age Signals request queue is full");
        return false;
    }
    if (age_signals_request_sequence_ ==
        std::numeric_limits<std::uint64_t>::max()) {
        SetError(error, "guest JNI Age Signals request sequence is exhausted");
        return false;
    }
    pending_age_signals_requests_.push_back(
        AgeSignalsRequest{++age_signals_request_sequence_,
                          first_callback_handle, debug_scenario,
                          second_callback_handle});
    return true;
}

bool GuestJni::QueuePopupDialogRequestLocked(PopupDialogRequest request,
                                              std::string* error) {
    constexpr std::size_t kMaximumPopupDialogStringSize = 64 * 1024;
    if (request.message.size() > kMaximumPopupDialogStringSize ||
        request.title.size() > kMaximumPopupDialogStringSize ||
        request.button.size() > kMaximumPopupDialogStringSize ||
        request.message.find('\0') != std::string::npos ||
        request.title.find('\0') != std::string::npos ||
        request.button.find('\0') != std::string::npos) {
        SetError(error,
                 "guest JNI PopupDialog text exceeds the copied-text contract");
        return false;
    }
    if (pending_popup_dialog_requests_.size() >=
        kPopupDialogRequestCapacity) {
        SetError(error, "guest JNI PopupDialog request queue is full");
        return false;
    }
    if (popup_dialog_request_sequence_ ==
        std::numeric_limits<std::uint64_t>::max()) {
        SetError(error, "guest JNI PopupDialog request sequence is exhausted");
        return false;
    }
    request.sequence = ++popup_dialog_request_sequence_;
    pending_popup_dialog_requests_.push_back(std::move(request));
    return true;
}

bool GuestJni::device_impl_started() const {
    const std::lock_guard lock(mutex_);
    return device_impl_started_;
}

bool GuestJni::device_screen_info_requested() const {
    const std::lock_guard lock(mutex_);
    return device_screen_info_requested_;
}

std::optional<bool> GuestJni::platform_splash_visible() const {
    const std::lock_guard lock(mutex_);
    return platform_splash_visible_;
}

std::optional<bool> GuestJni::haptics_in_external_display_enabled() const {
    const std::lock_guard lock(mutex_);
    return haptics_in_external_display_enabled_;
}

std::uint64_t GuestJni::haptics_vibrate_request_count() const {
    const std::lock_guard lock(mutex_);
    return haptics_vibrate_requests_;
}

bool GuestJni::WriteGuestMemory(std::uint64_t address, const void* source,
                                std::size_t size) {
    if (address_space_ == nullptr) return false;
    return address_space_->Write(address, source, size);
}

void GuestJni::ClearPendingException() {
    const std::lock_guard lock(mutex_);
    armr_local_op(locals_.get(), ARMR_LOCAL_CLEAR, Attachment(), 0);
    MirrorPendingExceptionLocked();
}

std::optional<bool> GuestJni::keep_screen_on() const {
    const std::lock_guard lock(mutex_);
    return keep_screen_on_;
}

bool GuestJni::startup_loading_finished() const {
    const std::lock_guard lock(mutex_);
    return startup_loading_finished_;
}

bool GuestJni::input_map_provider_initialized() const {
    const std::lock_guard lock(mutex_);
    return input_map_provider_initialized_;
}

bool GuestJni::app_not_responding_ui_task_requested() const {
    const std::lock_guard lock(mutex_);
    return app_not_responding_ui_task_requested_;
}

bool GuestJni::app_not_responding_task_processor_active() const {
    const std::lock_guard lock(mutex_);
    return app_not_responding_task_processor_active_;
}

std::size_t GuestJni::pending_ui_task_count() const {
    const std::lock_guard lock(mutex_);
    return pending_ui_tasks_.size();
}

std::vector<std::uint64_t> GuestJni::TakeReadyPendingUiTaskHandles() {
    const std::lock_guard lock(mutex_);
    const auto now=std::chrono::steady_clock::now();
    std::vector<std::uint64_t> handles;
    // This native consumer invokes Runnable.run only. Typed tasks must
    // remain queued for a descriptor-aware consumer instead of losing args.
    auto task=pending_ui_tasks_.begin();
    while(task!=pending_ui_tasks_.end()) {
        if(task->ready_at<=now && task->dispatch_class.empty()) {
            handles.push_back(task->native_handle);task=pending_ui_tasks_.erase(task);
        }else ++task;
    }
    return handles;
}

bool GuestJni::ReleaseQueuedMessageArgument(std::uint64_t reference, std::string* error) {
    const std::lock_guard lock(mutex_);
    if(!queued_message_arguments_.contains(reference)) return true;
    const auto object=global_object_references_.find(reference);
    if(object==global_object_references_.end()) {
        queued_message_arguments_.erase(reference);return true;
    }
    const auto identity=object->second.identity;
    if(!heap_->Release(reference,error)) return false;
    global_object_references_.erase(object);
    queued_message_arguments_.erase(reference);
    return ReclaimLocked(identity,error);
}

std::vector<GuestJni::PendingUiTaskInfo>
GuestJni::TakeReadyPendingUiTasks() {
    const std::lock_guard lock(mutex_);
    const auto now = std::chrono::steady_clock::now();
    std::vector<PendingUiTaskInfo> tasks;
    tasks.reserve(pending_ui_tasks_.size());
    auto task = pending_ui_tasks_.begin();
    while (task != pending_ui_tasks_.end()) {
        if (task->ready_at <= now) {
            tasks.push_back(PendingUiTaskInfo{
                task->native_handle, task->dispatch_class,
                task->dispatch_name, task->dispatch_signature,
                task->argument_reference});
            task = pending_ui_tasks_.erase(task);
        } else {
            ++task;
        }
    }
    return tasks;
}

std::vector<std::pair<std::uint64_t, std::uint64_t>>
GuestJni::TakePendingDisplayListeners() {
    const std::lock_guard lock(mutex_);
    auto listeners = std::move(display_listeners_);
    display_listeners_.clear();
    return listeners;
}

std::optional<std::pair<std::uint64_t, std::uint64_t>>
GuestJni::FindInterfaceProxy(std::string_view interface_type) {
    const std::lock_guard lock(mutex_);
    const std::string wanted = NormalizeCompatibilityType(interface_type);
    for (const auto& [reference, proxy] : interface_proxies_) {
        for (const std::string& iface : proxy.interfaces) {
            if (NormalizeCompatibilityType(iface) == wanted)
                return std::pair{reference, proxy.native_handle};
        }
    }
    return std::nullopt;
}

std::string GuestJni::DescribeInterfaceProxies() const {
    const std::lock_guard lock(mutex_);
    std::string result;
    for (const auto& [reference, proxy] : interface_proxies_) {
        if (!result.empty()) result.push_back('|');
        result += "ref=" + std::to_string(reference) + " handle=" +
                  std::to_string(proxy.native_handle) + " if=";
        bool first = true;
        for (const std::string& iface : proxy.interfaces) {
            if (!first) result.push_back(',');
            result += iface;
            first = false;
        }
    }
    return result;
}

std::vector<std::pair<std::uint64_t, std::uint64_t>>
GuestJni::TakeChoreographerCallbacks() {
    const std::lock_guard lock(mutex_);
    auto callbacks = std::move(choreographer_callbacks_);
    choreographer_callbacks_.clear();
    return callbacks;
}

std::vector<std::pair<std::uint64_t, std::uint64_t>>
GuestJni::TakePendingFrameCallbacks() {
    const std::lock_guard lock(mutex_);
    auto callbacks = std::move(pending_frame_callbacks_);
    pending_frame_callbacks_.clear();
    return callbacks;
}

std::optional<std::uint64_t>
GuestJni::next_pending_ui_task_delay_milliseconds() const {
    const std::lock_guard lock(mutex_);
    if (pending_ui_tasks_.empty()) return std::nullopt;
    const auto next = std::min_element(
        pending_ui_tasks_.begin(), pending_ui_tasks_.end(),
        [](const PendingUiTask& left, const PendingUiTask& right) {
            return left.ready_at < right.ready_at;
        });
    const auto now = std::chrono::steady_clock::now();
    if (next->ready_at <= now) return 0;
    const auto delay = std::chrono::ceil<std::chrono::milliseconds>(
        next->ready_at - now);
    return static_cast<std::uint64_t>(delay.count());
}

std::optional<std::uint64_t>
GuestJni::ads_platform_activity_identity() const {
    const std::lock_guard lock(mutex_);
    return ads_platform_activity_identity_;
}

std::optional<std::uint64_t>
GuestJni::ads_network_listener_native_pointer() const {
    const std::lock_guard lock(mutex_);
    return ads_network_listener_native_pointer_;
}

bool GuestJni::google_billing_connect_requested() const {
    const std::lock_guard lock(mutex_);
    return google_billing_connect_requested_;
}

bool GuestJni::facebook_sdk_teardown_requested() const {
    const std::lock_guard lock(mutex_);
    return facebook_sdk_teardown_requested_;
}

bool GuestJni::ads_http_reset_requested() const {
    const std::lock_guard lock(mutex_);
    return ads_http_reset_requested_;
}

std::optional<GuestJni::BrazeConfiguration>
GuestJni::braze_configuration() const {
    const std::lock_guard lock(mutex_);
    return braze_configuration_;
}

bool GuestJni::notification_token_provider_disconnected() const {
    const std::lock_guard lock(mutex_);
    return notification_token_provider_disconnected_;
}

bool GuestJni::notification_cancel_all_requested() const {
    const std::lock_guard lock(mutex_);
    return notification_cancel_all_requested_;
}

bool GuestJni::local_notification_cancel_all_requested() const {
    const std::lock_guard lock(mutex_);
    return local_notification_cancel_all_requested_;
}

std::optional<GuestJni::LocalNotificationSchedule>
GuestJni::local_notification_schedule() const {
    const std::lock_guard lock(mutex_);
    return local_notification_schedule_;
}

bool GuestJni::ff_base_sdk_initialized() const {
    const std::lock_guard lock(mutex_);
    return ff_base_sdk_initialized_;
}

bool GuestJni::initialized() const {
    const std::lock_guard lock(mutex_);
    return initialized_;
}

auto GuestJni::FindOwnedLocalClassReferenceLocked(
    std::uint64_t reference) const
    -> decltype(class_references_)::Record {
    const auto found = class_references_.find(reference);
    return found != class_references_.end() &&
                   CurrentThreadOwnsLocalReferenceLocked(reference)
               ? found
               : class_references_.end();
}

auto GuestJni::FindOwnedLocalObjectReferenceLocked(
    std::uint64_t reference) const
    -> decltype(object_references_)::Record {
    const auto found = object_references_.find(reference);
    return found != object_references_.end() &&
                   CurrentThreadOwnsLocalReferenceLocked(reference)
               ? found
               : object_references_.end();
}

bool GuestJni::IsClassReferenceLocked(std::uint64_t reference) const {
    return (class_references_.contains(reference) &&
            CurrentThreadOwnsLocalReferenceLocked(reference)) ||
           global_class_references_.contains(reference);
}

bool GuestJni::RecoverClassReferenceLocked(std::uint64_t reference) {
    if (!reference || !heap_ || class_references_.contains(reference) ||
        object_references_.contains(reference) ||
        global_object_references_.contains(reference) ||
        global_class_references_.contains(reference))
        return false;
    std::string type;
    if (!armr_jni_recover(heap_->get(), reference, &type, ReceiveJniText))
        return false;
    class_references_.emplace(reference,
                              ClassReference{reference, type, 0});
    TrackLocalReferenceLocked(reference);
    return true;
}

bool GuestJni::IsObjectReferenceLocked(std::uint64_t reference) const {
    return (object_references_.contains(reference) &&
            CurrentThreadOwnsLocalReferenceLocked(reference)) ||
           global_object_references_.contains(reference);
}

std::optional<std::uint64_t> GuestJni::ReferenceIdentityLocked(
    std::uint64_t reference) const {
    return ResolveReferenceLocked(reference, false);
}

std::optional<std::uint64_t> GuestJni::ResolveReferenceLocked(
    std::uint64_t reference, bool backend) const {
    if (!reference) return 0;
    std::uint64_t value = 0;
    if (!armr_refs_resolve(refs_.get(), reference,
                           CurrentThreadOwnsLocalReferenceLocked(reference),
                           backend, &value))
        return std::nullopt;
    return value;
}

std::optional<std::string_view> GuestJni::ObjectTypeLocked(
    std::uint64_t reference) const {
    ArmrRefView view{};
    if ((CurrentThreadOwnsLocalReferenceLocked(reference) &&
         armr_refs_get(refs_.get(), ARMR_LOCAL_OBJECT, reference, &view)) ||
        armr_refs_get(refs_.get(), ARMR_GLOBAL_OBJECT, reference, &view))
        return std::string_view(view.name.data, view.name.length);
    return std::nullopt;
}

std::optional<std::string_view> GuestJni::ClassTypeLocked(
    std::uint64_t reference) const {
    ArmrRefView view{};
    if ((CurrentThreadOwnsLocalReferenceLocked(reference) &&
         armr_refs_get(refs_.get(), ARMR_LOCAL_CLASS, reference, &view)) ||
        armr_refs_get(refs_.get(), ARMR_GLOBAL_CLASS, reference, &view))
        return std::string_view(view.name.data, view.name.length);
    return std::nullopt;
}

std::optional<GuestJniBackend::Handle> GuestJni::BackendReferenceLocked(
    std::uint64_t reference) const {
    return ResolveReferenceLocked(reference, true);
}

bool GuestJni::IsVmAddress(std::uint64_t address) const {
    return address != 0 && address == vm_address();
}

bool GuestJni::IsCurrentEnvironment(std::uint64_t address) const {
    const std::optional<std::uint64_t> current =
        CurrentEnvironmentAddress();
    return current && address == *current;
}

bool GuestJni::IsCurrentEnvironmentReference(std::uint64_t address) const {
    return IsCurrentEnvironment(address);
}

bool GuestJni::IsModeledAssetManager(std::uint64_t reference) const {
    const std::lock_guard lock(mutex_);
    if (backend_ != nullptr) return false;
    const auto actual = ObjectTypeLocked(reference);
    // JNI NewObject uses the canonical class name, while a modeled Context
    // or the NativeActivity bridge may carry the descriptor spelling.
    return actual && (*actual == "android/content/res/AssetManager" ||
                      *actual == "Landroid/content/res/AssetManager;");
}

bool GuestJni::IsObjectReferenceOfType(std::uint64_t reference,
                                       std::string_view type) const {
    const std::lock_guard lock(mutex_);
    const std::optional<std::string_view> actual = ObjectTypeLocked(reference);
    return actual && *actual == type;
}

bool GuestJni::WriteGuestPointer(std::uint64_t output,
                                 std::uint64_t value,
                                 std::string* error) const {
    if (output == 0 || address_space_ == nullptr ||
        !address_space_->Write(output, &value, sizeof(value))) {
        SetError(error, "guest JNI output pointer is invalid");
        return false;
    }
    return true;
}

}  // namespace isomr
