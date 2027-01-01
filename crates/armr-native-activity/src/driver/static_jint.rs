//! Retained static native `(I)I` bindings for one self-owned ELF graph.
//! This is not NativeActivity integration and does not execute DEX invoke.
use std::collections::BTreeMap;

use super::{Driver, Fault};
use crate::owned_assets::NoMedia;
use armr_package::{
    owned_static_jint_export_addresses, owned_static_jint_graph_export_addresses,
    parse_dex_metadata, DexClass, DexMetadata, OwnedStaticJintExportError,
    OWNED_STATIC_JINT_MAX_LIBRARIES, OWNED_STATIC_JINT_MAX_METHODS,
};

const DESCRIPTOR: &str = "(I)I";
const MAX_DEX_BYTES: usize = 8 * 1024 * 1024;
const MAX_DEX_PARTS: usize = 4;
const MAX_MULTI_DEX_PART_BYTES: usize = 4 * 1024 * 1024;
const MAX_MULTI_DEX_BYTES: usize = 6 * 1024 * 1024;
const MAX_ELF_BYTES: usize = 8 * 1024 * 1024;
const MAX_DEX_CLASSES: usize = 16 * 1024;
const MAX_DEX_METHODS: usize = 128 * 1024;
const MAX_INPUTS: usize = 16;

fn bounded_metadata(metadata: &DexMetadata) -> Result<(), Fault> {
    if metadata.len() > MAX_DEX_CLASSES {
        return Err(Fault::Bounds);
    }
    let mut methods = 0usize;
    for class in metadata.classes() {
        methods = methods
            .checked_add(class.methods.len())
            .ok_or(Fault::Bounds)?;
        if methods > MAX_DEX_METHODS {
            return Err(Fault::Bounds);
        }
    }
    Ok(())
}

fn native_method<'a>(
    metadata: &'a DexMetadata,
    class: &str,
    name: &str,
) -> Result<&'a DexClass, Fault> {
    let declared = metadata.class(class).ok_or(Fault::MissingEntry)?;
    let mut matches = declared.methods.iter().filter(|method| method.name == name);
    let method = matches.next().ok_or(Fault::MissingEntry)?;
    if matches.next().is_some()
        || method.descriptor != DESCRIPTOR
        || !method.is_native()
        || !method.is_static()
    {
        return Err(Fault::Input);
    }
    Ok(declared)
}

fn validate_catalog(catalog: &BTreeMap<&str, &[u8]>) -> Result<(), Fault> {
    if catalog.is_empty() || catalog.len() > OWNED_STATIC_JINT_MAX_LIBRARIES {
        return Err(Fault::Bounds);
    }
    let total = catalog
        .values()
        .try_fold(0usize, |sum, bytes| sum.checked_add(bytes.len()))
        .ok_or(Fault::Bounds)?;
    if total > MAX_ELF_BYTES {
        return Err(Fault::Bounds);
    }
    Ok(())
}

fn matching_exports(
    root: &str,
    catalog: &BTreeMap<&str, &[u8]>,
    class: &str,
    methods: &[String],
) -> Result<Vec<(Vec<u8>, u64)>, Fault> {
    let exports = if catalog.len() == 1 {
        owned_static_jint_export_addresses(
            catalog.get(root).copied().ok_or(Fault::Dependency)?,
            class,
            methods,
        )
    } else {
        owned_static_jint_graph_export_addresses(root, catalog, class, methods)
    }
    .map_err(|error| match error {
        OwnedStaticJintExportError::Header => Fault::InvalidElf,
        OwnedStaticJintExportError::Dependency => Fault::Dependency,
        OwnedStaticJintExportError::Import => Fault::Import("unresolved import".into()),
        OwnedStaticJintExportError::Hook => Fault::UnexpectedInitializer,
        OwnedStaticJintExportError::InvalidName => Fault::Input,
        OwnedStaticJintExportError::MissingEntry => Fault::MissingEntry,
    })?;
    if exports.len() != methods.len() {
        return Err(Fault::MissingEntry);
    }
    Ok(exports)
}

