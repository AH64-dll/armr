// Freestanding, self-authored ARM64 fixture; x0 supplies 1056 guest-writable
// bytes. The dynamic linker must resolve real JUMP_SLOT relocations. No NDK
// library, APK, copyrighted samples, or syscalls are required. Guest callbacks
// preserve their registers on their ordinary managed Android thread stack.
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
    mov w1, 3                // AAUDIO_FORMAT_PCM_I24_PACKED
    bl AAudioStreamBuilder_setFormat
    mov x0, x20
    add x1, x19, 8
    bl AAudioStreamBuilder_openStream
    cbnz w0, fail
    ldr x21, [x19, 8]
    mov x0, x20
    bl AAudioStreamBuilder_delete
    cbnz w0, fail
    mov x0, x21
    bl AAudioStream_getFormat
    cmp w0, 3
    b.ne fail
    // -0.25, +0.75: little-endian bytes 00 00 e0 | 00 00 60.
    // Reuse a 128-frame block twice to stay inside the original scratch.
    mov w4, 0x00e00000
    mov w7, 0x6000
    mov w5, 128
    add x6, x19, 32
pcm:
    str w4, [x6],4
    strh w7, [x6],2
    subs w5,w5,1
    b.ne pcm
    mov w22,2
write_block:
    mov x0,x21
    add x1,x19,32
    mov w2,128
    mov x3,0
    bl AAudioStream_write
    cmp w0,128
    b.ne fail
    subs w22,w22,1
    b.ne write_block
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
    // Restart the drained blocking stream with no new input. The actual
    // device callback observes a single starvation. Repeated empty periods
    // must not manufacture more underruns. Compare against the actual
    // baseline, as the backend may have a period between initial Start/Stop.
    mov x0,x21
    bl AAudioStream_getXRunCount
    add w23,w0,1
    mov x0,x21
    bl AAudioStream_requestStart
    cbnz w0,fail
    mov w22,100
wait_gap:
    mov x0,x21
    mov w1,4
    add x2,x19,16
    mov x3,0x9680
    movk x3,0x98,lsl 16
    bl AAudioStream_waitForStateChange
    mov x0,x21
    bl AAudioStream_getXRunCount
    cmp w0,w23
    b.eq gap_seen
    b.gt fail
    subs w22,w22,1
    b.ne wait_gap
    b fail
gap_seen:
    mov x0,x21
    bl AAudioStream_close
    cbnz w0,fail
    // A second stream uses a real guest data callback; it stays STARTED
    // after callback result STOP until the application requests stream stop.
    mov x0,x19
    bl AAudio_createStreamBuilder
    cbnz w0,fail
    ldr x20,[x19]
    // Games commonly request these two preferences. This mixer is shared,
    // and must report its honest fallback rather than reject a usable stream.
    mov x0,x20
    mov w1,0
    bl AAudioStreamBuilder_setSharingMode
    mov x0,x20
    mov w1,12
    bl AAudioStreamBuilder_setPerformanceMode
    mov x0,x20
    mov w1,44100
    bl AAudioStreamBuilder_setSampleRate
    mov x0,x20
    mov w1,2
    bl AAudioStreamBuilder_setChannelCount
    mov x0,x20
    mov w1,4                // AAUDIO_FORMAT_PCM_I32
    bl AAudioStreamBuilder_setFormat
    mov x0,x20
    mov w1,64
    bl AAudioStreamBuilder_setFramesPerDataCallback
    str wzr,[x19,24]
    str wzr,[x19,28]
    str wzr,[x19,32]
    str wzr,[x19,36]
    str wzr,[x19,40]          // callback progress diagnostic, not PCM
    mov x0,x20
    adr x1,error_local
    mov x2,x19
    bl AAudioStreamBuilder_setErrorCallback
    mov x0,x20
    adr x1, callback_local
    mov x2,x19
    bl AAudioStreamBuilder_setDataCallback
    mov x0,x20
    add x1,x19,8
    bl AAudioStreamBuilder_openStream
    cbnz w0,fail
    ldr x21,[x19,8]
    mov x0,x20
    bl AAudioStreamBuilder_delete
    cbnz w0,fail
    mov x0,x21
    bl AAudioStream_getFormat
    cmp w0,4
    b.ne fail
    mov x0,x21
    bl AAudioStream_getSharingMode
    cmp w0,1
    b.ne fail
    mov x0,x21
    bl AAudioStream_getPerformanceMode
    cmp w0,10
    b.ne fail
    mov x0,x21
    bl AAudioStream_getFramesPerBurst
    cmp w0,1
    b.lt fail
    mov x0,x21
    bl AAudioStream_getXRunCount
    cbnz w0,fail    // opened, not yet started: no underruns
    mov x0,x21
    bl AAudioStream_getFramesPerDataCallback
    cmp w0,64
    b.ne fail
    mov x0,x21
    mov x1,0
    mov w2,1
    mov x3,0
    bl AAudioStream_write
    cmn w0,895
    b.ne fail
    mov x0,x21
    bl AAudioStream_requestStart
    cbnz w0,fail
    mov w22,100
