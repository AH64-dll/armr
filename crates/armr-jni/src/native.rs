//! Transactional RegisterNatives for guest AArch64 code only. Registration
//! is data: never call these addresses with the host ABI or give them to a JVM.
use crate::{
    abi::{method_signature, ReadGuest},
    dispatch::{cstr, DispatchError},
    vm::{Env, Error, Ref, ThreadKey, Vm},
};
use std::collections::BTreeMap;

pub const LIMIT: usize = 4096;
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct NativeHandle(u64);
#[derive(Debug)]
pub struct Binding<'a> {
    pub class: &'a str,
    pub name: &'a str,
    pub descriptor: &'a str,
    pub guest_pc: u64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindError {
    Vm(Error),
    Memory(DispatchError),
    BadCount,
    InvalidMethod,
    Duplicate,
    InvalidCode,
    Stale,
    Capacity,
}
#[derive(Debug)]
struct Entry {
    handle: NativeHandle,
    pc: u64,
    mapping_id: u64,
}
type Key = (String, String, String);
#[derive(Default)]
pub struct Natives {
    entries: BTreeMap<Key, Entry>,
}
/// Map identity must be nonzero and change whenever executable storage is
/// unmapped/reused. Read/write permission alone must not grant execution.
pub trait CodeMap {
    fn executable_identity(&self, aligned_guest_pc: u64) -> Option<u64>;
}

/// JNI dynamic-link names, following the VM's short-before-long search order.
/// The long spelling mangles only the parameter descriptor, not the return
/// type. RegisterNatives is checked separately before dynamic lookup.
/// https://docs.oracle.com/en/java/javase/17/docs/specs/jni/design.html
#[derive(Debug, PartialEq, Eq)]
pub struct ExportNames {
    pub short: String,
    pub long: String,
}

fn declaration(
    class: &str,
    name: &str,
    descriptor: &str,
    is_static: bool,
) -> Result<(), BindError> {
    if class.len() > 1024
        || name.is_empty()
        || name.len() > 1024
        || class.split('/').any(|part| {
            part.is_empty() || part.bytes().any(|c| matches!(c, 0 | b'.' | b';' | b'['))
        })
        || name
            .bytes()
            .any(|c| matches!(c, 0 | b'.' | b';' | b'[' | b'/' | b'<' | b'>'))
        || method_signature(descriptor, is_static).is_err()
    {
        return Err(BindError::InvalidMethod);
    }
    Ok(())
}

fn jni_escape(s: &str) -> Result<String, BindError> {
    use std::fmt::Write;
    let mut out = String::new();
    for unit in s.encode_utf16() {
        match unit {
            0x30..=0x39 | 0x41..=0x5a | 0x61..=0x7a => {
                // The JNI specification rejects a raw 0..3 following a
                // mangled underscore (or at the start of an escaped string).
                // Otherwise special escapes could name a different method.
                if (0x30..=0x33).contains(&unit) && (out.is_empty() || out.ends_with('_')) {
                    return Err(BindError::InvalidMethod);
                }
                out.push(char::from(unit as u8));
            }
            0x2f => out.push('_'),
            0x5f => out.push_str("_1"),
            0x3b => out.push_str("_2"),
            0x5b => out.push_str("_3"),
            _ => write!(&mut out, "_0{unit:04x}").map_err(|_| BindError::InvalidMethod)?,
        }
    }
    Ok(out)
}

pub fn export_names(
    class: &str,
    name: &str,
    descriptor: &str,
    is_static: bool,
) -> Result<ExportNames, BindError> {
    declaration(class, name, descriptor, is_static)?;
    let sig = method_signature(descriptor, is_static).map_err(|_| BindError::InvalidMethod)?;
    let short = format!("Java_{}_{}", jni_escape(class)?, jni_escape(name)?);
    let arguments = jni_escape(&sig.parameters.concat())?;
    Ok(ExportNames {
        long: format!("{short}__{arguments}"),
        short,
    })
}