fn call_one(
    driver: &mut Driver<NoMedia>,
    class: &DexClass,
    entry: u64,
    value: i32,
) -> Result<i32, Fault> {
    driver.jni.begin()?;
    let outcome: Result<u64, Fault> = (|| {
        let jclass = driver.jni.owned_declared_class(class)?;
        let result = driver.call_inner(entry, &[crate::jni::ENV, jclass, u64::from(value as u32)]);
        result.map_err(|error| {
            driver
                .last_fault
                .take()
                .unwrap_or_else(|| Fault::from(error))
        })
    })();
    let ended = driver.jni.end();
    match outcome {
        Ok(raw) => {
            ended?;
            Ok(raw as u32 as i32)
        }
        Err(error) => Err(error),
    }
}

fn validate_request(dex: &[u8], elf: &[u8], class: &str, name: &str) -> Result<(), Fault> {
    if dex.is_empty() || elf.is_empty() || dex.len() > MAX_DEX_BYTES || elf.len() > MAX_ELF_BYTES {
        return Err(Fault::Bounds);
    }
    validate_names(class, name)
}

fn validate_names(class: &str, name: &str) -> Result<(), Fault> {
    if class.is_empty()
        || class.len() > 1024
        || name.is_empty()
        || name.len() > 1024
        || class.starts_with("java/")
        || class.starts_with("javax/")
        || class.starts_with("dalvik/")
        || class.starts_with("android/")
    {
        return Err(Fault::Input);
    }
    Ok(())
}

fn validate_request_many(
    dex: &[u8],
    elf: &[u8],
    class: &str,
    methods: &[String],
) -> Result<(), Fault> {
    if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
        return Err(Fault::Bounds);
    }
    for (index, name) in methods.iter().enumerate() {
        validate_request(dex, elf, class, name)?;
        if methods[..index].iter().any(|other| other == name) {
            return Err(Fault::Input);
        }
    }
    Ok(())
}

fn validate_request_parts(
    parts: &[&[u8]],
    elf: &[u8],
    class: &str,
    methods: &[String],
) -> Result<(), Fault> {
    if !(2..=MAX_DEX_PARTS).contains(&parts.len()) || elf.is_empty() || elf.len() > MAX_ELF_BYTES {
        return Err(Fault::Bounds);
    }
    let mut total = 0usize;
    for part in parts {
        if part.is_empty() || part.len() > MAX_MULTI_DEX_PART_BYTES {
            return Err(Fault::Bounds);
        }
        total = total.checked_add(part.len()).ok_or(Fault::Bounds)?;
        if total > MAX_MULTI_DEX_BYTES {
            return Err(Fault::Bounds);
        }
    }
    if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
        return Err(Fault::Bounds);
    }
    for (index, name) in methods.iter().enumerate() {
        validate_names(class, name)?;
        if methods[..index].iter().any(|other| other == name) {
            return Err(Fault::Input);
        }
    }
    Ok(())
}

/// One explicitly app-owned set of 1..=8 same-owner static `(I)I` native
/// bindings. The validated DEX metadata and the single mapped hook-free ELF
/// graph driver are retained together; every named call reuses that mapping and its
/// selected entry point. Dropping without `finish` never runs cleanup
/// implicitly.
pub struct OwnedStaticJint {
    driver: Driver<NoMedia>,
    metadata: DexMetadata,
    class: String,
    methods: Vec<(String, u64)>,
    calls_left: usize,
}

impl OwnedStaticJint {
    /// Validate one DEX declaration and hook-free ELF export, map the ELF, and
    /// pre-resolve the exact native entry before accepting any call.
    pub fn open(dex: &[u8], elf: &[u8], class: &str, name: &str) -> Result<Self, Fault> {
        let methods = [name.to_owned()];
        Self::open_many(dex, elf, class, &methods)
    }

    /// Validate 1..=8 same-owner static `(I)I` DEX declarations and hook-free
    /// ELF exports, map the ELF exactly once, and retain every selected entry in
    /// that same CPU memory image before accepting any call.
    pub fn open_many(
        dex: &[u8],
        elf: &[u8],
        class: &str,
        methods: &[String],
    ) -> Result<Self, Fault> {
        let catalog = BTreeMap::from([("root.so", elf)]);
        Self::open_catalog(dex, "root.so", &catalog, class, methods)
    }

    /// Validate one exact catalog root and its 1..=8 selected native images,
    /// map the graph once, and retain every admitted export in that same CPU
    /// memory image before accepting any call.
    pub fn open_catalog(
        dex: &[u8],
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        class: &str,
        methods: &[String],
    ) -> Result<Self, Fault> {
        Self::open_catalog_parts(&[dex], root, catalog, class, methods)
    }

