//! Structural inspection of the legacy title-specific .compat file. Rules
//! are deliberately NOT installed into the guest service/JNI runtime. An
//! exact signature or well-shaped legacy value is not an implemented API,
//! actual device fact, user consent or service availability.
use armr_types::{ArmrError, ErrorKind, Result};
use std::{collections::BTreeSet, fs::File, io::Read, path::Path};

const MAX_BYTES: u64 = 256 * 1024;
const MAX_RULES: usize = 4096;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatInspection {
    pub rules: usize,
    pub exact: usize,
    pub wildcard: usize,
    pub nontrailing_wildcard: usize,
    pub repeated_selectors: usize,
}
fn invalid(msg: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, msg)
}
fn pattern(value: &str) -> bool {
    // One historical profile includes an interior wildcard even though the
    // documented legacy syntax describes trailing prefix wildcards. Count it
    // as an ambiguous pattern, never attempt to match/dispatch it.
    !value.chars().any(char::is_whitespace)
}
fn value_shape(kind: &str, value: &str) -> bool {
    match kind {
        "void" | "static-void" => value.is_empty(),
        "boolean" | "static-boolean" => matches!(value, "true" | "false" | "1" | "0"),
        "int" | "static-int" => value.parse::<i32>().is_ok(),
        "long" | "static-long" => value.parse::<i64>().is_ok(),
        "float" => value.parse::<f32>().is_ok_and(f32::is_finite),
        "double" => value.parse::<f64>().is_ok_and(f64::is_finite),
        "string" | "static-string" | "object" | "static-object" | "array" | "static-array" => true,
        _ => false,
    }
}
pub fn inspect_compat(source: &Path) -> Result<CompatInspection> {
    if !std::fs::symlink_metadata(source)?.is_file() {
        return Err(invalid("expected ordinary compatibility file"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if std::fs::symlink_metadata(source)?.file_attributes() & 0x400 != 0 {
            return Err(invalid("reparse compatibility file refused"));
        }
    }
    let mut text = String::new();
    File::open(source)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)?;
    parse(&text)
}
fn parse(text: &str) -> Result<CompatInspection> {
    if text.len() as u64 > MAX_BYTES {
        return Err(invalid("compatibility file exceeds inspection cap"));
    }
    // Notepad and Windows PowerShell 5 can save UTF-8 with a leading BOM.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut exact = 0;
    let mut wildcard = 0;
    let mut nontrailing_wildcard = 0;
    let mut repeats = 0;
    let mut selectors = BTreeSet::new();
    for (number, raw) in text.lines().enumerate() {
        let row = raw.trim();
        if row.is_empty() || row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('|').map(str::trim).collect();
        let [kind, class, name, signature, value] = fields.as_slice() else {
            return Err(invalid(format!(
                "compat line {} must have five fields",
                number + 1
            )));
        };
        if fields
            .iter()
            .any(|f| f.len() > 4096 || f.chars().any(char::is_control))
            || !pattern(class)
            || !pattern(name)
            || !pattern(signature)
            || !value_shape(kind, value)
        {
            return Err(invalid(format!(
                "unsupported compatibility line shape {}",
                number + 1
            )));
        }
        if [class, name, signature]
            .iter()
            .any(|v| v.is_empty() || v.contains('*'))
        {
            wildcard += 1;
        } else {
            exact += 1;
        }
        if [class, name, signature]
            .iter()
            .any(|v| v.strip_suffix('*').unwrap_or(v).contains('*'))
        {
            nontrailing_wildcard += 1;
        }
        if exact + wildcard > MAX_RULES {
            return Err(invalid("compatibility row limit"));
        }
        if !selectors.insert((*kind, *class, *name, *signature)) {
            repeats += 1;
        }
    }
    Ok(CompatInspection {
        rules: exact + wildcard,
        exact,
        wildcard,
        nontrailing_wildcard,
        repeated_selectors: repeats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf8_bom_from_windows_editors_is_ignored() {
        let text = concat!("\u{feff}", include_str!("../../../games/ctr.compat"));
        assert_eq!(parse(text).unwrap().rules, 9);
    }
    #[test]
    fn baseline_files_are_only_counted() {
        // This profile deliberately stopped simulating vendor consent.
        let pvz = include_str!("../../../games/pvz1.compat");
        assert!(!pvz
            .lines()
            .any(|row| row
                .starts_with("void|csdk/glucentralservices/util/AndroidPlatform|showConsent|")));
        for (text, wanted, wild, nontrailing) in [
            (include_str!("../../../games/ctr.compat"), 9, 0, 0),
            (pvz, 58, 19, 1),
        ] {
            let result = parse(text).unwrap();
            assert_eq!(result.rules, wanted);
            assert_eq!(result.wildcard, wild);
            assert_eq!(result.nontrailing_wildcard, nontrailing);
        }
    }
    #[test]
    fn repeated_and_empty_patterns_counted_without_value_activation() {
        let r =
            parse("int|app/Class|method|()I|1\nint|app/Class|method|()I|2\nvoid||m*|*|\n").unwrap();
        assert_eq!(
            r,
            CompatInspection {
                rules: 3,
                exact: 2,
                wildcard: 1,
                nontrailing_wildcard: 0,
                repeated_selectors: 1
            }
        );
    }
    #[test]
    fn malformed_and_nonfinite_refused() {
        for row in [
            "bad|a|b|c|x",
            "int|a b|m|()I|2",
            "float|a|m|()F|NaN",
            "void|a|m|()V|unexpected",
            "int|a|m|()I|999999999999999999",
            "void|a|m|()V|extra|more",
            "void|a|m\u{0}|()V|",
        ] {
            assert!(parse(row).is_err(), "{row:?}");
        }
    }
}
