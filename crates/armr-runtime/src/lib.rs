//! Rust modules of the live game runtime. The C++ host links this crate as a
//! static library and registers every import listed here with its own import
//! registry (`native-runtime/win/aarch64/rust_modules.cpp`).
//!
//! Each module replaces one C++ file. Guest memory, the guest heap and thread
//! state still belong to C++ and are reached through [`Host`].
#![deny(unsafe_op_in_unsafe_fn)]
#[allow(unsafe_code)]
pub mod abi;
mod assets;
mod atexit;
mod call;
mod files;
mod format;
mod inflate;
mod locales;
mod log;
mod mappings;
mod math;
mod memory;
mod numbers;
mod properties;
mod random;
mod scan;
mod stdio;
mod table;
#[cfg(all(test, unix))]
mod testing;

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
    assets: assets::Assets,
    at_exit: atexit::AtExit,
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
            assets: assets::Assets::default(),
            at_exit: atexit::AtExit::default(),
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
