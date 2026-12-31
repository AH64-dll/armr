//! Detached, read-only snapshots returned specifically by SharedPreferences.
//! No generic HashMap constructor, Java collections runtime or account state is
//! implied. Each iterator and entry has its own identity and owns an Arc to the
//! bounded snapshot even if the parent local reference is deleted.
use super::{Value, Values};
use crate::jni::{
    dispatch::{Call, Reply},
    reference::normalize,
};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

const MAP: &str = "java/util/Map";
const SET: &str = "java/util/Set";
const ITER: &str = "java/util/Iterator";
const ENTRY: &str = "java/util/Map$Entry";
const BOOL: &str = "java/lang/Boolean";
const FLOAT: &str = "java/lang/Float";

type Entries = Vec<(Vec<u8>, Value)>;
type Snapshot = Arc<Entries>;

enum Record {
    Map(Snapshot),
    Set(Snapshot, bool), // keys only, or entries
    Iter(Snapshot, bool, usize),
    Entry(Snapshot, usize),
    Bool(bool),
    Float(u32),
}

#[derive(Default)]
pub(super) struct Collections {
    records: HashMap<u64, Record>,
    roots: Vec<Weak<Entries>>,
}

fn reply(class: &'static str, source: u64, index: usize) -> Reply {
    Reply::PreferenceObject(class, source, index as u32)
}
fn lookup(data: &Snapshot, key: &[u8]) -> Option<usize> {
    data.binary_search_by(|(candidate, _)| candidate.as_slice().cmp(key))
        .ok()
}
fn value(data: &Snapshot, source: u64, index: usize) -> Reply {
    match &data[index].1 {
        Value::Int(n) => Reply::Object("Ljava/lang/Integer;", (*n as i32).to_string().into_bytes()),
        Value::Long(n) => Reply::Object("Ljava/lang/Long;", (*n as i64).to_string().into_bytes()),
        Value::Text(v) => Reply::String(v.clone()),
        Value::Boolean(_) => reply("Ljava/lang/Boolean;", source, index),
        Value::Float(_) => reply("Ljava/lang/Float;", source, index),
    }
}

pub(super) fn method_class(class: &str) -> bool {
    matches!(
        class,
        MAP | SET
            | ITER
            | ENTRY
            | BOOL
            | FLOAT
            | "java/lang/Number"
            | "java/lang/Iterable"
            | "java/util/Collection"
    )
}

impl Collections {
    pub(super) fn discard(&mut self, id: u64) {
        self.records.remove(&id);
    }

