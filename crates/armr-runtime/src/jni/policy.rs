//! Layered per-profile JNI overrides. Parse a whole layer before appending
//! it, so an invalid line never activates the valid prefix of a file.
use std::{fs, io};
#[derive(Default)]
pub struct Policy(Vec<Entry>);
struct Entry {
    kind: String,
    class: String,
    name: String,
    signature: String,
    result: Value,
}
#[derive(Debug, PartialEq)]
pub enum Value {
    Bits(u64),
    Floating(u64),
    String(String),
    Object(String),
    Array(String),
}
fn canonical(kind: &str) -> &str {
    kind.strip_prefix("static-").unwrap_or(kind)
}
fn matches(pattern: &str, value: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return value.starts_with(prefix);
    }
    super::reference::matches(pattern, value)
}
fn parse_value(kind: &str, raw: &str) -> Option<Value> {
    Some(match kind {
        "void" => Value::Bits(0),
        "boolean" => Value::Bits(match raw {
            "1" | "true" => 1,
            "0" | "false" => 0,
            _ => return None,
        }),
        "int" | "long" => {
            let sign = raw.starts_with('-');
            let digits = raw.strip_prefix('-').unwrap_or(raw);
            let number = if let Some(hex) = digits
                .strip_prefix("0x")
                .or_else(|| digits.strip_prefix("0X"))
            {
                u64::from_str_radix(hex, 16).ok()?
            } else {
                digits.parse::<u64>().ok()?
            };
            Value::Bits(if sign { number.wrapping_neg() } else { number })
        }
        "float" => Value::Floating(raw.parse::<f32>().ok()?.to_bits().into()),
        "double" => Value::Floating(raw.parse::<f64>().ok()?.to_bits()),
        "string" => Value::String(raw.to_owned()),
        "object" if !raw.starts_with('[') => Value::Object(raw.to_owned()),
        "array" | "object" => Value::Array(if raw.starts_with('[') {
            raw.to_owned()
        } else {
            format!("[L{};", super::reference::normalize(raw))
        }),
        _ => return None,
    })
}
impl Policy {
    fn append(&mut self, text: &str) -> Result<usize, String> {
        let mut layer = Vec::new();
        for (index, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let bad = || format!("malformed JNI override at line {}", index + 1);
            let mut fields = line.splitn(5, '|');
            let kind = canonical(fields.next().ok_or_else(bad)?);
            let class = fields.next().ok_or_else(bad)?;
            let name = fields.next().ok_or_else(bad)?;
            let signature = fields.next().ok_or_else(bad)?;
            let raw = fields.next().ok_or_else(bad)?;
            let result = parse_value(kind, raw).ok_or_else(bad)?;
            layer.push(Entry {
                kind: kind.into(),
                class: class.into(),
                name: name.into(),
                signature: signature.into(),
                result,
            });
        }
        self.0.extend(layer);
        Ok(self.0.len())
    }
    pub fn load(&mut self, path: &str) -> Result<usize, String> {
        match fs::read_to_string(path) {
            Ok(text) => self.append(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(format!("could not load JNI override file ({})", e.kind())),
        }
    }
    pub fn find(&self, kind: &str, class: &str, name: &str, signature: &str) -> Option<&Value> {
        let kind = canonical(kind);
        self.0
            .iter()
            .find(|e| {
                e.kind == kind
                    && matches(&e.class, class)
                    && matches(&e.name, name)
                    && matches(&e.signature, signature)
            })
            .map(|e| &e.result)
    }
}
#[test]
fn layering_and_invalid_file_rollback() {
    let mut p = Policy::default();
    p.append("# ignored\r\nlong|a.b.Class|size|()J|-1\r\n")
        .unwrap();
    assert!(p.append("int|*|first|*|1\nbad").is_err());
    assert_eq!(p.find("int", "a", "first", "()I"), None);
    p.append("static-long|a/*|s*|*|0x10\nstring|*|label|*|a|b")
        .unwrap();
    assert_eq!(
        p.find("static-long", "La/b/Class;", "size", "()J"),
        Some(&Value::Bits(u64::MAX))
    );
    assert_eq!(
        p.find("long", "a/Other", "size", "()J"),
        Some(&Value::Bits(16))
    );
    assert_eq!(
        p.find("string", "any", "label", "()Ljava/lang/String;"),
        Some(&Value::String("a|b".into()))
    );
}
#[test]
fn tracked_profile_layers_parse() {
    for path in [
        "ctr.compat",
        "pvz1.compat",
        "lib/play-services-absent.compat",
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../games")
            .join(path);
        Policy::default()
            .append(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
}
