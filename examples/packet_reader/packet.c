/* Original Android application: consume a partial binary palette packet and draw its two colors. */
#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
static uint32_t palette[2];
static int probe(JNIEnv *e) {
    unsigned char *bytes = calloc(32,1);
    if (!bytes) return 1;
#define J(N,...) ((*e)->N(e,__VA_ARGS__))
#define EX() ((*e)->ExceptionCheck(e))
#define CHECK(n,x) do { if (!(x) || EX()) {if(EX()) (*e)->ExceptionClear(e);free(bytes);return n;} } while(0)
    jobject w=J(NewDirectByteBuffer,bytes,32);jclass bb=J(FindClass,"java/nio/ByteBuffer"),base=J(FindClass,"java/nio/Buffer");
    CHECK(2,w&&bb&&base);
#define M(n,s) J(GetMethodID,bb,n,s)
#define B(n,s) J(GetMethodID,base,n,s)
    jmethodID set=B("position","(I)Ljava/nio/Buffer;"),pos=B("position","()I"),lim=B("limit","(I)Ljava/nio/Buffer;"),mark=B("mark","()Ljava/nio/Buffer;");
    jmethodID seal=M("asReadOnlyBuffer","()Ljava/nio/ByteBuffer;"),dup=M("duplicate","()Ljava/nio/ByteBuffer;"),slice=M("slice","()Ljava/nio/ByteBuffer;"),compact=M("compact","()Ljava/nio/ByteBuffer;");
    jmethodID ro=M("isReadOnly","()Z"),pi=M("putInt","(I)Ljava/nio/ByteBuffer;"),pidx=M("putInt","(II)Ljava/nio/ByteBuffer;"),gc=M("getChar","()C"),gs=M("getShort","(I)S"),gi=M("getInt","()I"),idx=M("getInt","(I)I");
    jmethodID pc=M("putChar","(C)Ljava/nio/ByteBuffer;"),ps=M("putShort","(S)Ljava/nio/ByteBuffer;");
    CHECK(3,set&&pos&&lim&&mark&&seal&&dup&&slice&&compact&&ro&&pi&&pidx&&gc&&gs&&gi&&idx&&pc&&ps);
    const uint32_t left=0xff429ee1u,right=0xffb36b29u;
    CHECK(4,J(CallObjectMethod,w,pc,(jint)0xe064));CHECK(5,J(CallObjectMethod,w,ps,(jint)-245));
    CHECK(6,J(CallObjectMethod,w,pi,(jint)left));CHECK(7,J(CallObjectMethod,w,pi,(jint)right));
    CHECK(8,bytes[0]==0xe0&&bytes[1]==0x64&&bytes[2]==0xff&&bytes[3]==0x0b&&bytes[4]==0xff&&bytes[5]==0x42&&bytes[11]==0x29&&J(CallIntMethod,w,pos)==12);
    CHECK(9,J(CallObjectMethod,w,lim,12));CHECK(10,J(CallObjectMethod,w,set,0));CHECK(11,J(CallObjectMethod,w,mark));
    jobject r=J(CallObjectMethod,w,seal);CHECK(12,r);
    CHECK(13,J(CallBooleanMethod,r,ro));CHECK(14,!J(CallBooleanMethod,w,ro));
    CHECK(15,J(CallCharMethod,r,gc)==0xe064);CHECK(16,J(CallShortMethod,r,gs,2)==-245);
    CHECK(17,J(CallIntMethod,r,pos)==2);CHECK(18,J(CallIntMethod,w,pos)==0);
    CHECK(19,J(CallObjectMethod,r,set,4));
    palette[0]=(uint32_t)J(CallIntMethod,r,gi);CHECK(20,palette[0]==left);
    jobject tail=J(CallObjectMethod,r,slice);CHECK(21,tail);CHECK(21,J(GetDirectBufferCapacity,tail)==4);
    jobject clone=J(CallObjectMethod,tail,dup);CHECK(22,clone);CHECK(22,J(GetDirectBufferAddress,clone)==bytes+8);
    CHECK(23,J(CallBooleanMethod,clone,ro));
    jclass forbidden=J(FindClass,"java/nio/ReadOnlyBufferException");CHECK(24,forbidden);
    J(CallObjectMethod,clone,pidx,0,77); jthrowable ex=(*e)->ExceptionOccurred(e);(*e)->ExceptionClear(e);
    CHECK(25,ex&&J(IsInstanceOf,ex,forbidden));CHECK(26,J(CallIntMethod,clone,pos)==0);
    J(CallObjectMethod,tail,compact);ex=(*e)->ExceptionOccurred(e);(*e)->ExceptionClear(e);
    CHECK(27,ex&&J(IsInstanceOf,ex,forbidden));
    CHECK(28,J(CallObjectMethod,w,pidx,8,(jint)0xffb36b33u));
    palette[1]=(uint32_t)J(CallIntMethod,tail,idx,0);CHECK(29,palette[1]==0xffb36b33u);
    /* Consume two header elements. The leftover overlaps its destination. */
    CHECK(30,J(CallObjectMethod,w,set,4));CHECK(31,J(CallObjectMethod,w,compact));
    CHECK(32,J(CallIntMethod,w,pos)==8);CHECK(33,bytes[0]==0xff&&bytes[1]==0x42&&bytes[4]==0xff&&bytes[7]==0x33);
    CHECK(34,(uint32_t)J(CallIntMethod,r,idx,0)==left);
    free(bytes);return 0;
}
#ifdef __ANDROID__
#include <android/log.h>
#include <android/native_activity.h>
#include <android/native_window.h>
static void paint(ANativeActivity *a,ANativeWindow *w) {
    (void)a;ANativeWindow_Buffer b;
    if(ANativeWindow_setBuffersGeometry(w,16,12,1)||ANativeWindow_lock(w,&b,0))return;
    for(int y=0;y<b.height;y++) for(int x=0;x<b.width;x++)((uint32_t*)b.bits)[y*b.stride+x]=palette[x>=b.width/2];
    ANativeWindow_unlockAndPost(w);
}
void ANativeActivity_onCreate(ANativeActivity *a,void *s,size_t n) {
    (void)s;(void)n;int err=probe(a->env);
    __android_log_print(4,"PacketReader","error=%d left=%08x right=%08x",err,palette[0],palette[1]);
    if (err) palette[0]=palette[1]=0xff3030bdu;
    a->callbacks->onNativeWindowCreated=paint;a->callbacks->onNativeWindowRedrawNeeded=paint;
}
#else
JNIEXPORT jint JNICALL Java_PacketReader_check(JNIEnv *e,jclass c) {(void)c;return probe(e);}
#endif
