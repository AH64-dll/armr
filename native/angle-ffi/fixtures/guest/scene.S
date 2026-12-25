// SPDX-License-Identifier: MIT
// Original ARM64 draw routine. Real PLT imports; no game or host assets.
// x0=phase (0 red, 1 green); x1/x2=opaque display/surface. Top row stays blue.
.text
.global armr_fixture_draw
.type armr_fixture_draw,%function
armr_fixture_draw:
    stp x19,x20,[sp,#-32]!
    stp x21,x30,[sp,#16]
    mov w19,w0
    mov x20,x1
    mov x21,x2
    mov w0,#0
    mov w1,#0
    mov w2,#3
    mov w3,#2
    bl glViewport
    mov w0,#0xc11         // GL_SCISSOR_TEST
    bl glDisable
    fmov s0,#1.0
    fmov s1,wzr
    cbz w19,1f
    fmov s0,wzr
    fmov s1,#1.0
1:  fmov s2,wzr
    fmov s3,#1.0
    bl glClearColor
    mov w0,#0x4000        // GL_COLOR_BUFFER_BIT
    bl glClear
    mov w0,#0xc11
    bl glEnable
    mov w0,#0
    mov w1,#1
    mov w2,#3
    mov w3,#1
    bl glScissor
    fmov s0,wzr
    fmov s1,wzr
    fmov s2,#1.0
    fmov s3,#1.0
    bl glClearColor
    mov w0,#0x4000
    bl glClear
    mov w0,#0xc11
    bl glDisable
    bl glGetError
    cbnz w0,2f
    mov x0,x20
    mov x1,x21
    bl eglSwapBuffers
    b 3f
2:  mov w0,#0
3:  ldp x21,x30,[sp,#16]
    ldp x19,x20,[sp],#32
    ret
.size armr_fixture_draw,.-armr_fixture_draw
.section .note.GNU-stack,"",%progbits
