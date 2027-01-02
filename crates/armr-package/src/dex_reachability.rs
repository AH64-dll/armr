//! Bounded executable selection for the managed Activity route.
//! All declarations still come from the same checked APK metadata. A work
//! item is an exact owner/name/descriptor, never an inferred host alias.
use super::*;

pub(super) type MethodKey<'a> = (&'a str, &'a str, &'a str);

pub(super) fn key<'a>(owner: &'a str, m: &'a DexMethod) -> MethodKey<'a> {
    (owner, &m.name, &m.descriptor)
}

/// Root methods the host can directly enter, or whose runtime dispatch can
/// interact with framework entry points, are not treated as dead helpers.
/// Conservatively keep every non-private instance method, all constructors
/// and class initializers, and any declaration sharing modeled entry names.
/// Only ordinary private/static helpers may be selected transitively.
fn root_seed(m: &DexMethod) -> bool {
    m.name.starts_with('<')
        || (!m.is_static() && m.access & PRIVATE == 0)
        || matches!(
            m.name.as_str(),
            "onCreate"
                | "onDestroy"
                | "onNewIntent"
                | "onStart"
                | "onResume"
                | "onPause"
                | "onStop"
                | "onClick"
                | "findViewById"
                | "getApplicationContext"
                | "getPackageManager"
                | "getPackageName"
                | "getApplicationInfo"
                | "getLayoutInflater"
                | "setContentView"
                | "getResources"
                | "getString"
                | "getIntent"
                | "setIntent"
                | "isFinishing"
                | "isDestroyed"
                | "finish"
        )
}

/// The direct managed path has no general virtual dispatch for app
/// overrides of these modeled framework methods. Do not silently map an
/// exact owned override (or malformed static/private collision) to the
/// framework implementation even when the invocation names Activity.
pub(super) fn modeled_virtual_collision(m: &DexMethod) -> bool {
    matches!(
        (m.name.as_str(), m.descriptor.as_str()),
        ("findViewById", "(I)Landroid/view/View;")
            | ("getApplicationContext", "()Landroid/content/Context;")
            | ("getPackageManager", "()Landroid/content/pm/PackageManager;")
            | ("getPackageName", "()Ljava/lang/String;")
            | (
                "getApplicationInfo",
                "()Landroid/content/pm/ApplicationInfo;"
            )
            | ("getLayoutInflater", "()Landroid/view/LayoutInflater;")
            | ("setContentView", "(I)V" | "(Landroid/view/View;)V")
            | ("getResources", "()Landroid/content/res/Resources;")
            | ("getString", "(I)Ljava/lang/String;")
            | ("getIntent", "()Landroid/content/Intent;")
            | ("setIntent", "(Landroid/content/Intent;)V")
            | ("isFinishing" | "isDestroyed", "()Z")
            | ("finish", "()V")
    )
}

pub(super) struct Selection<'a> {
    /// Explicit mixed routes and legacy comparison retain eager admission.
    lazy: bool,
    root: &'a str,
    pub active: BTreeSet<&'a str>,
    pub methods: BTreeSet<MethodKey<'a>>,
    pending: VecDeque<(&'a str, &'a DexMethod)>,
    counts: BTreeMap<&'a str, usize>,
}
impl<'a> Selection<'a> {
    pub fn new(root: &'a str, lazy: bool) -> Self {
        Self {
            lazy,
            root,
            active: BTreeSet::new(),
            methods: BTreeSet::new(),
            pending: VecDeque::new(),
            counts: BTreeMap::new(),
        }
    }
    fn enqueue(&mut self, owner: &'a str, m: &'a DexMethod) -> Result<()> {
        if !self.methods.insert(key(owner, m)) {
            return Ok(());
        }
        if self.methods.len() > 64 {
            return Err(unsupported("more than 64 executable method declarations"));
        }
        if self.lazy {
            let count = self.counts.entry(owner).or_default();
            *count += 1;
            if *count > 16 {
                return Err(unsupported(
                    "more than 16 selected executable methods in one app class",
                ));
            }
        }
        self.pending.push_back((owner, m));
        Ok(())
    }
    pub fn activate(&mut self, c: &'a DexClass) -> Result<()> {
        let owner = c.name.as_str();
        if !self.active.insert(owner) {
            return Ok(());
        }
        if self.active.len() > 8 {
            return Err(unsupported("more than eight executable app classes"));
        }
        for m in &c.methods {
            if !self.lazy || (owner == self.root && root_seed(m)) || m.name == "<clinit>" {
                self.enqueue(owner, m)?;
            }
        }
        Ok(())
    }

