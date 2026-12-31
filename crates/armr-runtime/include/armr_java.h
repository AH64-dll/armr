#ifndef ARMR_JAVA_H
#define ARMR_JAVA_H
#include "armr_members.h"
#include "armr_refs.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrArrays ArmrArrays;
enum ArmrJavaCall { ARMR_JAVA_OBJECT, ARMR_JAVA_INT, ARMR_JAVA_LONG,
                    ARMR_JAVA_BOOLEAN, ARMR_JAVA_STATIC_OBJECT,
                    ARMR_JAVA_FLOAT, ARMR_JAVA_VOID, ARMR_JAVA_NEW_OBJECT, ARMR_JAVA_DOUBLE };
typedef struct ArmrJavaRequest {
    uint64_t method, receiver, args, thread;
    uint32_t kind;
} ArmrJavaRequest;
// Native input is borrowed only during armr_java_with_args. A null saved
// pointer denotes jvalue[] (stack = caller-owned array). Otherwise stack
// is SP. The V callback borrows its synthetic va_list until it returns.
typedef struct ArmrJavaSavedArgs {
    uint64_t general[5], vector[8][2];
} ArmrJavaSavedArgs;
typedef int (*ArmrJavaInvoke)(void*, uint64_t);
int armr_java_with_args(const ArmrHeap*, uint64_t, const ArmrJavaSavedArgs*,
                        void*, ArmrJavaInvoke);
int armr_java_with_args_count(const ArmrHeap*,uint64_t,const ArmrJavaSavedArgs*,uint32_t,
                              void*,ArmrJavaInvoke);
int armr_java_alloc_object(ArmrRefs*,const ArmrLocals*,const ArmrHeap*,uint64_t,uint64_t,
                            uint64_t*,void*,void*,ArmrJniReceive);
enum ArmrNonvirtualResult { ARMR_NONVIRTUAL_OBJECT,ARMR_NONVIRTUAL_BOOLEAN,ARMR_NONVIRTUAL_BYTE,
    ARMR_NONVIRTUAL_CHAR,ARMR_NONVIRTUAL_SHORT,ARMR_NONVIRTUAL_INT,ARMR_NONVIRTUAL_LONG,
    ARMR_NONVIRTUAL_FLOAT,ARMR_NONVIRTUAL_DOUBLE,ARMR_NONVIRTUAL_VOID };
int armr_java_nonvirtual_call(ArmrRefs*,const ArmrMembers*,const ArmrLocals*,ArmrArrays*,
    const ArmrHeap*,const ArmrSpace*,const ArmrFiles*,ArmrJavaRequest,uint64_t,int,uint64_t*,
    void*,void*,ArmrJniReceive);
// Returns 1 and exact result bits for a supported static scalar overload,
// 0 for unsupported methods, -1 for invalid guest arguments.
int armr_java_static_float(const ArmrMembers*,const ArmrSpace*,uint64_t method,uint64_t args,
                           int a_form,int double_result,uint64_t*);
// Trusted host device callbacks. Rust owns every private source handle
// against the actual Java AudioTrack identity, including last-ref cleanup.
typedef struct ArmrJavaAudioApiV1 {
    uint64_t (*open)(uint32_t,uint32_t,uint32_t);
    void (*close)(uint64_t);
    int32_t (*write)(uint64_t,const uint8_t*,size_t,uint32_t);
    void (*playing)(uint64_t,int32_t);
    void (*clear)(uint64_t);
    uint64_t (*position)(uint64_t);
    int32_t (*lost)(uint64_t);
    int32_t (*volume)(uint64_t,int32_t,int32_t);
} ArmrJavaAudioApiV1;
struct ArmrVorbisDecoderApi;
void armr_java_media_codec_v1(ArmrRefs*,const struct ArmrVorbisDecoderApi*);
int armr_java_audio_configure_v1(ArmrRefs*,const ArmrJavaAudioApiV1*);
/* Optional open function for FLOAT_LE data; the unchanged V1 device handles all other operations. */
void armr_java_audio_float_source_v1(ArmrRefs*,uint64_t (*open)(uint32_t,uint32_t,uint32_t));
/* Optional extension; leaves v1 source callback table layout unchanged. */
void armr_java_audio_channel_gains_v1(ArmrRefs*,int32_t (*set)(uint64_t,float,float));
void armr_java_audio_output_properties_v1(ArmrRefs*,uint32_t (*query)(uint32_t));
// Supported Android value and streaming AudioTrack constructors. Return
// 1 on success, 0 when outside this family, -1 for invalid input.
int armr_java_value_new(ArmrRefs*,const ArmrLocals*,const ArmrHeap*,const ArmrMembers*,
                        const ArmrSpace*,uint64_t,uint64_t,uint64_t,uint64_t,int,uint64_t*);
