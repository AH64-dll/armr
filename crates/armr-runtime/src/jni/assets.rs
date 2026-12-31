//! Exact Android asset-stream methods. An InputStream's identity owns its
//! cursor; Scanners retain the same cursor, even after the input local dies.
use super::{
    arrays::Memory,
    dispatch::{Call, Reply},
    members::Member,
    reference,
    stateful::Session,
};
use crate::files::java_asset::{JavaAsset, JavaDescriptor};
use std::{
    collections::HashMap,
    io::Read,
    sync::{Arc, Mutex},
};
type Stream = Arc<Mutex<Option<JavaAsset>>>;
struct Scanner {
    stream: Stream,
    delimiter: bool,
    closed: bool,
}
type SharedDescriptor = Arc<Mutex<JavaDescriptor>>;
struct DescriptorOwner {
    child: Option<u64>,
    length: u64,
    value: SharedDescriptor,
}
#[derive(Default)]
pub(crate) struct State {
    descriptors: HashMap<u64, DescriptorOwner>,
    file_descriptors: HashMap<u64, SharedDescriptor>,
    streams: HashMap<u64, Stream>,
    scanners: HashMap<u64, Scanner>,
}
impl State {
    pub(super) fn player_descriptor(&self, id: u64, file: bool) -> Option<JavaDescriptor> {
        let shared = if file {
            self.file_descriptors.get(&id)?
        } else {
            &self.descriptors.get(&id)?.value
        };
        let guard = shared.lock().ok()?;
        guard.valid().then(|| guard.clone())
    }

