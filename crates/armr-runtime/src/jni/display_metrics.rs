//! android/util/DisplayMetrics for the default logical surface.
pub(super) fn field(name: &str, signature: &str) -> Option<u32> {
    Some(match (signature, name) {
        ("I", "widthPixels" | "noncompatWidthPixels") => 1280,
        ("I", "heightPixels" | "noncompatHeightPixels") => 720,
        ("I", "densityDpi" | "noncompatDensityDpi") => 160,
        ("F", "density" | "scaledDensity" | "noncompatDensity" | "noncompatScaledDensity") => {
            1_f32.to_bits()
        }
        ("F", "xdpi" | "ydpi" | "noncompatXdpi" | "noncompatYdpi") => 160_f32.to_bits(),
        _ => return None,
    })
}
