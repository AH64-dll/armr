// LINK-ONLY declarations for generating standard ELF DT_NEEDED and PLT.
// Neither this file nor its generated DSO is opened by the guest runtime.
// Trap rather than return fake success if accidentally called.
.text
.globl dlopen,dlsym,dlclose
.type dlopen,%function
dlopen: brk #0; ret
.size dlopen,.-dlopen
.type dlsym,%function
dlsym: brk #0; ret
.size dlsym,.-dlsym
.type dlclose,%function
dlclose: brk #0; ret
.size dlclose,.-dlclose
.section .note.GNU-stack,"",%progbits