/// Where a freshly resolved JNI call target came from. The caller must keep
/// the same guest class-loader scope, registration table and executable
/// mapping generation stable through the actual AArch64 guest call.
#[derive(Debug, PartialEq, Eq)]
pub enum NativeSource {
    Registered(NativeHandle),
    Exported(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedNative {
    pub source: NativeSource,
    pub guest_pc: u64,
    pub mapping_id: u64,
}

impl Natives {
    /// Resolve a *declared native method* in the current guest class-loader
    /// namespace. This table must be scoped to that loader; class text alone
    /// does not identify classes from distinct loaders. Registered methods
    /// take precedence. Only if absent, ask
    /// the caller's committed guest-only export scope for short then long.
    /// A selected but stale/non-executable target must fail, not silently
    /// fall back. Never supply host JVM or operating-system dlsym addresses.
    /// This result is for immediate dispatch under the same owner/mapping
    /// lifetime fence; it is not a cached execution capability.
    pub fn resolve_declaration(
        &self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        mut guest_export: impl FnMut(&str) -> Option<u64>,
        code: &impl CodeMap,
    ) -> Result<Option<ResolvedNative>, BindError> {
        declaration(class, name, descriptor, is_static)?;
        if let Some(entry) = self
            .entries
            .get(&(class.into(), name.into(), descriptor.into()))
        {
            if code.executable_identity(entry.pc) != Some(entry.mapping_id) {
                return Err(BindError::InvalidCode);
            }
            return Ok(Some(ResolvedNative {
                source: NativeSource::Registered(entry.handle),
                guest_pc: entry.pc,
                mapping_id: entry.mapping_id,
            }));
        }
        let names = export_names(class, name, descriptor, is_static)?;
        for symbol in [names.short, names.long] {
            if let Some(pc) = guest_export(&symbol) {
                if pc == 0 || pc % 4 != 0 {
                    return Err(BindError::InvalidCode);
                }
                let mapping_id = code
                    .executable_identity(pc)
                    .filter(|id| *id != 0)
                    .ok_or(BindError::InvalidCode)?;
                return Ok(Some(ResolvedNative {
                    source: NativeSource::Exported(symbol),
                    guest_pc: pc,
                    mapping_id,
                }));
            }
        }
        Ok(None)
    }

    /// Each little-endian, 24-byte guest record contains two string pointers
    /// and a guest function pointer. A rejected batch leaves all old entries.
    pub fn register(
        &mut self,
        vm: &Vm,
        caller: (ThreadKey, Env),
        class: Ref,
        records: (u64, i32),
        mem: &impl ReadGuest,
        code: &impl CodeMap,
    ) -> Result<(), BindError> {
        let owner = vm
            .class_name(caller.0, caller.1, class)
            .map_err(BindError::Vm)?;
        let mut batch = BTreeMap::new();
        for (name, signature, target) in decode(records, mem, |pc| {
            code.executable_identity(pc)
                .filter(|id| *id != 0)
                .map(|id| (pc, id))
                .ok_or(BindError::InvalidCode)
        })? {
            let key = (owner.to_string(), name, signature);
            batch.insert(key, target);
        }
        let additions = batch
            .keys()
            .filter(|k| !self.entries.contains_key(*k))
            .count();
        if additions > LIMIT - self.entries.len() {
            return Err(BindError::Capacity);
        }
        // Allocate all handles before committing. Every replacement receives
        // a fresh ID so cached handles cannot call an obsolete target.
        let mut staged = Vec::with_capacity(batch.len());
        for (key, (pc, mapping_id)) in batch {
            staged.push((
                key,
                Entry {
                    pc,
                    mapping_id,
                    handle: NativeHandle(crate::vm::fresh().map_err(BindError::Vm)?),
                },
            ));
        }
        self.entries.extend(staged);
        Ok(())
    }
    pub fn find(&self, class: &str, name: &str, descriptor: &str) -> Option<NativeHandle> {
        // Bounded input avoids copying untrusted arbitrary-length metadata.
        if class.len() > 1024 || name.len() > 1024 || descriptor.len() > 1024 {
            return None;
        }
        self.entries
            .get(&(class.into(), name.into(), descriptor.into()))
            .map(|e| e.handle)
    }
    /// Recheck executable mapping on resolution. The session must hold the
    /// same mapping generation stable through actual guest dispatch.
    pub fn resolve(
        &self,
        handle: NativeHandle,
        code: &impl CodeMap,
    ) -> Result<Binding<'_>, BindError> {
        let ((class, name, descriptor), e) = self
            .entries
            .iter()
            .find(|(_, e)| e.handle == handle)
            .ok_or(BindError::Stale)?;
        if code.executable_identity(e.pc) != Some(e.mapping_id) {
            return Err(BindError::InvalidCode);
        }
        Ok(Binding {
            class,
            name,
            descriptor,
            guest_pc: e.pc,
        })
    }
    pub fn unregister(
        &mut self,
        vm: &Vm,
        caller: (ThreadKey, Env),
        class: Ref,
    ) -> Result<(), BindError> {
        let class = vm
            .class_name(caller.0, caller.1, class)
            .map_err(BindError::Vm)?;
        self.entries.retain(|(name, _, _), _| name != class);
        Ok(())
    }
}

/// Decode a bounded LP64 table in registration order. These addresses are
/// metadata only. Execution requires independent mapping checks by the caller.
pub fn read_records(
    records: (u64, i32),
    mem: &impl ReadGuest,
) -> Result<Vec<(String, String, u64)>, BindError> {
    decode(records, mem, Ok)
}

fn decode<T>(
    records: (u64, i32),
    mem: &impl ReadGuest,
    validate: impl Fn(u64) -> Result<T, BindError>,
) -> Result<Vec<(String, String, T)>, BindError> {
    let (table, count) = records;
    let total = usize::try_from(count)
        .ok()
        .filter(|n| *n <= LIMIT)
        .ok_or(BindError::BadCount)?;
    let mut batch = Vec::with_capacity(total);
    let mut seen = std::collections::BTreeSet::new();
    for index in 0..total {
        let at = table
            .checked_add((index * 24) as u64)
            .ok_or(BindError::Memory(DispatchError::BadAddress))?;
        let mut data = [0u8; 24];
        if table == 0 || at.checked_add(23).is_none() || !mem.read(at, &mut data) {
            return Err(BindError::Memory(DispatchError::BadAddress));
        }
        let word = |n: usize| u64::from_le_bytes(data[n..n + 8].try_into().expect("record layout"));
        let text = |a: u64| {
            String::from_utf8(cstr(mem, a, 1024).map_err(BindError::Memory)?)
                .map_err(|_| BindError::InvalidMethod)
        };
        let name = text(word(0))?;
        let signature = text(word(8))?;
        let pc = word(16);
        if name.is_empty()
            || name
                .bytes()
                .any(|v| matches!(v, b'.' | b';' | b'[' | b'/' | b'<' | b'>'))
            || method_signature(&signature, true).is_err()
        {
            return Err(BindError::InvalidMethod);
        }
        if pc == 0 || pc % 4 != 0 {
            return Err(BindError::InvalidCode);
        }
        let target = validate(pc)?;
        if !seen.insert((name.clone(), signature.clone())) {
            return Err(BindError::Duplicate);
        }
        batch.push((name, signature, target));
    }
    Ok(batch)
}

#[cfg(test)]
mod export_tests {
    use super::*;

