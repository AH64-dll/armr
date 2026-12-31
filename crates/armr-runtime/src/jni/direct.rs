//! JNI NIO borrows guest memory. A handle stores a guest virtual address,
//! never a pointer to the emulator's host allocation or the desktop JVM.
use super::{
    handles::{GLOBAL_OBJECT, LOCAL_OBJECT},
    locals::Locals,
    payload::Store,
    reference,
};
use crate::heap::Heap;
#[derive(Clone, Copy)]
struct Storage {
    address: u64,
    length: u64,
    lifetime: u64,
}
#[derive(Clone, Copy)]
pub(crate) struct Buffer {
    // All views validate the original allocation. An empty slice can start
    // one byte past its last byte without borrowing the next allocation.
    storage: Storage,
    offset: u64,
    capacity: u64,
    position: u64,
    limit: u64,
    mark: Option<u64>,
    read_only: bool,
}
fn token(heap: &Heap, addr: u64, len: u64) -> Option<u64> {
    heap.read().direct_region(addr, usize::try_from(len).ok()?)
}
pub(crate) enum AudioReadError {
    Stale,
    Allocation,
}
impl Buffer {
    pub(crate) fn audio_remaining(&self) -> u64 {
        self.limit - self.position
    }
    // Read a bounded native snapshot under the actual allocation lifetime
    // guard. Never hand a guest memory pointer to the host audio callback.
    pub(crate) fn audio_copy(&self, heap: &Heap, n: usize) -> Result<Vec<u8>, AudioReadError> {
        if n as u64 > self.audio_remaining() {
            return Err(AudioReadError::Stale);
        }
        let mut out = Vec::new();
        out.try_reserve_exact(n)
            .map_err(|_| AudioReadError::Allocation)?;
        out.resize(n, 0);
        if !heap.write().direct_bytes(
            self.storage.address,
            self.storage.length as usize,
            self.storage.lifetime,
            (self.offset + self.position) as usize,
            &mut out,
            false,
        ) {
            return Err(AudioReadError::Stale);
        }
        Ok(out)
    }
    // VM serialization holds this cursor unchanged until actual acceptance.
    pub(crate) fn audio_advance(&mut self, n: usize) {
        debug_assert!(n as u64 <= self.audio_remaining());
        self.position += n as u64;
    }
    fn live(&self, heap: &Heap) -> bool {
        token(heap, self.storage.address, self.storage.length) == Some(self.storage.lifetime)
    }
    fn slice(self) -> Self {
        let capacity = self.limit - self.position;
        Self {
            offset: self.offset + self.position,
            capacity,
            position: 0,
            limit: capacity,
            mark: None,
            ..self
        }
    }
    fn publish(
        self,
        store: &mut Store,
        locals: &mut Locals,
        heap: &Heap,
        thread: u64,
    ) -> Option<u64> {
        let handle = reference::local_object(
            store,
            locals,
            heap,
            thread,
            0,
            "Ljava/nio/DirectByteBuffer;",
        )?;
        store.direct.insert(handle, self);
        Some(handle)
    }
}
pub(crate) fn invoke(
    store: &mut Store,
    locals: &mut Locals,
    heap: &Heap,
    thread: u64,
    slot: u32,
    source: u64,
    capacity: u64,
) -> u64 {
    const INVALID: u64 = u64::MAX;
    let unavailable = if slot == 231 { INVALID } else { 0 };
    if thread == 0 {
        return unavailable;
    }
    if slot == 229 {
        if source == 0 || capacity > i32::MAX as u64 {
            return 0;
        }
        let Some(lifetime) = token(heap, source, capacity) else {
            return 0;
        };
        return Buffer {
            storage: Storage {
                address: source,
                length: capacity,
                lifetime,
            },
            offset: 0,
            capacity,
            position: 0,
            limit: capacity,
            mark: None,
            read_only: false,
        }
        .publish(store, locals, heap, thread)
        .unwrap_or(0);
    }
    if slot != 230 && slot != 231 {
        return unavailable;
    }
    let Some(id) = [LOCAL_OBJECT, GLOBAL_OBJECT]
        .into_iter()
        .filter(|k| *k == GLOBAL_OBJECT || locals.owner(source) == thread)
        .find_map(|k| store.handles.get(k, source).map(|v| v.identity))
    else {
        return unavailable;
    };
    let Some(entry) = store.direct.get(&id) else {
        return unavailable;
    };
    // JNI callers own their native allocation. Never rebind a stale object
    // after its allocation has been freed, moved, or replaced at the same VA.
    if !entry.live(heap) {
        return unavailable;
    }
    if slot == 230 {
        entry.storage.address + entry.offset
    } else {
        entry.capacity
    }
}