    pub(super) fn bind(
        &mut self,
        data: Option<&Values>,
        source: u64,
        dest: u64,
        class: &str,
        index: usize,
    ) -> bool {
        if source == dest || self.records.contains_key(&dest) || self.records.len() >= 8192 {
            return false;
        }
        let record = match class {
            MAP if index == 0 => {
                let Some(values) = data else {
                    return false;
                };
                self.roots.retain(|w| w.strong_count() > 0);
                // Every snapshot is <=1 MiB by the preference-store bound.
                if self.roots.len() >= 32 {
                    return false;
                }
                let snapshot: Snapshot =
                    Arc::new(values.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
                self.roots.push(Arc::downgrade(&snapshot));
                Record::Map(snapshot)
            }
            SET if index <= 1 => match self.records.get(&source) {
                Some(Record::Map(data)) => Record::Set(data.clone(), index == 1),
                _ => return false,
            },
            ITER if index == 0 => match self.records.get(&source) {
                Some(Record::Set(data, keys)) => Record::Iter(data.clone(), *keys, 0),
                _ => return false,
            },
            ENTRY => match self.records.get_mut(&source) {
                Some(Record::Iter(data, false, next)) if *next == index && index < data.len() => {
                    let result = Record::Entry(data.clone(), index);
                    *next += 1;
                    result
                }
                _ => return false,
            },
            BOOL | FLOAT => {
                let data = match self.records.get(&source) {
                    Some(Record::Map(data)) => data,
                    Some(Record::Entry(data, pos)) if *pos == index => data,
                    _ => return false,
                };
                match (data.get(index).map(|(_, v)| v), class) {
                    (Some(Value::Boolean(b)), BOOL) => Record::Bool(*b),
                    (Some(Value::Float(n)), FLOAT) => Record::Float(*n),
                    _ => return false,
                }
            }
            _ => return false,
        };
        self.records.insert(dest, record);
        true
    }

    pub(super) fn run(
        &mut self,
        call: &Call<'_>,
        kind: u32,
        class: &str,
        name: &str,
        sig: &str,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Option<Result<Reply, &'static str>> {
        if kind == 4 || !method_class(class) {
            return None;
        }
        let receiver = call.object(call.receiver).ok()?;
        let id = receiver.identity;
        let record = self.records.get_mut(&id)?;
        use Reply::*;
        let unsupported = || {
            Throw(
                "java/lang/UnsupportedOperationException",
                "unsupported operation on detached SharedPreferences snapshot",
            )
        };
        let key = || -> Result<Option<&[u8]>, &'static str> {
            let handle = arg(0)?;
            if handle == 0 {
                return Ok(None);
            }
            let obj = call.object(handle)?;
            let ty =
                std::str::from_utf8(&obj.payload.name).map_err(|_| "invalid snapshot key type")?;
            Ok((normalize(ty) == "java/lang/String").then(|| call.store.text(obj.identity)))
        };
        Some((|| {
            Ok(match record {
                Record::Map(data) if class == MAP => match (kind, name, sig) {
                    (1, "size", "()I") => Bits(data.len() as u64),
                    (3, "isEmpty", "()Z") => Bits(data.is_empty().into()),
                    (3, "containsKey", "(Ljava/lang/Object;)Z") => {
                        Bits(key()?.and_then(|k| lookup(data, k)).is_some().into())
                    }
                    (0, "get", "(Ljava/lang/Object;)Ljava/lang/Object;") => key()?
                        .and_then(|k| lookup(data, k))
                        .map_or(Bits(0), |i| value(data, id, i)),
                    (0, "entrySet", "()Ljava/util/Set;") => reply("Ljava/util/Set;", id, 0),
                    (0, "keySet", "()Ljava/util/Set;") => reply("Ljava/util/Set;", id, 1),
                    _ => unsupported(),
                },
                Record::Set(data, keys)
                    if matches!(class, SET | "java/util/Collection" | "java/lang/Iterable") =>
                {
                    match (kind, name, sig) {
                        (1, "size", "()I") => Bits(data.len() as u64),
                        (3, "isEmpty", "()Z") => Bits(data.is_empty().into()),
                        (0, "iterator", "()Ljava/util/Iterator;") => {
                            reply("Ljava/util/Iterator;", id, 0)
                        }
                        (3, "contains", "(Ljava/lang/Object;)Z") if *keys => {
                            Bits(key()?.and_then(|k| lookup(data, k)).is_some().into())
                        }
                        _ => unsupported(),
                    }
                }
                Record::Iter(data, keys, next) if class == ITER => match (kind, name, sig) {
                    (3, "hasNext", "()Z") => Bits((*next < data.len()).into()),
                    (0, "next", "()Ljava/lang/Object;") if *next >= data.len() => Throw(
                        "java/util/NoSuchElementException",
                        "preference iterator exhausted",
                    ),
                    (0, "next", "()Ljava/lang/Object;") if *keys => {
                        let result = String(data[*next].0.clone());
                        *next += 1;
                        result
                    }
                    (0, "next", "()Ljava/lang/Object;") => {
                        reply("Ljava/util/Map$Entry;", id, *next)
                    }
                    _ => unsupported(),
                },
                Record::Entry(data, index) if class == ENTRY => match (kind, name, sig) {
                    (0, "getKey", "()Ljava/lang/Object;") => String(data[*index].0.clone()),
                    (0, "getValue", "()Ljava/lang/Object;") => value(data, id, *index),
                    _ => unsupported(),
                },
                Record::Bool(b) if class == BOOL => match (kind, name, sig) {
                    (3, "booleanValue", "()Z") => Bits((*b).into()),
                    _ => unsupported(),
                },
                Record::Float(n) if matches!(class, FLOAT | "java/lang/Number") => {
                    match (kind, name, sig) {
                        (5, "floatValue", "()F") => Bits(*n as u64),
                        (2, "longValue", "()J") => Bits(f32::from_bits(*n) as i64 as u64),
                        (8, "doubleValue", "()D") => Bits(f64::from(f32::from_bits(*n)).to_bits()),
                        _ => unsupported(),
                    }
                }
                _ => return Err("declaring type does not match preference snapshot object"),
            })
        })())
    }
}
