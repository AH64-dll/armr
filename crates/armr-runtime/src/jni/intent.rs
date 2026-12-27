//! android/content/Intent
pub(super) fn string(name: &str) -> Option<String> {
    let action = name.strip_prefix("ACTION_")?;
    (!action.is_empty()).then(|| format!("android.intent.action.{action}"))
}
