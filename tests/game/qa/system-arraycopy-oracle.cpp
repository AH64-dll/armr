#include "jni_system_arraycopy.hpp"
#include <cstdio>
int main(){
    JavaVMOption option{const_cast<char*>("-Xcheck:jni"),nullptr};
    JavaVMInitArgs a{JNI_VERSION_1_8,1,&option,JNI_FALSE};JavaVM* vm=nullptr;JNIEnv* e=nullptr;
    if(JNI_CreateJavaVM(&vm,reinterpret_cast<void**>(&e),&a)!=JNI_OK) return 2;
    int failed=0,n=0;armr_testgame::UseSystemArraycopy(e,[&](const char* what,bool ok){++n;std::printf("%s %s\n",what,ok?"pass":"FAIL");if(!ok)++failed;});
    vm->DestroyJavaVM();return failed||n!=7;
}
