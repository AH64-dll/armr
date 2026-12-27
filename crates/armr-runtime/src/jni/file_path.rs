//! java.io.File's lexical operations on Android use '/' even on a Windows
//! host. Java strings may be stored in modified UTF-8: preserve all non-slash
//! bytes. Do not ask the host filesystem to interpret these strings.
use super::dispatch::Reply;
use std::borrow::Cow;
const STRING: &str = "()Ljava/lang/String;";
const FILE: &str = "()Ljava/io/File;";
const FILE_CLASS: &str = "Ljava/io/File;";

#[derive(Clone, Copy)]
pub(super) enum Op {
    Path,
    Name,
    Parent,
    ParentFile,
    IsAbsolute,
    Absolute,
    AbsoluteFile,
}
impl Op {
    pub(super) fn lookup(kind: u32, name: &str, sig: &str) -> Option<Self> {
        Some(match (kind, name, sig) {
            (0, "getPath" | "toString", STRING) => Self::Path,
            (0, "getName", STRING) => Self::Name,
            (0, "getParent", STRING) => Self::Parent,
            (0, "getParentFile", FILE) => Self::ParentFile,
            (3, "isAbsolute", "()Z") => Self::IsAbsolute,
            (0, "getAbsolutePath", STRING) => Self::Absolute,
            (0, "getAbsoluteFile", FILE) => Self::AbsoluteFile,
            _ => return None,
        })
    }
    pub(super) fn run(self, raw: &[u8], cwd: Option<&str>) -> Result<Reply, &'static str> {
        // Java's Unix File constructor removes repeated and trailing
        // separators, but preserves "." and ".." in lexical operations.
        let path = normalize(raw);
        let p: &[u8] = &path;
        Ok(match self {
            Self::Path => Reply::String(path.into_owned()),
            Self::IsAbsolute => Reply::Bits(u64::from(p.starts_with(b"/"))),
            Self::Name => Reply::String(p.rsplit(|&c| c == b'/').next().unwrap_or(p).into()),
            Self::Parent | Self::ParentFile => {
                let parent = p.iter().rposition(|&c| c == b'/').and_then(|at| {
                    if at == 0 {
                        (p.len() > 1).then_some(&p[..1])
                    } else {
                        Some(&p[..at])
                    }
                });
                match parent {
                    None => Reply::Bits(0), // includes root and a single relative component
                    Some(parent) if matches!(self, Self::ParentFile) => {
                        Reply::Object(FILE_CLASS, parent.into())
                    }
                    Some(parent) => Reply::String(parent.into()),
                }
            }
            Self::Absolute | Self::AbsoluteFile => {
                let absolute = if p.starts_with(b"/") {
                    path.into_owned()
                } else {
                    let cwd = cwd
                        .filter(|s| s.starts_with('/'))
                        .ok_or("guest working directory unavailable for relative File")?;
                    let mut out = cwd.as_bytes().to_vec();
                    if !p.is_empty() {
                        if !out.ends_with(b"/") {
                            out.push(b'/');
                        }
                        out.extend_from_slice(p);
                    }
                    out
                };
                if matches!(self, Self::AbsoluteFile) {
                    Reply::Object(FILE_CLASS, absolute)
                } else {
                    Reply::String(absolute)
                }
            }
        })
    }
}

