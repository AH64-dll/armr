// Standard JNI calls, shared by the owned guest and an ordinary desktop JVM oracle.
// Treat floating values as bytes: NaN payloads and signed zero must survive.
#pragma once
#include <jni.h>
#include <cstring>
#include <cstdint>
namespace armr_testgame {
template<typename T,typename U> inline T BitsAs(U in) {
    T out{};static_assert(sizeof(T)==sizeof(U));std::memcpy(&out,&in,sizeof(T));return out;
}
template<typename T,typename New,typename Set,typename Get,typename Loan,typename Release>
inline bool ArrayRoundTrip(JNIEnv* e, T x, T y, New make,Set put,Get get,Loan borrow,Release release) {
    auto local=make(3);if(!local||e->ExceptionCheck()||e->GetArrayLength(local)!=3)return false;
    auto alias=static_cast<decltype(local)>(e->NewGlobalRef(local));
    if(!alias)return false;
    e->DeleteLocalRef(local);
    const T initial[]{x,y}; T observed[3]{}, zero{};
    put(alias,1,2,initial);get(alias,0,3,observed);
    bool ok=!e->ExceptionCheck() && !std::memcmp(observed,&zero,sizeof(T)) && !std::memcmp(observed+1,initial,sizeof(initial));
    jboolean copied=JNI_FALSE;
    auto* ptr=ok?borrow(alias,&copied):nullptr;
    if(ptr) {
        std::memcpy(ptr,&x,sizeof(T));
        if(copied==JNI_TRUE) {
            release(alias,ptr,JNI_COMMIT);std::memcpy(ptr,&y,sizeof(T));release(alias,ptr,JNI_ABORT);
        }else release(alias,ptr,0);
        get(alias,0,1,observed);ok=!e->ExceptionCheck()&&!std::memcmp(observed,&x,sizeof(T));
        ptr=borrow(alias,nullptr);
        if(ptr){std::memcpy(ptr,&y,sizeof(T));release(alias,ptr,0);get(alias,0,1,observed);ok=ok&&!std::memcmp(observed,&y,sizeof(T));}
        else ok=false;
    } else ok=false;
    if(ok){
        jboolean copied2=JNI_FALSE;
        auto* raw=e->GetPrimitiveArrayCritical(alias,&copied2);
        if(!raw)ok=false;
        else {std::memcpy(raw,&x,sizeof(T));e->ReleasePrimitiveArrayCritical(alias,raw,0);get(alias,0,1,observed);ok=!std::memcmp(observed,&x,sizeof(T));}
    }
    e->DeleteGlobalRef(alias);return ok&&!e->ExceptionCheck();
}
inline void CheckAllPrimitiveArrays(JNIEnv* e,void (*check)(const char*,bool)) {
    if(e->PushLocalFrame(24)!=JNI_OK){check("jni-typed-arrays-frame",false);return;}
#define ARMR_ROUNDTRIP(K, T, x, y) do { \
    const bool ok=ArrayRoundTrip<T>(e,x,y,[&](jsize n){return e->New##K##Array(n);}, \
      [&](auto a,jsize i,jsize n,const T* p){e->Set##K##ArrayRegion(a,i,n,p);}, \
      [&](auto a,jsize i,jsize n,T* p){e->Get##K##ArrayRegion(a,i,n,p);}, \
      [&](auto a,jboolean* p){return e->Get##K##ArrayElements(a,p);}, \
      [&](auto a,T* p,jint mode){e->Release##K##ArrayElements(a,p,mode);});\
    check("jni-typed-arrays-" #K,ok); if(e->ExceptionCheck())e->ExceptionClear();\
}while(false)
    ARMR_ROUNDTRIP(Boolean,jboolean,JNI_TRUE,JNI_FALSE);
    ARMR_ROUNDTRIP(Char,jchar,0xd83d,0xde42);
    ARMR_ROUNDTRIP(Short,jshort,-32768,32767);
    ARMR_ROUNDTRIP(Float,jfloat,BitsAs<jfloat>(UINT32_C(0x7fc01234)),BitsAs<jfloat>(UINT32_C(0x80000000)));
    ARMR_ROUNDTRIP(Double,jdouble,BitsAs<jdouble>(UINT64_C(0x7ff8123456789abc)),BitsAs<jdouble>(UINT64_C(0x8000000000000000)));
#undef ARMR_ROUNDTRIP
    auto negative=e->FindClass("java/lang/NegativeArraySizeException");
    auto bounds=e->FindClass("java/lang/ArrayIndexOutOfBoundsException");
    auto failed=e->NewDoubleArray(-1);auto ex=e->ExceptionOccurred();e->ExceptionClear();
    bool typed=!failed&&ex&&e->IsInstanceOf(ex,negative);
    auto empty=e->NewFloatArray(0);jfloat scratch=0;if(empty)e->GetFloatArrayRegion(empty,0,1,&scratch);
    auto range=e->ExceptionOccurred();e->ExceptionClear();
    check("jni-typed-arrays-checked-exceptions",typed&&empty&&range&&e->IsInstanceOf(range,bounds));
    e->PopLocalFrame(nullptr);
}
}
