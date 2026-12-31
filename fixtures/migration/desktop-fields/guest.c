// Independently authored compiled AArch64 JNI caller for the optional
// real desktop-JVM bridge observation, not an Android/DEX application.
#include <jni.h>
#include <stdint.h>
static jfloat f32(uint32_t v) { union {uint32_t i; jfloat f;} u={.i=v};return u.f; }
static jdouble f64(uint64_t v) { union {uint64_t i; jdouble f;} u={.i=v};return u.f; }
static uint32_t bits32(jfloat v) {union {uint32_t i;jfloat f;} u={.f=v};return u.i;}
static uint64_t bits64(jdouble v) {union {uint64_t i;jdouble f;} u={.f=v};return u.i;}
__attribute__((visibility("default"))) uint64_t armr_desktop_field_probe(JNIEnv* env) {
    jclass c=(*env)->FindClass(env,"isomr/Probe");
    if(!c)return 10;
    jmethodID ctor=(*env)->GetMethodID(env,c,"<init>","()V");
    jobject o=ctor?(*env)->NewObjectA(env,c,ctor,0):0;
    if(!o)return 11;
    jmethodID reset=(*env)->GetMethodID(env,c,"resetFieldState","()V");
    if(!reset)return 12;
    (*env)->CallVoidMethodA(env,o,reset,0);
#define CHECK(T,SIG,VALUE,STATIC_VALUE,N) do { \
    jfieldID a=(*env)->GetFieldID(env,c,"field" SIG,SIG); \
    jfieldID b=(*env)->GetStaticFieldID(env,c,"static" SIG,SIG); \
    if(!a||!b)return N; \
    (*env)->Set##T##Field(env,o,a,VALUE); \
    (*env)->SetStatic##T##Field(env,c,b,STATIC_VALUE); \
    if((*env)->Get##T##Field(env,o,a)!=(VALUE) || \
       (*env)->GetStatic##T##Field(env,c,b)!=(STATIC_VALUE))return N+1; \
} while(0)
    CHECK(Boolean,"Z",JNI_TRUE,JNI_TRUE,20);
    CHECK(Byte,"B",(jbyte)-91,(jbyte)-17,22);
    CHECK(Char,"C",(jchar)0xfabc,(jchar)0xd800,24);
    CHECK(Short,"S",(jshort)-12345,(jshort)-30001,26);
    CHECK(Int,"I",-123456789,12345678,28);
    CHECK(Long,"J",(jlong)0x0123456789abcdefLL,(jlong)-9876543210123LL,30);
#undef CHECK
    jfieldID a=(*env)->GetFieldID(env,c,"fieldF","F");
    jfieldID b=(*env)->GetStaticFieldID(env,c,"staticF","F");
    if(!a||!b)return 40;
    (*env)->SetFloatField(env,o,a,f32(0x80000000));
    (*env)->SetStaticFloatField(env,c,b,f32(0x3f812345));
    if(bits32((*env)->GetFloatField(env,o,a))!=0x80000000 ||
        bits32((*env)->GetStaticFloatField(env,c,b))!=0x3f812345)return 41;
    a=(*env)->GetFieldID(env,c,"fieldD","D"); b=(*env)->GetStaticFieldID(env,c,"staticD","D");
    if(!a||!b)return 42;
    (*env)->SetDoubleField(env,o,a,f64(0xc029800000000000ULL));
    (*env)->SetStaticDoubleField(env,c,b,f64(0x8000000000000000ULL));
    if(bits64((*env)->GetDoubleField(env,o,a))!=0xc029800000000000ULL ||
        bits64((*env)->GetStaticDoubleField(env,c,b))!=0x8000000000000000ULL)return 43;
    a=(*env)->GetFieldID(env,c,"fieldL","Lisomr/Probe;");
    b=(*env)->GetStaticFieldID(env,c,"staticL","Lisomr/Probe;");
    if(!a||!b)return 44;
    jobject reflected=(*env)->ToReflectedField(env,c,a,JNI_FALSE);
    jobject global=reflected?(*env)->NewGlobalRef(env,reflected):0;
    if(!global)return 51;
    (*env)->DeleteLocalRef(env,reflected);
    if((*env)->FromReflectedField(env,global)!=a)return 52;
    (*env)->DeleteGlobalRef(env,global);
    reflected=(*env)->ToReflectedField(env,c,b,JNI_TRUE);
    if(!reflected||(*env)->FromReflectedField(env,reflected)!=b)return 53;
    (*env)->DeleteLocalRef(env,reflected);
    reflected=(*env)->ToReflectedMethod(env,c,ctor,JNI_FALSE);
    if(!reflected||(*env)->FromReflectedMethod(env,reflected)!=ctor)return 54;
    (*env)->DeleteLocalRef(env,reflected);
    (*env)->SetObjectField(env,o,a,o); (*env)->SetStaticObjectField(env,c,b,o);
    jobject x=(*env)->GetObjectField(env,o,a), y=(*env)->GetStaticObjectField(env,c,b);
    if(!x||!y||!(*env)->IsSameObject(env,o,x)||!(*env)->IsSameObject(env,o,y))return 45;
    // Independently executed Java code observes every actual write.
    jmethodID verify=(*env)->GetMethodID(env,c,"fieldState","()Lisomr/Probe;");
    reflected=verify?(*env)->ToReflectedMethod(env,c,verify,JNI_FALSE):0;
    if(!reflected||(*env)->FromReflectedMethod(env,reflected)!=verify)return 55;
    (*env)->DeleteLocalRef(env,reflected);
    jobject z=verify?(*env)->CallObjectMethodA(env,o,verify,0):0;
    if(!z||!(*env)->IsSameObject(env,z,o))return 46;
    (*env)->DeleteLocalRef(env,z);(*env)->DeleteLocalRef(env,y);(*env)->DeleteLocalRef(env,x);
    (*env)->SetObjectField(env,o,a,0);(*env)->SetStaticObjectField(env,c,b,0);
    if((*env)->GetObjectField(env,o,a)||(*env)->GetStaticObjectField(env,c,b))return 47;
    jfieldID immutable=(*env)->GetStaticFieldID(env,c,"FIELD_FINAL","I");
    if(!immutable||(*env)->GetStaticIntField(env,c,immutable)!=91)return 48;
    if((*env)->GetFieldID(env,c,"missing","I")||!(*env)->ExceptionCheck(env))return 49;
    (*env)->ExceptionClear(env);
    (*env)->CallVoidMethodA(env,o,reset,0);
    (*env)->DeleteLocalRef(env,o);(*env)->DeleteLocalRef(env,c);
    return (*env)->ExceptionCheck(env)?50:1;
}
