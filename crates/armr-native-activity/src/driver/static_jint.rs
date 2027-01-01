//! Retained static native `(I)I` bindings for one self-owned ELF graph.
//! This is not NativeActivity integration and does not execute DEX invoke.
use std::collections::BTreeMap;

use super::{Driver, Fault};
use crate::owned_assets::NoMedia;
use armr_package::{
    owned_static_jint_export_addresses, owned_static_jint_graph_export_addresses,
    owned_static_primitive_catalog_export_addresses,
    owned_static_primitive_catalog_graph_export_addresses,
    owned_static_primitive_multi_graph_export_addresses, parse_dex_metadata,
    static_primitive_signature, DexClass, DexMetadata, OwnedStaticJintExportError,
    StaticPrimitiveSignature, StaticPrimitiveType, StaticPrimitiveValue,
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
const UNSUPPORTED_NATIVE_FLAGS: u32 = 0x20 | 0x400 | 0x10000 | 0x20000;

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
    .map_err(export_error)?;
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
    let raw = call_raw(driver, class, entry, &[u64::from(value as u32)])?;
    Ok(raw as u32 as i32)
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

fn primitive_native_class<'a>(
    metadata: &'a DexMetadata,
    class: &str,
    name: &str,
    descriptor: &str,
) -> Result<&'a DexClass, Fault> {
    let declared = metadata.class(class).ok_or(Fault::MissingEntry)?;
    let mut matches = declared.methods.iter().filter(|method| method.name == name);
    let method = matches.next().ok_or(Fault::MissingEntry)?;
    if matches.next().is_some()
        || method.descriptor != descriptor
        || !method.is_native()
        || !method.is_static()
        || method.name.starts_with('<')
        || method.access & UNSUPPORTED_NATIVE_FLAGS != 0
        || (method.access & 7).count_ones() > 1
    {
        return Err(Fault::Input);
    }
    Ok(declared)
}

fn validate_primitive_owner_request_parts(
    parts: &[&[u8]],
    elf: &[u8],
    methods: &[(String, String, String)],
) -> Result<Vec<StaticPrimitiveSignature>, Fault> {
    if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
        return Err(Fault::Bounds);
    }
    if parts.is_empty()
        || parts.len() > MAX_DEX_PARTS
        || elf.is_empty()
        || elf.len() > MAX_ELF_BYTES
    {
        return Err(Fault::Bounds);
    }
    if parts.len() == 1 {
        if parts[0].is_empty() || parts[0].len() > MAX_DEX_BYTES {
            return Err(Fault::Bounds);
        }
    } else {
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
    }
    let mut signatures = Vec::with_capacity(methods.len());
    for (index, (owner, name, descriptor)) in methods.iter().enumerate() {
        validate_names(owner, name)?;
        if methods[..index]
            .iter()
            .any(|(other_owner, other_name, _)| other_owner == owner && other_name == name)
        {
            return Err(Fault::Input);
        }
        signatures.push(static_primitive_signature(descriptor).ok_or(Fault::Input)?);
    }
    Ok(signatures)
}

fn export_error(error: OwnedStaticJintExportError) -> Fault {
    match error {
        OwnedStaticJintExportError::Header => Fault::InvalidElf,
        OwnedStaticJintExportError::Dependency => Fault::Dependency,
        OwnedStaticJintExportError::Import => Fault::Import("unresolved import".into()),
        OwnedStaticJintExportError::Hook => Fault::UnexpectedInitializer,
        OwnedStaticJintExportError::InvalidName => Fault::Input,
        OwnedStaticJintExportError::MissingEntry => Fault::MissingEntry,
    }
}

fn prepare_primitive_metadata(
    parts: &[&[u8]],
    root_elf: &[u8],
    methods: &[(String, String, String)],
) -> Result<(DexMetadata, Vec<StaticPrimitiveSignature>), Fault> {
    let signatures = validate_primitive_owner_request_parts(parts, root_elf, methods)?;
    let mut metadata = parse_dex_metadata(parts[0]).map_err(|_| Fault::Input)?;
    for part in &parts[1..] {
        let parsed = parse_dex_metadata(part).map_err(|_| Fault::Input)?;
        metadata.merge(parsed).map_err(|_| Fault::Input)?;
    }
    if parts.len() > 1 {
        metadata.validate_hierarchy().map_err(|_| Fault::Input)?;
    }
    bounded_metadata(&metadata)?;
    for (owner, name, descriptor) in methods {
        let _ = primitive_native_class(&metadata, owner, name, descriptor)?;
    }
    Ok((metadata, signatures))
}

