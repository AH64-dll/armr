#pragma once
#include <jni.h>
#include <cstdint>
#include <cstring>
namespace armr_testgame {
inline bool UseGeometryValues(JNIEnv* e) {
    if(e->PushLocalFrame(16)!=JNI_OK) return false;
    jobject global = nullptr;
    const bool ok = [&]() {
        auto rect=e->FindClass("android/graphics/Rect");
        auto point=e->FindClass("android/graphics/PointF");
        if(!rect || !point || e->ExceptionCheck()) return false;
        auto rectangle=e->GetMethodID(rect,"<init>","(IIII)V");
        auto copy=e->GetMethodID(rect,"<init>","(Landroid/graphics/Rect;)V");
        auto x=e->GetFieldID(rect,"left","I");
        auto y=e->GetFieldID(rect,"bottom","I");
        auto coordinate=e->GetMethodID(point,"<init>","(FF)V");
        auto px=e->GetFieldID(point,"x","F");
        auto py=e->GetFieldID(point,"y","F");
        if(!rectangle || !copy || !x || !y || !coordinate || !px || !py || e->ExceptionCheck()) return false;
        auto bounds=e->NewObject(rect,rectangle,-4,5,20,40);
        if(!bounds || e->ExceptionCheck()) return false;
        auto original=e->NewObject(rect,copy,bounds);
        if(!original || e->ExceptionCheck()) return false;
        global=e->NewGlobalRef(bounds);
        if(!global || e->ExceptionCheck()) return false;
        e->DeleteLocalRef(bounds);
        e->SetIntField(global,x,12);
        if(e->ExceptionCheck() || e->GetIntField(global,x)!=12 || e->ExceptionCheck()
            || e->GetIntField(original,x)!=-4 || e->ExceptionCheck()
            || e->GetIntField(global,y)!=40 || e->ExceptionCheck()) return false;
        jvalue args[2]{};
        args[0].f = -0.0f; args[1].f=3.5f;
        auto p=e->NewObjectA(point,coordinate,args);
        if(!p || e->ExceptionCheck()) return false;
        auto observed=e->GetFloatField(p,px);
        std::uint32_t bits=0;std::memcpy(&bits,&observed,sizeof(bits));
        if (e->ExceptionCheck() || bits!=0x80000000u || e->GetFloatField(p,py)!=3.5f || e->ExceptionCheck()) return false;
        e->SetFloatField(p,py,-6.25f);
        if(e->ExceptionCheck() || e->GetFloatField(p,py)!=-6.25f || e->ExceptionCheck()) return false;
        auto q=e->NewObject(point,coordinate,4.25f,-8.75f);
        if(!q||e->ExceptionCheck()) return false;
        return e->GetFloatField(q,px)==4.25f && !e->ExceptionCheck()
            && e->GetFloatField(q,py)==-8.75f && !e->ExceptionCheck();
    }();
    if(e->ExceptionCheck()) e->ExceptionClear();
    if(global)e->DeleteGlobalRef(global);
    e->PopLocalFrame(nullptr);
    return ok;
}
}
