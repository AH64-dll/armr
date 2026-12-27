//! Android File constructors use Unix resolution irrespective of the host OS.
//! These objects carry an abstract pathname; constructing one does not open it.
use super::{
    dispatch::{Call, Reply},
    file_path::normalize,
};
const PATH: &str = "(Ljava/lang/String;)V";
const STRING_PARENT: &str = "(Ljava/lang/String;Ljava/lang/String;)V";
const FILE_PARENT: &str = "(Ljava/io/File;Ljava/lang/String;)V";
const FILE: &str = "Ljava/io/File;";
const NPE: &str = "java/lang/NullPointerException";

pub(super) fn construct(
    call: &Call<'_>,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Result<Reply, &'static str> {
    let child = match sig {
        PATH => arg(0)?,
        STRING_PARENT | FILE_PARENT => arg(1)?,
        _ => return Err("unsupported java/io/File constructor signature"),
    };
    if child == 0 {
        return Ok(Reply::Throw(
            NPE,
            if sig == PATH { "pathname" } else { "child" },
        ));
    }
    let child = normalize(call.string(child)?);
    let parent = if sig == PATH { 0 } else { arg(0)? };
    if parent == 0 {
        return Ok(Reply::Object(FILE, child.into_owned()));
    }
    let parent = if sig == STRING_PARENT {
        call.string(parent)?
    } else {
        let entry = call.object(parent)?;
        if !matches!(&*entry.payload.name, b"java/io/File" | b"Ljava/io/File;") {
            return Err("expected a JNI File parent");
        }
        call.store.text(entry.identity)
    };
    let parent = normalize(parent);
    let parent = if parent.is_empty() { b"/" } else { &parent[..] };
    let child = child.strip_prefix(b"/").unwrap_or(&child);
    let mut path = parent.to_vec();
    if !child.is_empty() {
        path.try_reserve(child.len().saturating_add(1))
            .map_err(|_| "JNI File path too long")?;
        if !path.ends_with(b"/") {
            path.push(b'/');
        }
        path.extend_from_slice(child);
    }
    Ok(Reply::Object(FILE, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jni::{
        arrays::Memory,
        handles::{Entry, GLOBAL_OBJECT, LOCAL_OBJECT},
        locals::Locals,
        members::{Key, Member},
        payload::{Payload, Store},
    };

    // Stack-only guest AAPCS64 argument list. Never dereference host pointers.
    struct Args([u64; 2]);
    impl Memory for Args {
        fn read(&self, addr: u64, out: &mut [u8]) -> bool {
            match (addr, out.len()) {
                (0x10, 32) => {
                    out.fill(0);
                    out[..8].copy_from_slice(&0x80u64.to_le_bytes());
                }
                (0x80 | 0x88, 8) => {
                    out.copy_from_slice(&self.0[((addr - 0x80) / 8) as usize].to_le_bytes());
                }
                _ => return false,
            }
            true
        }
        fn write(&self, _: u64, _: &[u8]) -> bool {
            panic!("a constructor must not mutate guest arguments");
        }
    }

    fn invoke(
        sig: &str,
        kind: u32,
        args: [u64; 2],
        list: u64,
        thread: u64,
        static_id: bool,
    ) -> Result<Reply, &'static str> {
        let mut store = Store::default();
        let mut locals = Locals::default();
        let rows: &[(u64, usize, &[u8], &[u8])] = &[
            (1, GLOBAL_OBJECT, b"java/lang/String", b"r//"),
            (2, GLOBAL_OBJECT, b"Ljava/lang/String;", b"///a/.//b/"),
            (3, LOCAL_OBJECT, b"Ljava/io/File;", b"/data//files/"),
            (4, GLOBAL_OBJECT, b"Ljava/lang/String;", b""),
            (5, GLOBAL_OBJECT, b"Ljava/lang/String;", b"//"),
            (6, GLOBAL_OBJECT, b"Ljava/lang/String;", b"\xED\xA0\x80"),
            (7, GLOBAL_OBJECT, b"Ljava/lang/String;", b"..\\x"),
        ];
        for &(id, k, ty, val) in rows {
            let entry = Entry {
                identity: id,
                backend: 0,
                payload: Payload {
                    method: 0,
                    name: ty.into(),
                },
            };
            assert_eq!(store.put(k, id, entry, val), Some(id));
            if k == LOCAL_OBJECT {
                locals.track(8, id);
            }
        }
        let member = Member {
            key: Key {
                class: 100,
                name: b"<init>".as_slice().into(),
                signature: sig.as_bytes().into(),
                is_static: static_id,
            }
            .into(),
            class_name: b"java/io/File".as_slice().into(),
            backend: 0,
        };
        Call {
            store: &store,
            thread,
            locals: &locals,
            files: None,
            receiver: 100,
            args: list,
        }
        .run(&member, kind, &Args(args))
    }
    #[test]
    fn each_overload_resolves_arguments_without_touching_the_host() {
        for (sig, args, path) in [
            (PATH, [4, 0], &b""[..]),
            (PATH, [2, 0], &b"/a/./b"[..]),
            (STRING_PARENT, [0, 1], &b"r"[..]),
            (FILE_PARENT, [0, 1], &b"r"[..]),
            (STRING_PARENT, [4, 1], &b"/r"[..]),
            (STRING_PARENT, [1, 4], &b"r"[..]),
            (STRING_PARENT, [1, 5], &b"r"[..]),
            (STRING_PARENT, [5, 5], &b"/"[..]),
            (STRING_PARENT, [1, 2], &b"r/a/./b"[..]),
            (FILE_PARENT, [3, 2], &b"/data/files/a/./b"[..]),
            (FILE_PARENT, [3, 7], &b"/data/files/..\\x"[..]),
            (FILE_PARENT, [3, 6], &b"/data/files/\xED\xA0\x80"[..]),
        ] {
            assert!(
                matches!(invoke(sig,7,args,0x10,8,false), Ok(Reply::Object(FILE,b)) if b==path),
                "{args:?}"
            );
        }
    }
    #[test]
    fn null_child_is_a_java_exception_and_invalid_references_are_never_files() {
        for (s, a) in [
            (PATH, [0, 0]),
            (STRING_PARENT, [1, 0]),
            (FILE_PARENT, [3, 0]),
        ] {
            assert!(matches!(
                invoke(s, 7, a, 0x10, 8, false),
                Ok(Reply::Throw(NPE, _))
            ));
        }
        for (s, a) in [
            (PATH, [3, 0]),
            (PATH, [99, 0]),
            (STRING_PARENT, [3, 1]),
            (FILE_PARENT, [2, 1]),
            ("(Ljava/net/URI;)V", [1, 0]),
        ] {
            assert!(invoke(s, 7, a, 0x10, 8, false).is_err());
        }
        assert!(invoke(FILE_PARENT, 7, [3, 1], 0x10, 9, false).is_err());
        assert!(invoke(PATH, 7, [1, 0], 0, 8, false).is_err());
        assert!(matches!(
            invoke(PATH, 0, [1, 0], 0x10, 8, false),
            Ok(Reply::Unmatched)
        ));
        assert!(matches!(
            invoke(PATH, 7, [1, 0], 0x10, 8, true),
            Ok(Reply::Unmatched)
        ));
    }
}
