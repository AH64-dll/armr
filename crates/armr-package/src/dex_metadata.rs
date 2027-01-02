//! Bounded, read-only DEX declaration metadata. Header/map/checksum and
//! declaration tables are format checks only; no APK authentication, bytecode
//! verification, class initialization, Java execution or Android permissions.
//! Encoding: https://source.android.com/docs/core/runtime/dex-format
#![forbid(unsafe_code)]
use crate::{preflight::dex_header, MetadataCheck};
use armr_types::{ArmrError, ErrorKind, Result};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const DEX_METADATA_FILE_CAP: usize = 16 * 1024 * 1024;
pub const DEX_METADATA_TOTAL_CAP: usize = 32 * 1024 * 1024;
pub const DEX_METADATA_FILES: usize = 64;
const MAX_STRINGS: usize = 262_144;
const MAX_IDS: usize = 65_535;
const MAX_CLASSES: usize = 32_768;
const MAX_META_BYTES: usize = 16 * 1024 * 1024;
const MAX_SIGNATURE: usize = 4096;
const NO_INDEX: u32 = u32::MAX;
const INTERFACE: u32 = 0x0200;
const NATIVE: u32 = 0x0100;
const STATIC: u32 = 0x0008;
const PRIVATE: u32 = 0x0002;
const CONSTRUCTOR: u32 = 0x10000;
const ABSTRACT: u32 = 0x0400;