    #[test]
    fn jni_short_long_unicode_and_overload_names() {
        assert_eq!(
            export_names(
                "arc/freetype/FreeType$Bitmap",
                "getBuffer",
                "(J)Ljava/nio/ByteBuffer;",
                true
            )
            .unwrap(),
            ExportNames {
                short: "Java_arc_freetype_FreeType_00024Bitmap_getBuffer".into(),
                long: "Java_arc_freetype_FreeType_00024Bitmap_getBuffer__J".into(),
            }
        );
        let names =
            export_names("pkg/Thing_猫", "x💧", "([[I[Ljava/lang/String;)V", false).unwrap();
        assert_eq!(names.short, "Java_pkg_Thing_1_0732b_x_0d83d_0dca7");
        assert_eq!(
            names.long,
            "Java_pkg_Thing_1_0732b_x_0d83d_0dca7___3_3I_3Ljava_lang_String_2"
        );
        assert_eq!(
            export_names("pkg/Thing", "call", "()V", true).unwrap().long,
            "Java_pkg_Thing_call__"
        );
        for (class, method, sig) in [
            ("pkg/1Type", "call", "()V"),
            ("pkg/Type", "2method", "()V"),
            ("pkg/Type", "call", "(Lpkg/3Type;)V"),
            ("pkg//Type", "call", "()V"),
            ("pkg/Type", "<init>", "()V"),
            ("pkg/Type", "call", "(I)Vgarbage"),
        ] {
            assert_eq!(
                export_names(class, method, sig, true),
                Err(BindError::InvalidMethod)
            );
        }
    }

