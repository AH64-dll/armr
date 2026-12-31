#pragma once
#include <jni.h>
#include <sys/system_properties.h>
#include <cstdint>
#include <cstring>
#include <initializer_list>

namespace armr_testgame {
inline void CheckStaticFields(JNIEnv* env, void (*check)(const char*,bool)) {
    auto b = env->FindClass("java/lang/Byte");
    auto c = env->FindClass("java/lang/Character");
    auto s = env->FindClass("java/lang/Short");
    auto i = env->FindClass("java/lang/Integer");
    auto j = env->FindClass("java/lang/Long");
    auto f = env->FindClass("java/lang/Float");
    auto d = env->FindClass("java/lang/Double");
    auto math = env->FindClass("java/lang/Math");
    auto field = [&](jclass cls, const char* name, const char* desc) {
        return cls ? env->GetStaticFieldID(cls, name, desc) : nullptr;
    };
    auto bmin=field(b,"MIN_VALUE","B"), cmax=field(c,"MAX_VALUE","C"),
         smin=field(s,"MIN_VALUE","S"), imax=field(i,"MAX_VALUE","I"),
         jmin=field(j,"MIN_VALUE","J");
    check("jni-static-narrow-and-long-fields", bmin&&cmax&&smin&&imax&&jmin &&
          env->GetStaticByteField(b,bmin)==-128 &&
          env->GetStaticCharField(c,cmax)==0xffff &&
          env->GetStaticShortField(s,smin)==-32768 &&
          env->GetStaticIntField(i,imax)==2147483647 &&
          env->GetStaticLongField(j,jmin)==INT64_MIN);
    auto fmin=field(f,"MIN_VALUE","F"), fnan=field(f,"NaN","F"),
         dmin=field(d,"MIN_VALUE","D"), dnan=field(d,"NaN","D"),
         pi=field(math,"PI","D");
    bool floating=fmin&&fnan&&dmin&&dnan&&pi;
    if(floating) {
        const float small=env->GetStaticFloatField(f,fmin), nan=env->GetStaticFloatField(f,fnan);
        const double tiny=env->GetStaticDoubleField(d,dmin), dn=env->GetStaticDoubleField(d,dnan),
            angle=env->GetStaticDoubleField(math,pi);
        uint32_t sb=0,nb=0;uint64_t tb=0,db=0,ab=0;
        std::memcpy(&sb,&small,sizeof(sb));std::memcpy(&nb,&nan,sizeof(nb));
        std::memcpy(&tb,&tiny,sizeof(tb));std::memcpy(&db,&dn,sizeof(db));
        std::memcpy(&ab,&angle,sizeof(ab));
        floating=sb==1&&nb==0x7fc00000&&tb==1&&db==UINT64_C(0x7ff8000000000000)&&
            ab==UINT64_C(0x400921fb54442d18);
    }
    check("jni-static-floating-field-bits", floating && !env->ExceptionCheck());
    for(auto cls : {b,c,s,i,j,f,d,math})if(cls)env->DeleteLocalRef(cls);

    // Native Bionic property and Java Build refer to the same compatibility
    // host, not a fabricated phone, certified build or actual Android OS.
    auto build=env->FindClass("android/os/Build");
    auto version=env->FindClass("android/os/Build$VERSION");
    auto modelfield=field(build,"MODEL","Ljava/lang/String;");
    auto fpfield=field(build,"FINGERPRINT","Ljava/lang/String;");
    auto sdkfield=field(version,"SDK_INT","I");
    auto model=modelfield?static_cast<jstring>(env->GetStaticObjectField(build,modelfield)):nullptr;
    auto fingerprint=fpfield?static_cast<jstring>(env->GetStaticObjectField(build,fpfield)):nullptr;
    const char* model_text=model?env->GetStringUTFChars(model,nullptr):nullptr;
    const char* fp_text=fingerprint?env->GetStringUTFChars(fingerprint,nullptr):nullptr;
    char property[PROP_VALUE_MAX]{}, absent[PROP_VALUE_MAX]{}, security[PROP_VALUE_MAX]{};
    bool identity= model_text&&fp_text &&
        __system_property_get("ro.product.model",property)==4 &&
        std::strcmp(model_text,property)==0 && std::strcmp(property,"ARMR")==0 &&
        std::strcmp(fp_text,"unknown")==0 &&
        __system_property_get("ro.build.fingerprint",absent)==0 && absent[0]==0 &&
        __system_property_get("ro.secure",security)==0 && security[0]==0 &&
        sdkfield && env->GetStaticIntField(version,sdkfield)==35;
    if(model_text)env->ReleaseStringUTFChars(model,model_text);
    if(fp_text)env->ReleaseStringUTFChars(fingerprint,fp_text);
    if(model)env->DeleteLocalRef(model);
    if(fingerprint)env->DeleteLocalRef(fingerprint);
    if(build)env->DeleteLocalRef(build);
    if(version)env->DeleteLocalRef(version);
    check("jni-static-truthful-compatibility-identity",identity&&!env->ExceptionCheck());
}
} // namespace armr_testgame