    pub fn discard(&mut self, id: u64) {
        self.descriptors.remove(&id);
        self.file_descriptors.remove(&id);
        self.streams.remove(&id);
        self.scanners.remove(&id);
    }
}
const MANAGER: &str = "android/content/res/AssetManager";
const FD: &str = "java/io/FileDescriptor";
const DESCRIPTOR: &str = "android/content/res/AssetFileDescriptor";
const INPUT: &str = "java/io/InputStream";
const SCANNER: &str = "java/util/Scanner";
const IO: Reply = Reply::Throw("java/io/IOException", "Asset stream unavailable");
const NULL: Reply = Reply::Throw("java/lang/NullPointerException", "Missing argument");
const STATE: Reply = Reply::Throw("java/lang/IllegalStateException", "Scanner closed");
const RANGE: Reply = Reply::Throw(
    "java/lang/IndexOutOfBoundsException",
    "Invalid byte array range",
);
const END: u64 = u32::MAX as u64;
const MAX_CHUNK: usize = 16 << 20;
type Result<T> = std::result::Result<T, &'static str>;
impl<M: Memory> Session<'_, M> {
    fn new_object(&mut self, ty: &str) -> Result<u64> {
        reference::local_object(
            self.store,
            self.locals,
            self.heap,
            self.thread,
            self.method,
            ty,
        )
        .ok_or("asset JNI object allocation failed")
    }
    fn asset_names(&mut self, names: Vec<String>) -> Reply {
        use super::{
            handles::{Entry, LOCAL_OBJECT},
            objects::Element,
            payload::Payload,
        };
        const OOM: Reply =
            Reply::Throw("java/lang/OutOfMemoryError", "Asset name array unavailable");
        const ARRAY: &str = "[Ljava/lang/String;";
        const STRING: &str = "Ljava/lang/String;";
        if !self.locals.ensure(self.thread, 1) {
            return OOM;
        }
        let mut children = Vec::new();
        if children.try_reserve_exact(names.len()).is_err() {
            return OOM;
        }
        let Some(array) = self.new_object(ARRAY).ok() else {
            return OOM;
        };
        let result = (|| {
            if !self.arrays.objects.create(array, ARRAY, names.len(), None) {
                return None;
            }
            for (i, name) in names.iter().enumerate() {
                let value = armr_jni::text::JavaString::from_storage(name.as_bytes())
                    .ok()?
                    .modified_utf8();
                let h = reference::allocate(self.heap, 2, STRING, &value)?;
                children.push(h);
                self.store.put(
                    LOCAL_OBJECT,
                    h,
                    Entry {
                        identity: h,
                        backend: 0,
                        payload: Payload {
                            method: self.method,
                            name: STRING.as_bytes().into(),
                        },
                    },
                    &value,
                )?;
                if !self.arrays.objects.set(
                    array,
                    i,
                    Some(Element {
                        class: false,
                        identity: h,
                        method: self.method,
                        ty: STRING.into(),
                        value,
                    }),
                ) {
                    return None;
                }
            }
            Some(())
        })();
        if result.is_some() {
            // Child identities are retained by the array, not by a hidden local
            // frame. Pin their guest identity blocks like ordinary JNI aliases.
            for child in children {
                self.store.handles.remove(LOCAL_OBJECT, child, true);
            }
            return Reply::Bits(array);
        }
        self.arrays.objects.remove(array);
        for child in children {
            // Keep already-retained identities pinned until teardown; the
            // array's pending reclaim list may still mention them.
            if !self.store.handles.remove(LOCAL_OBJECT, child, true) {
                let _ = self.heap.write().release(child, false);
            }
            self.store.reclaim(child);
        }
        self.locals.forget(array);
        self.store.handles.remove(LOCAL_OBJECT, array, false);
        self.store.reclaim(array);
        let _ = self.heap.write().release(array, false);
        OOM
    }
    pub(super) fn asset(
        &mut self,
        m: &Member,
        kind: u32,
        arg: impl Fn(usize) -> Result<u64>,
    ) -> Result<Reply> {
        use Reply::*;
        let class = reference::normalize(std::str::from_utf8(&m.class_name).unwrap_or(""));
        if !matches!(class, MANAGER | INPUT | SCANNER | DESCRIPTOR | FD) || m.key.is_static {
            return Ok(Unmatched);
        }
        let name = std::str::from_utf8(&m.key.name).unwrap_or("");
        let sig = std::str::from_utf8(&m.key.signature).unwrap_or("");
        if self.thread == 0 {
            return Err("asset call has no attached thread");
        }
        let call = Call {
            store: self.store,
            thread: self.thread,
            locals: self.locals,
            files: self.files,
            receiver: self.receiver,
            args: self.args,
        };
        if kind == 7
            && class == SCANNER
            && name == "<init>"
            && matches!(
                sig,
                "(Ljava/io/InputStream;)V" | "(Ljava/io/InputStream;Ljava/lang/String;)V"
            )
        {
            let r = arg(0)?;
            if r == 0 {
                return Ok(NULL);
            }
            let id = call.object(r)?.identity;
            let stream = self
                .store
                .assets
                .streams
                .get(&id)
                .cloned()
                .ok_or("Scanner requires an asset InputStream")?;
            if sig.contains("Ljava/lang/String;") {
                let ch = arg(1)?;
                if ch == 0 {
                    return Ok(NULL);
                }
                let charset = call.string(ch)?;
                if !charset.eq_ignore_ascii_case(b"UTF-8") && !charset.eq_ignore_ascii_case(b"UTF8")
                {
                    return Ok(Throw(
                        "java/lang/IllegalArgumentException",
                        "Only UTF-8 asset Scanner is supported",
                    ));
                }
            }
            let h = self.new_object("Ljava/util/Scanner;")?;
            self.store.assets.scanners.insert(
                h,
                Scanner {
                    stream,
                    delimiter: false,
                    closed: false,
                },
            );
            return Ok(Bits(h));
        }
        if !matches!(kind, 0..=3 | 6) {
            return Ok(Unmatched);
        }
        let obj = call.object(self.receiver)?;
        if reference::normalize(std::str::from_utf8(&obj.payload.name).unwrap_or("")) != class {
            return Err("asset call receiver type mismatch");
        }
        let id = obj.identity;
        match (kind, class, name, sig) {
            (
                0,
                MANAGER,
                "openFd",
                "(Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;",
            ) => {
                let h = arg(0)?;
                if h == 0 {
                    return Ok(NULL);
                }
                let name = armr_jni::text::JavaString::from_storage(call.string(h)?)
                    .ok()
                    .and_then(|s| std::string::String::from_utf16(s.units()).ok());
                let Some(descriptor) = name
                    .as_deref()
                    .and_then(|name| self.files?.java_descriptor(name).ok())
                else {
                    return Ok(Throw(
                        "java/io/FileNotFoundException",
                        "A stored mounted APK asset is required",
                    ));
                };
                if self.store.assets.descriptors.len() >= 256
                    || self.store.assets.descriptors.try_reserve(1).is_err()
                {
                    return Ok(Throw(
                        "java/lang/OutOfMemoryError",
                        "Too many asset descriptors",
                    ));
                }
                let h = self.new_object("Landroid/content/res/AssetFileDescriptor;")?;
                self.store.assets.descriptors.insert(
                    h,
                    DescriptorOwner {
                        child: None,
                        length: descriptor.length,
                        value: Arc::new(Mutex::new(descriptor)),
                    },
                );
                Ok(Bits(h))
            }
            (2, DESCRIPTOR, "getStartOffset" | "getDeclaredLength" | "getLength", "()J") => {
                Ok(self.store.assets.descriptors.get(&id).map_or(IO, |v| {
                    Bits(if name == "getStartOffset" {
                        0
                    } else {
                        v.length
                    })
                }))
            }
            (0, DESCRIPTOR, "getFileDescriptor", "()Ljava/io/FileDescriptor;") => {
                let Some(owner) = self.store.assets.descriptors.get(&id) else {
                    return Ok(IO);
                };
                let (old, shared) = (owner.child, owner.value.clone());
                if self.store.assets.file_descriptors.try_reserve(1).is_err() {
                    return Ok(Throw(
                        "java/lang/OutOfMemoryError",
                        "File descriptor allocation",
                    ));
                }
                // Each returned local can be deleted independently but the Java
                // FileDescriptor identity is the same for this parent. Existing
                // global or weak aliases and the parent share invalidation.
                let Some((handle, child)) = super::static_object_call::local_for_identity(
                    self,
                    old,
                    "Ljava/io/FileDescriptor;",
                    &[],
                ) else {
                    return Ok(Throw(
                        "java/lang/OutOfMemoryError",
                        "File descriptor handle",
                    ));
                };
                self.store.assets.descriptors.get_mut(&id).unwrap().child = Some(child);
                self.store.assets.file_descriptors.insert(child, shared);
                Ok(Bits(handle))
            }
            (3, FD, "valid", "()Z") => Ok(Bits(
                self.store.assets.player_descriptor(id, true).is_some() as u64,
            )),
            (6, DESCRIPTOR, "close", "()V") => {
                if let Some(d) = self.store.assets.descriptors.get_mut(&id) {
                    d.value
                        .lock()
                        .map_err(|_| "asset descriptor lock poisoned")?
                        .close();
                }
                Ok(Bits(0))
            }
            (0, MANAGER, "list", "(Ljava/lang/String;)[Ljava/lang/String;") => {
                let r = arg(0)?;
                if r == 0 {
                    return Ok(NULL);
                }
                let path = armr_jni::text::JavaString::from_storage(call.string(r)?)
                    .ok()
                    .and_then(|s| std::string::String::from_utf16(s.units()).ok());
                let Some(names) = path
                    .as_deref()
                    .and_then(|p| self.files.and_then(|f| f.asset_catalog(p, true).ok()))
                else {
                    return Ok(IO);
                };
                Ok(self.asset_names(names))
            }
            (
                0,
                MANAGER,
                "open",
                "(Ljava/lang/String;)Ljava/io/InputStream;"
                | "(Ljava/lang/String;I)Ljava/io/InputStream;",
            ) => {
                let r = arg(0)?;
                if r == 0 {
                    return Ok(NULL);
                }
                if sig.contains(";I)") && arg(1)? as u32 > 3 {
                    return Ok(Throw(
                        "java/lang/IllegalArgumentException",
                        "Invalid asset access mode",
                    ));
                }
                let raw = call.string(r)?;
                let path = armr_jni::text::JavaString::from_storage(raw)
                    .ok()
                    .and_then(|s| std::string::String::from_utf16(s.units()).ok());
                let Some(path) = path else {
                    return Ok(Throw("java/io/FileNotFoundException", "Invalid asset path"));
                };
                let file = match self.files.and_then(|fs| fs.java_asset(&path).ok()) {
                    Some(f) => f,
                    None => {
                        return Ok(Throw(
                            "java/io/FileNotFoundException",
                            "Asset unavailable in app mount",
                        ))
                    }
                };
                let h = self.new_object("Ljava/io/InputStream;")?;
                self.store
                    .assets
                    .streams
                    .insert(h, Arc::new(Mutex::new(Some(file))));
                Ok(Bits(h))
            }
            (1, INPUT, "available", "()I")
            | (1, INPUT, "read", "()I" | "([B)I" | "([BII)I")
            | (2, INPUT, "skip", "(J)J")
            | (6, INPUT, "close", "()V") => {
                let stream = self
                    .store
                    .assets
                    .streams
                    .get(&id)
                    .ok_or("unknown asset stream")?;
                let mut guard = stream.lock().map_err(|_| "asset stream poisoned")?;
                if name == "close" {
                    guard.take();
                    return Ok(Bits(0));
                }
                let Some(file) = guard.as_mut() else {
                    return Ok(IO);
                };
                match name {
                    "available" => Ok(file
                        .available()
                        .map_or(IO, |n| Bits(n.min(i32::MAX as u64)))),
                    "skip" => Ok(file.skip(arg(0)? as i64).map_or(IO, Bits)),
                    _ if sig == "()I" => {
                        let mut out = [0];
                        Ok(match file.read(&mut out) {
                            Ok(0) => Bits(END),
                            Ok(_) => Bits(out[0].into()),
                            Err(_) => IO,
                        })
                    }
                    _ => {
                        let r = arg(0)?;
                        if r == 0 {
                            return Ok(NULL);
                        }
                        let arr = call.object(r)?;
                        if arr.payload.name.as_ref() != b"[B" {
                            return Err("asset read expects byte array");
                        }
                        let cap = self
                            .arrays
                            .len(arr.identity, 1)
                            .ok_or("asset byte array has no storage")?;
                        let (offset, n) = if sig == "([B)I" {
                            (0, cap)
                        } else {
                            (arg(1)? as u32 as usize, arg(2)? as u32 as usize)
                        };
                        if offset > cap || n > cap - offset {
                            return Ok(RANGE);
                        }
                        if n == 0 {
                            return Ok(Bits(0));
                        }
                        let out = self
                            .arrays
                            .byte_region(arr.identity, offset, n.min(MAX_CHUNK))
                            .ok_or("invalid asset byte region")?;
                        Ok(match file.read(out) {
                            Ok(0) => Bits(END),
                            Ok(n) => Bits(n as u64),
                            Err(_) => IO,
                        })
                    }
                }
            }
            (0, SCANNER, "useDelimiter", "(Ljava/lang/String;)Ljava/util/Scanner;") => {
                let r = arg(0)?;
                if r == 0 {
                    return Ok(NULL);
                }
                let pattern = call.string(r)?;
                if !matches!(pattern, b"\\A" | b"\\Z" | b"\\z") {
                    return Err("unsupported asset Scanner delimiter");
                }
                let sc = self
                    .store
                    .assets
                    .scanners
                    .get_mut(&id)
                    .ok_or("unknown asset scanner")?;
                if sc.closed {
                    return Ok(STATE);
                }
                sc.delimiter = true;
                Ok(LocalAlias(self.receiver))
            }
            (0, SCANNER, "next", "()Ljava/lang/String;")
            | (3, SCANNER, "hasNext", "()Z")
            | (6, SCANNER, "close", "()V") => {
                let sc = self
                    .store
                    .assets
                    .scanners
                    .get_mut(&id)
                    .ok_or("unknown asset scanner")?;
                let mut g = sc.stream.lock().map_err(|_| "asset stream poisoned")?;
                if name == "close" {
                    sc.closed = true;
                    g.take();
                    return Ok(Bits(0));
                }
                if sc.closed {
                    return Ok(STATE);
                }
                let Some(f) = g.as_mut() else {
                    return Ok(if name == "hasNext" {
                        Bits(0)
                    } else {
                        Throw("java/util/NoSuchElementException", "No token")
                    });
                };
                let n = match f.available() {
                    Ok(n) => n,
                    Err(_) => return Ok(IO),
                };
                if name == "hasNext" {
                    return Ok(Bits(u64::from(n > 0)));
                }
                if !sc.delimiter {
                    return Err("asset Scanner.next requires a supported whole-input delimiter");
                }
                if n == 0 {
                    return Ok(Throw("java/util/NoSuchElementException", "No token"));
                }
                if n > MAX_CHUNK as u64 {
                    return Err("asset Scanner token exceeds limit");
                }
                let mut bytes = vec![0; n as usize];
                if f.read_exact(&mut bytes).is_err() {
                    return Ok(IO);
                }
                let units = std::string::String::from_utf8_lossy(&bytes)
                    .encode_utf16()
                    .collect::<Vec<_>>();
                let s = armr_jni::text::JavaString::from_units(&units)
                    .map_err(|_| "asset token is too large")?;
                Ok(String(s.modified_utf8()))
            }
            _ => Ok(Unmatched),
        }
    }
}