    struct Map;
    impl CodeMap for Map {
        fn executable_identity(&self, pc: u64) -> Option<u64> {
            match pc {
                0x1000 => Some(11),
                0x2000 => Some(22),
                _ => None,
            }
        }
    }

    #[test]
    fn registered_first_then_scope_short_before_long_and_fail_closed() {
        let mut reg = Natives::default();
        let (class, name, descriptor) = ("pkg/Type", "call", "(I)J");
        let names = export_names(class, name, descriptor, true).unwrap();
        let mut asked = Vec::new();
        let chosen = reg
            .resolve_declaration(
                class,
                name,
                descriptor,
                true,
                |symbol| {
                    asked.push(symbol.to_owned());
                    Some(if symbol == names.short {
                        0x1000
                    } else {
                        0x2000
                    })
                },
                &Map,
            )
            .unwrap()
            .unwrap();
        assert_eq!(asked, [names.short.clone()]);
        assert_eq!(chosen.guest_pc, 0x1000);
        assert_eq!(chosen.mapping_id, 11);
        asked.clear();
        let chosen = reg
            .resolve_declaration(
                class,
                name,
                descriptor,
                true,
                |symbol| {
                    asked.push(symbol.to_owned());
                    (symbol == names.long).then_some(0x2000)
                },
                &Map,
            )
            .unwrap()
            .unwrap();
        assert_eq!(asked, [names.short.clone(), names.long.clone()]);
        assert_eq!(chosen.source, NativeSource::Exported(names.long));
        assert_eq!(chosen.mapping_id, 22);
        asked.clear();
        assert_eq!(
            reg.resolve_declaration(
                class,
                name,
                descriptor,
                true,
                |symbol| {
                    asked.push(symbol.to_owned());
                    Some(0x1234)
                },
                &Map
            ),
            Err(BindError::InvalidCode)
        );
        assert_eq!(asked, [names.short]);
        let key = (class.to_owned(), name.to_owned(), descriptor.to_owned());
        reg.entries.insert(
            key.clone(),
            Entry {
                handle: NativeHandle(5),
                pc: 0x2000,
                mapping_id: 22,
            },
        );
        let chosen = reg
            .resolve_declaration(
                class,
                name,
                descriptor,
                true,
                |_| panic!("registered method must not look up exports"),
                &Map,
            )
            .unwrap()
            .unwrap();
        assert_eq!(chosen.source, NativeSource::Registered(NativeHandle(5)));
        reg.entries.get_mut(&key).unwrap().mapping_id = 99;
        assert_eq!(
            reg.resolve_declaration(
                class,
                name,
                descriptor,
                true,
                |_| panic!("invalid registered method must not fall back"),
                &Map
            ),
            Err(BindError::InvalidCode)
        );
    }
}
