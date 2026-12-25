//! Read-only inspection of locally supplied packages and profiles.
//! Import is intentionally separate from inspection: no APK code is loaded here.
#![forbid(unsafe_code)]
mod archive;
mod profile;
pub use archive::{inspect, Abi, ArchiveInfo, ArchiveKind, InspectionLimits};
pub use profile::{load_profile, relative_path_safe, resolve_inside, GameDriver, GameProfile};