pub(super) fn normalize(path: &[u8]) -> Cow<'_, [u8]> {
    if path == b"/" || (!path.ends_with(b"/") && !path.windows(2).any(|p| p == b"//")) {
        return Cow::Borrowed(path);
    }
    let mut out = Vec::with_capacity(path.len());
    for &byte in path {
        if byte != b'/' || out.last() != Some(&b'/') {
            out.push(byte);
        }
    }
    if out.len() > 1 && out.last() == Some(&b'/') {
        out.pop();
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn string(op: Op, p: &[u8], cwd: Option<&str>) -> Vec<u8> {
        match op.run(p, cwd).unwrap() {
            Reply::String(b) => b,
            _ => panic!("not a Java string"),
        }
    }

    #[test]
    fn android_separators_and_parent_rules_are_host_independent() {
        for (path, name, parent) in [
            (&b"////"[..], &b""[..], None),
            (b"", b"", None),
            (b"file", b"file", None),
            (b"/file", b"file", Some(&b"/"[..])),
            (b"a//b///", b"b", Some(&b"a"[..])),
            (b"/data//files/test", b"test", Some(&b"/data/files"[..])),
            (b"a\\b:c", b"a\\b:c", None),
            (b"data/../name", b"name", Some(&b"data/.."[..])),
            (
                b"/\xed\xa0\xbd\xed\xb8\x80",
                b"\xed\xa0\xbd\xed\xb8\x80",
                Some(&b"/"[..]),
            ),
        ] {
            assert_eq!(string(Op::Name, path, None), name);
            for op in [Op::Parent, Op::ParentFile] {
                match (op.run(path, None).unwrap(), parent) {
                    (Reply::Bits(0), None) => {}
                    (Reply::String(b), Some(p)) if matches!(op, Op::Parent) => assert_eq!(b, p),
                    (Reply::Object(FILE_CLASS, b), Some(p)) if matches!(op, Op::ParentFile) => {
                        assert_eq!(b, p)
                    }
                    _ => panic!("incorrect File parent"),
                }
            }
        }
    }

    #[test]
    fn absolute_uses_guest_cwd_only_when_needed_and_preserves_dot_components() {
        assert_eq!(
            string(Op::Absolute, b"cache/../art", Some("/app")),
            b"/app/cache/../art"
        );
        assert_eq!(string(Op::Absolute, b"cache", Some("/")), b"/cache");
        assert_eq!(string(Op::Absolute, b"", Some("/app")), b"/app");
        assert_eq!(string(Op::Absolute, b"/data//x/", None), b"/data/x");
        assert!(Op::Absolute.run(b"cache", None).is_err());
        assert!(Op::Absolute.run(b"cache", Some("C:\\host")).is_err());
        assert!(
            matches!(Op::AbsoluteFile.run(b"x", Some("/data")), Ok(Reply::Object(FILE_CLASS, p)) if p == b"/data/x")
        );
        assert!(matches!(
            Op::IsAbsolute.run(b"/x", None),
            Ok(Reply::Bits(1))
        ));
        assert!(matches!(
            Op::IsAbsolute.run(b"C:\\x", None),
            Ok(Reply::Bits(0))
        ));
        assert!(Op::lookup(0, "getParentFile", STRING).is_none());
        assert!(Op::lookup(4, "getPath", STRING).is_none());
        assert!(Op::lookup(0, "getCanonicalPath", STRING).is_none());
    }

    #[test]
    fn dispatch_validates_receiver_and_uses_shared_payload() {
        use crate::jni::{
            arrays::Memory,
            dispatch::Call,
            handles::{Entry, GLOBAL_OBJECT, LOCAL_OBJECT},
            locals::Locals,
            members::{Key, Member},
            payload::{Payload, Store},
        };
        struct NoArguments;
        impl Memory for NoArguments {
            fn read(&self, _: u64, _: &mut [u8]) -> bool {
                panic!("a no-argument Java method must not read guest memory");
            }
            fn write(&self, _: u64, _: &[u8]) -> bool {
                panic!("a no-argument Java method must not write guest memory");
            }
        }
        let mut store = Store::default();
        let mut locals = Locals::default();
        let make = |id: u64, name: &[u8]| Entry {
            identity: id,
            backend: 0,
            payload: Payload {
                method: 0,
                name: name.into(),
            },
        };
        let local = 10;
        let global = 20;
        let wrong = 30;
        assert_eq!(
            store.put(
                LOCAL_OBJECT,
                local,
                make(local, b"Ljava/io/File;"),
                b"/data/files"
            ),
            Some(local)
        );
        assert_eq!(
            store.put(
                GLOBAL_OBJECT,
                global,
                make(local, b"java/io/File"),
                b"other"
            ),
            Some(local)
        );
        assert_eq!(
            store.put(
                LOCAL_OBJECT,
                wrong,
                make(wrong, b"java/lang/String"),
                b"/spoof"
            ),
            Some(wrong)
        );
        for handle in [local, wrong] {
            locals.track(1, handle);
        }
        let method = Member {
            key: Key {
                class: 1,
                name: b"getName".as_slice().into(),
                signature: STRING.as_bytes().into(),
                is_static: false,
            }
            .into(),
            class_name: b"java/io/File".as_slice().into(),
            backend: 0,
        };
        let run = |thread, receiver| {
            Call {
                store: &store,
                thread,
                locals: &locals,
                files: None,
                receiver,
                args: 0,
            }
            .run(&method, 0, &NoArguments)
        };
        assert!(matches!(run(1,local), Ok(Reply::String(s)) if s == b"files"));
        assert!(matches!(run(2,global), Ok(Reply::String(s)) if s == b"files"));
        assert!(run(2, local).is_err());
        assert!(run(1, wrong).is_err());
        assert!(run(1, 0).is_err());
    }
}
