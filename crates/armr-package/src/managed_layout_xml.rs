//! Bounded initial display of one app-owned text widget in binary AXML.
use super::*;
use crate::{PackageResources, ResourceLocale};
#[derive(Clone, Debug)]
pub struct AndroidTextLayout {
    pub text: String,
    pub sp: u16,
    pub id: i32,
    pub editable: bool,
}
pub fn read_text_layout(
    data: &[u8],
    resources: &PackageResources,
    locale: Option<ResourceLocale>,
) -> Result<AndroidTextLayout> {
    if data.len() > 64 * 1024 {
        return Err(unsupported("layout exceeds limit"));
    }
    let (k, h, n) = chunk(data)?;
    if k != 3 || h != 8 || data.len() != n {
        return Err(bad("incomplete layout binary XML"));
    }
    let mut at = h;
    let mut strings = None;
    let mut ids = None;
    let mut ns = Vec::new();
    let mut root = None;
    let mut text = None;
    let mut closed = false;
    while at < n {
        let (kind, head, size) = chunk(&data[at..])?;
        let c = &data[at..at + size];
        at += size;
        match kind {
            1 if strings.is_none() && root.is_none() => {
                strings = Some(pool(c, head)?);
            }
            0x180 if head == 8 && ids.is_none() && root.is_none() => {
                let p = strings
                    .as_ref()
                    .ok_or_else(|| bad("layout resource map before string pool"))?;
                if (size - head) % 4 != 0 || (size - head) / 4 > p.len() {
                    return Err(bad("invalid layout resource map"));
                }
                ids = Some(
                    c[head..]
                        .chunks_exact(4)
                        .map(|v| u32::from_le_bytes(v.try_into().unwrap()))
                        .collect::<Vec<_>>(),
                );
            }
            0x100 | 0x101 if head >= 16 => {
                let p = strings
                    .as_ref()
                    .ok_or_else(|| bad("layout namespace before pool"))?;
                let prefix = u32at(c, head)?;
                let uri = u32at(c, head + 4)?;
                get_string(p, prefix)?;
                required_string(p, uri)?;
                if kind == 0x100 && root.is_none() && ns.len() < 16 {
                    ns.push((prefix, uri));
                } else if kind == 0x101 && closed && ns.pop() == Some((prefix, uri)) {
                } else {
                    return Err(bad("unexpected layout namespace"));
                }
            }
            0x102 if head >= 16 && root.is_none() => {
                let p = strings
                    .as_ref()
                    .ok_or_else(|| bad("missing layout strings"))?;
                if u32at(c, head)? != NONE {
                    return Err(unsupported("custom widget namespace"));
                }
                let name_index = u32at(c, head + 4)?;
                let name = required_string(p, name_index)?;
                let editable = match name {
                    "EditText" | "android.widget.EditText" => true,
                    "TextView" | "android.widget.TextView" => false,
                    _ => {
                        return Err(unsupported(
                            "only one TextView or EditText root is supported",
                        ))
                    }
                };
                let a = attrs(c, head, p, ids.as_deref().unwrap_or(&[]), &ns)?;
                for (namespace, name) in a.keys() {
                    if namespace != ANDROID_URI
                        || !matches!(
                            name.as_str(),
                            "layout_width"
                                | "layout_height"
                                | "id"
                                | "text"
                                | "textSize"
                                | "autoText"
                                | "capitalize"
                        )
                    {
                        return Err(unsupported("unmodeled text widget attribute"));
                    }
                }
                for dim in ["layout_width", "layout_height"] {
                    if attr(&a, ANDROID_URI, dim).map(Value::int).transpose()? != Some(u32::MAX) {
                        return Err(unsupported("text layout requires match_parent dimensions"));
                    }
                }
                let val = match attr(&a, ANDROID_URI, "text") {
                    None => String::new(),
                    Some(Value::Text(s)) => s.clone(),
                    Some(Value::Resource(MetadataReference::Static(id))) => resources
                        .get_for_locale(*id, locale)
                        .filter(|t| !t.styled)
                        .ok_or_else(|| unsupported("unresolved or styled Android widget text"))?
                        .text
                        .to_owned(),
                    _ => return Err(unsupported("unmodeled widget text value")),
                };
                if !val.bytes().all(|c| c == 10 || (32..127).contains(&c)) {
                    return Err(unsupported(
                        "initial widget text needs unsupported glyphs or shaping",
                    ));
                }
                if val.len() > 2048 {
                    return Err(unsupported("text length exceeds widget budget"));
                }
                let sp = match attr(&a, ANDROID_URI, "textSize") {
                    None => 16,
                    Some(Value::Dimension(v)) if v & 255 == 2 && (8..=72).contains(&(v >> 8)) => {
                        (v >> 8) as u16
                    }
                    _ => return Err(unsupported("textSize needs an integral 8–72 sp value")),
                };
                let id = match attr(&a, ANDROID_URI, "id") {
                    None => -1,
                    Some(Value::Resource(MetadataReference::Static(i))) => *i as i32,
                    _ => return Err(unsupported("invalid View ID")),
                };
                // These input-method hints do not change the initial text. Input
                // method editing is deliberately not modeled by this renderer.
                if let Some(v) = attr(&a, ANDROID_URI, "capitalize") {
                    if !editable || v.int()? > 3 {
                        return Err(unsupported("unsupported capitalization"));
                    }
                }
                if let Some(v) = attr(&a, ANDROID_URI, "autoText") {
                    if !editable {
                        return Err(unsupported("unexpected autoText"));
                    }
                    v.boolean()?;
                }
                text = Some(AndroidTextLayout {
                    text: val,
                    sp,
                    id,
                    editable,
                });
                root = Some(name_index);
            }
            0x103
                if head >= 16
                    && !closed
                    && root == Some(u32at(c, head + 4)?)
                    && u32at(c, head)? == NONE =>
            {
                closed = true;
            }
            _ => return Err(unsupported("nested or unexpected Android text layout node")),
        }
    }
    if !closed || !ns.is_empty() {
        return Err(bad("unfinished text layout XML"));
    }
    text.ok_or_else(|| bad("XML lacks text root"))
}
