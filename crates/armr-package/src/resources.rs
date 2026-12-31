//! Bounded base-package scalar reader. Neutral and exact two-letter locales
//! and portrait/landscape combinations are supported. General Android qualifier matching, split merges, overlays,
//! dynamic references and framework resources remain separate.
#![forbid(unsafe_code)]
use crate::manifest;
use armr_types::{ArmrError, ErrorKind, Result};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_RESOURCE_TABLE: usize = 32 * 1024 * 1024;
const TABLE: u16 = 2;
const POOL: u16 = 1;
const PACKAGE: u16 = 0x0200;
const TYPE: u16 = 0x0201;
const SPEC: u16 = 0x0202;
const MAX_ENTRIES: usize = 65_536;
const MAX_CHUNKS: usize = 8192;
fn bad(reason: &'static str) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, reason)
}
fn unsupported(reason: &'static str) -> ArmrError {
    ArmrError::new(ErrorKind::Unsupported, reason)
}
fn sub(data: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    data.get(
        at..at
            .checked_add(len)
            .ok_or_else(|| bad("resource offset overflow"))?,
    )
    .ok_or_else(|| bad("truncated resource table"))
}
fn u16at(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(sub(data, at, 2)?.try_into().unwrap()))
}
fn u32at(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(sub(data, at, 4)?.try_into().unwrap()))
}
struct Chunk<'a> {
    kind: u16,
    header: usize,
    bytes: &'a [u8],
}
impl<'a> Chunk<'a> {
    fn read(data: &'a [u8]) -> Result<Self> {
        let kind = u16at(data, 0)?;
        let header = u16at(data, 2)? as usize;
        let size = u32at(data, 4)? as usize;
        if header < 8 || header > size || header % 4 != 0 || size % 4 != 0 {
            return Err(bad("invalid resource chunk size"));
        }
        Ok(Self {
            kind,
            header,
            bytes: sub(data, 0, size)?,
        })
    }
    fn children(&self) -> Result<Vec<(usize, Chunk<'a>)>> {
        let mut at = self.header;
        let mut children = Vec::new();
        while at < self.bytes.len() {
            if children.len() == MAX_CHUNKS {
                return Err(bad("too many resource chunks"));
            }
            let chunk = Chunk::read(&self.bytes[at..])?;
            let size = chunk.bytes.len();
            children.push((at, chunk));
            at += size;
        }
        Ok(children)
    }
    fn strings(&self) -> Result<Vec<String>> {
        if self.kind != POOL {
            return Err(bad("resource offset does not identify a string pool"));
        }
        // Share the UTF-8/UTF-16 decoder and cumulative allocation limit with
        // the binary manifest reader, not an unchecked native cast.
        manifest::pool(self.bytes, self.header)
    }
}

/// Text and whether the full Android getText result would need spans.
#[derive(Debug, Clone, Copy)]
pub struct ResourceText<'a> {
    pub text: &'a str,
    pub styled: bool,
}
#[derive(Debug, Clone, Copy)]
enum Value {
    String(u32),
    Reference(u32),
    Integer(u32),
    Boolean(bool),
    Color(u32),
    StyleWindowColor(u32),
    Unsupported,
}
/// Explicit, narrow launch locale. Language-only / language-region are the
/// supported resource configurations; scripts and three-letter codes are not
/// silently interpreted as another locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ResourceLocale {
    language: [u8; 2],
    country: [u8; 2],
}
impl ResourceLocale {
    pub fn parse(value: &str) -> Option<Self> {
        let b = value.as_bytes();
        if !matches!(b.len(), 2 | 5) || !b[..2].iter().all(u8::is_ascii_lowercase) {
            return None;
        }
        let country = if b.len() == 5 {
            if b[2] != b'-' || !b[3..].iter().all(u8::is_ascii_uppercase) {
                return None;
            }
            [b[3], b[4]]
        } else {
            [0; 2]
        };
        Some(Self {
            language: [b[0], b[1]],
            country,
        })
    }
    pub fn language(self) -> [u8; 2] {
        self.language
    }
    pub fn country(self) -> [u8; 2] {
        self.country
    }
    fn language_only(self) -> Self {
        Self {
            country: [0; 2],
            ..self
        }
    }
}

