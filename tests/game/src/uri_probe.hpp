#pragma once
#include <jni.h>
#include <cstring>

// Intent owns actual JNI references to data and MIME, not copies with new
// identity. Clear and replacement never consume caller-owned aliases.
inline void CheckIntentData(JNIEnv* env, void (*check)(const char*, bool)) {
    if (env->PushLocalFrame(48)!=JNI_OK) {check("jni-intent-data-frame",false);return;}
    const auto ic=env->FindClass("android/content/Intent"), uc=env->FindClass("android/net/Uri");
    const auto uns=env->FindClass("java/lang/UnsupportedOperationException");
    const auto mid=[&](const char* n,const char* sig){return ic?env->GetMethodID(ic,n,sig):nullptr;};
    const auto parse=uc?env->GetStaticMethodID(uc,"parse","(Ljava/lang/String;)Landroid/net/Uri;"):nullptr;
    const auto ctor=mid("<init>","()V"), sd=mid("setData","(Landroid/net/Uri;)Landroid/content/Intent;");
    const auto st=mid("setType","(Ljava/lang/String;)Landroid/content/Intent;");
    const auto both=mid("setDataAndType","(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;");
    const auto normal=mid("setDataAndNormalize","(Landroid/net/Uri;)Landroid/content/Intent;");
    const auto gd=mid("getData","()Landroid/net/Uri;"), gt=mid("getType","()Ljava/lang/String;");
    const auto gs=mid("getDataString","()Ljava/lang/String;"), scheme=mid("getScheme","()Ljava/lang/String;");
    const auto a=ctor?env->NewObject(ic,ctor):nullptr, b=ctor?env->NewObject(ic,ctor):nullptr;
    const auto source=env->NewStringUTF("content://owned/folder/a"), mime=env->NewStringUTF("image/png");
    const auto data=parse&&source?env->CallStaticObjectMethod(uc,parse,source):nullptr;
    auto ag=a?env->NewGlobalRef(a):nullptr;
    if (!(ic&&uc&&uns&&parse&&sd&&st&&both&&normal&&gd&&gt&&gs&&scheme&&a&&b&&source&&mime&&data&&ag)||env->ExceptionCheck()){
        env->ExceptionClear();check("jni-intent-data-setup",false);if(ag)env->DeleteGlobalRef(ag);env->PopLocalFrame(nullptr);return;
    }
    const auto chain=[&](jobject obj,jobject alias){
        const bool ok=alias&&alias!=obj&&env->IsSameObject(alias,obj)&&env->GetObjectRefType(alias)==JNILocalRefType;
        if(ok)env->DeleteLocalRef(alias);return ok;
    };
    const auto text=[&](jobject j,const char* expected){
        if(!j)return false;
        auto bytes=env->GetStringUTFChars(static_cast<jstring>(j),nullptr);
        const bool ok=bytes&&std::strcmp(bytes,expected)==0;
        if(bytes)env->ReleaseStringUTFChars(static_cast<jstring>(j),bytes);
        env->DeleteLocalRef(j);return ok;
    };
    const bool set=chain(ag,env->CallObjectMethod(ag,both,data,mime))&&chain(b,env->CallObjectMethod(b,sd,data));
    auto d1=env->CallObjectMethod(ag,gd),t1=env->CallObjectMethod(ag,gt);
    const bool identities=set&&d1&&t1&&env->IsSameObject(d1,data)&&env->IsSameObject(t1,mime);
    env->DeleteLocalRef(data);env->DeleteLocalRef(mime);env->DeleteLocalRef(d1);env->DeleteLocalRef(t1);
    env->DeleteLocalRef(a);
    auto d2=env->CallObjectMethod(ag,gd),d3=env->CallObjectMethod(b,gd);
    auto t2=env->CallObjectMethod(ag,gt),t3=env->CallObjectMethod(ag,gt);
    check("jni-intent-data-retained-identity",identities&&d2&&d3&&t2&&t3&&d2!=d3&&t2!=t3&&
          env->IsSameObject(d2,d3)&&env->IsSameObject(t2,t3)&&text(env->CallObjectMethod(ag,gs),"content://owned/folder/a")&&
          text(env->CallObjectMethod(ag,scheme),"content"));
    const bool type=chain(ag,env->CallObjectMethod(ag,st,t2))&&!env->CallObjectMethod(ag,gd);
    auto current=env->CallObjectMethod(ag,gt);
    check("jni-intent-data-type-clears-data",type&&current&&env->IsSameObject(current,t2)&&
          env->IsSameObject(d2,env->CallObjectMethod(b,gd)));
    const bool only_data=chain(ag,env->CallObjectMethod(ag,sd,d2))&&!env->CallObjectMethod(ag,gt);
    check("jni-intent-data-clears-type",only_data&&env->IsSameObject(d2,env->CallObjectMethod(ag,gd)));
    auto normalized=env->CallObjectMethod(ag,normal,d2);
    const bool pending=env->ExceptionCheck();
    auto error=env->ExceptionOccurred();env->ExceptionClear();
    check("jni-intent-data-normalization-refusal",!normalized&&pending&&error&&env->IsInstanceOf(error,uns)&&
          env->IsSameObject(d2,env->CallObjectMethod(ag,gd)));
    const bool cleared=chain(ag,env->CallObjectMethod(ag,sd,static_cast<jobject>(nullptr)))&&
          !env->CallObjectMethod(ag,gd)&&!env->CallObjectMethod(ag,gt)&&!env->CallObjectMethod(ag,gs)&&!env->CallObjectMethod(ag,scheme);
    env->DeleteGlobalRef(ag);
    check("jni-intent-data-independent-owner",cleared&&env->IsSameObject(d3,env->CallObjectMethod(b,gd))&&
          chain(b,env->CallObjectMethod(b,sd,static_cast<jobject>(nullptr)))&&!env->CallObjectMethod(b,gd));
    env->PopLocalFrame(nullptr);
}