fn matching_primitive_owner_exports(
    root: &str,
    catalog: &BTreeMap<&str, &[u8]>,
    methods: &[(String, String, String)],
) -> Result<Vec<(Vec<u8>, u64)>, Fault> {
    let exports = if catalog.len() == 1 {
        owned_static_primitive_catalog_export_addresses(
            catalog.get(root).copied().ok_or(Fault::Dependency)?,
            methods,
        )
    } else {
        owned_static_primitive_catalog_graph_export_addresses(root, catalog, methods)
    }
    .map_err(export_error)?;
    if exports.len() != methods.len() {
        return Err(Fault::MissingEntry);
    }
    Ok(exports)
}

fn map_admitted_exports(
    root: &str,
    catalog: &BTreeMap<&str, &[u8]>,
    exports: &[(Vec<u8>, u64)],
) -> Result<Driver<NoMedia>, Fault> {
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
    for (_, pc) in exports {
        if !driver.code.accepts(driver.cpu.memory(), *pc) {
            return Err(Fault::MissingEntry);
        }
    }
    Ok(driver)
}

fn call_raw(
    driver: &mut Driver<NoMedia>,
    class: &DexClass,
    entry: u64,
    args: &[u64],
) -> Result<u64, Fault> {
    driver.jni.begin()?;
    let outcome: Result<u64, Fault> = (|| {
        let jclass = driver.jni.owned_declared_class(class)?;
        let mut registers = Vec::with_capacity(args.len() + 2);
        registers.push(crate::jni::ENV);
        registers.push(jclass);
        registers.extend_from_slice(args);
        let result = driver.call_inner(entry, &registers);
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
            Ok(raw)
        }
        Err(error) => Err(error),
    }
}

fn primitive_register_args(
    signature: &StaticPrimitiveSignature,
    args: &[StaticPrimitiveValue],
) -> Result<Vec<u64>, Fault> {
    if args.len() != signature.params.len() {
        return Err(Fault::Input);
    }
    let mut registers = Vec::with_capacity(args.len());
    for (expected, value) in signature.params.iter().zip(args) {
        match (expected, value) {
            (StaticPrimitiveType::Int, StaticPrimitiveValue::Int(value)) => {
                registers.push(u64::from(*value as u32));
            }
            (StaticPrimitiveType::Long, StaticPrimitiveValue::Long(value)) => {
                registers.push(*value as u64);
            }
            _ => return Err(Fault::Input),
        }
    }
    Ok(registers)
}

#[derive(Clone, Copy)]
enum PrimitiveResult {
    Int,
    Long,
    Void,
}

struct PrimitiveMethod {
    owner: String,
    name: String,
    descriptor: String,
    signature: StaticPrimitiveSignature,
    entry: u64,
}