#[derive(Debug, Clone)]
pub struct DexField {
    pub name: String,
    pub descriptor: String,
    pub access: u32,
}
#[derive(Debug, Clone)]
pub struct DexMethod {
    code_offset: usize,
    pub name: String,
    pub descriptor: String,
    pub access: u32,
}
impl DexMethod {
    pub fn is_native(&self) -> bool {
        self.access & NATIVE != 0
            && self.access & (ABSTRACT | CONSTRUCTOR) == 0
            && !matches!(self.name.as_str(), "<init>" | "<clinit>")
    }
    pub fn is_static(&self) -> bool {
        self.access & STATIC != 0
    }
}
#[derive(Debug, Clone)]
pub struct DexClass {
    /// Canonical JVM internal spelling (no L/; wrapper).
    pub name: String,
    pub superclass: Option<String>,
    pub interfaces: Vec<String>,
    pub access: u32,
    pub fields: Vec<DexField>,
    pub methods: Vec<DexMethod>,
    /// File-local offset, not parsed by read-only metadata inspection.
    pub static_values_offset: usize,
}
impl DexClass {
    pub fn is_interface(&self) -> bool {
        self.access & INTERFACE != 0
    }
}
#[derive(Debug, Default)]
pub struct DexMetadata {
    classes: BTreeMap<String, DexClass>,
    bytes: usize,
}
impl DexMetadata {
    pub fn class(&self, name: &str) -> Option<&DexClass> {
        self.classes.get(name)
    }
    pub fn classes(&self) -> impl Iterator<Item = &DexClass> {
        self.classes.values()
    }
    pub fn len(&self) -> usize {
        self.classes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }
    /// Merge a package's canonical root DEX entries. A duplicate definition
    /// (or cycle spanning multiple files) invalidates the entire proof.
    pub fn merge(&mut self, other: Self) -> Result<()> {
        if self.len() + other.len() > MAX_CLASSES || self.bytes + other.bytes > MAX_META_BYTES {
            return Err(limit());
        }
        if other
            .classes
            .keys()
            .any(|name| self.classes.contains_key(name))
        {
            return Err(bad("duplicate class definition in package DEX metadata"));
        }
        self.bytes += other.bytes;
        self.classes.extend(other.classes);
        Ok(())
    }
    /// An iterative topological check: no recursive traversal of untrusted
    /// graphs, no invented hierarchy for undeclared external types.
    pub fn validate_hierarchy(&self) -> Result<()> {
        let mut incoming: BTreeMap<&str, usize> =
            self.classes.keys().map(|s| (s.as_str(), 0)).collect();
        let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for class in self.classes.values() {
            for (parent, want_interface) in class
                .superclass
                .iter()
                .map(|p| (p, false))
                .chain(class.interfaces.iter().map(|p| (p, true)))
            {
                if let Some(target) = self.classes.get(parent) {
                    if target.is_interface() != want_interface {
                        return Err(bad("inconsistent DEX hierarchy kind"));
                    }
                    *incoming.get_mut(class.name.as_str()).unwrap() += 1;
                    dependents.entry(parent).or_default().push(&class.name);
                }
            }
        }
        let mut ready: VecDeque<&str> = incoming
            .iter()
            .filter_map(|(&name, &count)| (count == 0).then_some(name))
            .collect();
        let mut seen = 0usize;
        while let Some(name) = ready.pop_front() {
            seen += 1;
            for &child in dependents.get(name).into_iter().flatten() {
                let count = incoming.get_mut(child).unwrap();
                *count -= 1;
                if *count == 0 {
                    ready.push_back(child);
                }
            }
        }
        if seen != self.len() {
            return Err(bad("cyclic DEX class/interface hierarchy"));
        }
        Ok(())
    }
}
fn bad(message: &'static str) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, message)
}
fn limit() -> ArmrError {
    ArmrError::new(
        ErrorKind::Unsupported,
        "DEX declaration metadata exceeds supported budget",
    )
}
fn sub(data: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    data.get(
        at..at
            .checked_add(len)
            .ok_or_else(|| bad("DEX metadata offset overflow"))?,
    )
    .ok_or_else(|| bad("truncated DEX declaration"))
}
fn word(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(sub(data, at, 4)?.try_into().unwrap()))
}
fn half(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(sub(data, at, 2)?.try_into().unwrap()))
}
fn uleb(data: &[u8], at: &mut usize) -> Result<u32> {
    let mut value = 0u32;
    for i in 0..5 {
        let byte = sub(data, *at, 1)?[0];
        *at += 1;
        if i == 4 && byte > 0x0f {
            return Err(bad("DEX ULEB128 overflow"));
        }
        value |= u32::from(byte & 127) << (i * 7);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(bad("unterminated DEX ULEB128"))
}
fn budget(used: &mut usize, add: usize) -> Result<()> {
    *used = used
        .checked_add(add)
        .filter(|&n| n <= MAX_META_BYTES)
        .ok_or_else(limit)?;
    Ok(())
}
#[derive(Clone, Copy)]
struct Section {
    start: usize,
    end: usize,
    count: usize,
}
impl Section {
    fn contains(self, at: usize) -> bool {
        (self.start..self.end).contains(&at)
    }
}
fn sections(data: &[u8]) -> Result<BTreeMap<u16, Section>> {
    let at = word(data, 52)? as usize;
    let count = word(data, at)? as usize;
    let mut out = BTreeMap::new();
    let data_off = word(data, 108)? as usize;
    for i in 0..count {
        let item = at + 4 + i * 12;
        let kind = half(data, item)?;
        let start = word(data, item + 8)? as usize;
        let end = if i + 1 < count {
            word(data, item + 20)? as usize
        } else {
            data.len()
        };
        let n = word(data, item + 4)? as usize;
        if start >= end || (kind >= 0x1000 && start < data_off) {
            return Err(bad("invalid DEX section range"));
        }
        out.insert(
            kind,
            Section {
                start,
                end,
                count: n,
            },
        );
    }
    Ok(out)
}
fn fixed(
    data: &[u8],
    count_field: usize,
    offset_field: usize,
    width: usize,
    cap: usize,
) -> Result<(&[u8], usize)> {
    let count = word(data, count_field)? as usize;
    if count > cap {
        return Err(limit());
    }
    Ok((
        sub(data, word(data, offset_field)? as usize, count * width)?,
        count,
    ))
}
fn string_data(data: &[u8], used: &mut usize) -> Result<Vec<u16>> {
    let mut at = 0;
    let count = uleb(data, &mut at)? as usize;
    if count > MAX_META_BYTES / 2 {
        return Err(limit());
    }
    budget(used, count.checked_mul(2).ok_or_else(limit)?)?;
    let mut units = Vec::with_capacity(count.min(data.len()));
    loop {
        let first = sub(data, at, 1)?[0];
        at += 1;
        if first == 0 {
            break;
        }
        let (mut value, tails, minimum) = match first {
            1..=0x7f => (u16::from(first), 0, 1),
            0xc0..=0xdf => (u16::from(first & 31), 1, 0x80),
            0xe0..=0xef => (u16::from(first & 15), 2, 0x800),
            _ => return Err(bad("invalid DEX modified UTF-8")),
        };
        for _ in 0..tails {
            let byte = sub(data, at, 1)?[0];
            at += 1;
            if byte & 0xc0 != 0x80 {
                return Err(bad("invalid DEX string continuation"));
            }
            value = (value << 6) | u16::from(byte & 63);
        }
        if value < minimum && !(first == 0xc0 && value == 0) {
            return Err(bad("overlong DEX string encoding"));
        }
        if units.len() == count {
            return Err(bad("DEX string length mismatch"));
        }
        units.push(value);
    }
    if units.len() != count || data[at..].iter().any(|&byte| byte != 0) {
        return Err(bad("DEX string length or extent mismatch"));
    }
    Ok(units)
}
fn strings(data: &[u8], map: &BTreeMap<u16, Section>, used: &mut usize) -> Result<Vec<Vec<u16>>> {
    let (ids, count) = fixed(data, 56, 60, 4, MAX_STRINGS)?;
    if count == 0 {
        return Ok(Vec::new());
    }
    let section = *map
        .get(&0x2002)
        .ok_or_else(|| bad("missing DEX string data"))?;
    if section.count != count {
        return Err(bad("DEX string count/map mismatch"));
    }
    let mut offsets = Vec::with_capacity(count);
    for i in 0..count {
        let at = word(ids, i * 4)? as usize;
        if !section.contains(at) {
            return Err(bad("DEX string offset outside section"));
        }
        offsets.push((at, i));
    }
    offsets.sort_unstable();
    if offsets[0].0 != section.start || offsets.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err(bad("ambiguous or incomplete DEX string offsets"));
    }
    let mut result = vec![Vec::new(); count];
    for (i, &(at, slot)) in offsets.iter().enumerate() {
        let end = offsets.get(i + 1).map_or(section.end, |x| x.0);
        result[slot] = string_data(sub(data, at, end - at)?, used)?;
    }
    if result.windows(2).any(|w| w[0] >= w[1]) {
        return Err(bad("unsorted DEX string IDs"));
    }
    Ok(result)
}
fn string(strings: &[Vec<u16>], id: u32) -> Result<String> {
    let units = strings
        .get(id as usize)
        .ok_or_else(|| bad("invalid DEX string index"))?;
    if units.len() > MAX_SIGNATURE {
        return Err(limit());
    }
    String::from_utf16(units).map_err(|_| bad("non-scalar DEX declaration name"))
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_SIGNATURE
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '.' | ';' | '[' | ']' | '(' | ')' | '<' | '>' | '\\' | ':' | '\0'
                )
        })
}
fn class_name(descriptor: &str) -> Option<&str> {
    let name = descriptor.strip_prefix('L')?.strip_suffix(';')?;
    name.split('/').all(valid_name).then_some(name)
}
fn descriptor(value: &str) -> bool {
    let main = value.trim_start_matches('[');
    let dims = value.len() - main.len();
    dims <= 255
        && (class_name(main).is_some()
            || matches!(main, "Z" | "B" | "S" | "C" | "I" | "J" | "F" | "D")
            || dims == 0 && main == "V")
}
fn get_type(types: &[String], id: u32) -> Result<&str> {
    types
        .get(id as usize)
        .map(String::as_str)
        .ok_or_else(|| bad("DEX type index out of range"))
}
fn object_type(types: &[String], id: u32) -> Result<&str> {
    class_name(get_type(types, id)?).ok_or_else(|| bad("DEX class is not an object descriptor"))
}
fn type_lists(
    data: &[u8],
    section: Option<Section>,
    types: &[String],
) -> Result<BTreeMap<u32, Vec<u16>>> {
    let mut out = BTreeMap::new();
    let Some(section) = section else {
        return Ok(out);
    };
    if section.count > MAX_IDS || section.start % 4 != 0 {
        return Err(limit());
    }
    let mut at = section.start;
    let mut total = 0usize;
    for item in 0..section.count {
        let start = at;
        let count = word(data, at)? as usize;
        if count > MAX_IDS {
            return Err(limit());
        }
        total += count;
        if total > 262_144 {
            return Err(limit());
        }
        at += 4;
        if at + count * 2 > section.end {
            return Err(bad("truncated DEX type list"));
        }
        let mut list = Vec::with_capacity(count);
        for _ in 0..count {
            let index = half(data, at)?;
            at += 2;
            if get_type(types, index.into())? == "V" {
                return Err(bad("void DEX type list member"));
            }
            list.push(index);
        }
        // Each type_list starts on a four-byte boundary. The final item
        // can end at a halfword if the *next map section* is byte aligned
        // (D8 commonly places string_data immediately after it).
        if item + 1 < section.count {
            let next = (at + 3) & !3;
            if next > section.end || data[at..next].iter().any(|&b| b != 0) {
                return Err(bad("invalid padding before next DEX type list"));
            }
            at = next;
        }
        out.insert(start as u32, list);
    }
    if data[at..section.end].iter().any(|&b| b != 0) {
        return Err(bad("unmapped DEX type list data"));
    }
    Ok(out)
}
fn get_list(lists: &BTreeMap<u32, Vec<u16>>, at: u32) -> Result<&[u16]> {
    if at == 0 {
        Ok(&[])
    } else {
        lists
            .get(&at)
            .map(Vec::as_slice)
            .ok_or_else(|| bad("DEX list offset is not a mapped item"))
    }
}
fn shorty(ty: &str) -> char {
    if ty.starts_with(['[', 'L']) {
        'L'
    } else {
        ty.chars().next().unwrap()
    }
}
#[derive(Clone, Copy)]
struct FieldId {
    class: u16,
    ty: u16,
    name: u32,
}
#[derive(Clone, Copy)]
struct MethodId {
    class: u16,
    proto: u16,
    name: u32,
}
fn member_name(name: &str, method: bool) -> bool {
    !name.contains('/') && (valid_name(name) || method && matches!(name, "<init>" | "<clinit>"))
}
fn delta_index(data: &[u8], at: &mut usize, last: &mut u32, first: bool) -> Result<usize> {
    let delta = uleb(data, at)?;
    if !first && delta == 0 {
        return Err(bad("duplicate member in DEX class data"));
    }
    *last = last
        .checked_add(delta)
        .ok_or_else(|| bad("DEX member index overflow"))?;
    Ok(*last as usize)
}
struct Tables<'a> {
    types: &'a [String],
    strings: &'a [Vec<u16>],
    protos: &'a [String],
    fields: &'a [FieldId],
    methods: &'a [MethodId],
    code: Option<Section>,
}
impl Tables<'_> {
    fn declared_members(
        &self,
        data: &[u8],
        class_id: u32,
        class: &mut DexClass,
        used: &mut usize,
    ) -> Result<()> {
        let mut at = 0;
        let counts = [
            uleb(data, &mut at)?,
            uleb(data, &mut at)?,
            uleb(data, &mut at)?,
            uleb(data, &mut at)?,
        ];
        if counts.iter().any(|&n| n as usize > MAX_IDS) {
            return Err(limit());
        }
        let mut field_seen = BTreeSet::new();
        for (list, &count) in counts[..2].iter().enumerate() {
            let mut last = 0;
            for i in 0..count {
                let index = delta_index(data, &mut at, &mut last, i == 0)?;
                let access = uleb(data, &mut at)?;
                let id = self
                    .fields
                    .get(index)
                    .filter(|id| u32::from(id.class) == class_id)
                    .ok_or_else(|| bad("DEX field declaration belongs to another class"))?;
                if (access & STATIC != 0) != (list == 0) {
                    return Err(bad("DEX static/instance field declaration mismatch"));
                }
                if !field_seen.insert(index) {
                    return Err(bad("duplicate declared DEX field"));
                }
                let name = string(self.strings, id.name)?;
                let ty = get_type(self.types, id.ty.into())?;
                budget(used, name.len() + ty.len())?;
                class.fields.push(DexField {
                    name,
                    descriptor: ty.into(),
                    access,
                });
            }
        }
        let mut method_seen = BTreeSet::new();
        for (list, &count) in counts[2..].iter().enumerate() {
            let mut last = 0;
            for i in 0..count {
                let index = delta_index(data, &mut at, &mut last, i == 0)?;
                let access = uleb(data, &mut at)?;
                let code = uleb(data, &mut at)? as usize;
                let id = self
                    .methods
                    .get(index)
                    .filter(|id| u32::from(id.class) == class_id)
                    .ok_or_else(|| bad("DEX method declaration belongs to another class"))?;
                if !method_seen.insert(index) {
                    return Err(bad("duplicate declared DEX method"));
                }
                if access & (NATIVE | ABSTRACT) != 0 {
                    if code != 0 {
                        return Err(bad("native/abstract DEX method has code"));
                    }
                } else if code == 0 || code % 4 != 0 || !self.code.is_some_and(|s| s.contains(code))
                {
                    return Err(bad("DEX method code offset outside mapped code section"));
                }
                let name = string(self.strings, id.name)?;
                let descriptor = &self.protos[id.proto as usize];
                let constructor = matches!(name.as_str(), "<init>" | "<clinit>");
                let direct = access & (STATIC | PRIVATE | CONSTRUCTOR) != 0 || constructor;
                if direct != (list == 0)
                    || access & CONSTRUCTOR != 0 && !constructor
                    || access & NATIVE != 0
                        && (access & (ABSTRACT | CONSTRUCTOR) != 0 || constructor)
                    || constructor && !descriptor.ends_with(")V")
                    || name == "<init>" && access & STATIC != 0
                    || name == "<clinit>" && access & STATIC == 0
                {
                    return Err(bad("inconsistent DEX declared method flags/list"));
                }
                budget(used, name.len() + descriptor.len())?;
                class.methods.push(DexMethod {
                    code_offset: code,
                    name,
                    descriptor: descriptor.clone(),
                    access,
                });
            }
        }
        if data[at..].iter().any(|&b| b != 0) {
            return Err(bad("DEX class data extent mismatch"));
        }
        Ok(())
    }
}

