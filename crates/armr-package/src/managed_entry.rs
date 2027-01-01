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
// Android application ID and Java class package are separate identities.
// A foreign fully qualified spelling is only a *candidate*: the manifest
// policy below and the exact owning APK DEX declaration must both pass.
pub(super) fn component(pkg: &str, raw: &str, _strict: bool) -> Option<String> {
    let name = diagnostic_component(pkg, raw)?;
    (!["java/", "javax/", "android/", "dalvik/"]
        .iter()
        .any(|p| name.starts_with(p)))
    .then_some(name)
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
        if self.blocked || m.activity_count == 0 || m.activity_count != self.rows.len() {
            return;
        }
        let mut result = None;
        let package_prefix = m.package.replace('.', "/") + "/";
        for r in self.rows {
            // The newly supported foreign Java spelling must not widen the
            // existing component policy: require the strict attribute/child
            // allowlist as well as the same simple, exact launcher selection.
            if !r.simple || (!r.name.starts_with(&package_prefix) && !r.alias_compatible) {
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

/// Structural MAIN/LAUNCHER declarations for read-only diagnosis only.
/// Unlike executable Entries, a publisher may name an external package's
/// Activity or request permissions/processes. Report literal targets without
/// pretending those policies are implemented or authorizing a launch.
#[derive(Default)]
pub(super) struct DiagnosticEntries {
    current: Option<String>,
    filter: Option<(bool, bool)>,
    candidates: BTreeSet<String>,
    saturated: bool,
    policy: Option<DiagnosticPolicy>,
    policies: Vec<String>,
}
struct DiagnosticPolicy {
    target: String,
    exported: &'static str,
    enabled: &'static str,
    launch_mode: String,
    permission: bool,
    process: bool,
    filters: usize,
    launcher_filters: usize,
}
fn diagnostic_component(pkg: &str, raw: &str) -> Option<String> {
    let dotted = if raw.starts_with('.') {
        format!("{pkg}{raw}")
    } else if raw.contains('.') {
        raw.to_owned()
    } else {
        format!("{pkg}.{raw}")
    };
    (dotted.len() <= 512
        && dotted.split('.').all(|part| {
            let mut b = part.bytes();
            b.next()
                .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'_' | b'$'))
                && b.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$'))
        }))
    .then(|| dotted.replace('.', "/"))
}
impl DiagnosticEntries {
    pub(super) fn element(
        &mut self,
        stack: &[Element],
        ns: &str,
        tag: &str,
        attrs: &Attrs,
        pkg: &str,
    ) {
        if ns.is_empty()
            && matches!(tag, "activity" | "activity-alias")
            && path(stack, &["manifest", "application"])
        {
            let field = if tag == "activity-alias" {
                "targetActivity"
            } else {
                "name"
            };
            self.current = match attr(attrs, ANDROID_URI, field) {
                Some(Value::Text(raw)) => diagnostic_component(pkg, raw),
                _ => None,
            };
            self.filter = None;
            let flag = |name| match attr(attrs, ANDROID_URI, name) {
                Some(Value::Bool(true)) => "true",
                Some(Value::Bool(false)) => "false",
                None => "omitted",
                _ => "unresolved",
            };
            self.policy = self.current.as_ref().map(|target| DiagnosticPolicy {
                target: target.clone(),
                exported: flag("exported"),
                enabled: flag("enabled"),
                launch_mode: match attr(attrs, ANDROID_URI, "launchMode") {
                    None => "omitted".into(),
                    Some(Value::Int(n)) => format!("literal_int:{n}"),
                    Some(Value::Text(n))
                        if matches!(
                            n.as_str(),
                            "standard"
                                | "singleTop"
                                | "singleTask"
                                | "singleInstance"
                                | "singleInstancePerTask"
                        ) =>
                    {
                        n.clone()
                    }
                    _ => "unresolved_or_unmodeled".into(),
                },
                permission: attr(attrs, ANDROID_URI, "permission").is_some(),
                process: attr(attrs, ANDROID_URI, "process").is_some(),
                filters: 0,
                launcher_filters: 0,
            });
        } else if ns.is_empty() && tag == "intent-filter" && component_parent(stack, &[]) {
            self.filter = Some((false, false));
            if let Some(policy) = self.policy.as_mut() {
                policy.filters = policy.filters.saturating_add(1);
            }
        } else if ns.is_empty() && component_parent(stack, &["intent-filter"]) {
            if let Some((main, launcher)) = self.filter.as_mut() {
                match (tag, attr(attrs, ANDROID_URI, "name")) {
                    ("action", Some(Value::Text(n))) if n == "android.intent.action.MAIN" => {
                        *main = true
                    }
                    ("category", Some(Value::Text(n)))
                        if n == "android.intent.category.LAUNCHER" =>
                    {
                        *launcher = true
                    }
                    _ => (),
                }
            }
        }
    }
    pub(super) fn end(&mut self, stack: &[Element]) {
        if component_parent(stack, &["intent-filter"]) {
            if self.filter.take() == Some((true, true)) {
                if let Some(policy) = self.policy.as_mut() {
                    policy.launcher_filters = policy.launcher_filters.saturating_add(1);
                }
                if let Some(target) = &self.current {
                    if self.candidates.len() >= 32 && !self.candidates.contains(target) {
                        self.saturated = true;
                    } else {
                        self.candidates.insert(target.clone());
                    }
                }
            }
        } else if component_parent(stack, &[]) {
            self.current = None;
            self.filter = None;
            if let Some(p) = self.policy.take().filter(|p| p.launcher_filters > 0) {
                if self.policies.len() >= 32 {
                    self.saturated = true;
                } else {
                    self.policies.push(format!("target={:?} exported={} enabled={} launch_mode={} intent_filters={} launcher_filters={} permission_declared={} process_declared={} policy=unverified",p.target,p.exported,p.enabled,p.launch_mode,p.filters,p.launcher_filters,p.permission,p.process));
                }
            }
        }
    }
    pub(super) fn finish(self) -> (Option<Vec<String>>, Vec<String>) {
        (
            (!self.saturated).then(|| self.candidates.into_iter().collect()),
            self.policies,
        )
    }
}

#[cfg(test)]
mod diagnostic_tests {
    use super::*;
    fn e(name: &str) -> Element {
        Element {
            ns: String::new(),
            name: name.into(),
            native: None,
        }
    }
    fn attrs(name: &str, value: &str) -> Attrs {
        BTreeMap::from([((ANDROID_URI.into(), name.into()), Value::Text(value.into()))])
    }
    #[test]
    fn literal_external_class_is_a_candidate_not_a_boot_class() {
        assert_eq!(
            diagnostic_component("app.demo", "library.Launcher").as_deref(),
            Some("library/Launcher")
        );
        assert_eq!(
            component("app.demo", "library.Launcher", true).as_deref(),
            Some("library/Launcher")
        );
        assert!(component("app.demo", "android.app.Activity", true).is_none());
        assert!(diagnostic_component("app.demo", "../Launcher").is_none());
    }
    #[test]
    fn main_and_launcher_must_match_the_same_literal_filter() {
        let pkg = "dev.demo";
        let mut diagnostic = DiagnosticEntries::default();
        let mut stack = vec![e("manifest"), e("application")];
        diagnostic.element(
            &stack,
            "",
            "activity",
            &attrs("name", "other.Launcher"),
            pkg,
        );
        stack.push(e("activity"));
        diagnostic.element(&stack, "", "intent-filter", &Attrs::default(), pkg);
        stack.push(e("intent-filter"));
        diagnostic.element(
            &stack,
            "",
            "action",
            &attrs("name", "android.intent.action.MAIN"),
            pkg,
        );
        diagnostic.end(&stack);
        stack.pop();
        diagnostic.element(&stack, "", "intent-filter", &Attrs::default(), pkg);
        stack.push(e("intent-filter"));
        diagnostic.element(
            &stack,
            "",
            "category",
            &attrs("name", "android.intent.category.LAUNCHER"),
            pkg,
        );
        diagnostic.end(&stack);
        assert!(diagnostic.candidates.is_empty());
        stack.pop();
        diagnostic.element(&stack, "", "intent-filter", &Attrs::default(), pkg);
        stack.push(e("intent-filter"));
        diagnostic.element(
            &stack,
            "",
            "action",
            &attrs("name", "android.intent.action.MAIN"),
            pkg,
        );
        diagnostic.element(
            &stack,
            "",
            "category",
            &attrs("name", "android.intent.category.LAUNCHER"),
            pkg,
        );
        diagnostic.end(&stack);
        stack.pop();
        diagnostic.end(&stack);
        let (roots, policies) = diagnostic.finish();
        assert_eq!(roots, Some(vec!["other/Launcher".into()]));
        assert_eq!(policies.len(), 1);
        assert!(policies[0].contains("intent_filters=3 launcher_filters=1"));
    }
}
