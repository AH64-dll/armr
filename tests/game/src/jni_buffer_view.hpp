// Exercise the same public NIO/JNI calls that a native guest uses for a
// shared upload buffer. No host address crosses the guest boundary.
#pragma once
#include <jni.h>
#include <cstdlib>
#include <cmath>
#include <cstdint>

namespace armr_testgame {
inline bool UseDirectBufferViews(JNIEnv* env) {
    if (env->PushLocalFrame(48) != JNI_OK) return false;
    auto* bytes = static_cast<unsigned char*>(std::calloc(8, 1));
    const bool ok = [&]() {
        if (!bytes) return false;
        auto root = env->NewDirectByteBuffer(bytes, 8);
        auto type = env->FindClass("java/nio/ByteBuffer");
        auto base = env->FindClass("java/nio/Buffer");
        if (!root || !type || !base || env->ExceptionCheck()) return false;
        const auto duplicate = env->GetMethodID(type, "duplicate", "()Ljava/nio/ByteBuffer;");
        const auto slice = env->GetMethodID(type, "slice", "()Ljava/nio/ByteBuffer;");
        const auto set = env->GetMethodID(base, "position", "(I)Ljava/nio/Buffer;");
        const auto position = env->GetMethodID(base, "position", "()I");
        const auto put = env->GetMethodID(type, "put", "(B)Ljava/nio/ByteBuffer;");
        if (!duplicate || !slice || !set || !position || !put || env->ExceptionCheck()) return false;
        if (!env->CallObjectMethod(root, set, 3) || env->ExceptionCheck()) return false;
        auto other = env->CallObjectMethod(root, duplicate);
        if (!other || env->ExceptionCheck()) return false;
        auto tail = env->CallObjectMethod(root, slice);
        if (!tail || env->ExceptionCheck() || env->IsSameObject(root, other)) return false;
        if (env->GetDirectBufferAddress(tail) != bytes + 3 || env->GetDirectBufferCapacity(tail) != 5) return false;
        if (!env->CallObjectMethod(tail, put, (jint)0x5a) || env->ExceptionCheck()) return false;
        if (bytes[3] != 0x5a || env->CallIntMethod(root, position) != 3 || env->ExceptionCheck()) return false;
        if (env->CallIntMethod(tail, position) != 1 || env->ExceptionCheck()) return false;
        // JNI byte results retain signedness. Absolute get shares the
        // original backing storage and does not move the cursor.
        const auto get = env->GetMethodID(type, "get", "(I)B");
        bytes[6] = 0xa5;
        jvalue slot{};slot.i=3;
        if (!get || env->CallByteMethod(tail,get,jint(3)) != jbyte(-91) ||
            env->CallByteMethodA(tail,get,&slot) != jbyte(-91) ||
            env->functions->CallByteMethod(env,tail,get,jint(3)) != jbyte(-91) ||
            env->CallIntMethod(tail,position) != 1 || env->ExceptionCheck()) return false;
        // Upload a batch to the shared tail from a real Java byte[].
        auto batch = env->NewByteArray(3);
        auto bulkPut = env->GetMethodID(type, "put", "([BII)Ljava/nio/ByteBuffer;");
        if (!batch || !bulkPut || env->ExceptionCheck()) return false;
        const jbyte input[] = {10, 20, 30};
        env->SetByteArrayRegion(batch, 0, 3, input);
        if (env->ExceptionCheck() || !env->CallObjectMethod(tail, bulkPut, batch, 1, 2) || env->ExceptionCheck()) return false;
        if (bytes[4] != 20 || bytes[5] != 30 || env->CallIntMethod(tail, position) != 3 || env->ExceptionCheck()) return false;
        if (!env->CallObjectMethod(other, set, 8) || env->ExceptionCheck()) return false;
        auto empty = env->CallObjectMethod(other, slice);
        if (!empty || env->ExceptionCheck()) return false;
        // Real shared buffer through all three wide JNI families. Read the
        // same bytes through another view, preserve cursor for absolute reads,
        // and verify default Android/Java ByteBuffer byte order and signed zero.
        const auto putL=env->GetMethodID(type,"putLong","(J)Ljava/nio/ByteBuffer;");
        const auto absL=env->GetMethodID(type,"getLong","(I)J");
        const auto relL=env->GetMethodID(type,"getLong","()J");
        const auto putF=env->GetMethodID(type,"putFloat","(F)Ljava/nio/ByteBuffer;");
        const auto absF=env->GetMethodID(type,"getFloat","(I)F");
        const auto relF=env->GetMethodID(type,"getFloat","()F");
        const auto putD=env->GetMethodID(type,"putDouble","(D)Ljava/nio/ByteBuffer;");
        const auto absD=env->GetMethodID(type,"getDouble","(I)D");
        const auto relD=env->GetMethodID(type,"getDouble","()D");
        if (!putL||!absL||!relL||!putF||!absF||!relF||!putD||!absD||!relD) return false;
        // The existing root retains position 3; reset it and the duplicate.
        if (!env->CallObjectMethod(root,set,0)||!env->CallObjectMethod(other,set,0)) return false;
        constexpr jlong wide=0x0123456789abcdefLL;
        jvalue inputL{};inputL.j=wide;
        jvalue index{};index.i=0;
        if (!env->CallObjectMethodA(root,putL,&inputL) || bytes[0]!=0x01 || bytes[7]!=0xef ||
            env->CallLongMethodA(other,absL,&index)!=wide ||
            env->functions->CallLongMethod(env,other,absL,jint(0))!=wide ||
            env->CallIntMethod(other,position)!=0 || env->CallLongMethod(other,relL)!=wide)
            return false;
        if (!env->CallObjectMethod(root,set,0)||!env->CallObjectMethod(other,set,0) ||
            !env->functions->CallObjectMethod(env,root,putF,-0.0) ||
            bytes[0]!=0x80 || bytes[1]!=0 || bytes[2]!=0 || bytes[3]!=0)
            return false;
        const auto fA=env->CallFloatMethodA(other,absF,&index);
        const auto fDirect=env->functions->CallFloatMethod(env,other,absF,jint(0));
        const auto fV=env->CallFloatMethod(other,relF);
        if (fA!=0.0f||fDirect!=0.0f||fV!=0.0f||
            !std::signbit(fA)||!std::signbit(fDirect)||!std::signbit(fV)) return false;
        if (!env->CallObjectMethod(root,set,0)||!env->CallObjectMethod(other,set,0)) return false;
        const jdouble d=-12.75;
        jvalue inputD{};inputD.d=d;
        if (!env->CallObjectMethodA(root,putD,&inputD) || bytes[0]!=0xc0 || bytes[1]!=0x29 ||
            env->CallDoubleMethodA(other,absD,&index)!=d ||
            env->functions->CallDoubleMethod(env,other,absD,jint(0))!=d ||
            env->CallIntMethod(other,position)!=0 || env->CallDoubleMethod(other,relD)!=d)
            return false;
        // Relative underflow must preserve position and raise the actual type.
        const auto underflow=env->FindClass("java/nio/BufferUnderflowException");
        env->CallDoubleMethod(other,relD);
        const auto failure=env->ExceptionOccurred();
        env->ExceptionClear();
        if (!underflow||!failure||!env->IsInstanceOf(failure,underflow)||
            env->CallIntMethod(other,position)!=8||env->ExceptionCheck()) return false;
        env->DeleteLocalRef(failure);
        env->DeleteLocalRef(underflow);
        env->DeleteLocalRef(root);
        return env->GetDirectBufferCapacity(empty) == 0 && env->GetDirectBufferAddress(empty) == bytes + 8
            && env->GetDirectBufferAddress(tail) == bytes + 3;
    }();
    if (env->ExceptionCheck()) env->ExceptionClear();
    env->PopLocalFrame(nullptr);
    std::free(bytes);
    return ok;
}
}
