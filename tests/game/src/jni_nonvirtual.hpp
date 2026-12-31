#pragma once
#include <jni.h>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <bit>
#include <initializer_list>

namespace armr_testgame {
#define NV_V(Type,Name) \
inline Type Nv##Name##V(JNIEnv* env,jobject object,jclass cls,jmethodID method,...) { \
    va_list args;va_start(args,method); \
    Type value=env->functions->CallNonvirtual##Name##MethodV(env,object,cls,method,args); \
    va_end(args);return value; \
}
NV_V(jobject,Object)
NV_V(jboolean,Boolean)
NV_V(jbyte,Byte)
NV_V(jchar,Char)
NV_V(jshort,Short)
NV_V(jint,Int)
NV_V(jlong,Long)
NV_V(jfloat,Float)
NV_V(jdouble,Double)
#undef NV_V
inline void NvVoidV(JNIEnv* env,jobject object,jclass cls,jmethodID method,...) {
    va_list args;va_start(args,method);
    env->functions->CallNonvirtualVoidMethodV(env,object,cls,method,args);
    va_end(args);
}
inline bool TakeUnsupported(JNIEnv* env,jclass type) {
    if(!env->ExceptionCheck()) return false;
    jthrowable e=env->ExceptionOccurred();
    env->ExceptionClear();
    const bool ok=e&&env->IsInstanceOf(e,type)==JNI_TRUE;
    if(e)env->DeleteLocalRef(e);
    return ok&&!env->ExceptionCheck();
}
inline void CheckNonvirtual(JNIEnv* env,void (*check)(const char*,bool)) {
    if(env->PushLocalFrame(96)!=JNI_OK) {check("jni-nonvirtual-frame",false);return;}
    jclass obj=env->FindClass("java/lang/Object"),str=env->FindClass("java/lang/String");
    jclass integer=env->FindClass("java/lang/Integer"),number=env->FindClass("java/lang/Number");
    jclass lng=env->FindClass("java/lang/Long");
    jclass unsupported=env->FindClass("java/lang/UnsupportedOperationException");
    if(!obj||!str||!integer||!number||!lng||!unsupported) {
        check("jni-nonvirtual-class",false);env->PopLocalFrame(nullptr);return;
    }
    jstring a=env->NewStringUTF("same"),b=env->NewStringUTF("same");
    jobject alias=env->NewLocalRef(a);
    jmethodID eq=env->GetMethodID(obj,"equals","(Ljava/lang/Object;)Z");
    jmethodID base_hash=env->GetMethodID(obj,"hashCode","()I");
    jmethodID base_text=env->GetMethodID(obj,"toString","()Ljava/lang/String;");
    jmethodID klass=env->GetMethodID(obj,"getClass","()Ljava/lang/Class;");
    jmethodID str_hash=env->GetMethodID(str,"hashCode","()I");
    jvalue equal_arg={};equal_arg.l=b;
    const bool equality=a&&b&&alias&&eq&&!env->IsSameObject(a,b)&&
        env->CallBooleanMethod(a,eq,b)&&
        !env->functions->CallNonvirtualBooleanMethod(env,a,obj,eq,b)&&
        NvBooleanV(env,a,obj,eq,alias)&&
        !env->CallNonvirtualBooleanMethodA(a,obj,eq,&equal_arg);
    const jint hash=env->functions->CallNonvirtualIntMethod(env,a,obj,base_hash);
    const bool hashes=base_hash&&NvIntV(env,alias,obj,base_hash)==hash&&
        env->CallNonvirtualIntMethodA(a,obj,base_hash,nullptr)==hash;
    check("jni-nonvirtual-object-identity",equality&&hashes&&!env->ExceptionCheck());
    char expected[100];
    std::snprintf(expected,sizeof(expected),"java.lang.String@%x",
        static_cast<unsigned>(env->CallIntMethod(a,str_hash)));
    jstring base=static_cast<jstring>(env->functions->CallNonvirtualObjectMethod(env,a,obj,base_text));
    jstring base_v=static_cast<jstring>(NvObjectV(env,a,obj,base_text));
    jstring base_a=static_cast<jstring>(env->CallNonvirtualObjectMethodA(a,obj,base_text,nullptr));
    bool text=base_text&&base&&base_v&&base_a&&!env->IsSameObject(base,a)&&
        env->IsSameObject(env->CallObjectMethod(a,base_text),a);
    for(jstring value:{base,base_v,base_a}) {
        const char* bytes=value?env->GetStringUTFChars(value,nullptr):nullptr;
        text=text&&bytes&&std::strcmp(bytes,expected)==0;
        if(bytes)env->ReleaseStringUTFChars(value,bytes);
    }
    jobject cls=env->CallNonvirtualObjectMethodA(a,obj,klass,nullptr);
    check("jni-nonvirtual-actual-base-text",text&&klass&&cls&&env->IsSameObject(cls,str)&&!env->ExceptionCheck());

    jmethodID box_i=env->GetStaticMethodID(integer,"valueOf","(I)Ljava/lang/Integer;");
    jmethodID box_l=env->GetStaticMethodID(lng,"valueOf","(J)Ljava/lang/Long;");
    jobject ni=env->CallStaticObjectMethod(integer,box_i,-129);
    const jlong value=-1234567890123LL;
    jobject nl=env->CallStaticObjectMethod(lng,box_l,value);
    jmethodID byte=env->GetMethodID(number,"byteValue","()B");
    jmethodID small=env->GetMethodID(number,"shortValue","()S");
    jmethodID long_value=env->GetMethodID(lng,"longValue","()J");
    jmethodID float_value=env->GetMethodID(integer,"floatValue","()F");
    jmethodID double_value=env->GetMethodID(lng,"doubleValue","()D");
    jmethodID char_at=env->GetMethodID(str,"charAt","(I)C");
    jchar ch=0xf123; jstring wide=env->NewString(&ch,1);
    jvalue index={};index.i=0;
    const bool primitive=ni&&nl&&wide&&byte&&small&&long_value&&float_value&&double_value&&char_at&&
       env->functions->CallNonvirtualByteMethod(env,ni,number,byte)==127&&NvByteV(env,ni,number,byte)==127&&
       env->CallNonvirtualByteMethodA(ni,number,byte,nullptr)==127&&
       env->functions->CallNonvirtualShortMethod(env,ni,number,small)==-129&&NvShortV(env,ni,number,small)==-129&&
       env->CallNonvirtualShortMethodA(ni,number,small,nullptr)==-129&&
       env->functions->CallNonvirtualCharMethod(env,wide,str,char_at,0)==ch&&NvCharV(env,wide,str,char_at,0)==ch&&
       env->CallNonvirtualCharMethodA(wide,str,char_at,&index)==ch&&
       env->functions->CallNonvirtualLongMethod(env,nl,lng,long_value)==value&&NvLongV(env,nl,lng,long_value)==value&&
       env->CallNonvirtualLongMethodA(nl,lng,long_value,nullptr)==value&&
       env->functions->CallNonvirtualFloatMethod(env,ni,integer,float_value)==-129.0f&&
       NvFloatV(env,ni,integer,float_value)==-129.0f&&env->CallNonvirtualFloatMethodA(ni,integer,float_value,nullptr)==-129.0f&&
       env->functions->CallNonvirtualDoubleMethod(env,nl,lng,double_value)==static_cast<jdouble>(value)&&
       NvDoubleV(env,nl,lng,double_value)==static_cast<jdouble>(value)&&
       env->CallNonvirtualDoubleMethodA(nl,lng,double_value,nullptr)==static_cast<jdouble>(value);
    check("jni-nonvirtual-typed-primitive-forms",primitive&&!env->ExceptionCheck());
    jmethodID abstract=env->GetMethodID(number,"longValue","()J");
    const bool refused=abstract&&env->CallNonvirtualLongMethodA(nl,number,abstract,nullptr)==0&&TakeUnsupported(env,unsupported);
    jobject no_string=env->AllocObject(str);
    check("jni-nonvirtual-explicit-unavailable",refused&&!no_string&&TakeUnsupported(env,unsupported));

    jclass rect=env->FindClass("android/graphics/Rect"),rectf=env->FindClass("android/graphics/RectF");
    jobject r=env->AllocObject(rect),rf=env->AllocObject(rectf),plain=env->AllocObject(obj);
    jmethodID ctor=env->GetMethodID(rect,"<init>","(IIII)V");
    jmethodID ctorf=env->GetMethodID(rectf,"<init>","(FFFF)V");
    jmethodID object_init=env->GetMethodID(obj,"<init>","()V");
    jfieldID left=env->GetFieldID(rect,"left","I"),top=env->GetFieldID(rect,"top","I");
    jfieldID right=env->GetFieldID(rect,"right","I"),bottom=env->GetFieldID(rect,"bottom","I");
    jfieldID fleft=env->GetFieldID(rectf,"left","F"),fbottom=env->GetFieldID(rectf,"bottom","F");
    bool zero=r&&rf&&plain&&ctor&&ctorf&&left&&top&&right&&bottom&&fleft&&fbottom&&object_init&&
       env->GetIntField(r,left)==0&&env->GetIntField(r,top)==0&&env->GetIntField(r,right)==0&&env->GetIntField(r,bottom)==0&&
       std::bit_cast<uint32_t>(env->GetFloatField(rf,fleft))==0;
    if(zero) {
        env->functions->CallNonvirtualVoidMethod(env,r,rect,ctor,-10,20,30,40);
        NvVoidV(env,plain,obj,object_init);
        jvalue coords[4]={};coords[0].f=-0.0f;coords[1].f=1.5f;coords[2].f=2.5f;coords[3].f=8.75f;
        env->CallNonvirtualVoidMethodA(rf,rectf,ctorf,coords);
        bool direct=env->GetIntField(r,left)==-10&&env->GetIntField(r,top)==20&&
            env->GetIntField(r,right)==30&&env->GetIntField(r,bottom)==40&&
            std::bit_cast<uint32_t>(env->GetFloatField(rf,fleft))==0x80000000U&&env->GetFloatField(rf,fbottom)==8.75f;
        NvVoidV(env,rf,rectf,ctorf,-1.25,2.0,3.0,9.5);
        zero=zero&&direct&&env->GetFloatField(rf,fleft)==-1.25f&&env->GetFloatField(rf,fbottom)==9.5f;
    }
    check("jni-alloc-object-real-geometry-constructor",zero&&!env->ExceptionCheck());
    jclass filter=env->FindClass("android/content/IntentFilter");
    jmethodID make=env->GetMethodID(filter,"<init>","()V");
    jobject f=env->NewObject(filter,make);
    jmethodID add=env->GetMethodID(filter,"addAction","(Ljava/lang/String;)V");
    jmethodID count=env->GetMethodID(filter,"countActions","()I");
    jstring action=env->NewStringUTF("armr.nonvirtual.action");jvalue item={};item.l=action;
    bool mutation=f&&add&&count&&action;
    if(mutation) {
        env->functions->CallNonvirtualVoidMethod(env,f,filter,add,action);
        NvVoidV(env,f,filter,add,action);
        env->CallNonvirtualVoidMethodA(f,filter,add,&item);
        mutation=env->CallIntMethod(f,count)==1;
    }
    check("jni-nonvirtual-real-void-mutation",mutation&&!env->ExceptionCheck());
    env->PopLocalFrame(nullptr);
}
} // namespace armr_testgame