// Narrow resource configuration: selection must never silently treat unrelated
// nonzero qualifiers (night, density, script, SDK, etc.) as a neutral fallback.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Qualifiers {
    locale: Option<ResourceLocale>,
    landscape: Option<bool>,
}
impl Qualifiers {
    fn from_config(config: &[u8]) -> Option<Self> {
        if config.len() < 12
            || config[4..8].iter().any(|&b| b != 0)
            || config
                .get(13..)
                .is_some_and(|rest| rest.iter().any(|&b| b != 0))
        {
            return None;
        }
        let language = [config[8], config[9]];
        let country = [config[10], config[11]];
        let locale = if language == [0; 2] && country == [0; 2] {
            None
        } else if language.iter().all(u8::is_ascii_lowercase)
            && (country == [0; 2] || country.iter().all(u8::is_ascii_uppercase))
        {
            Some(ResourceLocale { language, country })
        } else {
            return None;
        };
        let landscape = match config.get(12).copied().unwrap_or(0) {
            0 => None,
            1 => Some(false),
            2 => Some(true),
            _ => return None,
        };
        Some(Self { locale, landscape })
    }
}

/// App-local scalar resources from the base table. Type and provenance are
/// retained so an integer cannot be mistaken for a display string or a boolean.
#[derive(Debug)]
pub struct PackageResources {
    layout_type: Option<u32>,
    style_type: Option<u32>,
    paint_types: BTreeSet<u32>,
    package: String,
    strings: Vec<String>,
    styled: Vec<bool>,
    values: BTreeMap<u32, Value>,
    variants: BTreeMap<(u32, Qualifiers), Value>,
    configured: BTreeSet<u32>,
}
impl PackageResources {
    pub fn layout_path(&self, id: u32, locale: Option<ResourceLocale>) -> Option<&str> {
        if self.layout_type != Some((id >> 16) & 255) {
            return None;
        }
        self.raw_text(id, false, locale, Some(true))
            .filter(|s| !s.styled)
            .map(|s| s.text)
    }
    /// The resource table, not an assumed res/layout filename convention,
    /// determines which exact-case ZIP members contain compiled layouts.
    /// Follow only local static references; gather variants without choosing
    /// or inventing an Android configuration. The caller still bounds reads.
    pub(crate) fn layout_files(&self) -> BTreeSet<&str> {
        let Some(layout_type) = self.layout_type else {
            return BTreeSet::new();
        };
        let mut options: BTreeMap<u32, Vec<Value>> = BTreeMap::new();
        for (&id, &value) in &self.values {
            options.entry(id).or_default().push(value);
        }
        for (&(id, _), &value) in &self.variants {
            options.entry(id).or_default().push(value);
        }
        let mut pending: Vec<u32> = options
            .keys()
            .copied()
            .filter(|id| ((id >> 16) & 255) == layout_type)
            .collect();
        let mut visited = BTreeSet::new();
        let mut files = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            for &value in options.get(&id).into_iter().flatten() {
                match value {
                    Value::String(index) => {
                        let index = index as usize;
                        if let Some(path) = self.strings.get(index).filter(|path| {
                            self.styled.get(index) == Some(&false)
                                && path.starts_with("res/")
                                && path.ends_with(".xml")
                                && crate::relative_path_safe(path)
                        }) {
                            files.insert(path.as_str());
                        }
                    }
                    Value::Reference(target) if target >> 24 == id >> 24 => {
                        pending.push(target);
                    }
                    _ => {}
                }
            }
        }
        files
    }

    pub(crate) fn solid_color(&self, id: u32, locale: Option<ResourceLocale>) -> Option<u32> {
        if !self.paint_types.contains(&((id >> 16) & 255)) {
            return None;
        }
        match self.resolve(id, false, locale, Some(true))? {
            Value::Color(c) => Some(c),
            _ => None,
        }
    }
    pub(crate) fn window_color(&self, id: u32, locale: Option<ResourceLocale>) -> Option<u32> {
        if self.style_type != Some((id >> 16) & 255) {
            return None;
        }
        match self.resolve(id, false, locale, Some(true))? {
            Value::StyleWindowColor(c) if c >> 24 == 255 => Some(c),
            _ => None,
        }
    }
    pub fn package(&self) -> &str {
        &self.package
    }
    fn resolve(
        &self,
        id: u32,
        invariant: bool,
        locale: Option<ResourceLocale>,
        landscape: Option<bool>,
    ) -> Option<Value> {
        let mut current = id;
        // Local static aliases only. Explicitly configured variants cannot
        // attest to configuration-invariant manifest metadata.
        for _ in 0..32 {
            if invariant && self.configured.contains(&current) {
                return None;
            }
            // Android ranks locale before orientation. Reapply the same ranking
            // at each reference hop, so a neutral alias can resolve to a variant.
            let mut best = None;
            for loc in [locale, locale.map(ResourceLocale::language_only), None] {
                for shape in [landscape, None] {
                    if loc.is_none() && shape.is_none() {
                        continue;
                    }
                    if let Some(v) = self.variants.get(&(
                        current,
                        Qualifiers {
                            locale: loc,
                            landscape: shape,
                        },
                    )) {
                        best = Some(v);
                        break;
                    }
                }
                if best.is_some() {
                    break;
                }
            }
            let value = best.or_else(|| self.values.get(&current))?;
            match *value {
                Value::Reference(id) => current = id,
                Value::Unsupported => return None,
                value => return Some(value),
            }
        }
        None
    }
    fn text(
        &self,
        id: u32,
        invariant: bool,
        locale: Option<ResourceLocale>,
        landscape: Option<bool>,
    ) -> Option<ResourceText<'_>> {
        let ty = (id >> 16) & 255;
        if self.layout_type == Some(ty)
            || self.style_type == Some(ty)
            || self.paint_types.contains(&ty)
        {
            return None;
        }
        self.raw_text(id, invariant, locale, landscape)
    }
    fn raw_text(
        &self,
        id: u32,
        invariant: bool,
        locale: Option<ResourceLocale>,
        landscape: Option<bool>,
    ) -> Option<ResourceText<'_>> {
        let Value::String(index) = self.resolve(id, invariant, locale, landscape)? else {
            return None;
        };
        Some(ResourceText {
            text: self.strings.get(index as usize)?,
            styled: *self.styled.get(index as usize)?,
        })
    }
    /// Neutral default configuration only; no locale/device selection.
    pub fn get(&self, id: u32) -> Option<ResourceText<'_>> {
        self.text(id, false, None, None)
    }
    pub fn get_for_locale(
        &self,
        id: u32,
        locale: Option<ResourceLocale>,
    ) -> Option<ResourceText<'_>> {
        self.text(id, false, locale, None)
    }
    /// Shape from an actual Android Activity viewport, not a guessed monitor.
    pub fn get_for_display(
        &self,
        id: u32,
        locale: Option<ResourceLocale>,
        landscape: Option<bool>,
    ) -> Option<ResourceText<'_>> {
        self.text(id, false, locale, landscape)
    }
    pub fn integer(&self, id: u32) -> Option<u32> {
        self.integer_for_locale(id, None)
    }
    pub fn integer_for_locale(&self, id: u32, locale: Option<ResourceLocale>) -> Option<u32> {
        self.integer_for_display(id, locale, None)
    }
    pub fn integer_for_display(
        &self,
        id: u32,
        locale: Option<ResourceLocale>,
        landscape: Option<bool>,
    ) -> Option<u32> {
        match self.resolve(id, false, locale, landscape)? {
            Value::Integer(value) => Some(value),
            _ => None,
        }
    }
    pub fn boolean(&self, id: u32) -> Option<bool> {
        self.boolean_for_locale(id, None)
    }
    pub fn boolean_for_locale(&self, id: u32, locale: Option<ResourceLocale>) -> Option<bool> {
        self.boolean_for_display(id, locale, None)
    }
    pub fn boolean_for_display(
        &self,
        id: u32,
        locale: Option<ResourceLocale>,
        landscape: Option<bool>,
    ) -> Option<bool> {
        match self.resolve(id, false, locale, landscape)? {
            Value::Boolean(value) => Some(value),
            _ => None,
        }
    }
    pub(crate) fn invariant_text(&self, id: u32) -> Option<&str> {
        let value = self.text(id, true, None, None)?;
        (!value.styled).then_some(value.text)
    }
    pub(crate) fn invariant_boolean(&self, id: u32) -> Option<bool> {
        match self.resolve(id, true, None, None)? {
            Value::Boolean(value) => Some(value),
            _ => None,
        }
    }
    pub(crate) fn invariant_integer(&self, id: u32) -> Option<u32> {
        match self.resolve(id, true, None, None)? {
            Value::Integer(value) => Some(value),
            _ => None,
        }
    }
}
/// Legacy string-only interface remains compatible over the typed table.
pub type StringResources = PackageResources;