/// Parse the declared class/type/proto/member metadata of one canonical DEX.
/// Referenced method IDs are not reported as declared methods unless the class
/// data actually contains their index. Code/annotations remain uninterpreted.
pub fn parse_dex_metadata(data: &[u8]) -> Result<DexMetadata> {
    decode_tables(data).map(|(metadata, _)| metadata)
}

// The ordinary inspection path never decodes or executes instructions. Only
// an explicitly requested diagnostic receives its bounded owned code model.
struct OwnedTables {
    types: Vec<String>,
    strings: Vec<Vec<u16>>,
    protos: Vec<String>,
    fields: Vec<FieldId>,
    methods: Vec<MethodId>,
    code: Option<Section>,
    encoded_arrays: Option<Section>,
}
fn decode_tables(data: &[u8]) -> Result<(DexMetadata, OwnedTables)> {
    if data.len() > DEX_METADATA_FILE_CAP {
        return Err(limit());
    }
    dex_header(data).map_err(|(state, msg)| {
        ArmrError::new(
            if state == MetadataCheck::Malformed {
                ErrorKind::InvalidInput
            } else {
                ErrorKind::Unsupported
            },
            msg,
        )
    })?;
    let map = sections(data)?;
    let mut temporary_budget = 0;
    let strings = strings(data, &map, &mut temporary_budget)?;
    let (type_ids, count) = fixed(data, 64, 68, 4, MAX_IDS)?;
    let mut types = Vec::with_capacity(count);
    let mut last = None;
    for i in 0..count {
        let idx = word(type_ids, i * 4)?;
        if last.is_some_and(|prev| prev >= idx) {
            return Err(bad("unsorted DEX type IDs"));
        }
        last = Some(idx);
        let ty = string(&strings, idx)?;
        if !descriptor(&ty) {
            return Err(bad("invalid DEX descriptor"));
        }
        budget(&mut temporary_budget, ty.len())?;
        types.push(ty);
    }
    let lists = type_lists(data, map.get(&0x1001).copied(), &types)?;
    let (proto_ids, count) = fixed(data, 72, 76, 12, MAX_IDS)?;
    let mut protos = Vec::with_capacity(count);
    let mut previous: Option<(u32, &[u16])> = None;
    for i in 0..count {
        let at = i * 12;
        let short = string(&strings, word(proto_ids, at)?)?;
        let ret = word(proto_ids, at + 4)?;
        let params = get_list(&lists, word(proto_ids, at + 8)?)?;
        if previous.is_some_and(|prev| prev >= (ret, params)) {
            return Err(bad("unsorted DEX prototypes"));
        }
        previous = Some((ret, params));
        let ret = get_type(&types, ret)?;
        let mut expected = String::from(shorty(ret));
        let mut desc = String::from("(");
        for &index in params {
            let ty = get_type(&types, index.into())?;
            expected.push(shorty(ty));
            desc.push_str(ty);
            if desc.len() > MAX_SIGNATURE {
                return Err(limit());
            }
        }
        desc.push(')');
        desc.push_str(ret);
        if short != expected || desc.len() > MAX_SIGNATURE {
            return Err(bad("invalid DEX prototype descriptor/shorty"));
        }
        budget(&mut temporary_budget, desc.len())?;
        protos.push(desc);
    }
    let (field_ids, count) = fixed(data, 80, 84, 8, MAX_IDS)?;
    let mut fields = Vec::with_capacity(count);
    let mut last = None;
    for i in 0..count {
        let at = i * 8;
        let id = FieldId {
            class: half(field_ids, at)?,
            ty: half(field_ids, at + 2)?,
            name: word(field_ids, at + 4)?,
        };
        let key = (id.class, id.name, id.ty);
        if last.is_some_and(|prev| prev >= key) {
            return Err(bad("unsorted DEX field IDs"));
        }
        last = Some(key);
        object_type(&types, id.class.into())?;
        if get_type(&types, id.ty.into())? == "V"
            || !member_name(&string(&strings, id.name)?, false)
        {
            return Err(bad("invalid DEX field ID"));
        }
        fields.push(id);
    }
    let (method_ids, count) = fixed(data, 88, 92, 8, MAX_IDS)?;
    let mut methods = Vec::with_capacity(count);
    let mut last = None;
    for i in 0..count {
        let at = i * 8;
        let id = MethodId {
            class: half(method_ids, at)?,
            proto: half(method_ids, at + 2)?,
            name: word(method_ids, at + 4)?,
        };
        let key = (id.class, id.name, id.proto);
        if last.is_some_and(|prev| prev >= key) {
            return Err(bad("unsorted DEX method IDs"));
        }
        last = Some(key);
        let ty = get_type(&types, id.class.into())?;
        if !(class_name(ty).is_some() || ty.starts_with('['))
            || id.proto as usize >= protos.len()
            || !member_name(&string(&strings, id.name)?, true)
        {
            return Err(bad("invalid DEX method ID"));
        }
        methods.push(id);
    }
    let tables = Tables {
        types: &types,
        strings: &strings,
        protos: &protos,
        fields: &fields,
        methods: &methods,
        code: map.get(&0x2001).copied(),
    };
    let (class_defs, count) = fixed(data, 96, 100, 32, MAX_CLASSES)?;
    let mut output = DexMetadata::default();
    let mut declared = Vec::new();
    let class_data = map.get(&0x2000).copied();
    for i in 0..count {
        let at = i * 32;
        let class_id = word(class_defs, at)?;
        let name = object_type(&types, class_id)?;
        let access = word(class_defs, at + 4)?;
        let super_idx = word(class_defs, at + 8)?;
        let superclass = if super_idx == NO_INDEX {
            if name != "java/lang/Object" {
                return Err(bad("DEX class lacks superclass"));
            }
            None
        } else {
            Some(object_type(&types, super_idx)?.to_owned())
        };
        if access & INTERFACE != 0 && superclass.as_deref() != Some("java/lang/Object") {
            return Err(bad("invalid DEX interface superclass"));
        }
        let mut interfaces = Vec::new();
        let mut distinct = BTreeSet::new();
        for &idx in get_list(&lists, word(class_defs, at + 12)?)? {
            let interface = object_type(&types, idx.into())?;
            if !distinct.insert(interface) || interface == name {
                return Err(bad("duplicate/self DEX interface"));
            }
            budget(&mut output.bytes, interface.len())?;
            interfaces.push(interface.to_owned());
        }
        let source = word(class_defs, at + 16)?;
        if source != NO_INDEX && source as usize >= strings.len() {
            return Err(bad("invalid DEX source file index"));
        }
        for (field, kind) in [(20, 0x2006), (28, 0x2005)] {
            let offset = word(class_defs, at + field)? as usize;
            if offset != 0 && !map.get(&kind).is_some_and(|s| s.contains(offset)) {
                return Err(bad(
                    "DEX annotation/static-value offset outside mapped section",
                ));
            }
        }
        let static_values_offset = word(class_defs, at + 28)? as usize;
        let offset = word(class_defs, at + 24)? as usize;
        if offset != 0 {
            if !class_data.is_some_and(|s| s.contains(offset)) {
                return Err(bad("DEX class data outside mapped section"));
            }
            declared.push((offset, class_id, name));
        }
        budget(
            &mut output.bytes,
            name.len() * 2 + superclass.as_ref().map_or(0, String::len),
        )?;
        if output
            .classes
            .insert(
                name.into(),
                DexClass {
                    name: name.into(),
                    superclass,
                    interfaces,
                    access,
                    fields: Vec::new(),
                    methods: Vec::new(),
                    static_values_offset,
                },
            )
            .is_some()
        {
            return Err(bad("duplicate DEX class definition"));
        }
    }
    declared.sort_unstable();
    if let Some(section) = class_data {
        if declared.len() != section.count
            || declared.first().is_none_or(|x| x.0 != section.start)
            || declared.windows(2).any(|w| w[0].0 == w[1].0)
        {
            return Err(bad("DEX class data map/count mismatch"));
        }
        for (i, &(start, class_id, name)) in declared.iter().enumerate() {
            let end = declared.get(i + 1).map_or(section.end, |x| x.0);
            tables.declared_members(
                sub(data, start, end - start)?,
                class_id,
                output.classes.get_mut(name).unwrap(),
                &mut output.bytes,
            )?;
        }
    }
    output.validate_hierarchy()?;
    let code = tables.code;
    Ok((
        output,
        OwnedTables {
            types,
            strings,
            protos,
            fields,
            methods,
            code,
            encoded_arrays: map.get(&0x2005).copied(),
        },
    ))
}

#[path = "dex_managed_image.rs"]
mod managed_image;
pub use managed_image::{
    activity_lifecycle_phase, exact_owned_instance_native, managed_call_signature,
    managed_class_initializer_opcode, managed_object_constructor_plan, managed_program_parts,
    managed_program_parts_with_native_jint, ordinary_call_signature,
    ordinary_initializer_composition_opcode, owned_instance_signature,
    verify_managed_activity_layer_constructor, verify_managed_object_constructor,
    ManagedActivityBase, ManagedBody, ManagedCallSignature, ManagedConstructorChild,
    ManagedConstructorPlan, ManagedFamilyCall, ManagedFamilyDispatch, ManagedFamilyTarget,
    ManagedField, ManagedFieldKind, ManagedInterfaceTargets, ManagedObjectClass,
    ManagedObjectField, ManagedObjectMethod, ManagedObjectNativeMethod, ManagedObjectType,
    ManagedOrdinaryVirtual, ManagedProgram, ManagedRef, ManagedStaticSlot,
};

pub(crate) use managed_image::sparse_dex_report;