// Android URI lexical methods use owned strings only; this never resolves or
// opens a host file, permission, resolver, connection or real content provider.
inline void CheckUri(JNIEnv* env, void (*check)(const char*, bool)) {
    CheckIntentData(env,check);
    if (env->PushLocalFrame(48) != JNI_OK) { check("jni-uri-frame",false); return; }
    const auto cls=env->FindClass("android/net/Uri");
    const auto npe=env->FindClass("java/lang/NullPointerException");
    const auto parse=cls?env->GetStaticMethodID(cls,"parse","(Ljava/lang/String;)Landroid/net/Uri;"):nullptr;
    const auto decode=cls?env->GetStaticMethodID(cls,"decode","(Ljava/lang/String;)Ljava/lang/String;"):nullptr;
    const auto method=[&](const char* n,const char* sig="()Ljava/lang/String;"){return cls?env->GetMethodID(cls,n,sig):nullptr;};
    const auto u=env->NewStringUTF("https://u%40a@[::1]:8443/a%2Fb/?#");
    const auto encoded=env->NewStringUTF("%F0%9F%98%80+%00");
    if (!(cls && npe && parse && decode && u && encoded) || env->ExceptionCheck()) {
        env->ExceptionClear();check("jni-uri-setup",false);env->PopLocalFrame(nullptr);return;
    }
    const auto from=[&](const char* s){auto j=env->NewStringUTF(s);auto obj=j?env->CallStaticObjectMethod(cls,parse,j):nullptr;if(j)env->DeleteLocalRef(j);return obj;};
    const auto same=[&](jobject value,const char* expected){
        if(env->ExceptionCheck())return false;
        if(!expected)return value==nullptr;
        if(!value)return false;
        const char* bytes=env->GetStringUTFChars(static_cast<jstring>(value),nullptr);
        const bool ok=bytes&&std::strcmp(bytes,expected)==0;
        if(bytes)env->ReleaseStringUTFChars(static_cast<jstring>(value),bytes);
        env->DeleteLocalRef(value);return ok;
    };
    const auto get=[&](jobject obj,const char* n,const char* expected){auto m=method(n);return m&&same(env->CallObjectMethod(obj,m),expected);};
    const auto flag=[&](jobject obj,const char* n,bool expected){auto m=method(n,"()Z");return m&&(env->CallBooleanMethod(obj,m)!=JNI_FALSE)==expected&&!env->ExceptionCheck();};
    const auto main=env->CallStaticObjectMethod(cls,parse,u);
    auto alias=main?env->NewGlobalRef(main):nullptr;
    if(main)env->DeleteLocalRef(main);
    auto port=method("getPort","()I");
    check("jni-uri-components",alias&&port&&get(alias,"getScheme","https")&&
          get(alias,"getEncodedAuthority","u%40a@[::1]:8443")&&get(alias,"getUserInfo","u@a")&&
          get(alias,"getHost","[::1]")&&env->CallIntMethod(alias,port)==8443&&
          get(alias,"getEncodedPath","/a%2Fb/")&&get(alias,"getPath","/a/b/")&&
          get(alias,"getLastPathSegment","a/b")&&get(alias,"getQuery","")&&get(alias,"getFragment",""));
    const auto opaque=from("mailto:user%2Btag@example.org?subject=x");
    const auto relative=from("folder/a#?ignored");
    const auto empty_auth=from("file:///a");
    check("jni-uri-opaque-relative",opaque&&relative&&empty_auth&&flag(opaque,"isOpaque",true)&&
          flag(opaque,"isAbsolute",true)&&get(opaque,"getPath",nullptr)&&get(opaque,"getAuthority",nullptr)&&
          get(opaque,"getSchemeSpecificPart","user+tag@example.org?subject=x")&&
          flag(relative,"isHierarchical",true)&&flag(relative,"isRelative",true)&&get(relative,"getScheme",nullptr)&&
          get(relative,"getQuery",nullptr)&&get(relative,"getFragment","?ignored")&&get(empty_auth,"getAuthority",""));
    auto j=static_cast<jstring>(env->CallStaticObjectMethod(cls,decode,encoded));
    const jchar* chars=j?env->GetStringChars(j,nullptr):nullptr;
    check("jni-uri-decoded-unicode",chars&&env->GetStringLength(j)==4&&chars[0]==0xd83d&&chars[1]==0xde00&&chars[2]=='+'&&chars[3]==0);
    if(chars)env->ReleaseStringChars(j,chars);
    auto other=from("https://u%40a@[::1]:8443/a%2Fb/?#");
    auto equals=method("equals","(Ljava/lang/Object;)Z"), hash=method("hashCode","()I");
    check("jni-uri-lexical-identity",alias&&other&&equals&&hash&&!env->IsSameObject(alias,other)&&
          env->CallBooleanMethod(alias,equals,other)&&env->CallIntMethod(alias,hash)==env->CallIntMethod(other,hash));
    auto bad=env->CallStaticObjectMethod(cls,parse,static_cast<jstring>(nullptr));
    auto pending=env->ExceptionCheck();
    auto throwable=env->ExceptionOccurred();
    env->ExceptionClear();
    check("jni-uri-null-parse",!bad&&pending&&throwable&&env->IsInstanceOf(throwable,npe)&&!env->ExceptionCheck());
    if(alias)env->DeleteGlobalRef(alias);
    env->PopLocalFrame(nullptr);
}
