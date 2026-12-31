//! Opt-in direct ABI probe for one self-owned static native `(I)I` export.
//! This is not NativeActivity integration and does not execute DEX invoke.
use super::{Driver, Fault};
use crate::owned_assets::NoMedia;
use armr_elf::LoadPlan;
use armr_jni::native::export_names;
use armr_package::{parse_dex_metadata, DexClass, DexMetadata};

const DESCRIPTOR: &str = "(I)I";
const BASE: u64 = 0x1000_0000;
const MAX_DEX_BYTES: usize = 8 * 1024 * 1024;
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

fn exact_export(elf: &[u8], class: &str, name: &str) -> Result<Vec<u8>, Fault> {
    let plan = LoadPlan::parse(elf, BASE).map_err(|_| Fault::InvalidElf)?;
    let dynamic = plan.dynamic().map_err(|_| Fault::InvalidElf)?;
    if !dynamic.needed().is_empty() {
        return Err(Fault::Dependency);
    }
    let relocated = dynamic
        .relocate(|_| None)
        .map_err(|_| Fault::Import("unresolved import".into()))?;
    if !relocated.initializers().is_empty() || !relocated.finalizers().is_empty() {
        return Err(Fault::UnexpectedInitializer);
    }
    if dynamic.export(b"JNI_OnLoad").is_some() || dynamic.export(b"JNI_OnUnload").is_some() {
        return Err(Fault::UnexpectedInitializer);
    }
    let names = export_names(class, name, DESCRIPTOR, true).map_err(|_| Fault::Input)?;
    [names.short, names.long]
        .into_iter()
        .find(|candidate| dynamic.export(candidate.as_bytes()).is_some())
        .map(String::into_bytes)
        .ok_or(Fault::MissingEntry)
}

fn call_one(driver: &mut Driver<NoMedia>, class: &DexClass, value: i32) -> Result<i32, Fault> {
    driver.jni.begin()?;
    let outcome: Result<u64, Fault> = (|| {
        let jclass = driver.jni.owned_declared_class(class)?;
        let entry = driver.entry;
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

/// One explicitly app-owned static `(I)I` native binding. The validated DEX
/// metadata and the single mapped hook-free ELF driver are retained together;
/// each `call` reuses that mapping and entry point. Dropping without `finish`
/// never runs cleanup implicitly.
pub struct OwnedStaticJint {
    driver: Driver<NoMedia>,
    metadata: DexMetadata,
    class: String,
    name: String,
    calls_left: usize,
}

impl OwnedStaticJint {
    /// Validate the DEX declaration and hook-free ELF export, map the ELF, and
    /// pre-resolve the exact native entry before accepting any call.
    pub fn open(dex: &[u8], elf: &[u8], class: &str, name: &str) -> Result<Self, Fault> {
        validate_request(dex, elf, class, name)?;
        let metadata = parse_dex_metadata(dex).map_err(|_| Fault::Input)?;
        bounded_metadata(&metadata)?;
        let _ = native_method(&metadata, class, name)?;
        let export = exact_export(elf, class, name)?;
        let driver = Driver::load(elf, &export, NoMedia)?;
        Ok(Self {
            driver,
            metadata,
            class: class.to_owned(),
            name: name.to_owned(),
            calls_left: MAX_INPUTS,
        })
    }

    /// Invoke the retained single-jint native method. The first failure stops
    /// the session; later calls fail without guest execution.
    pub fn call(&mut self, value: i32) -> Result<i32, Fault> {
        if self.driver.stopped {
            return Err(Fault::Stopped);
        }
        if self.calls_left == 0 {
            self.driver.stop();
            return Err(Fault::Bounds);
        }
        self.calls_left -= 1;
        let declared = native_method(&self.metadata, &self.class, &self.name)?;
        match call_one(&mut self.driver, declared, value) {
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