    /// Validate one to four canonical DEX parts, merge their actual declared
    /// metadata, and admit the same hook-free graph against the exact class.
    pub fn open_catalog_parts(
        parts: &[&[u8]],
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        class: &str,
        methods: &[String],
    ) -> Result<Self, Fault> {
        if parts.is_empty() || parts.len() > MAX_DEX_PARTS {
            return Err(Fault::Bounds);
        }
        validate_catalog(catalog)?;
        let root_elf = catalog.get(root).copied().ok_or(Fault::Dependency)?;
        if parts.len() == 1 {
            validate_request_many(parts[0], root_elf, class, methods)?;
        } else {
            validate_request_parts(parts, root_elf, class, methods)?;
        }
        let mut metadata = parse_dex_metadata(parts[0]).map_err(|_| Fault::Input)?;
        for part in &parts[1..] {
            let parsed = parse_dex_metadata(part).map_err(|_| Fault::Input)?;
            metadata.merge(parsed).map_err(|_| Fault::Input)?;
        }
        if parts.len() > 1 {
            metadata.validate_hierarchy().map_err(|_| Fault::Input)?;
        }
        bounded_metadata(&metadata)?;
        for name in methods {
            let _ = native_method(&metadata, class, name)?;
        }
        let exports = matching_exports(root, catalog, class, methods)?;
        let first = exports.first().ok_or(Fault::MissingEntry)?;
        let driver = if catalog.len() == 1 {
            Driver::load_catalog(root, catalog, &first.0, NoMedia)?
        } else {
            Driver::load_static_jint_catalog(root, catalog, &first.0, NoMedia)?
        };
        // Both paths place the supplied root at BASE. Never translate an
        // admission address by a guessed mapping delta.
        if driver.entry != first.1 {
            return Err(Fault::MissingEntry);
        }
        for (_, pc) in &exports {
            if !driver.code.accepts(driver.cpu.memory(), *pc) {
                return Err(Fault::MissingEntry);
            }
        }
        let methods = methods
            .iter()
            .cloned()
            .zip(exports.into_iter().map(|(_, pc)| pc))
            .collect();
        Ok(Self {
            driver,
            metadata,
            class: class.to_owned(),
            methods,
            calls_left: MAX_INPUTS,
        })
    }

    /// Invoke the retained single-jint native method. The first failure stops
    /// the session; later calls fail without guest execution.
    pub fn call(&mut self, value: i32) -> Result<i32, Fault> {
        if self.methods.len() != 1 {
            return Err(Fault::Input);
        }
        let method = self.methods[0].0.clone();
        self.call_named(&method, value)
    }

    /// Invoke one admitted method by exact name. All methods share one mapped
    /// image and one global call budget; the first failure stops the session;
    /// later calls and unadmitted names execute no guest instructions.
    pub fn call_named(&mut self, method: &str, value: i32) -> Result<i32, Fault> {
        let entry = self
            .methods
            .iter()
            .find(|(admitted, _)| admitted == method)
            .map(|(_, pc)| *pc)
            .ok_or(Fault::Input)?;

        if self.driver.stopped {
            return Err(Fault::Stopped);
        }
        if self.calls_left == 0 {
            self.driver.stop();
            return Err(Fault::Bounds);
        }
        if !self.driver.code.accepts(self.driver.cpu.memory(), entry) {
            self.driver.stop();
            return Err(Fault::MissingEntry);
        }
        self.calls_left -= 1;
        let declared = native_method(&self.metadata, &self.class, method)?;
        match call_one(&mut self.driver, declared, entry, value) {
            Ok(output) => Ok(output),
            Err(error) => {
                self.driver.stop();
                Err(error)
            }
        }
    }

    /// Explicit normal close after all intended calls have completed.
    pub fn finish(mut self) -> Result<(), Fault> {
        self.driver.finish_process().map(|_| ())
    }
}

pub fn call_owned_static_jint(
    dex: &[u8],
    elf: &[u8],
    class: &str,
    name: &str,
    inputs: &[i32],
) -> Result<Vec<i32>, Fault> {
    validate_request(dex, elf, class, name)?;
    if inputs.is_empty() || inputs.len() > MAX_INPUTS {
        return Err(Fault::Bounds);
    }
    let mut session = OwnedStaticJint::open(dex, elf, class, name)?;
    let mut outputs = Vec::with_capacity(inputs.len());
    for &value in inputs {
        outputs.push(session.call(value)?);
    }
    session.finish()?;
    Ok(outputs)
}