    /// Reach a specific declaration even if the call's opcode/access/argument
    /// is invalid: downstream admission must reject it, not fall through to
    /// an unrelated host method. No exact owned declaration means an existing
    /// modeled platform call may still be resolved by the interpreter.
    pub fn call(&mut self, c: &'a DexClass, target: &ManagedRef) -> Result<()> {
        self.activate(c)?;
        if self.lazy {
            if let Some(m) = c
                .methods
                .iter()
                .find(|m| m.name == target.name && m.descriptor == target.signature)
            {
                self.enqueue(&c.name, m)?;
            }
        }
        Ok(())
    }
    pub fn exact(&mut self, c: &'a DexClass, m: &'a DexMethod) -> Result<()> {
        self.activate(c)?;
        self.enqueue(c.name.as_str(), m)
    }
    pub fn pop(&mut self) -> Option<(&'a str, &'a DexMethod)> {
        self.pending.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method(name: &str, access: u32) -> DexMethod {
        DexMethod {
            name: name.to_owned(),
            descriptor: "()V".to_owned(),
            code_offset: 1,
            access,
        }
    }
    fn class(name: &str, methods: Vec<DexMethod>) -> DexClass {
        DexClass {
            name: name.to_owned(),
            superclass: Some("java/lang/Object".to_owned()),
            interfaces: vec![],
            access: 1,
            fields: vec![],
            methods,
            static_values_offset: 0,
        }
    }
    #[test]
    fn exact_reachability_seeds_external_methods_and_initializers() {
        let root = class(
            "x/Activity",
            vec![
                method("<init>", 1),
                method("onCreate", PRIVATE),
                method("onResume", 4),
                method("external", 1),
                method("finish", STATIC | PRIVATE),
                method("dead", STATIC | PRIVATE),
            ],
        );
        let utility = class(
            "x/Utility",
            vec![
                method("<init>", PRIVATE),
                method("<clinit>", STATIC),
                method("used", STATIC),
                method("dead", STATIC),
            ],
        );
        let mut s = Selection::new(&root.name, true);
        s.activate(&root).unwrap();
        assert_eq!(s.methods.len(), 5);
        assert!(!s.methods.contains(&("x/Activity", "dead", "()V")));
        let call = ManagedRef {
            class: utility.name.clone(),
            name: "used".into(),
            signature: "()V".into(),
        };
        s.call(&utility, &call).unwrap();
        s.call(&utility, &call).unwrap();
        assert_eq!(s.methods.len(), 7);
        assert!(s.methods.contains(&("x/Utility", "<clinit>", "()V")));
        assert!(!s.methods.contains(&("x/Utility", "<init>", "()V")));
        assert!(!s.methods.contains(&("x/Utility", "dead", "()V")));
    }
    #[test]
    fn aggregate_selection_and_active_class_budgets_stay_exact() {
        let classes: Vec<_> = (0..9)
            .map(|n| {
                class(
                    &format!("x/Util{n}"),
                    (0..9).map(|i| method(&format!("m{i}"), STATIC)).collect(),
                )
            })
            .collect();
        let mut s = Selection::new("x/Activity", true);
        for c in classes.iter().take(8) {
            for i in 0..8 {
                s.call(
                    c,
                    &ManagedRef {
                        class: c.name.clone(),
                        name: format!("m{i}"),
                        signature: "()V".into(),
                    },
                )
                .unwrap();
            }
        }
        assert_eq!(s.active.len(), 8);
        assert_eq!(s.methods.len(), 64);
        assert!(s
            .call(
                &classes[0],
                &ManagedRef {
                    class: classes[0].name.clone(),
                    name: "m8".into(),
                    signature: "()V".into(),
                }
            )
            .is_err());
        let mut classes_only = Selection::new("x/Activity", true);
        for c in classes.iter().take(8) {
            classes_only.activate(c).unwrap();
        }
        assert!(classes_only.activate(&classes[8]).is_err());
    }

    #[test]
    fn metadata_count_is_not_executable_budget_and_reachable_budget_is_enforced() {
        let root = class(
            "x/Activity",
            (0..100)
                .map(|i| method(&format!("m{i}"), STATIC | PRIVATE))
                .collect(),
        );
        let mut lazy = Selection::new(&root.name, true);
        lazy.activate(&root).unwrap();
        assert!(lazy.methods.is_empty());
        for i in 0..16 {
            lazy.call(
                &root,
                &ManagedRef {
                    class: root.name.clone(),
                    name: format!("m{i}"),
                    signature: "()V".into(),
                },
            )
            .unwrap();
        }
        assert!(lazy
            .call(
                &root,
                &ManagedRef {
                    class: root.name.clone(),
                    name: "m16".into(),
                    signature: "()V".into(),
                }
            )
            .is_err());
        let mut eager = Selection::new(&root.name, false);
        assert!(eager.activate(&root).is_err());
    }
}