wait_cb:
    mov x0,x21
    mov w1,4
    add x2,x19,16
    mov x3,0x9680
    movk x3,0x98,lsl 16 // 10ms, do not spin through native imports
    bl AAudioStream_waitForStateChange
    mov x0,x21
    bl AAudioStream_getFramesRead
    cmp x0,192
    b.eq callbacks_done
    subs w22,w22,1
    b.ne wait_cb
    b fail
callbacks_done:
    ldr w4,[x19,24]
    cmp w4,3
    b.ne fail
    ldr w4,[x19,40]
    cmp w4,3
    b.ne fail
    mov x0,x21
    bl AAudioStream_getFramesWritten
    cmp x0,192
    b.ne fail
    mov x0,x21
    bl AAudioStream_getState
    cmp w0,4
    b.ne fail
    mov x0,x21
    bl AAudioStream_requestStop
    cbnz w0,fail
    // Reuse the same stopped stream; this time, the application's data
    // callback signals an invalid result. Expect one asynchronous internal
    // error on our guest callback, not a pretend physical disconnection.
    mov w4,1
    str w4,[x19,28]
    mov x0,x21
    bl AAudioStream_requestStart
    cbnz w0,fail
    mov w22,100
wait_error:
    add x4,x19,32
    ldar w5,[x4]
    cmn w5,896
    b.eq error_reported
    mov x0,x21
    bl AAudioStream_getState
    mov w1,w0
    mov x0,x21
    add x2,x19,16
    mov x3,0x9680
    movk x3,0x98,lsl 16
    bl AAudioStream_waitForStateChange
    subs w22,w22,1
    b.ne wait_error
    b fail
error_reported:
    ldr w5,[x19,36]
    cmp w5,1
    b.ne fail
    mov x0,x21
    bl AAudioStream_close
    cbnz w0,fail
    // A data callback with no requested callback frames gets the actual
    // fixed negotiated quantum. No start or PCM output in this third stream.
    mov x0,x19
    bl AAudio_createStreamBuilder
    cbnz w0,fail
    ldr x20,[x19]
    mov x0,x20
    mov w1,44100
    bl AAudioStreamBuilder_setSampleRate
    mov x0,x20
    mov w1,2
    bl AAudioStreamBuilder_setChannelCount
    mov x0,x20
    mov w1,4
    bl AAudioStreamBuilder_setFormat
    mov x0,x20
    adr x1,callback_local
    mov x2,x19
    bl AAudioStreamBuilder_setDataCallback
    mov x0,x20
    add x1,x19,8
    bl AAudioStreamBuilder_openStream
    cbnz w0,fail
    ldr x21,[x19,8]
    mov x0,x20
    bl AAudioStreamBuilder_delete
    cbnz w0,fail
    mov x0,x21
    bl AAudioStream_getFramesPerDataCallback
    cmp w0,220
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
// AAPCS64 callback: (stream, userData, PCM-out guest pointer, numFrames).
.global guest_aaudio_callback
.type guest_aaudio_callback,%function
guest_aaudio_callback:
callback_local:
    // Same actual stream: its getter must still work from the callback, but
    // synchronous close must return AAUDIO_ERROR_INVALID_STATE, not deadlock.
    mov w4,1
    str w4,[x1,40]          // callback entered, before first stack write
    stp x29,x30,[sp,#-48]!
    stp x0,x1,[sp,#16]
    stp x2,x3,[sp,#32]
    bl AAudioStream_getFormat
    cmp w0,4
    b.ne bad_callback_stacked
    ldr x4,[sp,#24]
    mov w5,2
    str w5,[x4,40]          // nested getter returned expected format
    ldr x0,[sp,#16]
    bl AAudioStream_close
    cmn w0,895
    b.ne bad_callback_stacked
    ldr x0,[sp,#16]
    bl AAudioStream_requestFlush
    cmn w0,895
    b.ne bad_callback_stacked
    ldp x2,x3,[sp,#32]
    ldp x0,x1,[sp,#16]
    ldp x29,x30,[sp],#48
    mov w4,3
    str w4,[x1,40]          // synchronous close was correctly refused
    cmp w3,64
    b.ne bad_callback
    ldr x4,[x1,8]
    cmp x4,x0
    b.ne bad_callback
    ldr w6,[x1,28]
    cbnz w6,bad_callback
    ldr w6,[x1,24]
    add w6,w6,1
    str w6,[x1,24]
    mov w4,0x20000000
    lsl w7,w6,28
fill_callback:
    stp w4,w7,[x2],8
    subs w3,w3,1
    b.ne fill_callback
    cmp w6,3
    cset w0,eq
    ret
bad_callback_stacked:
    ldp x29,x30,[sp],#48
bad_callback:
    mov w0,99
    ret
.global guest_aaudio_error
.type guest_aaudio_error,%function
guest_aaudio_error:
error_local:
    ldr x4,[x1,8]
    cmp x4,x0
    b.ne error_return
    stp x29,x30,[sp,#-32]!
    stp x1,x2,[sp,#16]
    bl AAudioStream_requestFlush
    ldp x1,x2,[sp,#16]
    ldp x29,x30,[sp],#32
    cmn w0,895
    b.ne error_return
    ldr w5,[x1,36]
    add w5,w5,1
    str w5,[x1,36]
    add x4,x1,32
    stlr w2,[x4]
error_return:
    ret
// Keep the JIT's sequential decoder lookahead inside the mapped text segment.
.rept 32
    nop
.endr
    b .
