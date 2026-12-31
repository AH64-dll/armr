#pragma once
#include <jni.h>
#include <cstring>
namespace armr_testgame {
inline bool UseStringMethods(JNIEnv* e) {
    if(e->PushLocalFrame(32)!=JNI_OK) return false;
    const bool ok=[&](){
        auto s=e->FindClass("java/lang/String");
        auto bounds=e->FindClass("java/lang/StringIndexOutOfBoundsException");
        if(!s||!bounds||e->ExceptionCheck())return false;
        auto charAt=e->GetMethodID(s,"charAt","(I)C");
        auto cpAt=e->GetMethodID(s,"codePointAt","(I)I");
        auto sub=e->GetMethodID(s,"substring","(II)Ljava/lang/String;");
        auto index=e->GetMethodID(s,"indexOf","(II)I");
        auto starts=e->GetMethodID(s,"startsWith","(Ljava/lang/String;I)Z");
        auto compare=e->GetMethodID(s,"compareTo","(Ljava/lang/String;)I");
        auto concat=e->GetMethodID(s,"concat","(Ljava/lang/String;)Ljava/lang/String;");
        auto equals=e->GetMethodID(s,"equals","(Ljava/lang/Object;)Z");
        if(!charAt||!cpAt||!sub||!index||!starts||!compare||!concat||!equals||e->ExceptionCheck())return false;
        const jchar units[]={65,0,0xd83d,0xde00,0xd800,90};
        auto full=e->NewString(units,6);
        auto prefix=e->NewString(units+1,3);
        if(!full||!prefix||e->ExceptionCheck())return false;
        auto ch=e->CallCharMethod(full,charAt,4);if(e->ExceptionCheck()||ch!=0xd800)return false;
        jvalue char_arg{};
        std::memset(&char_arg,0xa5,sizeof(char_arg));char_arg.i=4;
        if(e->CallCharMethodA(full,charAt,&char_arg)!=0xd800||
           e->functions->CallCharMethod(e,full,charAt,jint(4))!=0xd800||
           e->ExceptionCheck())return false;
        // Inherited Java Number.shortValue uses signed narrowing of a
        // genuine boxed Long value on all three instance call paths.
        auto number=e->FindClass("java/lang/Number");
        auto long_cls=e->FindClass("java/lang/Long");
        auto box=long_cls?e->GetStaticMethodID(long_cls,"valueOf","(J)Ljava/lang/Long;"):nullptr;
        auto small=number?e->GetMethodID(number,"shortValue","()S"):nullptr;
        auto boxed=box?e->CallStaticObjectMethod(long_cls,box,jlong(0xff80)):nullptr;
        if(!boxed||!small||e->ExceptionCheck()||
           e->CallShortMethod(boxed,small)!=-128||
           e->CallShortMethodA(boxed,small,nullptr)!=-128||
           e->functions->CallShortMethod(e,boxed,small)!=-128||e->ExceptionCheck())return false;
        auto cp=e->CallIntMethod(full,cpAt,2);if(e->ExceptionCheck()||cp!=0x1f600)return false;
        auto at=e->CallIntMethod(full,index,static_cast<jint>(0x1f600),0);if(e->ExceptionCheck()||at!=2)return false;
        auto start=e->CallBooleanMethod(full,starts,prefix,1);if(e->ExceptionCheck()||start!=JNI_TRUE)return false;
        jvalue slice_args[2]{};slice_args[0].i=3;slice_args[1].i=5;
        auto slice=static_cast<jstring>(e->CallObjectMethodA(full,sub,slice_args));
        if(!slice||e->ExceptionCheck()||e->GetStringLength(slice)!=2)return false;
        jchar actual[2]{};e->GetStringRegion(slice,0,2,actual);
        if(e->ExceptionCheck()||actual[0]!=0xde00||actual[1]!=0xd800)return false;
        auto empty=e->NewStringUTF("");
        auto whole=static_cast<jstring>(e->CallObjectMethod(full,concat,empty));
        if(!whole||e->ExceptionCheck()||!e->IsSameObject(full,whole))return false;
        auto eq=e->CallBooleanMethod(full,equals,whole);
        if(e->ExceptionCheck()||eq!=JNI_TRUE)return false;
        auto first=e->NewStringUTF("AB");
        auto order=e->CallIntMethod(full,compare,first);
        if(e->ExceptionCheck()||order!=-66)return false;
        // A class token is metadata, never proof of an executable DEX class.
        // The actual application loader resolves the known Java String class;
        // a missing name must throw, not manufacture a Class.
        auto app=e->FindClass("dev/armr/testgame/Game");
        auto cc=e->FindClass("java/lang/Class");
        auto lc=e->FindClass("java/lang/ClassLoader");
        auto missing_type=e->FindClass("java/lang/ClassNotFoundException");
        auto get_loader=cc?e->GetMethodID(cc,"getClassLoader","()Ljava/lang/ClassLoader;"):nullptr;
        auto load=lc?e->GetMethodID(lc,"loadClass","(Ljava/lang/String;)Ljava/lang/Class;"):nullptr;
        auto loader=get_loader&&app?e->CallObjectMethod(app,get_loader):nullptr;
        auto class_name=e->NewStringUTF("java.lang.String");
        jvalue class_arg{};class_arg.l=class_name;
        auto loaded=loader&&load?e->CallObjectMethodA(loader,load,&class_arg):nullptr;
        if(!loaded||!missing_type||e->ExceptionCheck()||!e->IsSameObject(s,loaded))return false;
        auto find_library=e->GetMethodID(lc,"findLibrary","(Ljava/lang/String;)Ljava/lang/String;");
        auto library=e->NewStringUTF("armrtest");
        auto library_path=find_library?static_cast<jstring>(e->CallObjectMethod(loader,find_library,library)):nullptr;
        const char* path=library_path?e->GetStringUTFChars(library_path,nullptr):nullptr;
        const bool path_ok=path&&!std::strcmp(path,"/app/lib/arm64-v8a/libarmrtest.so");
        if(path)e->ReleaseStringUTFChars(library_path,path);
        auto absent_library=e->NewStringUTF("armr_missing_fixture");
        if(!path_ok||e->ExceptionCheck()||e->CallObjectMethod(loader,find_library,absent_library)||
           e->ExceptionCheck())return false;
        auto missing=e->NewStringUTF("dev.armr.testgame.DefinitelyAbsent");
        auto absent=e->functions->CallObjectMethod(e,loader,load,missing);
        auto missing_exception=e->ExceptionOccurred();e->ExceptionClear();
        if(absent||!missing_exception||!e->IsInstanceOf(missing_exception,missing_type))return false;
        (void)e->CallCharMethod(full,charAt,6);
        auto exception=e->ExceptionOccurred();e->ExceptionClear();
        return exception&&e->IsInstanceOf(exception,bounds)&&!e->ExceptionCheck();
    }();
    if(e->ExceptionCheck())e->ExceptionClear();
    e->PopLocalFrame(nullptr);
    return ok;
}
}
