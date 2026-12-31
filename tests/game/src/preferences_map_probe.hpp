// The owned guest exercises the same JNI calls made by a game reading all
// persisted settings. This is not a general Java Collections conformance test.
#pragma once
#include <jni.h>
#include <cmath>
#include <cstring>

template<typename Check>
void CheckPreferencesMap(JNIEnv* env, jobject context, Check check) {
    if (env->PushLocalFrame(64) != JNI_OK) {
        check("jni-preferences-map-frame", false);
        return;
    }
    auto ctx = env->FindClass("android/content/Context");
    auto prefs = env->FindClass("android/content/SharedPreferences");
    auto ed = env->FindClass("android/content/SharedPreferences$Editor");
    auto map = env->FindClass("java/util/Map");
    auto set = env->FindClass("java/util/Set");
    auto iter = env->FindClass("java/util/Iterator");
    auto entry = env->FindClass("java/util/Map$Entry");
    auto integer = env->FindClass("java/lang/Integer");
    auto longcls = env->FindClass("java/lang/Long");
    auto boolcls = env->FindClass("java/lang/Boolean");
    auto floatcls = env->FindClass("java/lang/Float");
    auto open = env->GetMethodID(ctx,"getSharedPreferences","(Ljava/lang/String;I)Landroid/content/SharedPreferences;");
    auto edit = env->GetMethodID(prefs,"edit","()Landroid/content/SharedPreferences$Editor;");
    auto all = env->GetMethodID(prefs,"getAll","()Ljava/util/Map;");
    auto clear = env->GetMethodID(ed,"clear","()Landroid/content/SharedPreferences$Editor;");
    auto commit = env->GetMethodID(ed,"commit","()Z");
    auto putInt = env->GetMethodID(ed,"putInt","(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;");
    auto putLong = env->GetMethodID(ed,"putLong","(Ljava/lang/String;J)Landroid/content/SharedPreferences$Editor;");
    auto putBool = env->GetMethodID(ed,"putBoolean","(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;");
    auto putFloat = env->GetMethodID(ed,"putFloat","(Ljava/lang/String;F)Landroid/content/SharedPreferences$Editor;");
    auto putStr = env->GetMethodID(ed,"putString","(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;");
    auto size = env->GetMethodID(map,"size","()I");
    auto contains = env->GetMethodID(map,"containsKey","(Ljava/lang/Object;)Z");
    auto get = env->GetMethodID(map,"get","(Ljava/lang/Object;)Ljava/lang/Object;");
    auto put = env->GetMethodID(map,"put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;");
    auto entries = env->GetMethodID(map,"entrySet","()Ljava/util/Set;");
    auto keys = env->GetMethodID(map,"keySet","()Ljava/util/Set;");
    auto iter_method = env->GetMethodID(set,"iterator","()Ljava/util/Iterator;");
    auto set_contains = env->GetMethodID(set,"contains","(Ljava/lang/Object;)Z");
    auto has_next = env->GetMethodID(iter,"hasNext","()Z");
    auto next = env->GetMethodID(iter,"next","()Ljava/lang/Object;");
    auto key_method = env->GetMethodID(entry,"getKey","()Ljava/lang/Object;");
    auto value_method = env->GetMethodID(entry,"getValue","()Ljava/lang/Object;");
    auto int_value = env->GetMethodID(integer,"intValue","()I");
    auto long_value = env->GetMethodID(longcls,"longValue","()J");
    auto bool_value = env->GetMethodID(boolcls,"booleanValue","()Z");
    auto float_value = env->GetMethodID(floatcls,"floatValue","()F");

    auto p = env->CallObjectMethod(context,open,env->NewStringUTF("armr-owned-map"),0);
    auto writer = env->CallObjectMethod(p,edit);
    auto i_key = env->NewStringUTF("int");
    auto l_key = env->NewStringUTF("long");
    auto b_key = env->NewStringUTF("bool");
    auto f_key = env->NewStringUTF("float");
    auto s_key = env->NewStringUTF("string");
    auto stored_string = env->NewStringUTF("guest-value");
    constexpr jlong large = 0x123456789aLL;
    env->CallObjectMethod(writer,clear);
    env->CallObjectMethod(writer,putInt,i_key,-42);
    env->CallObjectMethod(writer,putLong,l_key,large);
    env->CallObjectMethod(writer,putBool,b_key,JNI_TRUE);
    env->CallObjectMethod(writer,putFloat,f_key,-0.0);
    env->CallObjectMethod(writer,putStr,s_key,stored_string);
    const bool committed = env->CallBooleanMethod(writer,commit);
    auto snapshot = env->CallObjectMethod(p,all);
    if (!committed || !snapshot || env->ExceptionCheck()) {
        if (env->ExceptionCheck()) env->ExceptionClear();
        check("jni-preferences-map-snapshot", false);
        env->PopLocalFrame(nullptr);
        return;
    }
    auto boxed = env->CallObjectMethod(snapshot,get,i_key);
    const bool lookup = env->CallIntMethod(snapshot,size) == 5 &&
        env->CallBooleanMethod(snapshot,contains,i_key) && boxed &&
        env->CallIntMethod(boxed,int_value) == -42 &&
        !env->CallBooleanMethod(snapshot,contains,boxed) &&
        !env->CallObjectMethod(snapshot,get,boxed);
    // A later edit is visible in a fresh Map but must not mutate this snapshot.
    env->CallObjectMethod(writer,clear);
    env->CallObjectMethod(writer,putInt,i_key,99);
    const bool changed = env->CallBooleanMethod(writer,commit);
    auto newer = env->CallObjectMethod(p,all);
    auto newer_int = newer ? env->CallObjectMethod(newer,get,i_key) : nullptr;
    check("jni-preferences-map-snapshot", lookup && changed && newer && newer_int &&
        env->CallIntMethod(newer,size) == 1 && env->CallIntMethod(newer_int,int_value) == 99 &&
        env->CallIntMethod(snapshot,size) == 5);
    env->CallObjectMethod(snapshot,put,i_key,boxed);
    auto blocked = env->ExceptionOccurred();
    if (blocked) env->ExceptionClear();
    auto unsupported = env->FindClass("java/lang/UnsupportedOperationException");
    check("jni-preferences-map-readonly", blocked && env->IsInstanceOf(blocked,unsupported));
    auto entry_set = env->CallObjectMethod(snapshot,entries);
    auto key_set = env->CallObjectMethod(snapshot,keys);
    auto cursor = entry_set ? env->CallObjectMethod(entry_set,iter_method) : nullptr;
    auto key_cursor = key_set ? env->CallObjectMethod(key_set,iter_method) : nullptr;
    auto global = cursor ? env->NewGlobalRef(cursor) : nullptr;
    const bool set_ok = key_set && key_cursor && env->CallBooleanMethod(key_set,set_contains,f_key);
    if (cursor) env->DeleteLocalRef(cursor);
    if (entry_set) env->DeleteLocalRef(entry_set);
    if (key_set) env->DeleteLocalRef(key_set);
    env->DeleteLocalRef(snapshot); // Arc must keep entries/iterators alive independently.
    unsigned seen=0, count=0;
    bool values_ok = global != nullptr;
    while (global && count < 6 && env->CallBooleanMethod(global,has_next)) {
        if (env->PushLocalFrame(8) != JNI_OK) { values_ok=false; break; }
        auto item = env->CallObjectMethod(global,next);
        auto key = item ? static_cast<jstring>(env->CallObjectMethod(item,key_method)) : nullptr;
        auto val = item ? env->CallObjectMethod(item,value_method) : nullptr;
        const char* name = key ? env->GetStringUTFChars(key,nullptr) : nullptr;
        unsigned bit=0;
        bool ok=false;
        if (name && val) {
            if (!strcmp(name,"int")) { bit=1; ok=env->CallIntMethod(val,int_value)==-42; }
            else if (!strcmp(name,"long")) { bit=2; ok=env->CallLongMethod(val,long_value)==large; }
            else if (!strcmp(name,"bool")) { bit=4; ok=env->CallBooleanMethod(val,bool_value)==JNI_TRUE; }
            else if (!strcmp(name,"float")) {
                bit=8; const auto n=env->CallFloatMethod(val,float_value);
                ok=n==0.0f && std::signbit(n);
            } else if (!strcmp(name,"string")) {
                bit=16;
                auto string=static_cast<jstring>(val);
                const char* text=env->GetStringUTFChars(string,nullptr);
                ok=text && !strcmp(text,"guest-value");
                if(text) env->ReleaseStringUTFChars(string,text);
            }
        }
        if (name) env->ReleaseStringUTFChars(key,name);
        values_ok = values_ok && bit && !(seen&bit) && ok && !env->ExceptionCheck();
        if(env->ExceptionCheck()) env->ExceptionClear();
        seen |= bit; ++count;
        env->PopLocalFrame(nullptr);
    }
    check("jni-preferences-map-entries", values_ok && count==5 && seen==31 &&
        !env->CallBooleanMethod(global,has_next));
    if (global) env->CallObjectMethod(global,next);
    auto exhausted=env->ExceptionOccurred();
    if (exhausted) env->ExceptionClear();
    auto exhausted_class=env->FindClass("java/util/NoSuchElementException");
    check("jni-preferences-map-exhausted", exhausted && env->IsInstanceOf(exhausted,exhausted_class));
    if(global) env->DeleteGlobalRef(global);
    unsigned key_count=0;
    bool keys_ok=set_ok;
    while(key_cursor && key_count<6 && env->CallBooleanMethod(key_cursor,has_next)) {
        auto key=env->CallObjectMethod(key_cursor,next);
        keys_ok = keys_ok && key != nullptr;
        if(key) env->DeleteLocalRef(key);
        ++key_count;
    }
    check("jni-preferences-map-keys", keys_ok && key_count==5);
    env->PopLocalFrame(nullptr);
}
