//! Exact standalone ARM64 object JNI bindings. No host/raw references cross
//! the managed VM boundary; session owns host-only identities.
use super::*;
use armr_dex::{NativeObjectResult, OwnedObjectId};
use armr_jni::vm::OwnedInstanceIdentity;
use armr_package::{
    exact_owned_instance_native, owned_instance_catalog_export_addresses, owned_instance_signature,
};

pub struct OwnedInstanceJni {
    driver: Driver<NoMedia>,
    entries: Vec<(String, String, String, u64)>,
    identities: BTreeMap<OwnedObjectId, OwnedInstanceIdentity>,
    calls_left: usize,
}

impl OwnedInstanceJni {
    pub fn open(
        parts: &[&[u8]],
        root: &str,
        elf: &[u8],
        methods: &[(String, String, String)],
    ) -> Result<Self, Fault> {
        if methods.is_empty()
            || methods.len() > OWNED_STATIC_JINT_MAX_METHODS
            || parts.is_empty()
            || parts.len() > MAX_DEX_PARTS
            || elf.is_empty()
            || elf.len() > MAX_ELF_BYTES
        {
            return Err(Fault::Bounds);
        }
        let one = parts.len() == 1;
        let mut total = 0usize;
        for part in parts {
            if part.is_empty()
                || part.len()
                    > if one {
                        MAX_DEX_BYTES
                    } else {
                        MAX_MULTI_DEX_PART_BYTES
                    }
            {
                return Err(Fault::Bounds);
            }
            total = total.checked_add(part.len()).ok_or(Fault::Bounds)?;
        }
        if total
            > if one {
                MAX_DEX_BYTES
            } else {
                MAX_MULTI_DEX_BYTES
            }
        {
            return Err(Fault::Bounds);
        }
        let mut metadata = parse_dex_metadata(parts[0]).map_err(|_| Fault::Input)?;
        for part in &parts[1..] {
            metadata
                .merge(parse_dex_metadata(part).map_err(|_| Fault::Input)?)
                .map_err(|_| Fault::Input)?;
        }
        metadata.validate_hierarchy().map_err(|_| Fault::Input)?;
        bounded_metadata(&metadata)?;
        for (index, (owner, name, desc)) in methods.iter().enumerate() {
            validate_names(owner, name)?;
            let class = metadata.class(owner).ok_or(Fault::MissingEntry)?;
            if !exact_owned_instance_native(class, name, desc)
                || methods[..index]
                    .iter()
                    .any(|m| m.0 == *owner && m.1 == *name)
            {
                return Err(Fault::Input);
            }
        }
        let exports =
            owned_instance_catalog_export_addresses(elf, methods).map_err(export_error)?;
        let catalog = BTreeMap::from([(root, elf)]);
        let driver = map_admitted_exports(root, &catalog, &exports)?;
        let entries = methods
            .iter()
            .cloned()
            .zip(exports)
            .map(|((o, n, d), (_, pc))| (o, n, d, pc))
            .collect();
        Ok(Self {
            driver,
            entries,
            identities: BTreeMap::new(),
            calls_left: MAX_INPUTS,
        })
    }

    pub fn call(
        &mut self,
        owner: &str,
        method: &str,
        descriptor: &str,
        receiver: OwnedObjectId,
        argument: Option<OwnedObjectId>,
        selector: i32,
    ) -> Result<NativeObjectResult, Fault> {
        if self.driver.stopped {
            return Err(Fault::Stopped);
        }
        let result = self.call_checked(owner, method, descriptor, receiver, argument, selector);
        if result.is_err() {
            self.driver.stop();
        }
        result
    }
    fn call_checked(
        &mut self,
        owner: &str,
        method: &str,
        descriptor: &str,
        receiver: OwnedObjectId,
        argument: Option<OwnedObjectId>,
        selector: i32,
    ) -> Result<NativeObjectResult, Fault> {
        let entry = self
            .entries
            .iter()
            .find(|(o, n, d, _)| o == owner && n == method && d == descriptor)
            .map(|x| x.3)
            .ok_or(Fault::Input)?;
        let returns_ref = owned_instance_signature(owner, descriptor).ok_or(Fault::Input)?;
        if self.calls_left == 0
            || receiver.index() >= 32
            || argument.is_some_and(|id| id.index() >= 32)
        {
            return Err(Fault::Bounds);
        }
        if !self.driver.code.accepts(self.driver.cpu.memory(), entry) {
            return Err(Fault::MissingEntry);
        }
        self.driver.jni.begin_owned_instance()?;
        let outcome = (|| {
            for id in std::iter::once(receiver).chain(argument) {
                if let std::collections::btree_map::Entry::Vacant(slot) = self.identities.entry(id)
                {
                    slot.insert(self.driver.jni.owned_instance_identity(owner)?);
                }
            }
            let receiver_local = self
                .driver
                .jni
                .localize_owned_instance(&self.identities[&receiver], owner)?;
            let argument_local = match argument {
                Some(id) => self
                    .driver
                    .jni
                    .localize_owned_instance(&self.identities[&id], owner)?,
                None => 0,
            };
            let registers = [
                crate::jni::ENV,
                receiver_local,
                argument_local,
                u64::from(selector as u32),
            ];
            self.calls_left -= 1;
            let raw = self.driver.call_inner(entry, &registers).map_err(|error| {
                self.driver
                    .last_fault
                    .take()
                    .unwrap_or_else(|| Fault::from(error))
            })?;
            if !returns_ref {
                return Ok(NativeObjectResult::Int(raw as u32 as i32));
            }
            if raw == 0 {
                return Ok(NativeObjectResult::Ref(None));
            }
            // Return may be a distinct local alias, including one promoted
            // from a nested frame. Resolve while the exact native floor lives.
            for id in std::iter::once(receiver).chain(argument) {
                if self
                    .driver
                    .jni
                    .owned_instance_matches(raw, &self.identities[&id], owner)?
                {
                    return Ok(NativeObjectResult::Ref(Some(id)));
                }
            }
            Err(Fault::Service(
                "JNI instance return is not an exact input identity",
            ))
        })();
        let ended = self.driver.jni.end_owned_instance();
        match (outcome, ended) {
            (Ok(v), Ok(())) => Ok(v),
            (Err(call), Err(cleanup)) => Err(Fault::NativeBoundaryCleanup {
                call: Box::new(call),
                cleanup: Box::new(cleanup),
            }),
            (Err(e), Ok(())) | (Ok(_), Err(e)) => Err(e),
        }
    }
    pub fn jni_calls(&self) -> u64 {
        self.driver.jni.calls
    }
    pub fn finish(mut self) -> Result<(), Fault> {
        self.identities.clear();
        self.driver.finish_process().map(|_| ())
    }
}
