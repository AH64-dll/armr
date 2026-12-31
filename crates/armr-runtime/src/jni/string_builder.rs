//! Mutable Java strings use modified UTF-8 payloads owned by the stable
//! object identity. Only documented, implemented append signatures mutate.
use super::{
    arrays::Memory,
    dispatch::{argument, Reply},
    handles::{Entry, GLOBAL_OBJECT, LOCAL_OBJECT},
    locals::Locals,
    members::Member,
    payload::{Payload, Store},
    reference::normalize,
};
use armr_jni::text::JavaString;
const BUILDER: &str = "java/lang/StringBuilder";
const BUFFER: &str = "java/lang/StringBuffer";
const ABSTRACT: &str = "java/lang/AbstractStringBuilder";
const STRING: &str = "java/lang/String";

#[derive(Debug, PartialEq, Eq)]
enum Error {
    Invalid,
    Unsupported,
}
type Ownership<'a> = Option<(&'a Locals, u64)>;

fn owned_object<'a>(
    s: &'a Store,
    own: Ownership<'_>,
    raw: u64,
) -> Result<&'a Entry<Payload>, Error> {
    let local = own.is_none_or(|(locals, thread)| thread != 0 && locals.owner(raw) == thread);
    [LOCAL_OBJECT, GLOBAL_OBJECT]
        .into_iter()
        .filter(|&k| k == GLOBAL_OBJECT || local)
        .find_map(|k| s.handles.get(k, raw))
        .filter(|e| e.backend == 0)
        .ok_or(Error::Invalid)
}
fn ty(entry: &Entry<Payload>) -> Result<&str, Error> {
    std::str::from_utf8(&entry.payload.name)
        .map(normalize)
        .map_err(|_| Error::Invalid)
}
fn mutable(c: &str) -> bool {
    matches!(c, BUILDER | BUFFER)
}
fn class(c: &str) -> bool {
    mutable(c) || c == ABSTRACT
}
fn builder<'a>(
    s: &'a Store,
    own: Ownership<'_>,
    receiver: u64,
    declared: &str,
) -> Result<&'a Entry<Payload>, Error> {
    let entry = owned_object(s, own, receiver)?;
    let actual = ty(entry)?;
    if mutable(actual) && (declared == actual || declared == ABSTRACT) {
        Ok(entry)
    } else {
        Err(Error::Invalid)
    }
}
fn render(s: &Store, own: Ownership<'_>, arg: &str, raw: u64) -> Result<Vec<u8>, Error> {
    Ok(match arg {
        "I" => (raw as i32).to_string().into_bytes(),
        "J" => (raw as i64).to_string().into_bytes(),
        "Z" => (raw as u8 != 0).to_string().into_bytes(),
        "C" => JavaString::from_units(&[raw as u16])
            .map_err(|_| Error::Invalid)?
            .modified_utf8(),
        "Ljava/lang/String;"
        | "Ljava/lang/Object;"
        | "Ljava/lang/CharSequence;"
        | "Ljava/lang/StringBuffer;" => {
            if raw == 0 {
                return Ok(b"null".to_vec());
            }
            let entry = owned_object(s, own, raw)?;
            let actual = ty(entry)?;
            match arg {
                "Ljava/lang/String;" if actual != STRING => return Err(Error::Invalid),
                "Ljava/lang/StringBuffer;" if actual != BUFFER => return Err(Error::Invalid),
                _ if actual != STRING && !mutable(actual) => return Err(Error::Unsupported),
                _ => {}
            }
            // Includes empty strings and isolated UTF16 surrogates, unlike
            // formatting invented class names/identities for unknown objects.
            s.text(entry.identity).to_vec()
        }
        _ => return Err(Error::Unsupported),
    })
}
fn append_argument<'a>(declared: &str, signature: &'a str) -> Result<&'a str, Error> {
    let (arg, ret) = signature
        .strip_prefix('(')
        .and_then(|s| s.split_once(')'))
        .ok_or(Error::Invalid)?;
    let ret = ret
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .ok_or(Error::Invalid)?;
    // Native Android/JDK bridges may expose AbstractStringBuilder's covariant
    // result. Appendable has only single char/CharSequence bridge overloads.
    if ret != declared
        && !(mutable(declared) && ret == ABSTRACT)
        && !(class(declared)
            && ret == "java/lang/Appendable"
            && matches!(arg, "C" | "Ljava/lang/CharSequence;"))
    {
        return Err(Error::Unsupported);
    }
    if !matches!(
        arg,
        "I" | "J"
            | "Z"
            | "C"
            | "Ljava/lang/String;"
            | "Ljava/lang/Object;"
            | "Ljava/lang/CharSequence;"
            | "Ljava/lang/StringBuffer;"
    ) {
        return Err(Error::Unsupported);
    }
    Ok(arg)
}
fn apply(
    s: &mut Store,
    own: Ownership<'_>,
    receiver: u64,
    declared: &str,
    signature: &str,
    raw: impl FnOnce() -> Result<u64, Error>,
) -> Result<(), Error> {
    builder(s, own, receiver, declared)?;
    let arg = append_argument(declared, signature)?;
    let piece = render(s, own, arg, raw()?)?;
    if !s.write(receiver, 1, &piece) {
        return Err(Error::Invalid);
    }
    Ok(())
}
fn reply_error(error: Error) -> Result<Reply, &'static str> {
    match error {
        Error::Invalid => Err("invalid JNI builder receiver, argument or storage"),
        Error::Unsupported => Ok(Reply::Throw(
            "java/lang/UnsupportedOperationException",
            "native Java builder overload or argument type is unsupported",
        )),
    }
}
pub(crate) fn dispatch(
    s: &mut Store,
    own: (&Locals, u64),
    member: &Member,
    kind: u32,
    receiver: u64,
    args: u64,
    mem: &impl Memory,
) -> Option<Result<Reply, &'static str>> {
    dispatch_with_args(s, own, member, kind, receiver, |i| argument(mem, args, i))
}