/// One explicitly app-owned set of 1..=8 static native bindings.
/// The original constructors remain fixed to `(I)I`; the primitive constructors
/// admit retained canonical integer/void descriptors, including exact owner/
/// name/descriptor triples. The validated DEX metadata and the single mapped
/// hook-free ELF graph driver are retained together; every named call reuses
/// that mapping and its selected entry. Dropping without `finish` never runs cleanup.
pub struct OwnedStaticJint {
    driver: Driver<NoMedia>,
    metadata: DexMetadata,
    class: String,
    methods: Vec<(String, u64)>,
    primitive_methods: Vec<PrimitiveMethod>,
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
        let driver = map_admitted_exports(root, catalog, &exports)?;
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
            primitive_methods: Vec::new(),
            calls_left: MAX_INPUTS,
        })
    }

    /// Descriptor-aware single-owner admission wrapper. The original
    /// constructors remain fixed to `(I)I`.
    pub fn open_primitive_catalog_parts(
        parts: &[&[u8]],
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        class: &str,
        methods: &[(String, String)],
    ) -> Result<Self, Fault> {
        if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
            return Err(Fault::Bounds);
        }
        let owned: Vec<(String, String, String)> = methods
            .iter()
            .map(|(name, descriptor)| (class.to_owned(), name.clone(), descriptor.clone()))
            .collect();
        let mut session = Self::open_primitive_owner_catalog_parts(parts, root, catalog, &owned)?;
        session.class = class.to_owned();
        Ok(session)
    }

    /// Descriptor-aware admission for canonical integer/void static native
    /// methods identified by exact ordered owner/name/descriptor triples.
    pub fn open_primitive_owner_catalog_parts(
        parts: &[&[u8]],
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        methods: &[(String, String, String)],
    ) -> Result<Self, Fault> {
        validate_catalog(catalog)?;
        let root_elf = catalog.get(root).copied().ok_or(Fault::Dependency)?;
        let (metadata, signatures) = prepare_primitive_metadata(parts, root_elf, methods)?;
        let exports = matching_primitive_owner_exports(root, catalog, methods)?;
        let driver = map_admitted_exports(root, catalog, &exports)?;
        Self::from_primitive_entries(driver, metadata, methods, signatures, exports)
    }

    /// Exact two-root static primitive graph. Metadata is checked first;
    /// every root address is checked against the actual mapped image.
    pub fn open_primitive_owner_multi_catalog_parts(
        parts: &[&[u8]],
        roots: &[&str],
        catalog: &BTreeMap<&str, &[u8]>,
        methods: &[(String, String, String)],
        method_roots: &[String],
    ) -> Result<Self, Fault> {
        validate_catalog(catalog)?;
        if roots.len() != 2 || method_roots.len() != methods.len() {
            return Err(Fault::Input);
        }
        let root_elf = catalog.get(roots[0]).copied().ok_or(Fault::Dependency)?;
        let (metadata, signatures) = prepare_primitive_metadata(parts, root_elf, methods)?;
        let exports = owned_static_primitive_multi_graph_export_addresses(
            roots,
            catalog,
            methods,
            method_roots,
        )
        .map_err(export_error)?;
        if exports.len() != methods.len() {
            return Err(Fault::MissingEntry);
        }
        let first = exports.first().ok_or(Fault::MissingEntry)?;
        let entry_root = method_roots.first().ok_or(Fault::MissingEntry)?;
        let expected = method_roots
            .iter()
            .zip(&exports)
            .map(|(root, (symbol, pc))| (root.as_str(), symbol.as_slice(), *pc))
            .collect::<Vec<_>>();
        let driver = Driver::load_static_jint_roots(
            roots, catalog, entry_root, &first.0, &expected, NoMedia,
        )?;
        if driver.entry != first.1 {
            return Err(Fault::MissingEntry);
        }
        Self::from_primitive_entries(driver, metadata, methods, signatures, exports)
    }
    fn from_primitive_entries(
        driver: Driver<NoMedia>,
        metadata: DexMetadata,
        methods: &[(String, String, String)],
        signatures: Vec<StaticPrimitiveSignature>,
        exports: Vec<(Vec<u8>, u64)>,
    ) -> Result<Self, Fault> {
        if methods.len() != signatures.len()
            || methods.len() != exports.len()
            || exports
                .iter()
                .any(|(_, pc)| !driver.code.accepts(driver.cpu.memory(), *pc))
        {
            return Err(Fault::MissingEntry);
        }
        let mut primitive_methods = Vec::with_capacity(methods.len());
        for (((owner, name, descriptor), signature), (_, entry)) in
            methods.iter().cloned().zip(signatures).zip(exports)
        {
            primitive_methods.push(PrimitiveMethod {
                owner,
                name,
                descriptor,
                signature,
                entry,
            });
        }
        Ok(Self {
            driver,
            metadata,
            class: String::new(),
            methods: Vec::new(),
            primitive_methods,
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

    /// Invoke one admitted single-owner primitive by exact name and descriptor.
    /// Arguments are checked against the retained declaration before guest
    /// execution.
    pub fn call_primitive_named(
        &mut self,
        method: &str,
        descriptor: &str,
        args: &[StaticPrimitiveValue],
    ) -> Result<Option<StaticPrimitiveValue>, Fault> {
        let owner = self.class.clone();
        self.call_primitive_owned(&owner, method, descriptor, args)
    }

    /// Invoke one admitted primitive by exact owner, name, and descriptor.
    /// Arguments and the exact declaring class identity are checked before
    /// guest execution.
    pub fn call_primitive_owned(
        &mut self,
        owner: &str,
        method: &str,
        descriptor: &str,
        args: &[StaticPrimitiveValue],
    ) -> Result<Option<StaticPrimitiveValue>, Fault> {
        let (entry, result, registers) = {
            let bound = self
                .primitive_methods
                .iter()
                .find(|bound| {
                    bound.owner == owner && bound.name == method && bound.descriptor == descriptor
                })
                .ok_or(Fault::Input)?;
            let result = match &bound.signature.result {
                StaticPrimitiveType::Int => PrimitiveResult::Int,
                StaticPrimitiveType::Long => PrimitiveResult::Long,
                StaticPrimitiveType::Void => PrimitiveResult::Void,
            };
            let registers = primitive_register_args(&bound.signature, args)?;
            (bound.entry, result, registers)
        };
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
        let declared = primitive_native_class(&self.metadata, owner, method, descriptor)?;
        match call_raw(&mut self.driver, declared, entry, &registers) {
            Ok(raw) => Ok(match result {
                PrimitiveResult::Int => Some(StaticPrimitiveValue::Int(raw as u32 as i32)),
                PrimitiveResult::Long => Some(StaticPrimitiveValue::Long(raw as i64)),
                PrimitiveResult::Void => None,
            }),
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

#[cfg(feature = "owned-mixed-activity")]
mod instance_jni;
#[cfg(feature = "owned-mixed-activity")]
pub use instance_jni::OwnedInstanceJni;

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