fn styles(chunk: &Chunk<'_>, strings: &[String]) -> Result<Vec<bool>> {
    let count = strings.len();
    let style_count = u32at(chunk.bytes, 12)? as usize;
    let style_start = u32at(chunk.bytes, 24)? as usize;
    if style_count > count || (style_count > 0 && style_start == 0) {
        return Err(bad("invalid resource style pool"));
    }
    let mut styled = vec![false; count];
    let style_data = chunk
        .bytes
        .get(style_start..)
        .ok_or_else(|| bad("bad style pool offset"))?;
    let mut spans = 0usize;
    for (index, target) in styled.iter_mut().enumerate().take(style_count) {
        let offset = u32at(chunk.bytes, chunk.header + (count + index) * 4)?;
        if offset == u32::MAX {
            continue;
        }
        let mut at = offset as usize;
        if at % 4 != 0 {
            return Err(bad("unaligned resource style offset"));
        }
        let len = strings[index].encode_utf16().count();
        loop {
            spans += 1;
            if spans > MAX_ENTRIES {
                return Err(bad("resource style span limit"));
            }
            let tag = u32at(style_data, at)?;
            if tag == u32::MAX {
                break;
            }
            let first = u32at(style_data, at + 4)? as usize;
            let last = u32at(style_data, at + 8)? as usize;
            if tag as usize >= count || first > last || last >= len {
                return Err(bad("invalid resource style span"));
            }
            *target = true;
            at += 12;
        }
    }
    Ok(styled)
}
fn package_name(bytes: &[u8]) -> Result<String> {
    let units: Vec<u16> = sub(bytes, 12, 256)?
        .chunks_exact(2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .take_while(|&unit| unit != 0)
        .collect();
    if units.is_empty() || units.len() >= 128 {
        return Err(bad("invalid resource package name"));
    }
    String::from_utf16(&units).map_err(|_| bad("invalid resource package encoding"))
}
fn simple_entry(bytes: &[u8], keys: usize, strings: usize) -> Result<Value> {
    let flags = u16at(bytes, 2)?;
    let compact = flags & 8 != 0;
    if flags & 0x00f0 != 0 || (!compact && flags & 0xff00 != 0) {
        return Err(unsupported("unrecognized resource entry flags"));
    }
    let key = if compact {
        u16at(bytes, 0)? as usize
    } else {
        u32at(bytes, 4)? as usize
    };
    if key >= keys {
        return Err(bad("resource key out of range"));
    }
    let (kind, value) = if compact {
        if flags & 1 != 0 {
            return Err(bad("complex compact resource entry"));
        }
        (flags >> 8, u32at(bytes, 4)?)
    } else {
        let size = u16at(bytes, 0)? as usize;
        if size < 8 || size % 4 != 0 {
            return Err(bad("invalid resource entry size"));
        }
        if flags & 1 != 0 {
            // A bag/map isn't a string. Only validate its declared extent.
            if size < 16 {
                return Err(bad("short complex resource entry"));
            }
            let count = u32at(bytes, 12)? as usize;
            if count > MAX_ENTRIES {
                return Err(bad("resource map limit"));
            }
            sub(bytes, 0, size + count * 12)?;
            // One explicit opaque windowBackground overrides the inherited value.
            // No guessing complex themes, drawables, aliases, or platform defaults.
            if count == 1 && u32at(bytes, size)? == 0x01010054 {
                let typed = sub(bytes, size + 4, 8)?;
                if u16at(typed, 0)? == 8 && typed[2] == 0 && (0x1c..=0x1f).contains(&typed[3]) {
                    return Ok(Value::StyleWindowColor(u32at(typed, 4)?));
                }
            }
            return Ok(Value::Unsupported);
        }
        let typed = sub(bytes, size, 8)?;
        if u16at(typed, 0)? != 8 || typed[2] != 0 {
            return Err(bad("invalid typed resource value"));
        }
        (u16::from(typed[3]), u32at(typed, 4)?)
    };
    Ok(match kind {
        3 if (value as usize) < strings => Value::String(value),
        3 => return Err(bad("resource value string index out of range")),
        1 => Value::Reference(value),
        0x1c..=0x1f => Value::Color(value),
        0x10 | 0x11 => Value::Integer(value),
        0x12 => Value::Boolean(value != 0),
        _ => Value::Unsupported,
    })
}
#[derive(Default)]
struct Values {
    neutral: BTreeMap<u32, Value>,
    variants: BTreeMap<(u32, Qualifiers), Value>,
    configured: BTreeSet<u32>,
}
fn read_type(
    chunk: &Chunk<'_>,
    package_id: u32,
    spec_count: usize,
    keys: usize,
    strings: usize,
    out: &mut Values,
) -> Result<()> {
    let bytes = chunk.bytes;
    if chunk.header < 24 || u16at(bytes, 10)? != 0 {
        return Err(bad("invalid resource type header"));
    }
    let config_size = u32at(bytes, 20)? as usize;
    if config_size < 4 || config_size % 4 != 0 || config_size != chunk.header - 20 {
        return Err(bad("invalid resource configuration length"));
    }
    let type_id = bytes[8] as u32;
    let flags = bytes[9];
    if flags > 2 {
        return Err(unsupported("unrecognized resource type flags"));
    }
    let count = u32at(bytes, 12)? as usize;
    let start = u32at(bytes, 16)? as usize;
    if count > spec_count || start % 4 != 0 {
        return Err(bad("invalid resource type entry count or alignment"));
    }
    let width = if flags == 2 { 2 } else { 4 };
    let table_end = chunk.header + count * width;
    if start < table_end || start > bytes.len() {
        return Err(bad("invalid resource entry table offset"));
    }
    // Every configured variant disqualifies configuration-invariant metadata.
    // Only exact supported qualifiers participate in launch selection.
    let config = sub(bytes, 20, config_size)?;
    let neutral = config[4..].iter().all(|&b| b == 0);
    let qualifiers = Qualifiers::from_config(config);
    let mut offsets = Vec::new();
    let mut last_sparse = None;
    for i in 0..count {
        let at = chunk.header + i * width;
        let (index, offset) = match flags {
            1 => {
                let index = u16at(bytes, at)? as usize;
                if index >= spec_count || last_sparse.is_some_and(|last| index <= last) {
                    return Err(bad("unordered or out-of-range sparse resource index"));
                }
                last_sparse = Some(index);
                (index, u32::from(u16at(bytes, at + 2)?) * 4)
            }
            2 => {
                let offset = u16at(bytes, at)?;
                if offset == u16::MAX {
                    continue;
                }
                (i, u32::from(offset) * 4)
            }
            _ => {
                let offset = u32at(bytes, at)?;
                if offset == u32::MAX {
                    continue;
                }
                (i, offset)
            }
        };
        if offset % 4 != 0 || offset as usize >= bytes.len() - start {
            return Err(bad("invalid resource entry offset"));
        }
        offsets.push((offset as usize, index));
    }
    // Identical offsets are permitted; distinct entries may not overlap.
    offsets.sort_unstable();
    let mut i = 0;
    while i < offsets.len() {
        let offset = offsets[i].0;
        let stop = i + offsets[i..].partition_point(|x| x.0 == offset);
        let next = offsets.get(stop).map_or(bytes.len() - start, |x| x.0);
        let value = simple_entry(sub(bytes, start + offset, next - offset)?, keys, strings)?;
        for &(_, index) in &offsets[i..stop] {
            let id = (package_id << 24) | (type_id << 16) | index as u32;
            if neutral {
                if out.neutral.insert(id, value).is_some() {
                    return Err(bad("duplicate default resource value"));
                }
            } else {
                out.configured.insert(id);
                if let Some(q) = qualifiers {
                    if out.variants.insert((id, q), value).is_some() {
                        return Err(bad("duplicate scalar resource variant"));
                    }
                }
            }
            if out.neutral.len() > MAX_ENTRIES
                || out.variants.len() > MAX_ENTRIES
                || out.configured.len() > MAX_ENTRIES
            {
                return Err(bad("scalar resource count limit"));
            }
        }
        i = stop;
    }
    Ok(())
}

/// Read a selected app's base-package scalar values. The default API remains
/// neutral; locale-only values are selected via the explicit locale API.
/// No split merging, dynamic references, or other resource types.
pub fn parse_package_resources(data: &[u8], expected_package: &str) -> Result<PackageResources> {
    parse_resources_with_layouts(data, expected_package, false)
}
pub(crate) fn parse_resources_with_layouts(
    data: &[u8],
    expected_package: &str,
    layouts: bool,
) -> Result<PackageResources> {
    if data.len() > MAX_RESOURCE_TABLE {
        return Err(bad("resource table exceeds limit"));
    }
    let table = Chunk::read(data)?;
    if table.kind != TABLE || table.header < 12 || table.bytes.len() != data.len() {
        return Err(bad("invalid compiled resource table"));
    }
    if u32at(table.bytes, 8)? != 1 {
        return Err(unsupported("multi-package resource table"));
    }
    let children = table.children()?;
    let mut pool = None;
    let mut package = None;
    for (_, child) in &children {
        match child.kind {
            POOL if pool.is_none() => pool = Some(child),
            PACKAGE if package.is_none() => package = Some(child),
            POOL | PACKAGE => return Err(bad("duplicate resource table section")),
            _ => return Err(unsupported("unrecognized resource table section")),
        }
    }
    let pool = pool.ok_or_else(|| bad("missing global resource string pool"))?;
    let strings = pool.strings()?;
    let styled = styles(pool, &strings)?;
    let package = package.ok_or_else(|| bad("missing resource package"))?;
    if package.header != 284 && package.header != 288 {
        return Err(unsupported("unsupported resource package header"));
    }
    let id = u32at(package.bytes, 8)?;
    if !(2..=255).contains(&id) || package_name(package.bytes)? != expected_package {
        return Err(bad("resource package does not match selected app"));
    }
    if package.header == 288 && u32at(package.bytes, 284)? != 0 {
        return Err(unsupported("split resource type ID offsets"));
    }
    let children = package.children()?;
    let find_pool = |at: u32| -> Result<&Chunk<'_>> {
        children
            .iter()
            .find(|(offset, _)| *offset == at as usize)
            .map(|(_, child)| child)
            .filter(|child| child.kind == POOL)
            .ok_or_else(|| bad("invalid package string pool offset"))
    };
    let type_at = u32at(package.bytes, 268)?;
    let key_at = u32at(package.bytes, 276)?;
    if type_at == key_at {
        return Err(bad("resource type and key pools overlap"));
    }
    let types = find_pool(type_at)?.strings()?;
    let keys = find_pool(key_at)?.strings()?.len();
    if types.len() > 255 {
        return Err(bad("resource type count limit"));
    }
    let mut specs = BTreeMap::new();
    for (_, chunk) in &children {
        match chunk.kind {
            TYPE | SPEC => {
                if chunk.header < 16 {
                    return Err(bad("short resource type section"));
                }
                let ty = chunk.bytes[8];
                if ty == 0 || usize::from(ty) > types.len() {
                    return Err(bad("invalid resource type ID"));
                }
                if chunk.kind == SPEC {
                    let count = u32at(chunk.bytes, 12)? as usize;
                    if count > MAX_ENTRIES
                        || chunk.bytes.len() != chunk.header + count * 4
                        || specs.insert(ty, count).is_some()
                    {
                        return Err(bad("invalid resource type specification"));
                    }
                }
            }
            POOL => (),
            // No shared-library resolution, overlays, or staged alias remap.
            0x0203..=0x0206 => (),
            _ => return Err(unsupported("unrecognized resource package section")),
        }
    }
    let mut values = Values::default();
    for (_, chunk) in &children {
        if chunk.kind == TYPE {
            let ty = chunk.bytes[8];
            let count = *specs
                .get(&ty)
                .ok_or_else(|| bad("resource type lacks specification"))?;
            if matches!(
                types[usize::from(ty) - 1].as_str(),
                "string" | "integer" | "bool"
            ) || (layouts
                && matches!(
                    types[usize::from(ty) - 1].as_str(),
                    "layout" | "color" | "drawable" | "style"
                ))
            {
                read_type(chunk, id, count, keys, strings.len(), &mut values)?;
            }
        }
    }
    Ok(PackageResources {
        paint_types: types
            .iter()
            .enumerate()
            .filter(|(_, name)| matches!(name.as_str(), "color" | "drawable"))
            .map(|(i, _)| i as u32 + 1)
            .collect(),
        style_type: types
            .iter()
            .position(|t| t == "style")
            .map(|i| i as u32 + 1),
        layout_type: types
            .iter()
            .position(|t| t == "layout")
            .map(|i| i as u32 + 1),
        package: expected_package.to_owned(),
        strings,
        styled,
        values: values.neutral,
        variants: values.variants,
        configured: values.configured,
    })
}

pub fn parse_string_resources(data: &[u8], expected_package: &str) -> Result<StringResources> {
    parse_package_resources(data, expected_package)
}

#[cfg(test)]
mod exact_layout_files_tests {
    use super::*;

    #[test]
    fn layout_paths_preserve_exact_names_and_follow_local_aliases() {
        let aliases = BTreeMap::from([
            (0x7f010001, Value::String(0)),
            (0x7f010002, Value::Reference(0x7f020001)),
            (0x7f010003, Value::String(2)),
            (0x7f020001, Value::String(1)),
            (0x7f020002, Value::String(3)),
        ]);
        let resources = PackageResources {
            layout_type: Some(1),
            style_type: None,
            paint_types: BTreeSet::new(),
            package: "owned.fixture".into(),
            strings: vec![
                "res/A.xml".into(),
                "res/a.xml".into(),
                "res/../escape.xml".into(),
                "res/unrelated.xml".into(),
            ],
            styled: vec![false; 4],
            values: aliases,
            variants: BTreeMap::new(),
            configured: BTreeSet::new(),
        };
        assert_eq!(
            resources.layout_files(),
            BTreeSet::from(["res/A.xml", "res/a.xml"])
        );
    }
}
