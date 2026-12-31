// Owned package fixture: never opens a host path, downloads files, or uses an account.
#pragma once
#include <jni.h>
#include <cstring>
#include <initializer_list>
namespace armr_testgame {
inline void CheckJavaAssetStreams(JNIEnv* e, void(*check)(const char*,bool)) {
    if(e->PushLocalFrame(40)!=JNI_OK){check("jni-asset-frame",false);return;}
    auto mc=e->FindClass("android/content/res/AssetManager"), ic=e->FindClass("java/io/InputStream");
    auto sc=e->FindClass("java/util/Scanner");
    auto ctor=mc?e->GetMethodID(mc,"<init>","()V"):nullptr;
    auto open=mc?e->GetMethodID(mc,"open","(Ljava/lang/String;I)Ljava/io/InputStream;"):nullptr;
    auto plain=mc?e->GetMethodID(mc,"open","(Ljava/lang/String;)Ljava/io/InputStream;"):nullptr;
    auto av=ic?e->GetMethodID(ic,"available","()I"):nullptr, read=ic?e->GetMethodID(ic,"read","()I"):nullptr;
    auto bulk=ic?e->GetMethodID(ic,"read","([BII)I"):nullptr, skip=ic?e->GetMethodID(ic,"skip","(J)J"):nullptr;
    auto close=ic?e->GetMethodID(ic,"close","()V"):nullptr;
    auto scan=sc?e->GetMethodID(sc,"<init>","(Ljava/io/InputStream;)V"):nullptr;
    auto delimiter=sc?e->GetMethodID(sc,"useDelimiter","(Ljava/lang/String;)Ljava/util/Scanner;"):nullptr;
    auto next=sc?e->GetMethodID(sc,"next","()Ljava/lang/String;"):nullptr;
    auto has=sc?e->GetMethodID(sc,"hasNext","()Z"):nullptr, end=sc?e->GetMethodID(sc,"close","()V"):nullptr;
    auto mgr=ctor?e->NewObject(mc,ctor):nullptr;
    auto name=e->NewStringUTF("hello.txt");
    auto fnf=e->FindClass("java/io/FileNotFoundException"),io=e->FindClass("java/io/IOException"),bounds=e->FindClass("java/lang/IndexOutOfBoundsException");
    auto caught=[&](jclass type){auto ex=e->ExceptionOccurred(); e->ExceptionClear(); bool ok=ex&&e->IsInstanceOf(ex,type); if(ex)e->DeleteLocalRef(ex);return ok;};
    bool setup=mgr&&name&&open&&plain&&av&&read&&bulk&&skip&&close&&scan&&delimiter&&next&&has&&end&&fnf&&io&&bounds&&!e->ExceptionCheck();
    check("jni-asset-setup",setup);
    if(setup) {
        jvalue open_args[2]{};open_args[0].l=name;open_args[1].i=2;
        auto in=e->CallObjectMethodA(mgr,open,open_args); auto arr=e->NewByteArray(5);
        bool ok=in&&arr&&e->CallIntMethod(in,av)==23&&e->CallIntMethod(in,read)=='h'&&e->CallLongMethod(in,skip,(jlong)-8)==0&&e->CallLongMethod(in,skip,(jlong)5)==5;
        if(ok){e->CallIntMethod(in,bulk,arr,4,2);ok=caught(bounds)&&e->CallIntMethod(in,av)==17;
            jvalue args[3]{};args[0].l=arr;args[1].i=1;args[2].i=4;
            ok=ok&&e->CallIntMethodA(in,bulk,args)==4&&!e->ExceptionCheck();}
        jbyte bytes[5]{};if(ok)e->GetByteArrayRegion(arr,0,5,bytes);
        ok=ok&&bytes[0]==0&&!std::memcmp(bytes+1,"from",4)&&e->CallLongMethod(in,skip,(jlong)999)==13&&e->CallIntMethod(in,read)==-1&&e->CallIntMethod(in,bulk,arr,0,0)==0;
        check("jni-asset-reads-skip-eof",ok&&!e->ExceptionCheck());
        e->ExceptionClear();
        if(in) {e->CallVoidMethod(in,close);e->CallVoidMethod(in,close);e->CallIntMethod(in,av);}
        check("jni-asset-closed",in&&caught(io));
        bool refusals=true;for(const char* p:{"not-a-fixture","../hello.txt","/other/hello.txt"}) {
            auto missing=e->NewStringUTF(p); auto result=e->CallObjectMethod(mgr,plain,missing);
            bool refused=!result&&caught(fnf); refusals=refusals&&refused;
        }
        check("jni-asset-missing-and-traversal",refusals);
        auto src=e->CallObjectMethod(mgr,plain,name), scanner=src?e->NewObject(sc,scan,src):nullptr;
        if(src)e->DeleteLocalRef(src);
        auto pat=e->NewStringUTF("\\A");auto alias=scanner?e->CallObjectMethod(scanner,delimiter,pat):nullptr;
        bool scanner_ok=alias&&e->IsSameObject(scanner,alias)&&e->CallBooleanMethod(alias,has);
        auto value=scanner_ok?static_cast<jstring>(e->CallObjectMethod(scanner,next)):nullptr;
        const char* chars=value?e->GetStringUTFChars(value,nullptr):nullptr;
        scanner_ok=chars&&!std::strcmp(chars,"hello from the package\n")&&!e->CallBooleanMethod(alias,has);
        if(chars)e->ReleaseStringUTFChars(value,chars);
        if(scanner)e->CallVoidMethod(scanner,end);
        check("jni-asset-scanner-retains-stream",scanner_ok&&!e->ExceptionCheck());
        auto list=e->GetMethodID(mc,"list","(Ljava/lang/String;)[Ljava/lang/String;");
        auto catalog=e->NewStringUTF("catalog");
        auto root=e->NewStringUTF("");
        auto missing_dir=e->NewStringUTF("catalog/not-here");
        auto bad=e->NewStringUTF("../");
        auto npe=e->FindClass("java/lang/NullPointerException");
        jvalue list_args[1]{};list_args[0].l=catalog;
        auto names=list?static_cast<jobjectArray>(e->CallObjectMethodA(mgr,list,list_args)):nullptr;
        const char16_t* wanted[]={u"alpha.txt",u"compressed.txt",u"sub",u"zeta.txt",u"موج 🎮.txt"};
        bool listed=names&&e->GetArrayLength(names)==5;
        if(listed)for(int i=0;i<5;++i) {
            auto name=static_cast<jstring>(e->GetObjectArrayElement(names,i));
            const auto* text=name?e->GetStringChars(name,nullptr):nullptr;
            size_t units=0;while(wanted[i][units])++units;
            listed=listed&&text&&e->GetStringLength(name)==static_cast<jsize>(units)
                &&!memcmp(text,wanted[i],units*sizeof(jchar));
            if(text)e->ReleaseStringChars(name,text);
            if(name)e->DeleteLocalRef(name);
        }
        auto n1=names?e->GetObjectArrayElement(names,0):nullptr;
        auto global=n1?e->NewGlobalRef(n1):nullptr;
        if(n1)e->DeleteLocalRef(n1);
        auto n2=names?e->GetObjectArrayElement(names,0):nullptr;
        listed=listed&&global&&n2&&e->IsSameObject(global,n2);
        if(global)e->DeleteGlobalRef(global);
        if(n2)e->DeleteLocalRef(n2);
        check("jni-asset-list-sorted-directories-unicode",listed&&!e->ExceptionCheck());
        auto roots=list?static_cast<jobjectArray>(e->CallObjectMethod(mgr,list,root)):nullptr;
        auto empty=list?static_cast<jobjectArray>(e->CallObjectMethod(mgr,list,missing_dir)):nullptr;
        check("jni-asset-list-root-empty",roots&&e->GetArrayLength(roots)==2&&empty&&e->GetArrayLength(empty)==0&&!e->ExceptionCheck());
        auto invalid=list?e->CallObjectMethod(mgr,list,bad):nullptr;
        bool rejects=list&&!invalid&&caught(io);
        auto nullpath=list?e->CallObjectMethod(mgr,list,static_cast<jstring>(nullptr)):nullptr;
        rejects=rejects&&list&&!nullpath&&caught(npe);
        check("jni-asset-list-errors",rejects&&!e->ExceptionCheck());

    }
    if(e->ExceptionCheck())e->ExceptionClear();e->PopLocalFrame(nullptr);
}
}