pub(crate) fn dispatch_with_args(
    s: &mut Store,
    own: (&Locals, u64),
    member: &Member,
    kind: u32,
    receiver: u64,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Option<Result<Reply, &'static str>> {
    if kind != 0 || member.key.is_static {
        return None;
    }
    let declared = normalize(std::str::from_utf8(&member.class_name).ok()?);
    if !class(declared) {
        return None;
    }
    let name = std::str::from_utf8(&member.key.name).ok()?;
    let sig = std::str::from_utf8(&member.key.signature).ok()?;
    match (name, sig) {
        ("toString", "()Ljava/lang/String;") => {
            Some(match builder(s, Some(own), receiver, declared) {
                Ok(entry) => Ok(Reply::String(s.text(entry.identity).to_vec())),
                Err(error) => reply_error(error),
            })
        }
        ("append", _) => Some(
            match apply(s, Some(own), receiver, declared, sig, || {
                arg(0).map_err(|_| Error::Invalid)
            }) {
                Ok(()) => Ok(Reply::LocalAlias(receiver)),
                Err(error) => reply_error(error),
            },
        ),
        _ => None,
    }
}

// Legacy host ABI kept for binary compatibility; production dispatch above also
// validates attachment ownership and the registered declaring class.
pub fn append(s: &mut Store, receiver: u64, signature: &str, raw: u64) -> bool {
    let Ok(declared) = owned_object(s, None, receiver)
        .and_then(ty)
        .map(str::to_owned)
    else {
        return false;
    };
    apply(s, None, receiver, &declared, signature, || Ok(raw)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn char_is_one_utf16_unit_and_integer_arguments_are_narrowed() {
        let s = Store::default();
        for (kind, n, expected) in [
            ("C", 0, b"\xc0\x80".as_slice()),
            ("C", 0x20ac, b"\xe2\x82\xac"),
            ("C", 0xd800, b"\xed\xa0\x80"),
            ("I", 0xffffffff, b"-1"),
            ("Z", 256, b"false"),
            ("Ljava/lang/String;", 0, b"null"),
        ] {
            assert_eq!(render(&s, None, kind, n).as_deref(), Ok(expected));
        }
    }
    #[test]
    fn validates_types_and_owners_before_mutating() {
        let (mut s, mut l) = (Store::default(), Locals::default());
        for (kind, id, ty, value) in [
            (LOCAL_OBJECT, 1, BUILDER, b"x".as_slice()),
            (GLOBAL_OBJECT, 2, BUFFER, b"b"),
            (LOCAL_OBJECT, 3, STRING, b"z"),
            (GLOBAL_OBJECT, 4, "java/lang/Object", b"fabricated"),
        ] {
            assert!(s
                .put(
                    kind,
                    id,
                    Entry {
                        identity: id,
                        backend: 0,
                        payload: Payload {
                            method: 0,
                            name: ty.as_bytes().into()
                        }
                    },
                    value
                )
                .is_some());
        }
        l.track(7, 1);
        l.track(8, 3);
        let own = Some((&l, 7));
        let str_sig = "(Ljava/lang/String;)Ljava/lang/StringBuilder;";
        assert_eq!(
            apply(&mut s, own, 1, BUILDER, str_sig, || Ok(3)),
            Err(Error::Invalid)
        );
        assert_eq!(
            apply(&mut s, Some((&l, 8)), 1, BUILDER, str_sig, || Ok(0)),
            Err(Error::Invalid)
        );
        assert_eq!(
            apply(&mut s, own, 1, BUFFER, str_sig, || Ok(0)),
            Err(Error::Invalid)
        );
        assert_eq!(
            apply(
                &mut s,
                own,
                1,
                BUILDER,
                "(Ljava/lang/Object;)Ljava/lang/StringBuilder;",
                || Ok(4)
            ),
            Err(Error::Unsupported)
        );
        assert_eq!(
            apply(
                &mut s,
                own,
                1,
                BUILDER,
                "(D)Ljava/lang/StringBuilder;",
                || panic!("don't read unsupported argument")
            ),
            Err(Error::Unsupported)
        );
        assert_eq!(s.text(1), b"x");
        assert_eq!(
            apply(
                &mut s,
                own,
                1,
                BUILDER,
                "(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;",
                || Ok(1)
            ),
            Ok(())
        );
        assert_eq!(s.text(1), b"xx");
        assert_eq!(
            apply(
                &mut s,
                own,
                2,
                BUFFER,
                "(Ljava/lang/StringBuffer;)Ljava/lang/StringBuffer;",
                || Ok(2)
            ),
            Ok(())
        );
        assert_eq!(s.text(2), b"bb");
        assert_eq!(apply(&mut s, own, 1, BUILDER, str_sig, || Ok(0)), Ok(()));
        assert_eq!(s.text(1), b"xxnull");
    }
}
