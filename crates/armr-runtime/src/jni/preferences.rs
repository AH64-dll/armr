//! SharedPreferences per runtime. Each Editor stages a last-write-wins set.
//! Publish the supported scalar types to the mounted game's private data dir.
//! Apply writes synchronously in this compatibility slice (no background
//! Android lifecycle queue); never report commit success for volatile state.
use super::{
    arrays::Memory,
    dispatch::{Call, Reply},
    members::Member,
    reference::{assignable, normalize},
};
use std::collections::{BTreeMap, HashMap};
mod collections;
mod disk;
type Result<T> = std::result::Result<T, &'static str>;
pub const FILE: &str = "android/content/SharedPreferences";
pub const EDITOR: &str = "android/content/SharedPreferences$Editor";
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Int(u32),
    Long(u64),
    Boolean(bool),
    Text(Vec<u8>),
    Float(u32),
}
type Values = BTreeMap<Vec<u8>, Value>;
#[derive(Default)]
struct Edits {
    clear: bool,
    changes: HashMap<Vec<u8>, Option<Value>>,
    size: usize,
}
impl Edits {
    fn insert(&mut self, key: Vec<u8>, value: Option<Value>) -> Result<()> {
        fn size(key: &[u8], value: &Option<Value>) -> usize {
            9 + key.len()
                + match value {
                    Some(Value::Text(text)) => text.len(),
                    _ => 8,
                }
        }
        let existing = self.changes.get(&key);
        if key.len() > disk::KEY
            || !disk::valid_string(&key)
            || matches!(&value, Some(Value::Text(text)) if text.len() > disk::TEXT || !disk::valid_string(text))
            || (existing.is_none() && self.changes.len() >= disk::COUNT)
        {
            return Err("preference edit exceeds supported size");
        }
        let next = self.size - existing.map_or(0, |v| size(&key, v)) + size(&key, &value);
        if next > disk::LIMIT {
            return Err("preference editor exceeds supported size");
        }
        self.size = next;
        self.changes.insert(key, value);
        Ok(())
    }
}
#[derive(Default)]
pub struct Preferences {
    files: HashMap<Vec<u8>, Values>,
    pending: HashMap<u64, Edits>,
    collections: collections::Collections,
}
impl Preferences {
    pub fn discard(&mut self, id: u64) {
        self.pending.remove(&id);
        self.collections.discard(id);
    }

    /// Under the native VM lock, bind a newly allocated snapshot reference to
    /// its source identity. The returned map/set/iterator owns no raw guest pointers.
    pub(crate) fn bind_collection(
        &mut self,
        source: u64,
        dest: u64,
        class: &str,
        index: usize,
        source_text: &[u8],
    ) -> bool {
        self.collections
            .bind(self.files.get(source_text), source, dest, class, index)
    }
    fn load(&mut self, file: &[u8], backing: Option<disk::Backing<'_>>) -> Result<()> {
        if self.files.contains_key(file) {
            return Ok(());
        }
        if disk::filename(file).is_none() || self.files.len() >= 64 {
            return Err("unsupported preference file count or name");
        }
        let values = backing
            .map(|b| b.load(file))
            .transpose()
            .map_err(|_| "could not load existing preferences")?
            .unwrap_or_default();
        self.files.insert(file.into(), values);
        Ok(())
    }
    fn read(&self, file: &[u8], key: &[u8]) -> Option<&Value> {
        self.files.get(file)?.get(key)
    }
    fn publish(&mut self, id: u64, file: &[u8], backing: Option<disk::Backing<'_>>) -> bool {
        let Some(values) = self.files.get_mut(file) else {
            return false;
        };
        let mut next = values.clone();
        if let Some(edits) = self.pending.remove(&id) {
            if edits.clear {
                next.clear();
            }
            for (key, value) in edits.changes {
                if let Some(v) = value {
                    next.insert(key, v);
                } else {
                    next.remove(&key);
                }
            }
        }
        let Some(bytes) = disk::pack(&next) else {
            return false;
        };
        // Android publishes the in-memory edit before disk acknowledgement.
        *values = next;
        backing.is_some_and(|b| b.publish(file, &bytes).is_ok())
    }
}

