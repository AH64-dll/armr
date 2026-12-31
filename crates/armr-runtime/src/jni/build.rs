//! android/os/Build: compatibility-host identity, never a physical Android
//! device, serial, vendor fingerprint, release-key proof or certificate.
pub(super) fn string(name: &str) -> Option<String> {
    Some(crate::properties::build_string(name)?.to_owned())
}
