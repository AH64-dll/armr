//! One-dimensional, bounded LinearLayout weights in compiled Android XML.
//! This path keeps exact binding to the resource table and never assumes a theme.
use super::*;
use crate::{PackageResources, ResourceLocale};
#[derive(Clone, Debug)]
pub struct WeightedChild {
    pub weight: u16,
    pub color: u32,
    pub id: i32,
}
#[derive(Clone, Debug)]
pub struct WeightedLayout {
    pub horizontal: bool,
    pub background: u32,
    pub children: Vec<WeightedChild>,
}
fn options(a: &Attrs, allowed: &[&str]) -> Result<()> {
    if a.keys()
        .any(|(ns, k)| ns != ANDROID_URI || !allowed.contains(&k.as_str()))
    {
        return Err(unsupported("unmodeled attribute on weighted layout"));
    }
    Ok(())
}
fn parse_color(
    v: Option<&Value>,
    r: &PackageResources,
    l: Option<ResourceLocale>,
) -> Result<Option<u32>> {
    Ok(match v {
        Some(Value::Color(c)) => Some(*c),
        Some(Value::Resource(MetadataReference::Static(id))) => Some(
            r.solid_color(*id, l)
                .ok_or_else(|| unsupported("no flat color for this Android drawable"))?,
        ),
        None => None,
        _ => {
            return Err(unsupported(
                "weighted layout needs a literal color or a local flat color drawable",
            ))
        }
    })
}
fn matte(fg: Option<u32>, bg: Option<u32>) -> Result<u32> {
    let c = fg.unwrap_or(0);
    let a = c >> 24;
    if a == 255 {
        return Ok(c);
    }
    let d = bg.ok_or_else(|| {
        unsupported("layout needs an explicit opaque Android windowBackground; no theme is assumed")
    })?;
    let mut out = 0xff000000;
    for bit in [0, 8, 16] {
        out |= ((((c >> bit) & 255) * a + ((d >> bit) & 255) * (255 - a) + 127) / 255) << bit;
    }
    Ok(out)
}
pub fn read_weighted_layout(
    data: &[u8],
    r: &PackageResources,
    locale: Option<ResourceLocale>,
    theme: Option<u32>,
) -> Result<Option<WeightedLayout>> {
    if data.len() > 64 * 1024 {
        return Err(unsupported("layout exceeds bound"));
    }
    let (k, h, n) = chunk(data)?;
    if k != 3 || h != 8 || n != data.len() {
        return Err(bad("incomplete Android layout"));
    }
    let mut at = h;
    let mut strings = None;
    let mut ids = None;
    let mut ns = Vec::new();
    let mut names = Vec::new();
    let mut result: Option<WeightedLayout> = None;
    let mut closed = false;
    while at < n {
        let (kind, head, size) = chunk(&data[at..])?;
        let c = &data[at..at + size];
        at += size;
        match kind {
            1 if strings.is_none() && result.is_none() => strings = Some(pool(c, head)?),
            0x180 if head == 8 && ids.is_none() && result.is_none() => {
                let p = strings
                    .as_ref()
                    .ok_or_else(|| bad("resource map before strings"))?;
                if (size - head) % 4 != 0 || (size - head) / 4 > p.len() {
                    return Err(bad("invalid layout resource map"));
                }
                ids = Some(
                    c[head..]
                        .chunks_exact(4)
                        .map(|x| u32::from_le_bytes(x.try_into().unwrap()))
                        .collect::<Vec<_>>(),
                );
            }
            0x100 | 0x101 if head >= 16 => {
                let p = strings
                    .as_ref()
                    .ok_or_else(|| bad("layout namespace before string pool"))?;
                let prefix = u32at(c, head)?;
                let uri = u32at(c, head + 4)?;
                get_string(p, prefix)?;
                required_string(p, uri)?;
                if kind == 0x100 && result.is_none() && ns.len() < 16 {
                    ns.push((prefix, uri));
                } else if kind == 0x101 && closed && ns.pop() == Some((prefix, uri)) {
                } else {
                    return Err(bad("unbalanced weighted layout namespace"));
                }
            }
            0x102 if head >= 16 && !closed => {
                let p = strings.as_ref().ok_or_else(|| bad("missing layout pool"))?;
                if u32at(c, head)? != NONE {
                    return Err(unsupported("custom layout namespace"));
                }
                let ni = u32at(c, head + 4)?;
                let name = required_string(p, ni)?;
                if names.is_empty()
                    && !matches!(name, "LinearLayout" | "android.widget.LinearLayout")
                {
                    return Ok(None);
                }
                let a = attrs(c, head, p, ids.as_deref().unwrap_or(&[]), &ns)?;
                let get = |k| attr(&a, ANDROID_URI, k);
                if result.is_none() {
                    options(
                        &a,
                        &["layout_width", "layout_height", "orientation", "background"],
                    )?;
                    for k in ["layout_width", "layout_height"] {
                        if !matches!(get(k),Some(Value::Int(v)) if *v==u32::MAX) {
                            return Err(unsupported("weighted root requires match_parent extent"));
                        }
                    }
                    let horizontal = match get("orientation") {
                        None | Some(Value::Int(0)) => true,
                        Some(Value::Int(1)) => false,
                        _ => return Err(unsupported("unknown LinearLayout orientation")),
                    };
                    let color = parse_color(get("background"), r, locale)?;
                    result = Some(WeightedLayout {
                        horizontal,
                        background: matte(color, theme.and_then(|t| r.window_color(t, locale)))?,
                        children: Vec::new(),
                    });
                } else {
                    if names.len() != 1 || !matches!(name, "TextView" | "android.widget.TextView") {
                        return Err(unsupported(
                            "weighted layout currently accepts flat colored TextView cells only",
                        ));
                    }
                    options(
                        &a,
                        &[
                            "layout_width",
                            "layout_height",
                            "layout_weight",
                            "background",
                            "id",
                        ],
                    )?;
                    let lay = result.as_mut().unwrap();
                    if lay.children.len() >= 32 {
                        return Err(unsupported("weighted layout has over 32 children"));
                    }
                    let (axis, cross) = if lay.horizontal {
                        ("layout_width", "layout_height")
                    } else {
                        ("layout_height", "layout_width")
                    };
                    if !matches!(get(axis),Some(Value::Dimension(bits)) if bits>>8==0 && (*bits & 255)==1)
                        || !matches!(get(cross),Some(Value::Int(v)) if *v==u32::MAX)
                    {
                        return Err(unsupported(
                            "weighted cell needs zero dp along axis, match_parent across axis",
                        ));
                    }
                    let w = match get("layout_weight") {
                        Some(Value::FloatBits(bits)) => f32::from_bits(*bits),
                        _ => return Err(unsupported("missing numeric layout_weight")),
                    };
                    if !w.is_finite() || w.fract() != 0.0 || !(1.0..=4096.0).contains(&w) {
                        return Err(unsupported("weight must be an integer from 1 through 4096"));
                    }
                    let id = match get("id") {
                        None => -1,
                        Some(Value::Resource(MetadataReference::Static(i))) => *i as i32,
                        _ => return Err(unsupported("unsupported weighted child id")),
                    };
                    lay.children.push(WeightedChild {
                        weight: w as u16,
                        id,
                        color: parse_color(get("background"), r, locale)?.unwrap_or(0),
                    });
                }
                names.push(ni);
            }
            0x103
                if head >= 16
                    && !closed
                    && u32at(c, head)? == NONE
                    && names.pop() == Some(u32at(c, head + 4)?) =>
            {
                if names.is_empty() {
                    closed = true;
                }
            }
            _ => return Err(unsupported("unsupported binary XML weighted layout record")),
        }
    }
    if !closed || !ns.is_empty() || !names.is_empty() {
        return Err(bad("unfinished weighted layout"));
    }
    if result.as_ref().is_none_or(|r| r.children.is_empty()) {
        return Err(unsupported("empty weighted layout"));
    }
    Ok(result)
}