pub(super) fn is_buffer(class: &str) -> bool {
    matches!(
        class,
        "java/nio/Buffer" | "java/nio/ByteBuffer" | "java/nio/DirectByteBuffer"
    )
}
impl<M: super::arrays::Memory> super::stateful::Session<'_, M> {
    pub(super) fn buffer(
        &mut self,
        m: &super::members::Member,
        kind: u32,
        class: &str,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<super::dispatch::Reply, &'static str> {
        use super::dispatch::Reply::*;
        let name = std::str::from_utf8(&m.key.name).unwrap_or("");
        let sig = std::str::from_utf8(&m.key.signature).unwrap_or("");
        if m.key.is_static || !is_buffer(class) {
            return Ok(Unmatched);
        }
        let Some(id) = [LOCAL_OBJECT, GLOBAL_OBJECT]
            .into_iter()
            .filter(|k| *k == GLOBAL_OBJECT || self.locals.owner(self.receiver) == self.thread)
            .find_map(|k| self.store.handles.get(k, self.receiver).map(|e| e.identity))
        else {
            return Err("invalid buffer receiver");
        };
        let Some(b) = self.store.direct.get_mut(&id) else {
            return Ok(Unmatched);
        };
        const GONE: super::dispatch::Reply = Throw(
            "java/lang/IllegalStateException",
            "Direct buffer storage no longer live",
        );
        const BAD: super::dispatch::Reply = Throw(
            "java/lang/IllegalArgumentException",
            "Invalid buffer position or limit",
        );
        const INDEX: super::dispatch::Reply = Throw(
            "java/lang/IndexOutOfBoundsException",
            "Invalid buffer index",
        );
        if !b.live(self.heap) {
            return Ok(GONE);
        }
        const READ_ONLY: super::dispatch::Reply = Throw(
            "java/nio/ReadOnlyBufferException",
            "Cannot modify a read-only buffer",
        );
        let alias = || LocalAlias(self.receiver);
        match (kind, name, sig) {
            (0, "duplicate" | "slice", "()Ljava/nio/ByteBuffer;" | "()Ljava/nio/Buffer;")
            | (0, "asReadOnlyBuffer", "()Ljava/nio/ByteBuffer;")
                if name != "asReadOnlyBuffer" || class != "java/nio/Buffer" =>
            {
                // Both are new Java identities over the same backing storage.
                // duplicate copies position/limit/mark; slice starts unmarked.
                let view = match name {
                    "slice" => b.slice(),
                    "asReadOnlyBuffer" => Buffer {
                        read_only: true,
                        ..*b
                    },
                    _ => *b,
                };
                Ok(
                    match view.publish(self.store, self.locals, self.heap, self.thread) {
                        Some(handle) => Bits(handle),
                        None => Throw(
                            "java/lang/OutOfMemoryError",
                            "Cannot allocate direct buffer view",
                        ),
                    },
                )
            }
            (1, "capacity", "()I") => Ok(Bits(b.capacity)),
            (1, "limit", "()I") => Ok(Bits(b.limit)),
            (1, "position", "()I") => Ok(Bits(b.position)),
            (1, "remaining", "()I") => Ok(Bits(b.limit - b.position)),
            (3, "hasRemaining", "()Z") => Ok(Bits(u64::from(b.position < b.limit))),
            (3, "isDirect", "()Z") => Ok(Bits(1)),
            (3, "isReadOnly", "()Z") => Ok(Bits(b.read_only as u64)),
            (0, "compact", "()Ljava/nio/ByteBuffer;") if class != "java/nio/Buffer" => {
                if b.read_only {
                    return Ok(READ_ONLY);
                }
                let remaining = b.limit - b.position;
                if !self.heap.write().direct_move(
                    b.storage.address,
                    b.storage.length as usize,
                    b.storage.lifetime,
                    b.offset as usize,
                    (b.offset + b.position) as usize,
                    remaining as usize,
                ) {
                    return Ok(GONE);
                }
                b.position = remaining;
                b.limit = b.capacity;
                b.mark = None;
                Ok(alias())
            }
            (0, "position" | "limit", "(I)Ljava/nio/Buffer;" | "(I)Ljava/nio/ByteBuffer;") => {
                let v = u64::from(arg(0)? as u32);
                if name == "position" {
                    if v > b.limit {
                        return Ok(BAD);
                    }
                    b.position = v
                } else {
                    if v > b.capacity {
                        return Ok(BAD);
                    }
                    b.limit = v;
                    b.position = b.position.min(v)
                }
                if b.mark.is_some_and(|m| m > b.position) {
                    b.mark = None
                }
                Ok(alias())
            }
            (
                0,
                "clear" | "flip" | "rewind" | "mark" | "reset",
                "()Ljava/nio/Buffer;" | "()Ljava/nio/ByteBuffer;",
            ) => {
                match name {
                    "clear" => {
                        b.position = 0;
                        b.limit = b.capacity;
                        b.mark = None
                    }
                    "flip" => {
                        b.limit = b.position;
                        b.position = 0;
                        b.mark = None
                    }
                    "rewind" => {
                        b.position = 0;
                        b.mark = None
                    }
                    "mark" => b.mark = Some(b.position),
                    _ => {
                        if let Some(v) = b.mark {
                            b.position = v
                        } else {
                            return Ok(Throw("java/nio/InvalidMarkException", "No buffer mark"));
                        }
                    }
                }
                Ok(alias())
            }
            (0, "get" | "put", "([B)Ljava/nio/ByteBuffer;" | "([BII)Ljava/nio/ByteBuffer;")
                if class != "java/nio/Buffer" =>
            {
                if name == "put" && b.read_only {
                    return Ok(READ_ONLY);
                }
                let handle = arg(0)?;
                if handle == 0 {
                    return Ok(Throw("java/lang/NullPointerException", "Null byte array"));
                }
                let array_id = [LOCAL_OBJECT, GLOBAL_OBJECT]
                    .into_iter()
                    .filter(|k| *k == GLOBAL_OBJECT || self.locals.owner(handle) == self.thread)
                    .find_map(|k| self.store.handles.get(k, handle))
                    .filter(|entry| entry.payload.name.as_ref() == b"[B")
                    .map(|entry| entry.identity)
                    .ok_or("expected a JNI byte array")?;
                let size = self.arrays.len(array_id, 1).ok_or("missing byte array")?;
                let (start, count) = if sig.starts_with("([BII)") {
                    (arg(1)? as u32 as usize, arg(2)? as u32 as usize)
                } else {
                    (0, size)
                };
                if start > size || count > size - start {
                    return Ok(Throw(
                        "java/lang/IndexOutOfBoundsException",
                        "Invalid byte array range",
                    ));
                }
                let write = name == "put";
                if count as u64 > b.limit - b.position {
                    return Ok(if write {
                        Throw(
                            "java/nio/BufferOverflowException",
                            "Not enough buffer space",
                        )
                    } else {
                        Throw(
                            "java/nio/BufferUnderflowException",
                            "Not enough buffer data",
                        )
                    });
                }
                let data = self
                    .arrays
                    .byte_region(array_id, start, count)
                    .ok_or("invalid byte array range")?;
                if !self.heap.write().direct_bytes(
                    b.storage.address,
                    b.storage.length as usize,
                    b.storage.lifetime,
                    (b.offset + b.position) as usize,
                    data,
                    write,
                ) {
                    return Ok(GONE);
                }
                b.position += count as u64;
                Ok(alias())
            }
            (1, "getShort", "()S" | "(I)S")
            | (1, "getChar", "()C" | "(I)C")
            | (1, "getInt", "()I" | "(I)I")
            | (0, "putShort", "(S)Ljava/nio/ByteBuffer;" | "(IS)Ljava/nio/ByteBuffer;")
            | (0, "putChar", "(C)Ljava/nio/ByteBuffer;" | "(IC)Ljava/nio/ByteBuffer;")
            | (0, "putInt", "(I)Ljava/nio/ByteBuffer;" | "(II)Ljava/nio/ByteBuffer;")
            | (2, "getLong", "()J" | "(I)J")
            | (5, "getFloat", "()F" | "(I)F")
            | (8, "getDouble", "()D" | "(I)D")
            | (0, "putLong", "(J)Ljava/nio/ByteBuffer;" | "(IJ)Ljava/nio/ByteBuffer;")
            | (0, "putFloat", "(F)Ljava/nio/ByteBuffer;" | "(IF)Ljava/nio/ByteBuffer;")
            | (0, "putDouble", "(D)Ljava/nio/ByteBuffer;" | "(ID)Ljava/nio/ByteBuffer;")
                if class != "java/nio/Buffer" =>
            {
                // Java's newly-created direct buffers (including each new
                // view) use BIG_ENDIAN. Explicit ByteOrder switching is not
                // yet supported; no host-native byte order is guessed.
                let write = name.starts_with("put");
                if write && b.read_only {
                    return Ok(READ_ONLY);
                }
                // Only the exact primitive signatures above reach this path:
                // putInt(I) is relative; putInt(II) has an index and a value.
                let parameters = sig.as_bytes();
                let absolute = parameters[1] == b'I' && (!write || parameters[2] != b')');
                let width = match &name[3..] {
                    "Char" | "Short" => 2,
                    "Int" | "Float" => 4,
                    _ => 8,
                };
                let index = if absolute {
                    u64::from(arg(0)? as u32)
                } else {
                    b.position
                };
                if index > b.limit || width > b.limit - index {
                    return Ok(if absolute {
                        INDEX
                    } else if write {
                        Throw(
                            "java/nio/BufferOverflowException",
                            "Not enough buffer space",
                        )
                    } else {
                        Throw(
                            "java/nio/BufferUnderflowException",
                            "Not enough buffer data",
                        )
                    });
                }
                let mut data = if write {
                    arg(usize::from(absolute))?.to_be_bytes()
                } else {
                    [0; 8]
                };
                // Narrow values occupy the low-order bytes; long and double
                // retain all 64 raw bits, including signed zero and NaN.
                if !self.heap.write().direct_bytes(
                    b.storage.address,
                    b.storage.length as usize,
                    b.storage.lifetime,
                    (b.offset + index) as usize,
                    &mut data[(8 - width) as usize..],
                    write,
                ) {
                    return Ok(GONE);
                }
                if !absolute {
                    b.position += width;
                }
                Ok(if write {
                    alias()
                } else {
                    Bits(u64::from_be_bytes(data))
                })
            }
            (1, "get", "()B" | "(I)B")
            | (0, "put", "(B)Ljava/nio/ByteBuffer;" | "(IB)Ljava/nio/ByteBuffer;")
                if class != "java/nio/Buffer" =>
            {
                let absolute = sig.starts_with("(I");
                if name == "put" && b.read_only {
                    return Ok(READ_ONLY);
                }
                let idx = if absolute {
                    u64::from(arg(0)? as u32)
                } else {
                    b.position
                };
                if idx >= b.limit {
                    return Ok(if absolute {
                        INDEX
                    } else if name == "get" {
                        Throw("java/nio/BufferUnderflowException", "No bytes remaining")
                    } else {
                        Throw("java/nio/BufferOverflowException", "No bytes remaining")
                    });
                }
                let value = if name == "put" {
                    Some(arg(usize::from(absolute))? as u8)
                } else {
                    None
                };
                let mut byte = [value.unwrap_or(0)];
                if !self.heap.write().direct_bytes(
                    b.storage.address,
                    b.storage.length as usize,
                    b.storage.lifetime,
                    (b.offset + idx) as usize,
                    &mut byte,
                    value.is_some(),
                ) {
                    return Ok(GONE);
                }
                if !absolute {
                    b.position += 1
                }
                Ok(if value.is_none() {
                    Bits(u64::from(byte[0] as i8 as i32 as u32))
                } else {
                    alias()
                })
            }
            _ => Ok(Unmatched),
        }
    }
}
