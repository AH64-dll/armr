//! android/content/Intent
pub(super) fn string(name: &str) -> Option<String> {
    let action = name.strip_prefix("ACTION_")?;
    (!action.is_empty()).then(|| format!("android.intent.action.{action}"))
}

// An Intent with no extras returns the caller's default.
pub(super) fn default_extra(name: &str, sig: &str, value: u64) -> Option<u64> {
    Some(match (name, sig) {
        ("getIntExtra", "(Ljava/lang/String;I)I") => value as u32 as u64,
        ("getLongExtra", "(Ljava/lang/String;J)J") => value,
        ("getBooleanExtra", "(Ljava/lang/String;Z)Z") => (value as u8 != 0) as u64,
        _ => return None,
    })
}
