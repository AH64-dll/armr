//! Rust modules of the live game runtime. The C++ host links this crate as a
//! static library and registers every import listed here with its own import
//! registry (`native-runtime/win/aarch64/rust_modules.cpp`).
//!
//! Thread lifecycle and synchronization still belong to
//! the native host. [`Host`] also carries the shared Rust service handles.
#![deny(unsafe_op_in_unsafe_fn)]
#[allow(unsafe_code)]
pub mod abi;
mod assets;
mod atexit;
mod call;
mod cpu;
mod dl;
mod elf;
mod files;
mod format;
mod frame_timing;
mod gfx_present;
mod gfx_uniform;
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
mod numbers;
mod process;
mod profile;
mod properties;
mod random;
mod registry;
mod scan;
mod signals;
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
    dl: dl::Loader,
    assets: assets::Assets,
    at_exit: atexit::AtExit,
    once: lifecycle::Once,
    log: log::Log,
    mappings: mappings::Mappings,
    random: random::Random,
    locales: locales::Locales,
    stdio: stdio::Stdio,
}

impl Runtime {
    pub fn new(host: Host) -> Self {
        Self {
            host,
            process: process::Process::default(),
            dl: dl::Loader::default(),
            assets: assets::Assets::default(),
            at_exit: atexit::AtExit::default(),
            once: lifecycle::Once::default(),
            log: log::Log::default(),
            mappings: mappings::Mappings::default(),
            random: random::Random::default(),
            locales: locales::Locales::default(),
            stdio: stdio::Stdio::default(),
        }
    }
}

/// One diagnostic line on stderr; a closed stderr is not an error.
fn log(line: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{line}");
}
