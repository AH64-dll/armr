//! In-memory, exact-name module catalog. It has no filesystem API: importers
//! supply already-authorized bytes; a DT_NEEDED string cannot select a host path.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const MAX_MODULES: usize = 64;
const STRIDE: u64 = 1 << 32;
#[derive(Debug)]
pub enum ModuleError {
    BadName,
    Missing(String),
    Cycle(String),
    Limit,
    Elf(Error),
}
impl From<Error> for ModuleError {
    fn from(e: Error) -> Self {
        Self::Elf(e)
    }
}
fn filename(name: &[u8]) -> std::result::Result<&str, ModuleError> {
    let s = std::str::from_utf8(name).map_err(|_| ModuleError::BadName)?;
    if s.is_empty()
        || s.len() > 255
        || s == "."
        || s == ".."
        || s.bytes().any(|b| matches!(b, 0 | b'/' | b'\\' | b':'))
    {
        return Err(ModuleError::BadName);
    }
    Ok(s)
}
/// Root gets first_base. Dependencies get successive 4GiB slots on discovery;
/// initialization and symbol lookup are dependency-first, as on baseline.
pub struct PreparedModules<'a> {
    order: Vec<(&'a str, LoadPlan<'a>)>,
    // Legacy prepare has no scoped policy. Independent roots opt in.
    scopes: Option<Vec<Vec<usize>>>,
    host_dependencies: BTreeSet<String>,
}
fn unversioned(
    mut host: impl FnMut(&[u8]) -> Option<u64>,
) -> impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64> {
    move |name, version| if version.is_none() { host(name) } else { None }
}
// Actual directed dependencies are dependency-first. Build the closure
// once on the multi-root route, never consult arbitrary already-mapped roots.
fn transitive_scopes(dependencies: &[Vec<usize>]) -> Option<Vec<Vec<usize>>> {
    let mut scopes: Vec<Vec<usize>> = Vec::with_capacity(dependencies.len());
    for (index, direct) in dependencies.iter().enumerate() {
        let mut seen = BTreeSet::new();
        for &dep in direct {
            if dep >= index {
                return None;
            }
            seen.insert(dep);
            seen.extend(scopes[dep].iter().copied());
        }
        scopes.push(seen.into_iter().collect());
    }
    Some(scopes)
}
impl<'a> PreparedModules<'a> {
    pub fn prepare(
        root: &str,
        catalog: &BTreeMap<&'a str, &'a [u8]>,
        first_base: u64,
        host_deps: &BTreeSet<&str>,
    ) -> std::result::Result<Self, ModuleError> {
        let mut this = Self {
            order: Vec::new(),
            scopes: None,
            host_dependencies: BTreeSet::new(),
        };
        let mut visiting = BTreeSet::new();
        let mut next = first_base;
        this.visit(root, catalog, host_deps, &mut visiting, &mut next)?;
        Ok(this)
    }
    /// Deterministically map independent roots with shared dependencies once.
    /// New static namespace requires scoped DT_NEEDED resolution, unlike
    /// the pre-existing single-root compatibility path.
    pub fn prepare_roots(
        roots: &[&str],
        catalog: &BTreeMap<&'a str, &'a [u8]>,
        first_base: u64,
        host_deps: &BTreeSet<&str>,
    ) -> std::result::Result<Self, ModuleError> {
        if !(2..=MAX_MODULES).contains(&roots.len()) {
            return Err(ModuleError::Limit);
        }
        let mut roots = roots.to_vec();
        roots.sort_unstable();
        if roots.windows(2).any(|w| w[0] == w[1]) {
            return Err(ModuleError::BadName);
        }
        let mut this = Self {
            order: Vec::new(),
            scopes: None,
            host_dependencies: BTreeSet::new(),
        };
        let mut visiting = BTreeSet::new();
        let mut next = first_base;
        for root in &roots {
            this.visit(root, catalog, host_deps, &mut visiting, &mut next)?;
        }
        let mut direct = Vec::with_capacity(this.order.len());
        for (index, (_, plan)) in this.order.iter().enumerate() {
            let mut deps = Vec::new();
            for &raw in plan.dynamic()?.needed() {
                let name = filename(raw)?;
                if host_deps.contains(name) {
                    continue;
                }
                let dep = this.order[..index]
                    .iter()
                    .position(|(key, _)| *key == name)
                    .ok_or_else(|| ModuleError::Missing(name.to_owned()))?;
                if !deps.contains(&dep) {
                    deps.push(dep);
                }
            }
            direct.push(deps);
        }
        let scopes = transitive_scopes(&direct).ok_or(ModuleError::BadName)?;
        let indices = roots
            .iter()
            .map(|root| {
                this.order
                    .iter()
                    .position(|(name, _)| name == root)
                    .ok_or_else(|| ModuleError::Missing((*root).to_owned()))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for &index in &indices {
            if indices
                .iter()
                .any(|other| scopes[index].binary_search(other).is_ok())
            {
                return Err(ModuleError::Cycle(this.order[index].0.to_owned()));
            }
        }
        this.scopes = Some(scopes);
        Ok(this)
    }

    fn visit(
        &mut self,
        name: &str,
        catalog: &BTreeMap<&'a str, &'a [u8]>,
        host_deps: &BTreeSet<&str>,
        visiting: &mut BTreeSet<&'a str>,
        next: &mut u64,
    ) -> std::result::Result<(), ModuleError> {
        filename(name.as_bytes())?;
        let (&key, &bytes) = catalog
            .get_key_value(name)
            .ok_or_else(|| ModuleError::Missing(name.to_string()))?;
        if self.order.iter().any(|(s, _)| *s == key) {
            return Ok(());
        }
        if !visiting.insert(key) {
            return Err(ModuleError::Cycle(name.to_string()));
        }
        if visiting.len() + self.order.len() > MAX_MODULES {
            return Err(ModuleError::Limit);
        }
        let base = *next;
        *next = add(base, STRIDE)?;
        let plan = LoadPlan::parse(bytes, base)?;
        for &raw in plan.dynamic()?.needed() {
            let needed = filename(raw)?;
            if host_deps.contains(needed) {
                self.host_dependencies.insert(needed.to_string());
                continue;
            }
            self.visit(needed, catalog, host_deps, visiting, next)?;
        }
        visiting.remove(key);
        self.order.push((key, plan));
        Ok(())
    }
    pub fn host_dependencies(&self) -> &BTreeSet<String> {
        &self.host_dependencies
    }
    pub fn link(
        &self,
        host: impl FnMut(&[u8]) -> Option<u64>,
    ) -> std::result::Result<ModuleSet<'_>, ModuleError> {
        self.link_with_prior(|_, _| None, unversioned(host))
    }
    pub fn link_bound(
        &self,
        host: &host::HostBindings,
    ) -> std::result::Result<ModuleSet<'_>, ModuleError> {
        self.link_with_prior(|_, _| None, |n, v| host.resolve(n, v))
    }
    /// Build one immutable initial-exec TLS layout for the startup graph.
    /// Every owner thread must map its own copy before entering the guest.
    pub fn link_static_tls(
        &self,
        host: impl FnMut(&[u8]) -> Option<u64>,
    ) -> std::result::Result<(ModuleSet<'_>, static_tls::StaticTls), ModuleError> {
        self.link_static_tls_versioned(unversioned(host))
    }
    pub fn link_static_tls_bound(
        &self,
        host: &host::HostBindings,
    ) -> std::result::Result<(ModuleSet<'_>, static_tls::StaticTls), ModuleError> {
        self.link_static_tls_versioned(|n, v| host.resolve(n, v))
    }
    pub(crate) fn link_static_tls_versioned(
        &self,
        mut host: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
    ) -> std::result::Result<(ModuleSet<'_>, static_tls::StaticTls), ModuleError> {
        let mut tls = static_tls::StaticTls::from_plans(&self.order)?;
        let mut ready: Vec<LoadedModule<'_>> = Vec::new();
        for (index, (name, p)) in self.order.iter().enumerate() {
            let scope = self.scopes.as_ref().map(|scopes| scopes[index].as_slice());
            let metadata = p.dynamic()?;
            let image = metadata.relocate_initial_exec(
                |sym, version| self.resolve_ready(&ready, scope, sym, version, &mut host),
                tls.target(name, 0),
                |sym, version| match version {
                    Some(r) => {
                        let (i, m) = ready
                            .iter()
                            .enumerate()
                            .find(|(_, m)| m.name.as_bytes() == r.library)?;
                        if scope.is_some_and(|s| s.binary_search(&i).is_err()) {
                            return None;
                        }
                        tls.target(m.name, m.metadata.tls_export(sym, Some(r.version))?)
                    }
                    None => ready
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| scope.is_none_or(|s| s.binary_search(i).is_ok()))
                        .find_map(|(_, m)| tls.target(m.name, m.metadata.tls_export(sym, None)?)),
                },
            )?;
            tls.refresh(name, p, &image)?;
            ready.push(LoadedModule {
                name,
                metadata,
                image,
            });
        }
        Ok((ModuleSet { ready }, tls))
    }
    /// Open later TLS-free objects that may use initial-exec references into
    /// a committed startup template. No module may enlarge that template.
    fn resolve_ready(
        &self,
        ready: &[LoadedModule<'_>],
        scope: Option<&[usize]>,
        sym: &[u8],
        version: Option<VersionRequirement<'_>>,
        host: &mut impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
    ) -> Option<u64> {
        match version {
            Some(r)
                if self
                    .order
                    .iter()
                    .any(|(name, _)| name.as_bytes() == r.library) =>
            {
                let (i, module) = ready
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.name.as_bytes() == r.library)?;
                if scope.is_some_and(|s| s.binary_search(&i).is_err()) {
                    return None;
                }
                module.metadata.versioned_export(sym, r.version)
            }
            Some(r) => host(sym, Some(r)),
            None => ready
                .iter()
                .enumerate()
                .filter(|(i, _)| scope.is_none_or(|s| s.binary_search(i).is_ok()))
                .find_map(|(_, m)| m.metadata.export(sym))
                .or_else(|| host(sym, None)),
        }
    }
    #[cfg(feature = "mapped-memory")]
    pub(crate) fn link_with_prior_tls(
        &self,
        mut prior: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
        mut tls: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<static_tls::TlsTarget>,
        mut host: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
    ) -> std::result::Result<ModuleSet<'_>, ModuleError> {
        if self.scopes.is_some() {
            return Err(Error::Unsupported(1030).into());
        }
        let mut ready: Vec<LoadedModule<'_>> = Vec::new();
        for (name, p) in &self.order {
            if p.tls().is_some() {
                return Err(Error::Unsupported(1030).into());
            }
            let metadata = p.dynamic()?;
            let image = metadata.relocate_initial_exec(
                |sym, version| {
                    prior(sym, version)
                        .or_else(|| self.resolve_ready(&ready, None, sym, version, &mut host))
                },
                None,
                &mut tls,
            )?;
            ready.push(LoadedModule {
                name,
                metadata,
                image,
            });
        }
        Ok(ModuleSet { ready })
    }
    pub(crate) fn link_with_prior(
        &self,
        mut prior: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
        mut host: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
    ) -> std::result::Result<ModuleSet<'_>, ModuleError> {
        let mut ready: Vec<LoadedModule<'_>> = Vec::new();
        for (index, (name, p)) in self.order.iter().enumerate() {
            let scope = self.scopes.as_ref().map(|scopes| scopes[index].as_slice());
            let metadata = p.dynamic()?;
            let image = metadata.relocate_versioned(|sym, version| {
                scope
                    .is_none()
                    .then(|| prior(sym, version))
                    .flatten()
                    .or_else(|| self.resolve_ready(&ready, scope, sym, version, &mut host))
            })?;
            ready.push(LoadedModule {
                name,
                metadata,
                image,
            });
        }
        Ok(ModuleSet { ready })
    }
}
pub struct LoadedModule<'a> {
    pub name: &'a str,
    pub metadata: Dynamic<'a>,
    pub image: LinkedImage<'a>,
}
pub struct ModuleSet<'a> {
    ready: Vec<LoadedModule<'a>>,
}
impl<'a> ModuleSet<'a> {
    pub fn modules(&self) -> &[LoadedModule<'a>] {
        &self.ready
    }
    pub fn root(&self) -> &LoadedModule<'a> {
        self.ready.last().expect("construction requires a root")
    }
    pub fn initializers(&self) -> impl Iterator<Item = u64> + '_ {
        self.ready
            .iter()
            .flat_map(|m| m.image.initializers().iter().copied())
    }
    pub fn finalizers(&self) -> impl Iterator<Item = u64> + '_ {
        self.ready
            .iter()
            .rev()
            .flat_map(|m| m.image.finalizers().iter().copied())
    }
}

