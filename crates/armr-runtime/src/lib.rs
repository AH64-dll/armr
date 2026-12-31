//! Rust modules of the live game runtime. The C++ host links this crate as a
//! static library and registers every import listed here with its own import
//! registry (`native-runtime/win/aarch64/rust_modules.cpp`).
//!
//! Thread lifecycle and synchronization still belong to
//! the native host. [`Host`] also carries the shared Rust service handles.
#![deny(unsafe_op_in_unsafe_fn)]
#[allow(unsafe_code)]
pub mod abi;
mod activity_control_abi;
mod android_image;
mod assets;
mod atexit;
mod binder_parcel;
mod call;
mod configuration_abi;
mod cpu;
mod dl;
mod elf;
mod files;
mod format;
mod frame_timing;
mod gfx_buffers;
mod gfx_compressed;
mod gfx_compute;
mod gfx_draw_buffer;
mod gfx_egl;
mod gfx_pipeline;
mod gfx_present;
mod gfx_queries;
mod gfx_raster;
mod gfx_resources;
mod gfx_sampler;
mod gfx_shader_source;
mod gfx_state;
mod gfx_sync;
mod gfx_texture;
mod gfx_uniform;
mod gfx_uniform_query;
mod gfx_unpack;
mod heap;
mod inflate;
mod jni;
mod lifecycle;
mod locales;
mod log;
mod mappings;
mod math;
mod memory;
mod native_aaudio;
mod native_aaudio_worker;
mod numbers;
mod opensl_handles;
mod opensl_iid;
mod opensl_queue;
mod process;
mod profile;
mod properties;
mod random;
mod registry;
mod saved_transfer;
mod scan;
mod session_lease;
mod signals;
mod startup_timing;
mod stdio;
mod sync;
mod table;
#[cfg(all(test, unix))]
mod testing;
mod threads;
mod time;
mod tls;

pub use abi::{Host, Registers};
use call::{Call, Outcome};
pub use table::IMPORTS;

pub struct Import {
    pub name: &'static str,
    pub run: fn(&mut Call) -> Outcome,
}

/// State of one guest process.
pub struct Runtime {
    host: Host,
    process: process::Process,
    bionic_lifecycle: lifecycle::bionic::Lifecycle,
    parcels: binder_parcel::Parcels,
    dl: dl::Loader,
    assets: assets::Assets,
    images: android_image::Images,
    configurations: configuration_abi::Configurations,
    at_exit: atexit::AtExit,
    once: lifecycle::Once,
    log: log::Log,
    mappings: mappings::Mappings,
    random: random::Random,
    locales: locales::Locales,
    stdio: stdio::Stdio,
    input_queues: abi::input_queue_abi::InputQueues,
    activity_control: activity_control_abi::ActivityControl,
}

impl Runtime {
    pub fn new(host: Host) -> Self {
        Self {
            host,
            process: process::Process::default(),
            bionic_lifecycle: lifecycle::bionic::Lifecycle::default(),
            parcels: binder_parcel::Parcels::default(),
            dl: dl::Loader::default(),
            assets: assets::Assets::default(),
            images: android_image::Images::default(),
            configurations: configuration_abi::Configurations::default(),
            at_exit: atexit::AtExit::default(),
            once: lifecycle::Once::default(),
            log: log::Log::default(),
            mappings: mappings::Mappings::default(),
            random: random::Random::default(),
            locales: locales::Locales::default(),
            stdio: stdio::Stdio::default(),
            input_queues: abi::input_queue_abi::InputQueues::default(),
            activity_control: activity_control_abi::ActivityControl::default(),
        }
    }
}

/// One diagnostic line on stderr; a closed stderr is not an error.
fn log(line: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{line}");
}
