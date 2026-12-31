//! Bounded reference operations for the supported Android View hierarchy.
use super::{invalid, unsupported, ManagedProgram};
use armr_types::Result;
pub(super) fn known(name: &str) -> bool {
    matches!(
        name,
        "android/view/View"
            | "android/view/ViewGroup"
            | "android/widget/FrameLayout"
            | "android/widget/LinearLayout"
            | "android/widget/TextView"
            | "android/widget/EditText"
    )
}
pub(super) fn target(program: &ManagedProgram, index: u16) -> Result<&str> {
    let descriptor = program
        .types
        .get(usize::from(index))
        .ok_or_else(|| invalid("invalid DEX type index"))?;
    descriptor
        .strip_prefix('L')
        .and_then(|d| d.strip_suffix(';'))
        .filter(|d| known(d))
        .ok_or_else(|| unsupported("reference type outside the modeled Android View hierarchy"))
}