#[cfg(feature = "mapped-memory")]
impl ModuleSet<'_> {
    /// A single bounded map for the root and all admitted dependencies.
    pub fn address_space(
        &self,
        byte_limit: usize,
        region_limit: usize,
    ) -> std::result::Result<armr_memory::AddressSpace, armr_memory::Fault> {
        let mut mem = armr_memory::AddressSpace::new(byte_limit, region_limit);
        for m in &self.ready {
            m.image.map_into(&mut mem)?;
        }
        Ok(mem)
    }
}

#[cfg(feature = "mapped-memory")]
pub mod runtime;

#[cfg(feature = "mapped-memory")]
pub mod handles;

#[cfg(feature = "mapped-memory")]
pub mod catalog;

#[cfg(feature = "mapped-memory")]
pub mod libdl;

pub mod static_tls;

pub mod host;

pub mod probe;

#[cfg(test)]
mod scoped_tests {
    use super::transitive_scopes;
    #[test]
    fn shared_dependency_scopes_exclude_other_ready_roots() {
        let direct = vec![vec![], vec![], vec![0], vec![], vec![0, 3], vec![2, 4]];
        assert_eq!(
            transitive_scopes(&direct).unwrap(),
            vec![
                vec![],
                vec![],
                vec![0],
                vec![],
                vec![0, 3],
                vec![0, 2, 3, 4]
            ]
        );
        assert!(transitive_scopes(&[vec![1], vec![]]).is_none());
    }
}
