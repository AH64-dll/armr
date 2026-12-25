//! Portable JNI contracts. No host pointers, Android framework, or guest
//! execution are implied by these functions. Callers supply the guest memory.
#![forbid(unsafe_code)]
pub mod abi;
pub mod text;

pub mod vm;
