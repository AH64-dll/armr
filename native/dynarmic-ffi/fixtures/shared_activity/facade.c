/* Original fixture. This root forwards to a separate, actually linked AArch64
 * library. The dependency owns the callback table and drawing implementation. */
struct ANativeActivity;
extern void armr_dependency_create(struct ANativeActivity*,void*,__SIZE_TYPE__);
__attribute__((visibility("default")))
void ANativeActivity_onCreate(struct ANativeActivity* a,void* data,__SIZE_TYPE__ size){
    armr_dependency_create(a,data,size);
}

#ifdef ARMR_SHARED_JNI
/* JNI_OnLoad is looked up on the requested root. Its implementation, including
 * actual JavaVM and JNIEnv table calls, lives in the separately linked DSO. */
extern __INT32_TYPE__ armr_dependency_onload(void *vm,void *reserved);
__attribute__((visibility("default")))
__INT32_TYPE__ JNI_OnLoad(void *vm,void *reserved){
    return armr_dependency_onload(vm,reserved);
}
#endif
