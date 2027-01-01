//! Opt-in single-owner AArch64 NativeActivity harness. See README for limits.
#![forbid(unsafe_code)]
#[cfg(feature = "native-jit")]
mod driver;
#[cfg(feature = "native-jit")]
pub use driver::*;

#[cfg(feature = "native-jit")]
pub mod owned_cpu;
#[cfg(feature = "native-jit")]
pub mod owned_stage;

#[cfg(feature = "native-jit")]
mod jni;

#[cfg(feature = "desktop-probe")]
mod desktop;

#[cfg(feature = "native-jit")]
pub mod owned_assets;

#[cfg(feature = "native-jit")]
pub mod owned_graph;

#[cfg(feature = "native-jit")]
pub mod owned_namespace;

#[cfg(feature = "worker-jni")]
pub mod workers;

#[cfg(feature = "worker-jni")]
pub mod shared_activity;

#[cfg(feature = "worker-jni")]
pub mod owned_worker_activity;

#[cfg(feature = "native-jit")]
pub mod owned_java_assets;

#[cfg(feature = "native-jit")]
pub mod owned_java_streams;

#[cfg(feature = "owned-mixed-activity")]
mod mixed_provider;
#[cfg(feature = "owned-mixed-activity")]
pub use mixed_provider::{
    run_owned_mixed_activity, OwnedMixedProvider, OwnedMixedProviderHandle, OwnedMixedRun,
};