struct Reader<'a, M>(&'a M);
impl<M: Memory> armr_jni::abi::ReadGuest for Reader<'_, M> {
    fn read(&self, at: u64, bytes: &mut [u8]) -> bool {
        self.0.read(at, bytes)
    }
}
impl Call<'_> {
    // Only the two exact preference overloads use a floating argument.
    // V/direct decode promoted C double from the SIMD/overflow bank, while
    // A form must read the literal jvalue float bits from its argument array.
    pub(crate) fn preferences_float(
        &self,
        member: &Member,
        kind: u32,
        mem: &impl Memory,
        a_form: bool,
    ) -> Option<Result<Reply>> {
        if member.key.is_static {
            return None;
        }
        let class = normalize(std::str::from_utf8(&member.class_name).ok()?);
        let name = std::str::from_utf8(&member.key.name).ok()?;
        let sig = std::str::from_utf8(&member.key.signature).ok()?;
        if !matches!(
            (kind, class, name, sig),
            (5, FILE, "getFloat", "(Ljava/lang/String;F)F")
                | (
                    0,
                    EDITOR,
                    "putFloat",
                    "(Ljava/lang/String;F)Landroid/content/SharedPreferences$Editor;"
                )
        ) {
            return None;
        }
        Some((|| {
            use armr_jni::abi::{method_signature, read_jvalues, read_varargs};
            let signature = method_signature(sig, false)
                .map_err(|_| "invalid floating preference signature")?;
            let args = if a_form {
                read_jvalues(&Reader(mem), self.args, &signature)
            } else {
                read_varargs(&Reader(mem), self.args, &signature)
            }
            .map_err(|_| "invalid floating preference arguments")?;
            self.preferences(kind, class, name, sig, |index| {
                args.get(index)
                    .map(|v| v.bits)
                    .ok_or("missing floating preference argument")
            })
        })())
    }
}
impl Call<'_> {
    pub(super) fn preference_collection(
        &self,
        kind: u32,
        class: &str,
        name: &str,
        sig: &str,
        arg: impl Fn(usize) -> Result<u64>,
    ) -> Option<Result<Reply>> {
        if kind == 4 || !collections::method_class(class) {
            return None;
        }
        let mut prefs = match self.store.preferences.lock() {
            Ok(state) => state,
            Err(_) => return Some(Err("preferences unavailable")),
        };
        prefs.collections.run(self, kind, class, name, sig, arg)
    }
    pub(super) fn preferences(
        &self,
        kind: u32,
        class: &str,
        name: &str,
        sig: &str,
        arg: impl Fn(usize) -> Result<u64>,
    ) -> Result<Reply> {
        use Reply::*;
        let receiver = self.object(self.receiver)?;
        let ty = normalize(
            std::str::from_utf8(&receiver.payload.name)
                .map_err(|_| "invalid preference receiver")?,
        );
        let backing = self
            .files
            .zip(self.store.package.name())
            .map(|(files, package)| disk::Backing { files, package });
        let mut prefs = self
            .store
            .preferences
            .lock()
            .map_err(|_| "preferences unavailable")?;
        if name == "getSharedPreferences"
            && kind == 0
            && sig == "(Ljava/lang/String;I)Landroid/content/SharedPreferences;"
        {
            if !assignable(ty, "android/content/Context") {
                return Err("invalid preferences context");
            }
            let file = self.string(arg(0)?)?;
            if disk::filename(file).is_none() || arg(1)? as u32 != 0 {
                return Ok(Throw(
                    "java/lang/IllegalArgumentException",
                    "unsupported preference name or mode",
                ));
            }
            if prefs.load(file, backing).is_err() {
                // A corrupt or inaccessible existing snapshot is not an empty
                // preference file; never overwrite it through an ordinary edit.
                return Ok(Throw(
                    "java/lang/IllegalStateException",
                    "could not open preferences",
                ));
            }
            return Ok(Object("Landroid/content/SharedPreferences;", file.into()));
        }
        let id = receiver.identity;
        let file = self.store.text(id);
        if ty == FILE && class == FILE {
            if prefs.load(file, backing).is_err() {
                return Ok(Throw(
                    "java/lang/IllegalStateException",
                    "could not open preferences",
                ));
            }
            if kind == 0
                && name == "edit"
                && matches!(
                    sig,
                    "()Landroid/content/SharedPreferences$Editor;" | "()Ljava/lang/Object;"
                )
            {
                return Ok(Object(
                    "Landroid/content/SharedPreferences$Editor;",
                    file.into(),
                ));
            }
            if (kind, name, sig) == (0, "getAll", "()Ljava/util/Map;") {
                return Ok(PreferenceObject("Ljava/util/Map;", id, 0));
            }
            let key = || self.string(arg(0)?);
            return Ok(match (kind, name, sig) {
                (3, "contains", "(Ljava/lang/String;)Z") => {
                    Bits(prefs.read(file, key()?).is_some().into())
                }
                (1, "getInt", "(Ljava/lang/String;I)I") => Bits(match prefs.read(file, key()?) {
                    Some(Value::Int(n)) => *n as u64,
                    None => arg(1)? as u32 as u64,
                    Some(_) => {
                        return Ok(Throw(
                            "java/lang/ClassCastException",
                            "preference is not int",
                        ))
                    }
                }),
                (2, "getLong", "(Ljava/lang/String;J)J") => Bits(match prefs.read(file, key()?) {
                    Some(Value::Long(n)) => *n,
                    None => arg(1)?,
                    Some(_) => {
                        return Ok(Throw(
                            "java/lang/ClassCastException",
                            "preference is not long",
                        ))
                    }
                }),
                (3, "getBoolean", "(Ljava/lang/String;Z)Z") => {
                    Bits(match prefs.read(file, key()?) {
                        Some(Value::Boolean(v)) => (*v).into(),
                        None => u64::from(arg(1)? as u8 != 0),
                        Some(_) => {
                            return Ok(Throw(
                                "java/lang/ClassCastException",
                                "preference is not boolean",
                            ))
                        }
                    })
                }
                (5, "getFloat", "(Ljava/lang/String;F)F") => Bits(match prefs.read(file, key()?) {
                    Some(Value::Float(n)) => *n as u64,
                    None => arg(1)? as u32 as u64,
                    Some(_) => {
                        return Ok(Throw(
                            "java/lang/ClassCastException",
                            "preference is not float",
                        ))
                    }
                }),
                (0, "getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                    match prefs.read(file, key()?) {
                        Some(Value::Text(s)) => String(s.clone()),
                        Some(_) => {
                            return Ok(Throw(
                                "java/lang/ClassCastException",
                                "preference is not string",
                            ))
                        }
                        None => {
                            let default = arg(1)?;
                            if default == 0 {
                                Bits(0)
                            } else {
                                String(self.string(default)?.into())
                            }
                        }
                    }
                }
                _ => Unmatched,
            });
        }
        if ty != EDITOR
            || (class != EDITOR && !(class == "java/lang/Object" && name == "putString"))
        {
            return Ok(Unmatched);
        }
        if prefs.load(file, backing).is_err() {
            return Ok(Throw(
                "java/lang/IllegalStateException",
                "could not open preferences",
            ));
        }
        if matches!(
            (kind, name, sig),
            (6, "apply", "()V") | (3, "commit", "()Z")
        ) {
            let saved = prefs.publish(id, file, backing);
            if !saved && kind == 6 {
                // apply() is void. Keep the in-memory change when disk is
                // unavailable, but do not pretend to have saved it.
                crate::log("ARMR preference apply could not persist");
            }
            return Ok(Bits(u64::from(kind == 3 && saved)));
        }
        let Some((params, ret)) = sig.split_once(')') else {
            return Ok(Unmatched);
        };
        if kind != 0
            || !matches!(
                ret,
                "Landroid/content/SharedPreferences$Editor;" | "Ljava/lang/Object;"
            )
        {
            return Ok(Unmatched);
        }
        let value = match (name, params) {
            ("clear", "(") => {
                prefs.pending.entry(id).or_default().clear = true;
                return Ok(LocalAlias(self.receiver));
            }
            ("remove", "(Ljava/lang/String;") => None,
            ("putInt", "(Ljava/lang/String;I") => Some(Value::Int(arg(1)? as u32)),
            ("putLong", "(Ljava/lang/String;J") => Some(Value::Long(arg(1)?)),
            ("putFloat", "(Ljava/lang/String;F") => Some(Value::Float(arg(1)? as u32)),
            ("putBoolean", "(Ljava/lang/String;Z") => Some(Value::Boolean(arg(1)? as u8 != 0)),
            ("putString", "(Ljava/lang/String;Ljava/lang/String;") => {
                let handle = arg(1)?;
                if handle == 0 {
                    None
                } else {
                    Some(Value::Text(self.string(handle)?.into()))
                }
            }
            _ => return Ok(Unmatched),
        };
        let key = self.string(arg(0)?)?;
        if prefs
            .pending
            .entry(id)
            .or_default()
            .insert(key.into(), value)
            .is_err()
        {
            return Ok(Throw(
                "java/lang/IllegalStateException",
                "preference editor exceeds supported size",
            ));
        }
        Ok(LocalAlias(self.receiver))
    }
}
#[test]
fn editors_publish_independently_and_clear_before_writes() {
    let mut p = Preferences::default();
    p.load(b"file", None).unwrap();
    for id in 1..=3 {
        p.pending
            .entry(id)
            .or_default()
            .insert(b"k".to_vec(), Some(Value::Long(id)))
            .unwrap();
    }
    assert_eq!(p.read(b"file", b"k"), None);
    assert!(!p.publish(2, b"file", None));
    p.discard(3);
    assert!(!p.publish(3, b"file", None));
    assert_eq!(p.read(b"file", b"k"), Some(&Value::Long(2)));
    assert_eq!(p.read(b"other", b"k"), None);
    p.pending.get_mut(&1).unwrap().clear = true;
    assert!(!p.publish(1, b"file", None));
    assert_eq!(p.read(b"file", b"k"), Some(&Value::Long(1)));
}
