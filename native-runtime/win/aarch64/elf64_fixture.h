#pragma once

#include "host_audio.h"
#include "import_registry.h"
#include "../../../crates/armr-audio-host/include/armr_aaudio.h"
#include <array>
#include <cstddef>
#include <cstdint>
#include <vector>

namespace isomr::test {

// The previous default (OpenSL-disabled) runtime exposed 999 callables.
// Keep the exact count, including optional linked-library ABI generations;
// do not infer the expected result from the registry under inspection.
inline constexpr std::array kNewGraphicsImports{
    "glBlitFramebufferANGLE", "glBlitFramebufferNV",
    "glUniformMatrix2x3fv", "glUniformMatrix2x4fv", "glUniformMatrix3x2fv",
    "glUniformMatrix3x4fv", "glUniformMatrix4x2fv", "glUniformMatrix4x3fv",
    "glGetBooleani_v", "glGetVertexAttribiv",
    "glBeginQuery", "glDeleteQueries", "glEndQuery", "glGenQueries",
    "glGetQueryObjectuiv", "glGetQueryiv", "glIsQuery",
    "glFramebufferTextureLayer", "glGetBufferParameteri64v",
    "glIsVertexArray", "glRenderbufferStorageMultisample",
    "glBeginTransformFeedback","glBindTransformFeedback","glDeleteTransformFeedbacks",
    "glEndTransformFeedback","glGenTransformFeedbacks","glGetTransformFeedbackVarying",
    "glIsTransformFeedback","glPauseTransformFeedback","glResumeTransformFeedback",
    "glTransformFeedbackVaryings", "glMapBufferRangeEXT",
    "glGetBufferPointervOES", "glFlushMappedBufferRangeEXT",
    "glDispatchCompute", "glDispatchComputeIndirect", "glBindImageTexture",
    "glMemoryBarrier", "glMemoryBarrierByRegion", "glGetProgramInterfaceiv",
    "glGetProgramResourceIndex", "glGetProgramResourceLocation",
    "glGetProgramResourceName", "glGetProgramResourceiv",
    "glSamplerParameterIiv", "glSamplerParameterIuiv",
    "glGetSamplerParameterIiv", "glGetSamplerParameterIuiv",
    "glProgramUniform1f", "glProgramUniform1fv", "glProgramUniform2f",
    "glProgramUniform2fv", "glProgramUniform3f", "glProgramUniform3fv",
    "glProgramUniform4f", "glProgramUniform4fv", "glProgramUniform1i",
    "glProgramUniform1iv", "glProgramUniform2i", "glProgramUniform2iv",
    "glProgramUniform3i", "glProgramUniform3iv", "glProgramUniform4i",
    "glProgramUniform4iv", "glProgramUniform1ui", "glProgramUniform1uiv",
    "glProgramUniform2ui", "glProgramUniform2uiv", "glProgramUniform3ui",
    "glProgramUniform3uiv", "glProgramUniform4ui", "glProgramUniform4uiv",
    "glProgramUniformMatrix2fv", "glProgramUniformMatrix3fv", "glProgramUniformMatrix4fv",
    "glProgramUniformMatrix2x3fv", "glProgramUniformMatrix2x4fv", "glProgramUniformMatrix3x2fv",
    "glProgramUniformMatrix3x4fv", "glProgramUniformMatrix4x2fv", "glProgramUniformMatrix4x3fv",
    "glGenProgramPipelines", "glDeleteProgramPipelines", "glIsProgramPipeline",
    "glBindProgramPipeline", "glUseProgramStages", "glActiveShaderProgram",
    "glValidateProgramPipeline", "glGetProgramPipelineiv", "glGetProgramPipelineInfoLog",
    "glCreateShaderProgramv", "glBlendEquationi", "glBlendEquationSeparatei",
    "glBlendFunci", "glBlendFuncSeparatei", "glBufferStorageEXT", "eglQueryAPI", "glTexParameterIiv", "glTexParameterIuiv",
    "glGetTexParameterIiv", "glGetTexParameterIuiv",
    "eglCreateSyncKHR", "eglDestroySyncKHR", "eglClientWaitSyncKHR",
    "eglGetSyncAttribKHR", "eglWaitSyncKHR"};
inline std::size_t ExpectedAudioImports() {
    const auto* api = HostAAudioApi();
    if (!api) return 0;
    constexpr auto callback_bytes = offsetof(ArmrAAudioApi, finish_callback)
        + sizeof(ArmrAAudioApi::finish_callback);
    if (api->size < callback_bytes || !api->finish_callback) return 36;
    // Optional newer named exports use the same ABI layout, not a new size.
    for (std::size_t i = 0; i < api->count; ++i) {
        const char* name = api->name(i);
        if (name && std::string_view(name) == "AAudioStream_getFramesPerBurst") return 40;
    }
    return 38;
}
inline constexpr std::array kDescriptorReadinessImports{
    "eventfd", "eventfd_read", "eventfd_write", "poll", "__poll_chk",
    "ppoll", "ppoll64", "__ppoll_chk", "__ppoll64_chk",
    "timerfd_create", "timerfd_settime", "timerfd_gettime", "epoll_create",
    "epoll_create1", "epoll_ctl", "epoll_wait", "epoll_pwait",
    "epoll_pwait64", "epoll_pwait2", "epoll_pwait2_64", "pipe2"};
inline constexpr std::array kAppMetadataImports{"android_get_application_target_sdk_version"};
inline constexpr std::array kLp64AssetImports{
    "AAsset_getLength", "AAsset_getRemainingLength", "AAsset_seek",
    "AAssetManager_openDir", "AAssetDir_getNextFileName", "AAssetDir_rewind", "AAssetDir_close",
    "AAsset_openFileDescriptor", "AAsset_openFileDescriptor64", "AAsset_isAllocated"};
inline constexpr std::array kTypedIntegerImports{
    "__isomr_jni_call_byte_method_v", "__isomr_jni_call_char_method_v", "__isomr_jni_call_short_method_v",
    "__isomr_jni_call_static_byte_method", "__isomr_jni_call_static_byte_method_v",
    "__isomr_jni_call_static_char_method", "__isomr_jni_call_static_char_method_v",
    "__isomr_jni_call_static_short_method", "__isomr_jni_call_static_short_method_v"};
inline constexpr std::array kNativeInputImports{
    "ALooper_prepare", "ALooper_forThread", "ALooper_acquire", "ALooper_release",
    "ALooper_wake", "ALooper_pollOnce", "ALooper_addFd", "ALooper_removeFd",
    "AInputQueue_attachLooper", "AInputQueue_detachLooper", "AInputQueue_hasEvents",
    "AInputQueue_getEvent", "AInputQueue_preDispatchEvent", "AInputQueue_finishEvent",
    "AInputEvent_getType", "AInputEvent_getSource", "AInputEvent_getDeviceId",
    "AMotionEvent_getPressure", "AMotionEvent_getHistoricalPressure", "AMotionEvent_getHistorySize",
    "AMotionEvent_getAxisValue",
    "AMotionEvent_getHistoricalEventTime",
    "AMotionEvent_getHistoricalX",
    "AMotionEvent_getHistoricalY",
    "AMotionEvent_getHistoricalRawX",
    "AMotionEvent_getHistoricalRawY",
    "AMotionEvent_getHistoricalAxisValue",
    "AMotionEvent_getAction", "AMotionEvent_getPointerCount", "AMotionEvent_getPointerId",
    "AMotionEvent_getX", "AMotionEvent_getY", "AMotionEvent_getRawX", "AMotionEvent_getRawY",
    "AMotionEvent_getDownTime", "AMotionEvent_getEventTime", "AMotionEvent_getToolType",
    "AKeyEvent_getAction", "AKeyEvent_getFlags", "AKeyEvent_getKeyCode", "AKeyEvent_getMetaState",
    "AKeyEvent_getRepeatCount", "AKeyEvent_getScanCode", "AKeyEvent_getDownTime", "AKeyEvent_getEventTime"};
// Six ALooper names formerly belonged to the legacy native stub set.
static_assert(kNativeInputImports.size()==45);
inline constexpr std::array kAndroidConfigurationImports{
    "AConfiguration_new", "AConfiguration_delete", "AConfiguration_fromAssetManager",
    "AConfiguration_getLanguage", "AConfiguration_getCountry", "AConfiguration_getMcc",
    "AConfiguration_getMnc", "AConfiguration_getOrientation", "AConfiguration_getTouchscreen",
    "AConfiguration_getDensity", "AConfiguration_getKeyboard", "AConfiguration_getNavigation",
    "AConfiguration_getKeysHidden", "AConfiguration_getNavHidden", "AConfiguration_getSdkVersion",
    "AConfiguration_getScreenSize", "AConfiguration_getScreenLong", "AConfiguration_getScreenRound",
    "AConfiguration_getUiModeType", "AConfiguration_getUiModeNight", "AConfiguration_getScreenWidthDp",
    "AConfiguration_getScreenHeightDp", "AConfiguration_getSmallestScreenWidthDp",
    "AConfiguration_getLayoutDirection", "AConfiguration_getGrammaticalGender",
    "AConfiguration_copy", "AConfiguration_diff", "AConfiguration_setLanguage", "AConfiguration_setCountry",
    "AConfiguration_setMcc", "AConfiguration_setMnc", "AConfiguration_setOrientation", "AConfiguration_setTouchscreen",
    "AConfiguration_setDensity", "AConfiguration_setKeyboard", "AConfiguration_setNavigation", "AConfiguration_setKeysHidden",
    "AConfiguration_setNavHidden", "AConfiguration_setSdkVersion", "AConfiguration_setScreenSize", "AConfiguration_setScreenLong",
    "AConfiguration_setScreenRound", "AConfiguration_setUiModeType", "AConfiguration_setUiModeNight", "AConfiguration_setScreenWidthDp",
    "AConfiguration_setScreenHeightDp", "AConfiguration_setSmallestScreenWidthDp", "AConfiguration_setLayoutDirection", "AConfiguration_setGrammaticalGender"};
static_assert(kAndroidConfigurationImports.size()==49);
inline constexpr std::array kNativeActivityControlImports{"ANativeActivity_finish", "ANativeActivity_setWindowFlags"};
// Independent ABI inventory, compared with the historical import oracle in 8269feb.
// 95 first-party exports added to the Rust name table; the previous oracle
// already covers the 10 later motion calls and setWindowFlags. The named
// callback trampoline is the one additional native registration. Keeping
// these names explicit prevents an unrelated extra from hiding a missing API.
inline constexpr std::array kLaterRuntimeImports{
    "AChoreographer_getInstance", "AChoreographer_postFrameCallback", "AChoreographer_postFrameCallback64",
    "AChoreographer_postFrameCallbackDelayed", "AChoreographer_postFrameCallbackDelayed64", "AImageDecoderHeaderInfo_getAlphaFlags",
    "AImageDecoderHeaderInfo_getAndroidBitmapFormat", "AImageDecoderHeaderInfo_getHeight", "AImageDecoderHeaderInfo_getMimeType",
    "AImageDecoderHeaderInfo_getWidth", "AImageDecoder_createFromAAsset", "AImageDecoder_createFromBuffer",
    "AImageDecoder_createFromFd", "AImageDecoder_decodeImage", "AImageDecoder_delete",
    "AImageDecoder_getHeaderInfo", "AImageDecoder_getMinimumStride", "AImageDecoder_setAndroidBitmapFormat",
    "AImageDecoder_setCrop", "AImageDecoder_setUnpremultipliedRequired", "AParcel_appendFrom",
    "AParcel_create", "AParcel_delete", "AParcel_getDataPosition",
    "AParcel_getDataSize", "AParcel_marshal", "AParcel_readBool",
    "AParcel_readBoolArray", "AParcel_readByte", "AParcel_readByteArray",
    "AParcel_readChar", "AParcel_readCharArray", "AParcel_readDouble",
    "AParcel_readDoubleArray", "AParcel_readFloat", "AParcel_readFloatArray",
    "AParcel_readInt32", "AParcel_readInt32Array", "AParcel_readInt64",
    "AParcel_readInt64Array", "AParcel_readStatusHeader", "AParcel_readString",
    "AParcel_readUint32", "AParcel_readUint32Array", "AParcel_readUint64",
    "AParcel_readUint64Array", "AParcel_setDataPosition", "AParcel_unmarshal",
    "AParcel_writeBool", "AParcel_writeBoolArray", "AParcel_writeByte",
    "AParcel_writeByteArray", "AParcel_writeChar", "AParcel_writeCharArray",
    "AParcel_writeDouble", "AParcel_writeDoubleArray", "AParcel_writeFloat",
    "AParcel_writeFloatArray", "AParcel_writeInt32", "AParcel_writeInt32Array",
    "AParcel_writeInt64", "AParcel_writeInt64Array", "AParcel_writeStatusHeader",
    "AParcel_writeString", "AParcel_writeUint32", "AParcel_writeUint32Array",
    "AParcel_writeUint64", "AParcel_writeUint64Array", "AStatus_delete",
    "AStatus_fromExceptionCode", "AStatus_fromExceptionCodeWithMessage", "AStatus_fromServiceSpecificError",
    "AStatus_fromServiceSpecificErrorWithMessage", "AStatus_fromStatus", "AStatus_getExceptionCode",
    "AStatus_getMessage", "AStatus_getServiceSpecificError", "AStatus_getStatus",
    "AStatus_isOk", "AStatus_newOk", "__openat_2",
    "faccessat", "fdatasync", "fmemopen",
    "fstatat", "fstatat64", "funopen",
    "funopen64", "mkdirat", "openat",
    "openat64", "renameat", "sched_getparam",
    "sched_getscheduler", "unlinkat", "__armr_private_android_frame_completed",
};
static_assert(kLaterRuntimeImports.size()==96);
inline std::size_t ExpectedRuntimeImports() {
    return 999 + kDescriptorReadinessImports.size() + kNewGraphicsImports.size() + kAppMetadataImports.size() + kLp64AssetImports.size() + kTypedIntegerImports.size() + (kNativeInputImports.size()-6) + kAndroidConfigurationImports.size() + kNativeActivityControlImports.size() + kLaterRuntimeImports.size() + ExpectedAudioImports();
}
inline bool ImportNamesMatch(const Aarch64ImportRegistry& imports) {
    for (const char* name : kLaterRuntimeImports)
        if (!imports.ResolveCallable(name)) return false;
    // Exact modeled nonvirtual methods, allocation and desktop field/reflect entries replace unsupported slots.
    for (auto name : {"__isomr_jni_alloc_object",
        "__isomr_jni_call_nonvirtual_object_method",
        "__isomr_jni_call_nonvirtual_object_method_v",
        "__isomr_jni_call_nonvirtual_object_method_a",
        "__isomr_jni_call_nonvirtual_boolean_method",
        "__isomr_jni_call_nonvirtual_boolean_method_v",
        "__isomr_jni_call_nonvirtual_boolean_method_a",
        "__isomr_jni_call_nonvirtual_byte_method",
        "__isomr_jni_call_nonvirtual_byte_method_v",
        "__isomr_jni_call_nonvirtual_byte_method_a",
        "__isomr_jni_call_nonvirtual_char_method",
        "__isomr_jni_call_nonvirtual_char_method_v",
        "__isomr_jni_call_nonvirtual_char_method_a",
        "__isomr_jni_call_nonvirtual_short_method",
        "__isomr_jni_call_nonvirtual_short_method_v",
        "__isomr_jni_call_nonvirtual_short_method_a",
        "__isomr_jni_call_nonvirtual_int_method",
        "__isomr_jni_call_nonvirtual_int_method_v",
        "__isomr_jni_call_nonvirtual_int_method_a",
        "__isomr_jni_call_nonvirtual_long_method",
        "__isomr_jni_call_nonvirtual_long_method_v",
        "__isomr_jni_call_nonvirtual_long_method_a",
        "__isomr_jni_call_nonvirtual_float_method",
        "__isomr_jni_call_nonvirtual_float_method_v",
        "__isomr_jni_call_nonvirtual_float_method_a",
        "__isomr_jni_call_nonvirtual_double_method",
        "__isomr_jni_call_nonvirtual_double_method_v",
        "__isomr_jni_call_nonvirtual_double_method_a",
        "__isomr_jni_call_nonvirtual_void_method",
        "__isomr_jni_call_nonvirtual_void_method_v",
        "__isomr_jni_call_nonvirtual_void_method_a",
        "__isomr_jni_from_reflected_field",
        "__isomr_jni_to_reflected_field",
        "__isomr_jni_get_byte_field",
        "__isomr_jni_get_char_field",
        "__isomr_jni_get_short_field",
        "__isomr_jni_set_object_field",
        "__isomr_jni_set_boolean_field",
        "__isomr_jni_set_byte_field",
        "__isomr_jni_set_char_field",
        "__isomr_jni_set_short_field",
        "__isomr_jni_set_long_field",
        "__isomr_jni_set_double_field",
        "__isomr_jni_get_static_boolean_field",
        "__isomr_jni_set_static_object_field",
        "__isomr_jni_set_static_boolean_field",
        "__isomr_jni_set_static_byte_field",
        "__isomr_jni_set_static_char_field",
        "__isomr_jni_set_static_short_field",
        "__isomr_jni_set_static_int_field",
        "__isomr_jni_set_static_long_field",
        "__isomr_jni_set_static_float_field",
        "__isomr_jni_set_static_double_field"})
        if (!imports.ResolveCallable(name)) return false;
    // New field handlers replace existing unsupported-slot names.
    for (auto name : {"__isomr_jni_get_boolean_field", "__isomr_jni_get_static_byte_field", "__isomr_jni_get_static_char_field",
                      "__isomr_jni_get_static_short_field", "__isomr_jni_get_static_long_field",
                      "__isomr_jni_get_static_float_field", "__isomr_jni_get_static_double_field"})
        if (!imports.ResolveCallable(name)) return false;
    // New monitor names replace two existing unsupported-slot imports.
    for (auto name : {"__isomr_jni_monitor_enter", "__isomr_jni_monitor_exit"})
        if (!imports.ResolveCallable(name)) return false;
    for (auto name : kNativeActivityControlImports)
        if (!imports.ResolveCallable(name)) return false;
    for (auto name : kAndroidConfigurationImports)
        if (!imports.ResolveCallable(name)) return false;
    for (auto name : kNativeInputImports)
        if (!imports.ResolveCallable(name)) return false;
    for (auto name : kDescriptorReadinessImports)
        if (!imports.ResolveCallable(name)) return false;
    for (auto name : kNewGraphicsImports)
        if (!imports.ResolveCallable(name)) return false;
    for (auto name : kAppMetadataImports)
        if (!imports.ResolveCallable(name)) return false;
    for (auto name : kLp64AssetImports)
        if (!imports.ResolveCallable(name)) return false;
    for (auto name : kTypedIntegerImports)
        if (!imports.ResolveCallable(name)) return false;
    const auto audio = ExpectedAudioImports();
    const auto* api = HostAAudioApi();
    return (!api || api->count == audio) &&
        imports.ResolveCallable("AAudio_createStreamBuilder").has_value() == (audio != 0) &&
        imports.ResolveCallable("AAudioStream_write").has_value() == (audio != 0) &&
        imports.ResolveCallable("AAudioStreamBuilder_setFramesPerDataCallback").has_value() == (audio >= 38) &&
        imports.ResolveCallable("AAudioStream_getFramesPerDataCallback").has_value() == (audio >= 38) &&
        imports.ResolveCallable("AAudioStream_getFramesPerBurst").has_value() == (audio == 40) &&
        imports.ResolveCallable("AAudioStream_getXRunCount").has_value() == (audio == 40);
}


constexpr std::uint64_t kFixtureEntry = 0x1000;
constexpr std::uint64_t kFixtureImportThunk = 0x1100;
constexpr std::uint64_t kFixtureRelativeSlot = 0x3000;
constexpr std::uint64_t kFixtureImportSlot = 0x3008;
constexpr std::uint64_t kFixtureInitArray = 0x3020;
constexpr std::uint64_t kFixtureBssProbe = 0x3200;
constexpr std::uint64_t kFixtureInitializer = 0x1200;
constexpr std::uint64_t kFixtureHeapTerminal = kFixtureEntry + 24;
constexpr std::uint64_t kFixtureThreadTerminal = kFixtureEntry + 16;
constexpr std::uint64_t kFixtureThreadDestructor = kFixtureEntry + 32;
constexpr std::uint64_t kFixtureThreadLoop = kFixtureEntry + 48;
constexpr std::uint64_t kFixtureThreadImport = kFixtureEntry + 64;
constexpr std::uint64_t kFixtureThreadCompare = kFixtureEntry + 96;
constexpr std::uint64_t kFixtureThreadBoundedLoop = kFixtureEntry + 112;
constexpr std::uint64_t kFixtureThreadUnresolvedSvc = kFixtureEntry + 128;
constexpr std::uint64_t kFixtureMemoryReadWrite = kFixtureEntry + 128;
constexpr std::uint64_t kFixtureMemoryReadSample = kFixtureEntry + 160;
constexpr std::uint64_t kFixtureEntryAbiFloat = 0x1080;
constexpr std::uint64_t kFixtureEntryAbiMixed = 0x1100;
constexpr std::uint64_t kFixtureEntryAbiInterleaved = 0x1180;
constexpr std::uint64_t kFixtureEntryAbiVector = 0x1200;
constexpr std::uint64_t kFixtureEntryAbiStack = 0x1280;
constexpr std::uint64_t kFixtureEntryAbiUnbalanced = 0x1300;
constexpr std::uint64_t kFixtureEntryAbiZero = 0x1400;
constexpr std::size_t kFixtureRelaInformationFileOffset = 0x808;

std::vector<std::uint8_t> MakeElf64Fixture();
std::vector<std::uint8_t> MakeElf64GnuHashFixture();
std::vector<std::uint8_t> MakeElf64MalformedGnuHashFixture();
std::vector<std::uint8_t> MakeElf64TlsExportFixture();
std::vector<std::uint8_t> MakeElf64AbsoluteExportFixture();
std::vector<std::uint8_t> MakeElf64EndMarkerExportFixture();
std::vector<std::uint8_t> MakeElf64HeapFixture();
std::vector<std::uint8_t> MakeElf64MemoryOperationFixture();
std::vector<std::uint8_t> MakeElf64TimeFixture();
std::vector<std::uint8_t> MakeElf64ThreadIdentityFixture();
std::vector<std::uint8_t> MakeElf64ThreadStartFixture();
std::vector<std::uint8_t> MakeElf64JniOnLoadFixture();
std::vector<std::uint8_t> MakeElf64ExclusiveMemoryFixture();
std::vector<std::uint8_t> MakeElf64EntryAbiFixture();
std::vector<std::uint8_t> MakeElf64RelrFixture();
std::vector<std::uint8_t> MakeElf64ProviderFixture();
std::vector<std::uint8_t> MakeElf64ConsumerFixture();
std::vector<std::uint8_t> MakeElf64UnsafeDependencyFixture();
std::vector<std::uint8_t> MakeElf64UnknownDependencyFixture();
std::vector<std::uint8_t> MakeElf64CycleAFixture();
std::vector<std::uint8_t> MakeElf64CycleBFixture();

}  // namespace isomr::test
