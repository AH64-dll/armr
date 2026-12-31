//! Single source of truth for the optional AAudio ABI and versioned ELF admission.
macro_rules! imports {
    ($($id:ident => $name:literal),+ $(,)?) => {
        #[derive(Copy, Clone)]
        pub(crate) enum Op { $($id),+ }
        pub(crate) const IMPORTS: &[(Op, &std::ffi::CStr)] = &[$((Op::$id, $name)),+];
    }
}
imports! {
    Create => c"AAudio_createStreamBuilder",
    Delete => c"AAudioStreamBuilder_delete",
    SampleRate => c"AAudioStreamBuilder_setSampleRate",
    Channels => c"AAudioStreamBuilder_setChannelCount",
    Samples => c"AAudioStreamBuilder_setSamplesPerFrame",
    Format => c"AAudioStreamBuilder_setFormat",
    Direction => c"AAudioStreamBuilder_setDirection",
    Sharing => c"AAudioStreamBuilder_setSharingMode",
    Performance => c"AAudioStreamBuilder_setPerformanceMode",
    Capacity => c"AAudioStreamBuilder_setBufferCapacityInFrames",
    Device => c"AAudioStreamBuilder_setDeviceId",
    DataCallback => c"AAudioStreamBuilder_setDataCallback",
    ErrorCallback => c"AAudioStreamBuilder_setErrorCallback",
    Open => c"AAudioStreamBuilder_openStream",
    Start => c"AAudioStream_requestStart",
    Pause => c"AAudioStream_requestPause",
    Flush => c"AAudioStream_requestFlush",
    Stop => c"AAudioStream_requestStop",
    Close => c"AAudioStream_close",
    State => c"AAudioStream_getState",
    Wait => c"AAudioStream_waitForStateChange",
    GetRate => c"AAudioStream_getSampleRate",
    GetChannels => c"AAudioStream_getChannelCount",
    GetSamples => c"AAudioStream_getSamplesPerFrame",
    GetFormat => c"AAudioStream_getFormat",
    GetDirection => c"AAudioStream_getDirection",
    GetSharing => c"AAudioStream_getSharingMode",
    GetPerformance => c"AAudioStream_getPerformanceMode",
    GetCapacity => c"AAudioStream_getBufferCapacityInFrames",
    GetSize => c"AAudioStream_getBufferSizeInFrames",
    SetSize => c"AAudioStream_setBufferSizeInFrames",
    Written => c"AAudioStream_getFramesWritten",
    ReadFrames => c"AAudioStream_getFramesRead",
    Write => c"AAudioStream_write",
    Read => c"AAudioStream_read",
    CallbackFrames => c"AAudioStreamBuilder_setFramesPerDataCallback",
    GetCallbackFrames => c"AAudioStream_getFramesPerDataCallback",
    Timestamp => c"AAudioStream_getTimestamp",
    Burst => c"AAudioStream_getFramesPerBurst",
    XRuns => c"AAudioStream_getXRunCount",
}
