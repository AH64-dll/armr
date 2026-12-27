// Freestanding, self-authored ARM64 fixture; x0 supplies 1056 guest-writable
// bytes. The dynamic linker must resolve real JUMP_SLOT relocations. No NDK
// library, APK, copyrighted samples, stack, or syscalls are required.
.text
.global guest_aaudio_play
.type guest_aaudio_play,%function
guest_aaudio_play:
    mov x19, x0
    bl AAudio_createStreamBuilder
    cbnz w0, fail
    ldr x20, [x19]
    mov x0, x20
    mov w1, 2
    bl AAudioStreamBuilder_setChannelCount
    mov x0, x20
    mov w1, 44100
    bl AAudioStreamBuilder_setSampleRate
    mov x0, x20
    mov w1, 1
    bl AAudioStreamBuilder_setFormat
    mov x0, x20
    add x1, x19, 8
    bl AAudioStreamBuilder_openStream
    cbnz w0, fail
    ldr x21, [x19, 8]
    mov x0, x20
    bl AAudioStreamBuilder_delete
    cbnz w0, fail
    mov w4, 0xe000
    movk w4, 0x6000, lsl 16
    mov w5, 256
    add x6, x19, 32
pcm:
    str w4, [x6],4
    subs w5,w5,1
    b.ne pcm
    mov x0,x21
    add x1,x19,32
    mov w2,256
    mov x3,0
    bl AAudioStream_write
    cmp w0,256
    b.ne fail
    mov x0,x21
    bl AAudioStream_requestStart
    cbnz w0,fail
    mov x0,x21
    bl AAudioStream_requestStop
    cbnz w0,fail
    mov x0,x21
    mov w1,9                 // AAUDIO_STREAM_STATE_STOPPING
    add x2,x19,16
    mov x3,0xca00
    movk x3,0x3b9a,lsl 16    // 1 second
    bl AAudioStream_waitForStateChange
    cbnz w0,fail
    ldr w0,[x19,16]
    cmp w0,10
    b.ne fail
    mov x0,x21
    bl AAudioStream_getFramesRead
    cmp x0,256
    b.ne fail
    mov x0,x21
    bl AAudioStream_close
    cbnz w0,fail
    mov w0,0
    b guest_halt
fail:
    mov w0,1
.global guest_halt
.type guest_halt,%function
guest_halt:
    hlt 0
// Keep the JIT's sequential decoder lookahead inside the mapped text segment.
.rept 32
    nop
.endr
    b .
