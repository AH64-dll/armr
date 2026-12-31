//! Framework methods implemented directly against live JNI records.
//! An unmatched call falls through. A matched call with bad data fails.
use super::{
    arrays::Memory,
    handles::{Entry, GLOBAL_OBJECT, LOCAL_OBJECT},
    input_device, java_string,
    locals::Locals,
    members::Member,
    numbers,
    payload::{Payload, Store},
    reference::normalize,
    uri,
};
use crate::files::Files;
use armr_jni::abi::VaList;

pub enum Reply {
    Unmatched,
    Throw(&'static str, &'static str),
    Bits(u64),
    String(Vec<u8>),
    Object(&'static str, Vec<u8>),
    IntArray(Vec<u32>),
    LocalAlias(u64),
    ExtrasSnapshot(u64),
    PreferenceObject(&'static str, u64, u32),
}
type Result<T> = std::result::Result<T, &'static str>;
pub struct Call<'a> {
    pub store: &'a Store,
    pub thread: u64,
    pub locals: &'a Locals,
    pub files: Option<&'a Files>,
    pub receiver: u64,
    pub args: u64,
}
pub(super) fn argument(mem: &impl Memory, base: u64, index: usize) -> Result<u64> {
    let mut data = [0; 32];
    if base == 0 || !mem.read(base, &mut data) {
        return Err("invalid JNI argument list");
    }
    let mut bytes = data.chunks_exact(8);
    let mut next = || {
        bytes
            .next()
            .and_then(|b| b.try_into().ok())
            .map(u64::from_le_bytes)
            .ok_or("short JNI argument list")
    };
    let stack = next()?;
    let general_top = next()?;
    let vector_top = next()?;
    let offsets = next()?;
    let list = VaList {
        stack,
        general_top,
        vector_top,
        general_offset: offsets as i32,
        vector_offset: (offsets >> 32) as i32,
    };
    let at = list
        .general(index)
        .map_err(|_| "invalid JNI argument offset")?;
    let mut value = [0; 8];
    if !mem.read(at, &mut value) {
        return Err("unreadable JNI argument");
    }
    Ok(u64::from_le_bytes(value))
}
impl Call<'_> {
    fn owned(&self, handle: u64) -> bool {
        self.thread != 0 && self.locals.owner(handle) == self.thread
    }
    pub(super) fn object(&self, handle: u64) -> Result<&Entry<Payload>> {
        [LOCAL_OBJECT, GLOBAL_OBJECT]
            .iter()
            .filter(|&&k| k == GLOBAL_OBJECT || self.owned(handle))
            .find_map(|&k| self.store.handles.get(k, handle))
            .ok_or("invalid JNI object")
    }
    pub(super) fn string(&self, handle: u64) -> Result<&[u8]> {
        let object = self.object(handle)?;
        if !matches!(
            &object.payload.name[..],
            b"java/lang/String" | b"Ljava/lang/String;"
        ) {
            return Err("expected a JNI string");
        }
        Ok(self.store.text(object.identity))
    }
    pub fn run(&self, m: &Member, kind: u32, mem: &impl Memory) -> Result<Reply> {
        self.run_with_args(m, kind, mem, |i| argument(mem, self.args, i))
    }
    /// Existing Java implementations can consume typed, narrowed arguments
    /// decoded at a checked native entry point, without re-reading a va_list.
    pub(crate) fn run_with_args(
        &self,
        m: &Member,
        kind: u32,
        mem: &impl Memory,
        arg: impl Fn(usize) -> Result<u64> + Copy,
    ) -> Result<Reply> {
        use Reply::*;
        fn text(s: &[u8]) -> &str {
            std::str::from_utf8(s).unwrap_or("")
        }
        let class = text(&m.class_name);
        let class = normalize(class);
        let Ok(name) = std::str::from_utf8(&m.key.name) else {
            return Ok(Unmatched);
        };
        let Ok(sig) = std::str::from_utf8(&m.key.signature) else {
            return Ok(Unmatched);
        };
        if m.key.is_static != (kind == 4) {
            return Ok(Unmatched);
        }
        if let Some(result) = super::package_permissions::query(self, kind, class, name, sig, arg) {
            return result;
        }
        if let Some(result) = super::package_info::query(self, kind, class, name, sig, arg) {
            return result;
        }
        if let Some(result) = super::resources::query(self, kind, class, name, sig, arg) {
            return result;
        }
        // NewObjectV used to construct every File with an empty payload.
        // Other constructor families stay in their native dispatch path.
        if kind == 7 {
            return if class == "java/io/File" && name == "<init>" {
                super::file_constructor::construct(self, sig, arg)
            } else {
                Ok(Unmatched)
            };
        }
        if matches!(kind, 1..=3 | 5 | 6) && !self.store.events.is_empty() {
            if let Ok(receiver) = self.object(self.receiver) {
                if let Some(event) = self.store.events.get(&receiver.identity) {
                    return event.method(kind, name, sig, || arg(0)).map(Bits);
                }
            }
        }
        if super::bundle::class(class) {
            return self.bundle(kind, class, name, sig, arg);
        }
        if class == "android/content/IntentFilter" {
            return super::intent_filter::query(self, kind, name, sig, arg);
        }

        if let Some(reply) = self.preference_collection(kind, class, name, sig, arg) {
            return reply;
        }
        if let Some(reply) = self.preferences_float(m, kind, mem, false) {
            return reply;
        }
        if kind != 4
            && (matches!(class, super::preferences::FILE | super::preferences::EDITOR)
                || name == "getSharedPreferences"
                || (class == "java/lang/Object" && name == "putString"))
        {
            return self.preferences(kind, class, name, sig, arg);
        }
        if kind == 0 && super::context_dir::is_context(class) {
            if let Some(result) = super::broadcasts::register(self, name, sig, arg) {
                return result;
            }
            if let Some(dir) = super::context_dir::Dir::lookup(name, sig) {
                return super::context_dir::invoke(self, dir, arg);
            }
        }
        if class == "java/io/File" {
            let file_path = || {
                let receiver = self.object(self.receiver)?;
                if normalize(text(&receiver.payload.name)) != class {
                    return Err("invalid JNI File receiver");
                }
                Ok(self.store.text(receiver.identity))
            };
            if let Some(op) = super::file_path::Op::lookup(kind, name, sig) {
                return op.run(file_path()?, self.files.and_then(Files::guest_cwd));
            }
            if let Some(mutation) = super::file_mutation::Mutation::lookup(kind, name, sig) {
                return mutation.invoke(self, file_path()?, arg);
            }
            if let Some(query) = super::file_query::Query::lookup(kind, name, sig) {
                return Ok(Bits(query.get(self.files, file_path()?)));
            }
        }
        match (kind, class, name, sig) {
            (4, input_device::DEVICE, "getDeviceIds", "()[I") => {
                Ok(IntArray(vec![input_device::ID]))
            }
            (4, input_device::DEVICE, "getDevice", "(I)Landroid/view/InputDevice;") => {
                Ok(input_device::lookup(arg(0)? as u32))
            }
            (0 | 1 | 3, input_device::DEVICE, _, _) | (1 | 5, input_device::RANGE, _, _) => {
                let obj = self.object(self.receiver)?;
                if normalize(text(&obj.payload.name)) != class {
                    return Err("invalid input device receiver");
                }
                if class == input_device::DEVICE {
                    input_device::device(kind, name, sig, arg)
                } else {
                    input_device::range(self.store.text(obj.identity), kind, name, sig)
                }
            }

            (1, "java/lang/String", "length" | "hashCode", "()I")
            | (3, "java/lang/String", "isEmpty", "()Z") => {
                java_string::scalar(self.string(self.receiver)?, name)
                    .map(Bits)
                    .ok_or("invalid Java string")
            }
            (3, "java/lang/String", "equals", "(Ljava/lang/Object;)Z") => {
                let receiver = self.string(self.receiver)?;
                let other = arg(0)?;
                if other == 0 {
                    return Ok(Bits(0));
                }
                let entry = self
                    .store
                    .handles
                    .resolve(other, self.owned(other))
                    .ok_or("invalid String.equals argument")?;
                Ok(Bits(u64::from(
                    matches!(
                        &*entry.payload.name,
                        b"Ljava/lang/String;" | b"java/lang/String"
                    ) && self.object(other).is_ok()
                        && java_string::same(receiver, self.store.text(entry.identity))
                            .ok_or("invalid Java string equality operand")?,
                )))
            }

            (_, "java/lang/String", _, _) => java_string::method(self, kind, name, sig, arg),
            (0 | 1, "java/lang/CharSequence", "charAt" | "subSequence", _) => {
                if self.string(self.receiver).is_ok() {
                    java_string::method(self, kind, name, sig, arg)
                } else {
                    Ok(Unmatched)
                }
            }

            (4, "java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;")
            | (4, "java/lang/Long", "valueOf", "(J)Ljava/lang/Long;") => {
                let value = numbers::boxed(class, sig, arg(0)?).ok_or("invalid boxed number")?;
                Ok(if class == "java/lang/Integer" {
                    Object("Ljava/lang/Integer;", value)
                } else {
                    Object("Ljava/lang/Long;", value)
                })
            }
            (
                4,
                "android/net/Uri",
                "encode",
                "(Ljava/lang/String;)Ljava/lang/String;"
                | "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ) => {
                let source = arg(0)?;
                if source == 0 {
                    return Ok(Bits(0));
                }
                let allow = if sig == "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;" {
                    arg(1)?
                } else {
                    0
                };
                let extra = if allow == 0 {
                    &[][..]
                } else {
                    self.string(allow)?
                };
                Ok(String(
                    uri::encode(self.string(source)?, extra)
                        .ok_or("invalid or oversized encoded URI")?,
                ))
            }
            (_, "android/net/Uri", _, _) => uri::method(self, kind, name, sig, arg),
            (0..=2, "java/lang/Integer" | "java/lang/Long" | "java/lang/Number", _, _)
                if matches!(
                    (kind, name, sig),
                    (0, "toString", "()Ljava/lang/String;")
                        | (1, "intValue", "()I")
                        | (2, "longValue", "()J")
                ) =>
            {
                let obj = self.object(self.receiver)?;
                let ty = text(&obj.payload.name);
                let ty = normalize(ty);
                if class != "java/lang/Number" && class != ty {
                    return Err("boxed number receiver type mismatch");
                }
                let n = numbers::parse(ty, self.store.text(obj.identity))
                    .ok_or("invalid boxed number")?;
                Ok(match kind {
                    0 => String(n.to_string().into_bytes()),
                    1 => Bits(n as u32 as u64),
                    _ => Bits(n as u64),
                })
            }
            (0..=3 | 6, "android/content/Intent", _, _) => self.intent_extras(kind, name, sig, arg),
            (1 | 2, "java/io/File" | "android/os/StatFs" | "android/os/StatFsV", _, _)
                if sig == if kind == 1 { "()I" } else { "()J" } =>
            {
                let obj = self.object(self.receiver)?;
                if normalize(text(&obj.payload.name)) != class {
                    return Err("invalid storage receiver");
                }
                let path = std::str::from_utf8(self.store.text(obj.identity))
                    .map_err(|_| "invalid guest storage path")?;
                let Some(volume) = self
                    .files
                    .and_then(|f| f.mounted_volume(if path.is_empty() { "/data" } else { path }))
                else {
                    return Ok(Unmatched);
                };
                Ok(volume.get(class, name, sig).map_or(Unmatched, Bits))
            }
            _ => Ok(Unmatched),
        }
    }
}
