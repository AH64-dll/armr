//! Static, capability-scoped library/import classification. Unlike the legacy
//! probe's numeric fallback, a missing import never receives an address. This
//! neither relocates nor maps constructors, and cannot authorize execution.
use super::{host::HostBindings, ModuleError, PreparedModules};
use crate::{
    inspection::{ImportRequirement, RelocationInspection},
    Dynamic,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposition<'a> {
    /// A correctly named/typed guest export in the prior dependency order.
    GuestExport(&'a str),
    /// An explicitly supplied library and exact version policy; the caller must
    /// still prove the actual mapped service and ABI before running the guest.
    HostGrant,
    /// Unversioned ordinary weak import; the existing linker resolves it to 0.
    WeakZero,
    /// TLS provider exists, but an actual static layout is needed and is not
    /// created in this diagnostic. No late dynamic TLS is implied.
    StaticTlsExport(&'a str),
    Missing,
}
#[derive(Debug)]
pub struct ImportBinding<'a> {
    pub import: ImportRequirement<'a>,
    pub disposition: Disposition<'a>,
}
#[derive(Debug)]
pub struct ModuleInspection<'a> {
    pub module: &'a str,
    pub relocations: RelocationInspection<'a>,
    pub bindings: Vec<ImportBinding<'a>>,
}
#[derive(Debug)]
pub struct BindingInspection<'a> {
    pub modules: Vec<ModuleInspection<'a>>,
}
impl PreparedModules<'_> {
    /// Exact dependency-first resolution scope used by the ordinary startup
    /// linker. A versioned guest dependency cannot fall through to host names.
    /// TLS exports are classified as candidates for an explicit static layout.
    pub fn inspect_bindings(
        &self,
        host: &HostBindings,
    ) -> Result<BindingInspection<'_>, ModuleError> {
        let mut modules = Vec::new();
        let mut ready: Vec<(&str, Dynamic<'_>)> = Vec::new();
        for (name, plan) in &self.order {
            let metadata = plan.dynamic()?;
            let relocations = metadata.inspect_relocations()?;
            let mut bindings = Vec::with_capacity(relocations.imports.len());
            for import in &relocations.imports {
                let find = |n: &str, d: &Dynamic<'_>| {
                    if let Some(req) = import.version {
                        if n.as_bytes() != req.library {
                            return None;
                        }
                    }
                    if import.tls {
                        d.tls_export(import.symbol, import.version.map(|v| v.version))
                    } else {
                        match import.version {
                            Some(req) => d.versioned_export(import.symbol, req.version),
                            None => d.export(import.symbol),
                        }
                    }
                };
                let guest = ready.iter().find_map(|(n, d)| find(n, d).map(|v| (*n, v)));
                let required_guest = import
                    .version
                    .is_some_and(|v| self.order.iter().any(|(n, _)| n.as_bytes() == v.library));
                let disposition = match guest {
                    Some((n, _)) if import.tls => Disposition::StaticTlsExport(n),
                    Some((_, 0)) if import.weak && import.version.is_none() => {
                        Disposition::WeakZero
                    }
                    Some((_, 0)) => Disposition::Missing,
                    Some((n, _)) => Disposition::GuestExport(n),
                    None if !import.tls
                        && !required_guest
                        && host.resolve(import.symbol, import.version).is_some() =>
                    {
                        Disposition::HostGrant
                    }
                    None if !import.tls && import.weak && import.version.is_none() => {
                        Disposition::WeakZero
                    }
                    _ => Disposition::Missing,
                };
                bindings.push(ImportBinding {
                    import: import.clone(),
                    disposition,
                });
            }
            modules.push(ModuleInspection {
                module: name,
                relocations,
                bindings,
            });
            ready.push((name, metadata));
        }
        Ok(BindingInspection { modules })
    }
}
