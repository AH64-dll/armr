//! Read-only inspection of locally supplied packages and profiles.
//! Import is intentionally separate from inspection: no APK code is loaded here.
#![forbid(unsafe_code)]
mod archive;
mod compat;
pub use compat::{inspect_compat, CompatInspection};
mod profile;
mod profile_edit;
pub use archive::{inspect, Abi, ArchiveInfo, ArchiveKind, InspectionLimits};
pub use profile::{load_profile, relative_path_safe, resolve_inside, GameDriver, GameProfile};
pub use profile_edit::copy_edit_profile;

#[cfg(feature = "import-apk")]
mod stage;
#[cfg(feature = "import-apk")]
pub use stage::{manifest_from_apk, stage_apk, StageReceipt};

mod manifest;
pub use manifest::{parse_binary_manifest, ManifestInfo, NativeActivityInfo};
