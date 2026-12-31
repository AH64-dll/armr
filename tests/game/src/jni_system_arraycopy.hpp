#pragma once
#include <jni.h>
#include <cstdint>
#include <cstring>
namespace armr_testgame {
// Runs unchanged in the owned native ARM64 APK and the OpenJDK 21 oracle.
template<class Observe> void UseSystemArraycopy(JNIEnv* e, Observe check) {
    if(e->PushLocalFrame(48)!=JNI_OK) {check("jni-arraycopy-frame",false);return;}
    const auto sys=e->FindClass("java/lang/System"),obj=e->FindClass("java/lang/Object"),
        str=e->FindClass("java/lang/String");
    const auto method=e->GetStaticMethodID(sys,"arraycopy","(Ljava/lang/Object;ILjava/lang/Object;II)V");
    auto x=e->NewIntArray(5); auto y=e->NewIntArray(5); auto bytes=e->NewByteArray(5);
    auto alias=e->NewGlobalRef(x);
    auto copy=[&](jobject a,jint src,jobject b,jint dst,jint n){
        jvalue args[5]{};args[0].l=a;args[1].i=src;args[2].l=b;args[3].i=dst;args[4].i=n;
        e->CallStaticVoidMethodA(sys,method,args);(void)e->ExceptionCheck();
    };
    auto caught=[&](const char* name){
        jthrowable error=e->ExceptionOccurred();if(!error)return false;
        e->ExceptionClear();const auto cls=e->FindClass(name);
        const bool result=cls&&e->IsInstanceOf(error,cls);
        if(cls)e->DeleteLocalRef(cls);
        e->DeleteLocalRef(error);return result;
    };
    jint init[5]={2,3,5,7,11},read[5]{};
    bool ok=sys&&obj&&str&&method&&x&&y&&bytes&&alias&&!e->ExceptionCheck();
    if(!ok){check("jni-arraycopy-prerequisites",false);if(e->ExceptionCheck())e->ExceptionClear();if(alias)e->DeleteGlobalRef(alias);e->PopLocalFrame(nullptr);return;}
    e->SetIntArrayRegion(x,0,5,init);
    copy(x,0,alias,1,4);
    e->GetIntArrayRegion(x,0,5,read);
    check("jni-arraycopy-right-overlap-global",!e->ExceptionCheck()&&read[0]==2&&read[1]==2&&read[2]==3&&read[3]==5&&read[4]==7);
    e->CallStaticVoidMethod(sys,method,alias,1,x,0,4);(void)e->ExceptionCheck();
    copy(x,0,y,0,5);
    e->GetIntArrayRegion(y,0,5,read);
    check("jni-arraycopy-left-overlap-distinct",!e->ExceptionCheck()&&read[0]==2&&read[1]==3&&read[2]==5&&read[3]==7&&read[4]==7);
    copy(x,5,y,5,0);ok=!e->ExceptionCheck();
    copy(x,4,y,0,2);ok=ok&&caught("java/lang/IndexOutOfBoundsException");
    copy(x,-1,y,2,0);ok=ok&&caught("java/lang/IndexOutOfBoundsException");
    copy(x,0,bytes,0,0);ok=ok&&caught("java/lang/ArrayStoreException");
    copy(nullptr,0,bytes,-1,1);ok=ok&&caught("java/lang/NullPointerException");
    e->GetIntArrayRegion(y,0,5,read);
    check("jni-arraycopy-exceptions-no-mutation",ok&&read[0]==2&&read[4]==7);
    const uint32_t raw[3]={0x7fc12345u,0x80000000u,0x3f800000u};
    jfloat samples[3]{};std::memcpy(samples,raw,sizeof(raw));
    auto f=e->NewFloatArray(3),g=e->NewFloatArray(3);
    e->SetFloatArrayRegion(f,0,3,samples);copy(f,0,g,0,3);
    e->GetFloatArrayRegion(g,0,3,samples);ok=!e->ExceptionCheck()&&!std::memcmp(samples,raw,sizeof(raw));
    copy(x,0,g,0,0);ok=ok&&caught("java/lang/ArrayStoreException");
    jlong words[2]={static_cast<jlong>(0x1122334455667788LL),-0x123456789LL};jlong output[2]{};
    auto j=e->NewLongArray(2),k=e->NewLongArray(2);
    e->SetLongArrayRegion(j,0,2,words);copy(j,0,k,0,2);e->GetLongArrayRegion(k,0,2,output);
    check("jni-arraycopy-raw-float-wide-no-reinterpret",ok&&!e->ExceptionCheck()&&!std::memcmp(words,output,sizeof(words)));
    const auto a=e->NewStringUTF("alpha"),b=e->NewStringUTF("beta");
    auto src=e->NewObjectArray(3,obj,a),dst=e->NewObjectArray(3,str,b);
    e->SetObjectArrayElement(src,1,obj);
    copy(src,0,dst,0,3);
    ok=caught("java/lang/ArrayStoreException");
    auto one=e->GetObjectArrayElement(dst,0),two=e->GetObjectArrayElement(dst,1),three=e->GetObjectArrayElement(dst,2);
    check("jni-arraycopy-object-prefix-on-store-error",ok&&e->IsSameObject(one,a)&&e->IsSameObject(two,b)&&e->IsSameObject(three,b));
    e->SetObjectArrayElement(dst,1,nullptr);copy(dst,0,dst,1,2);
    auto z=e->GetObjectArrayElement(dst,2),v=e->GetObjectArrayElement(dst,1);
    check("jni-arraycopy-object-overlap-null",!e->ExceptionCheck()&&!z&&e->IsSameObject(v,a));
    copy(a,0,dst,0,0); check("jni-arraycopy-non-array",caught("java/lang/ArrayStoreException"));
    e->DeleteGlobalRef(alias);e->PopLocalFrame(nullptr);
}
}
