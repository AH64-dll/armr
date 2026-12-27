//! In-memory SharedPreferences per runtime. Each Editor stages a last-write-
//! wins set independently of other editors on the same preference file.
use super::{
    dispatch::{Call, Reply},
    reference::{assignable, normalize},
};
use std::collections::HashMap;
type Result<T> = std::result::Result<T, &'static str>;
pub const FILE: &str = "android/content/SharedPreferences";
pub const EDITOR: &str = "android/content/SharedPreferences$Editor";
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Int(u32),
    Long(u64),
    Boolean(bool),
    Text(Vec<u8>),
}
#[derive(Default)]
struct Edits {
    clear: bool,
    changes: HashMap<Vec<u8>, Option<Value>>,
}
#[derive(Default)]
pub struct Preferences {
    files: HashMap<Vec<u8>, HashMap<Vec<u8>, Value>>,
    pending: HashMap<u64, Edits>,
}
impl Preferences {
    pub fn discard(&mut self, id: u64) {
        self.pending.remove(&id);
    }
    fn read(&self, file: &[u8], key: &[u8]) -> Option<&Value> {
        self.files.get(file)?.get(key)
    }
    fn publish(&mut self, id: u64, file: &[u8]) {
        let Some(edits) = self.pending.remove(&id) else {
            return;
        };
        let values = self.files.entry(file.into()).or_default();
        // Android always clears first, including writes queued before clear().
        if edits.clear {
            values.clear();
        }
        for (key, value) in edits.changes {
            if let Some(v) = value {
                values.insert(key, v);
            } else {
                values.remove(&key);
            }
        }
    }
}

impl Call<'_> {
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
        if name == "getSharedPreferences" && kind == 0 && sig.starts_with("(Ljava/lang/String;I)L")
        {
            if !assignable(ty, "android/content/Context") {
                return Err("invalid preferences context");
            }
            let file = self.string(arg(0)?)?;
            if file.is_empty() || arg(1)? as u32 != 0 {
                return Err("invalid preference name or mode");
            }
            return Ok(Object("Landroid/content/SharedPreferences;", file.into()));
        }
        let id = receiver.identity;
        let file = self.store.text(id);
        if ty == FILE && class == FILE {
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
            let key = || self.string(arg(0)?);
            let prefs = self
                .store
                .preferences
                .lock()
                .map_err(|_| "preferences unavailable")?;
            return Ok(match (kind, name, sig) {
                (3, "contains", "(Ljava/lang/String;)Z") => {
                    Bits(prefs.read(file, key()?).is_some().into())
                }
                (1, "getInt", "(Ljava/lang/String;I)I") => Bits(match prefs.read(file, key()?) {
                    Some(Value::Int(n)) => *n as u64,
                    _ => arg(1)? as u32 as u64,
                }),
                (2, "getLong", "(Ljava/lang/String;J)J") => Bits(match prefs.read(file, key()?) {
                    Some(Value::Long(n)) => *n,
                    _ => arg(1)?,
                }),
                (3, "getBoolean", "(Ljava/lang/String;Z)Z") => {
                    Bits(match prefs.read(file, key()?) {
                        Some(Value::Boolean(v)) => (*v).into(),
                        _ => u64::from(arg(1)? as u8 != 0),
                    })
                }
                (0, "getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                    match prefs.read(file, key()?) {
                        Some(Value::Text(s)) => String(s.clone()),
                        _ => {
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
        let mut prefs = self
            .store
            .preferences
            .lock()
            .map_err(|_| "preferences unavailable")?;
        if matches!(
            (kind, name, sig),
            (6, "apply", "()V") | (3, "commit", "()Z")
        ) {
            prefs.publish(id, file);
            return Ok(Bits((kind == 3).into()));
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
        prefs
            .pending
            .entry(id)
            .or_default()
            .changes
            .insert(key.into(), value);
        Ok(LocalAlias(self.receiver))
    }
}
#[test]
fn editors_publish_independently_and_clear_before_writes() {
    let mut p = Preferences::default();
    for id in 1..=3 {
        p.pending
            .entry(id)
            .or_default()
            .changes
            .insert(b"k".to_vec(), Some(Value::Long(id)));
    }
    assert_eq!(p.read(b"file", b"k"), None);
    p.publish(2, b"file");
    p.discard(3);
    p.publish(3, b"file");
    assert_eq!(p.read(b"file", b"k"), Some(&Value::Long(2)));
    assert_eq!(p.read(b"other", b"k"), None);
    p.pending.get_mut(&1).unwrap().clear = true;
    p.publish(1, b"file");
    assert_eq!(p.read(b"file", b"k"), Some(&Value::Long(1)));
}