// Store the launch package once per runtime; an empty name is unconfigured.
int armr_java_configure_package(ArmrRefs*, ArmrJniText);
int armr_java_resource_viewport(ArmrRefs*, uint32_t width, uint32_t height);
// Manifest-backed target SDK, or Android API FUTURE (10000) when unknown.
int32_t armr_java_target_sdk(const ArmrRefs*, const ArmrFiles*);
// With a source identity, copy the event instead of using the supplied fields.
int armr_motion_set(ArmrRefs*, uint64_t, uint64_t, int32_t, float, float, int64_t);
// Copy scalar extras to a newly registered local Bundle under the VM lock.
int armr_bundle_snapshot(const ArmrRefs*, uint64_t source_identity, uint64_t destination);
// Bind a newly registered detached preference-map object. Selector is four LE bytes.
int armr_preferences_bind(const ArmrRefs*, uint64_t source_identity, uint64_t destination, ArmrJniText selector);
// Frozen C ABI tags returned by armr_java_call; see jni_dispatch_abi.rs.
enum ArmrJavaReplyTag { ARMR_REPLY_ERROR = -1, ARMR_REPLY_UNMATCHED = 0,
    ARMR_REPLY_SCALAR = 1, ARMR_REPLY_STRING = 2, ARMR_REPLY_OBJECT = 3,
    ARMR_REPLY_INT_ARRAY = 4, ARMR_REPLY_THROW = 5, ARMR_REPLY_LOCAL_ALIAS = 6,
    ARMR_REPLY_BUNDLE_SNAPSHOT = 7, ARMR_REPLY_PREFERENCE_OBJECT = 8 };
int armr_java_instance_field(ArmrRefs*,const ArmrMembers*,const ArmrLocals*,const ArmrFiles*,ArmrJavaRequest,int write,uint64_t*,void*,void*,ArmrJniReceive);
int armr_java_asset_call(ArmrRefs*, const ArmrMembers*, const ArmrLocals*, ArmrArrays*, const ArmrHeap*, const ArmrSpace*, const ArmrFiles*, ArmrJavaRequest, uint64_t*, void*, void*, ArmrJniReceive);
// Instance JNI Boolean family: scalar (1), Java throw (5), native Runnable
// post (9, bits=runnable handle, aux=delay), or explicit error (-1).
#define ARMR_BOOL_NATIVE_POST 9
int armr_java_boolean_call(ArmrRefs*,const ArmrMembers*,const ArmrLocals*,ArmrArrays*,
    const ArmrHeap*,const ArmrSpace*,const ArmrFiles*,ArmrJavaRequest,int a_form,
    uint64_t* bits,uint64_t* aux,void*,void*,ArmrJniReceive);
// Instance integer return descriptor is part of the slot contract.
enum ArmrJavaIntegralResult { ARMR_RESULT_INT, ARMR_RESULT_BYTE, ARMR_RESULT_CHAR, ARMR_RESULT_SHORT };
int armr_java_integer_call(ArmrRefs*,const ArmrMembers*,const ArmrLocals*,ArmrArrays*,
    const ArmrHeap*,const ArmrSpace*,const ArmrFiles*,ArmrJavaRequest,int a_form,
    uint32_t result_type,uint64_t* bits,void*,void*,ArmrJniReceive);
