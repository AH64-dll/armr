// Original AArch64 guest fixture. All operations are through the session's
// synthetic libdl boundary and an explicitly authorized owned module catalog.
// Returns 57 only after dlopen, dlsym, plugin add7(19,31), dlclose succeed.
.text
.globl fixture_main
.type fixture_main,%function
fixture_main:
    stp x29,x30,[sp,#-32]!
    mov x29,sp
    stp x19,x20,[sp,#16]
    adrp x0,plugin
    add x0,x0,:lo12:plugin
    mov x1,#2
    bl dlopen
    cbz x0,fail
    mov x19,x0
    adrp x1,entry_name
    add x1,x1,:lo12:entry_name
    bl dlsym
    cbz x0,close_fail
    mov x16,x0
    mov x0,#19
    mov x1,#31
    blr x16
    mov x20,x0
    mov x0,x19
    bl dlclose
    cbnz w0,fail
    cmp x20,#57
    cset x0,eq
    mov x1,#57
    mul x0,x0,x1
    b done
close_fail:
    mov x0,x19
    bl dlclose
fail:
    mov x0,#0
done:
    ldp x19,x20,[sp,#16]
    ldp x29,x30,[sp],#32
    ret
.size fixture_main,.-fixture_main
.section .rodata
plugin: .asciz "plugin.so"
entry_name: .asciz "armr_qa_add7"
.section .note.GNU-stack,"",%progbits
