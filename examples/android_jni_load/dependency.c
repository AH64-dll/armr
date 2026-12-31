#include <jni.h>
static int entered;
int packet_library_marker(void) { return entered; }
JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)vm; (void)reserved; entered=1; return RETURN_VERSION;
}
