//! Unambiguous ordinary launcher selection; never makes an internal screen
//! independently runnable and never claims to implement startActivity.
use super::*;
#[derive(Default)]
pub(super) struct Entries {
    app_theme: Option<u32>,
    blocked: bool,
    rows: Vec<Row>,
}
struct Row {
    name: String,
    exported: Option<bool>,
    theme: Option<u32>,
    count: u8,
    main: bool,
    launcher: bool,
    simple: bool,
    alias_target: Option<String>,
    alias_compatible: bool,
}
fn path(stack: &[Element], names: &[&str]) -> bool {
    stack.len() == names.len()
        && stack
            .iter()
            .zip(names)
            .all(|(e, n)| e.ns.is_empty() && e.name == *n)
}
fn component(pkg: &str, raw: &str, strict: bool) -> Option<String> {
    let dotted = if raw.starts_with('.') {
        format!("{pkg}{raw}")
    } else if raw.contains('.') {
        raw.to_owned()
    } else {
        format!("{pkg}.{raw}")
    };
    if !dotted.starts_with(&format!("{pkg}."))
        || (strict
            && (dotted.len() > 512
                || !dotted.split('.').all(|part| {
                    let mut b = part.bytes();
                    b.next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'_' | b'$'))
                        && b.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$'))
                })))
    {
        return None;
    }
    Some(dotted.replace('.', "/"))
}
fn component_parent(stack: &[Element], extra: &[&str]) -> bool {
    stack.len() == 3 + extra.len()
        && path(&stack[..2], &["manifest", "application"])
        && stack[2].ns.is_empty()
        && matches!(stack[2].name.as_str(), "activity" | "activity-alias")
        && path(&stack[3..], extra)
}
impl Entries {
    pub(super) fn element(
        &mut self,
        stack: &[Element],
        ns: &str,
        tag: &str,
        attrs: &Attrs,
        pkg: &str,
    ) {
        if self.blocked {
            return;
        }
        let a = |name| attr(attrs, ANDROID_URI, name);
        let theme = |base| match a("theme") {
            None => base,
            Some(Value::Resource(MetadataReference::Static(id))) => Some(*id),
            _ => None,
        };
        if ns.is_empty() && tag == "application" && path(stack, &["manifest"]) {
            self.app_theme = theme(None);
            self.blocked = a("permission").is_some();
        } else if ns.is_empty()
            && matches!(tag, "activity" | "activity-alias")
            && path(stack, &["manifest", "application"])
        {
            if self.rows.len() >= 32 {
                self.blocked = true;
                return;
            }
            let Some(Value::Text(raw)) = a("name") else {
                self.blocked = true;
                return;
            };
            let Some(n) = component(pkg, raw, tag == "activity-alias") else {
                self.blocked = true;
                return;
            };
            if self.rows.iter().any(|r| r.name == n) {
                self.blocked = true;
                return;
            }
            let alias_target = if tag == "activity-alias" {
                let Some(Value::Text(raw)) = a("targetActivity") else {
                    self.blocked = true;
                    return;
                };
                let Some(target) = component(pkg, raw, true) else {
                    self.blocked = true;
                    return;
                };
                // Android requires an already-declared Activity, not another alias.
                if !self
                    .rows
                    .iter()
                    .any(|r| r.name == target && r.alias_target.is_none())
                {
                    self.blocked = true;
                    return;
                }
                Some(target)
            } else {
                None
            };
            // Only the simple launcher form is supported. Never erase a component's
            // permission, process, or other unmodeled policy to manufacture a launch.
            let alias_compatible = component(pkg, raw, true).is_some()
                && attrs.keys().all(|(ns, k)| {
                    ns == ANDROID_URI
                        && (matches!(
                            k.as_str(),
                            "name" | "exported" | "enabled" | "label" | "icon"
                        ) || if alias_target.is_some() {
                            k == "targetActivity"
                        } else {
                            k == "theme"
                        })
                });
            let exported = match a("exported") {
                Some(Value::Bool(b)) => Some(*b),
                _ => None,
            };
            let simple = a("permission").is_none()
                && a("process").is_none()
                && a("launchMode").is_none()
                && a("parentActivityName").is_none()
                && a("enabled").is_none_or(|v| matches!(v, Value::Bool(true)));
            self.rows.push(Row {
                name: n,
                alias_target,
                alias_compatible,
                exported,
                theme: theme(self.app_theme),
                count: 0,
                main: false,
                launcher: false,
                simple,
            });
        } else if ns.is_empty() && tag == "intent-filter" && component_parent(stack, &[]) {
            if let Some(r) = self.rows.last_mut() {
                r.count = r.count.saturating_add(1);
                r.simple &= attrs.is_empty() && r.count == 1;
            }
        } else if component_parent(stack, &["intent-filter"]) {
            if let Some(r) = self.rows.last_mut() {
                match (ns, tag, a("name")) {
                    ("", "action", Some(Value::Text(n)))
                        if n == "android.intent.action.MAIN" && !r.main && attrs.len() == 1 =>
                    {
                        r.main = true
                    }
                    ("", "category", Some(Value::Text(n)))
                        if n == "android.intent.category.LAUNCHER"
                            && !r.launcher
                            && attrs.len() == 1 =>
                    {
                        r.launcher = true
                    }
                    _ => r.simple = false,
                }
            }
        } else if stack.len() >= 3
            && path(&stack[..2], &["manifest", "application"])
            && matches!(stack[2].name.as_str(), "activity" | "activity-alias")
        {
            if let Some(r) = self.rows.last_mut() {
                r.alias_compatible = false;
            }
        }
    }
    pub(super) fn finish(self, m: &mut ManifestInfo) {
        if m.has_activity_alias {
            if self.blocked
                || self.rows.len() != m.activity_count + 1
                || self.rows.iter().any(|r| !r.simple || !r.alias_compatible)
            {
                return;
            }
            let Some(alias) = self.rows.iter().find(|r| r.alias_target.is_some()) else {
                return;
            };
            if (alias.exported, alias.count, alias.main, alias.launcher)
                != (Some(true), 1, true, true)
            {
                return;
            }
            let Some(target) = self
                .rows
                .iter()
                .find(|r| Some(&r.name) == alias.alias_target.as_ref())
            else {
                return;
            };
            if self
                .rows
                .iter()
                .filter(|r| r.alias_target.is_none())
                .any(|r| {
                    r.count != 0
                        || r.main
                        || r.launcher
                        || r.exported.is_none()
                        || (r.name != target.name && r.exported != Some(false))
                })
            {
                return;
            }
            m.managed_candidate = Some(target.name.clone());
            m.explicit_theme = target.theme;
            m.resolved_managed_launcher = true;
            return;
        }
        if self.blocked || m.activity_count <= 1 || m.activity_count != self.rows.len() {
            return;
        }
        let mut result = None;
        for r in self.rows {
            if !r.simple {
                return;
            }
            match (r.exported, r.count, r.main, r.launcher) {
                (Some(false), 0, false, false) => (),
                (Some(true), 1, true, true) if result.is_none() => result = Some((r.name, r.theme)),
                _ => return,
            }
        }
        if let Some((name, theme)) = result {
            m.managed_candidate = Some(name);
            m.explicit_theme = theme;
            m.resolved_managed_launcher = true;
        }
    }
}
