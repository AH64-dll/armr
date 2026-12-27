//! Single-argument StringBuilder and StringBuffer append overloads.
use super::{
    handles::{GLOBAL_OBJECT, LOCAL_OBJECT},
    payload::Store,
};
use armr_jni::text::JavaString;

fn render(store: &Store, arg: &str, raw: u64) -> Option<Vec<u8>> {
    Some(match arg {
        "I" => (raw as i32).to_string().into_bytes(),
        "J" => (raw as i64).to_string().into_bytes(),
        "Z" => (raw as u8 != 0).to_string().into_bytes(),
        "C" => JavaString::from_units(&[raw as u16]).ok()?.modified_utf8(),
        "Ljava/lang/String;"
        | "Ljava/lang/Object;"
        | "Ljava/lang/CharSequence;"
        | "Ljava/lang/StringBuffer;" => {
            if raw == 0 {
                return Some(b"null".to_vec());
            }
            let e = [LOCAL_OBJECT, GLOBAL_OBJECT]
                .iter()
                .find_map(|&k| store.handles.get(k, raw))?;
            let value = store.text(e.identity);
            let name = &e.payload.name[..];
            let ty = name
                .strip_prefix(b"L")
                .and_then(|s| s.strip_suffix(b";"))
                .unwrap_or(name);
            if !value.is_empty()
                || matches!(
                    ty,
                    b"java/lang/String" | b"java/lang/StringBuilder" | b"java/lang/StringBuffer"
                )
            {
                value.to_vec()
            } else {
                let mut text = ty
                    .iter()
                    .map(|&b| if b == b'/' { b'.' } else { b })
                    .collect::<Vec<_>>();
                text.extend_from_slice(format!("@{:x}", e.identity).as_bytes());
                text
            }
        }
        _ => return None,
    })
}
pub fn append(store: &mut Store, receiver: u64, signature: &str, raw: u64) -> bool {
    let Some((arg, _)) = signature.strip_prefix('(').and_then(|s| s.split_once(')')) else {
        return false;
    };
    let Some(piece) = render(store, arg, raw) else {
        return false;
    };
    store.write(receiver, 1, &piece)
}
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
        assert_eq!(render(&s, kind, n).as_deref(), Some(expected));
    }
}