// Object call result 10: encoded u64 argument vector for an exact native
// host-owned callback. All other replies retain the standard ABI tags.
#define ARMR_OBJECT_NATIVE 10
int armr_java_object_call(ArmrRefs*,const ArmrMembers*,const ArmrLocals*,ArmrArrays*,
    const ArmrHeap*,const ArmrSpace*,const ArmrFiles*,ArmrJavaRequest,int a_form,
    uint64_t* bits,void*,void*,ArmrJniReceive);
int armr_java_object_result(const ArmrRefs*,const ArmrMembers*,const ArmrLocals*,
    uint64_t thread,uint64_t method,uint64_t value);
// Static object native handoff 13, only exact registered callback factories.
#define ARMR_STATIC_OBJECT_NATIVE 13
int armr_java_static_object_call(ArmrRefs*,const ArmrMembers*,const ArmrLocals*,ArmrArrays*,
    const ArmrHeap*,const ArmrSpace*,const ArmrFiles*,ArmrJavaRequest,int a_form,
    uint64_t* bits,void*,void*,ArmrJniReceive);
int armr_java_static_object_result(const ArmrRefs*,const ArmrMembers*,const ArmrLocals*,
    const ArmrFiles*,uint64_t thread,uint64_t method,uint64_t value);
// Static scalar result descriptor/slot contract, checked against actual class.
enum ArmrJavaStaticResult { ARMR_STATIC_BOOLEAN, ARMR_STATIC_BYTE, ARMR_STATIC_CHAR,
    ARMR_STATIC_SHORT, ARMR_STATIC_INT, ARMR_STATIC_LONG, ARMR_STATIC_FLOAT, ARMR_STATIC_DOUBLE };
#define ARMR_STATIC_FIELD_OBJECT 8
int armr_java_static_field(const ArmrRefs*,const ArmrMembers*,const ArmrLocals*,uint64_t receiver,uint64_t field,uint64_t thread,uint32_t result_type,uint64_t* bits,void*,void*,ArmrJniReceive);
#define ARMR_STATIC_SCALAR_NATIVE 14
int armr_java_static_scalar_call(const ArmrRefs*,const ArmrMembers*,const ArmrLocals*,const ArmrSpace*,
    const ArmrFiles*,ArmrJavaRequest,int a_form,uint32_t result_type,uint64_t* bits,void*,void*,ArmrJniReceive);
#define ARMR_STATIC_VOID_NATIVE 15
int armr_java_static_void_call(const ArmrRefs*,const ArmrMembers*,const ArmrLocals*,ArmrArrays*,const ArmrSpace*,
    const ArmrFiles*,ArmrJavaRequest,int a_form,uint64_t* bits,void*,void*,ArmrJniReceive);
void armr_java_thread_detach(ArmrRefs*,uint64_t thread);
// Void call result 11: validated typed arguments for an explicit native effect.
#define ARMR_VOID_NATIVE 11
int armr_java_void_call(ArmrRefs*,const ArmrMembers*,const ArmrLocals*,ArmrArrays*,
    const ArmrHeap*,const ArmrSpace*,const ArmrFiles*,ArmrJavaRequest,int a_form,
    uint64_t* bits,void*,void*,ArmrJniReceive);
int armr_java_resource_call(ArmrRefs*, const ArmrMembers*, const ArmrLocals*, ArmrArrays*, const ArmrHeap*, const ArmrSpace*, const ArmrFiles*, ArmrJavaRequest, uint64_t*, void*, void*, ArmrJniReceive);
// Native instance J/F/D: scalar, exception, or exact host-dispatch args.
#define ARMR_WIDE_NATIVE 12
int armr_java_wide_call(ArmrRefs*,const ArmrMembers*,const ArmrLocals*,ArmrArrays*,
    const ArmrHeap*,const ArmrSpace*,const ArmrFiles*,ArmrJavaRequest,int a_form,
    uint64_t* bits,void*,void*,ArmrJniReceive);
int armr_java_call(ArmrRefs*, const ArmrMembers*, const ArmrLocals*,
                   const ArmrSpace*,
                   const ArmrFiles*, ArmrJavaRequest, uint64_t*, void*, void*, ArmrJniReceive);
#ifdef __cplusplus
}
#endif
#endif
