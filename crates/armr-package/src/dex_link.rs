//! Link the small managed instruction subset across the APK's own DEX files.
//! The wire format's u16 IDs, file offsets, and code items are file-local.
//! Relocate *only* index operands in selected code, never a literal, branch,
//! register or payload. Method identities are shared by full JVM signature.
use super::*;
const FIELD_STATIC: u32 = 0x0008;
const MAX_PRIMITIVE_STATIC_VALUES: usize = 32;
/// Validated file-local declaration index; executable operand pools are
/// deliberately separate and grow only from selected bodies in sparse mode.
pub(super) struct Linked<'a> {
    pub meta: DexMetadata,
    pub units: Vec<Unit<'a>>,
    pub owners: BTreeMap<String, usize>,
    pub pools: Pools,
    pub stats: SourceStats,
}
#[derive(Default, Debug, Clone, Copy)]
pub(super) struct SourceStats {
    pub bytes: usize,
    pub strings: usize,
    pub types: usize,
    pub fields: usize,
    pub methods: usize,
    pub classes: usize,
    pub code_items: usize,
}
#[derive(Default)]
pub(super) struct Pools {
    pub refs: Vec<ManagedRef>,
    pub strings: Vec<String>,
    pub types: Vec<String>,
    pub field_refs: Vec<(String, String, String)>,
    pub class_literals: BTreeSet<usize>,
    pub interface_refs: BTreeSet<usize>,
    // Method identities must be canonical across every file. Other selected
    // operands retain their actual source-file identity, just as before.
    method_ids: BTreeMap<ManagedRef, u16>,
    local_ids: BTreeMap<(usize, u8, u16), u16>,
    bytes: usize,
}
impl Pools {
    pub fn payload_bytes(&self) -> usize {
        self.bytes
    }
    fn bounded_id(len: usize, cap: usize) -> Result<u16> {
        if len >= cap {
            return Err(unsupported("selected DEX operand pool budget exceeded"));
        }
        u16::try_from(len).map_err(|_| limit())
    }
    fn method(&mut self, key: ManagedRef) -> Result<u16> {
        if let Some(id) = self.method_ids.get(&key) {
            return Ok(*id);
        }
        let id = Self::bounded_id(self.refs.len(), 16384)?;
        budget(
            &mut self.bytes,
            2 * (key.class.len() + key.name.len() + key.signature.len()),
        )?;
        self.refs.push(key.clone());
        self.method_ids.insert(key, id);
        Ok(id)
    }
    pub fn declaration(&mut self, owner: &str, m: &DexMethod) -> Result<u16> {
        self.method(ManagedRef {
            class: owner.to_owned(),
            name: m.name.clone(),
            signature: m.descriptor.clone(),
        })
    }
    fn operand(&mut self, unit: &Unit<'_>, kind: u8, local: u16) -> Result<u16> {
        let key = (unit.file, kind, local);
        if let Some(id) = self.local_ids.get(&key) {
            return Ok(*id);
        }
        let table = unit
            .local
            .as_ref()
            .ok_or_else(|| bad("missing source-local DEX table"))?;
        let idx = usize::from(local);
        let id = match kind {
            0 => {
                let raw = table
                    .strings
                    .get(idx)
                    .ok_or_else(|| bad("DEX string operand outside declaring file"))?;
                if raw.len() > 4096 {
                    return Err(limit());
                }
                let text = String::from_utf16(raw).map_err(|_| {
                    unsupported("unpaired UTF16 literal not supported in managed pilot")
                })?;
                let id = Self::bounded_id(self.strings.len(), 16384)?;
                budget(&mut self.bytes, text.len())?;
                self.strings.push(text);
                id
            }
            1 => {
                let ty = unit
                    .types
                    .get(idx)
                    .ok_or_else(|| bad("DEX type operand outside declaring file"))?;
                let id = Self::bounded_id(self.types.len(), 65535)?;
                budget(&mut self.bytes, ty.len())?;
                self.types.push(ty.clone());
                id
            }
            2 => {
                let f = table
                    .fields
                    .get(idx)
                    .ok_or_else(|| bad("DEX field operand outside declaring file"))?;
                let owner = object_type(&unit.types, u32::from(f.class))?;
                let name = string(&table.strings, f.name)?;
                let ty = get_type(&unit.types, u32::from(f.ty))?;
                let id = Self::bounded_id(self.field_refs.len(), 65535)?;
                budget(&mut self.bytes, owner.len() + name.len() + ty.len())?;
                self.field_refs
                    .push((owner.to_owned(), name, ty.to_owned()));
                id
            }
            3 => {
                let m = table
                    .methods
                    .get(idx)
                    .ok_or_else(|| bad("method reference outside its declaring DEX"))?;
                let ty = get_type(&unit.types, u32::from(m.class))?;
                let owner = class_name(ty).unwrap_or(ty);
                let name = string(&table.strings, m.name)?;
                let sig = table
                    .protos
                    .get(usize::from(m.proto))
                    .ok_or_else(|| bad("DEX method prototype missing"))?;
                self.method(ManagedRef {
                    class: owner.to_owned(),
                    name,
                    signature: sig.clone(),
                })?
            }
            _ => return Err(bad("invalid linked DEX operand kind")),
        };
        self.local_ids.insert(key, id);
        Ok(id)
    }
}
struct LocalTables {
    strings: Vec<Vec<u16>>,
    protos: Vec<String>,
    fields: Vec<FieldId>,
    methods: Vec<MethodId>,
}
struct Pool {
    base: usize,
    len: usize,
}
impl Pool {
    fn index(&self, local: u16) -> Result<u16> {
        let idx = usize::from(local);
        if idx >= self.len {
            return Err(bad("DEX operand outside its declaring file"));
        }
        u16::try_from(self.base + idx).map_err(|_| limit())
    }
}
pub(super) struct Unit<'a> {
    data: &'a [u8],
    file: usize,
    local: Option<LocalTables>,
    starts: Vec<usize>,
    end: usize,
    pub types: Vec<String>,
    str_pool: Pool,
    type_pool: Pool,
    field_pool: Pool,
    method_map: Vec<u16>,
    encoded_arrays: Option<Section>,
}
impl Unit<'_> {
    pub fn code(&self, start: usize) -> Result<&[u8]> {
        let i = self
            .starts
            .binary_search(&start)
            .map_err(|_| bad("unknown file-local DEX code offset"))?;
        let end = self.starts.get(i + 1).copied().unwrap_or(self.end);
        sub(self.data, start, end - start)
    }
    pub fn relocate(&self, raw: &[u8], pools: &mut Pools) -> Result<Vec<u16>> {
        if raw.len() % 2 != 0 {
            return Err(bad("unaligned DEX code bytes"));
        }
        let mut code: Vec<u16> = raw
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        let mut at = 0;
        while at < code.len() {
            let (span, payload) = crate::managed_item_span(&code, at)?;
            if !payload {
                let op = code[at] as u8;
                match op {
                    0x1a
                    | 0x1c
                    | 0x1f
                    | 0x20
                    | 0x22
                    | 0x23
                    | 0x52..=0x6d
                    | 0x6e..=0x72
                    | 0x74..=0x78 => {
                        let operand = &mut code[at + 1];
                        *operand = if self.local.is_some() {
                            let kind = match op {
                                0x1a => 0,
                                0x1c | 0x1f | 0x20 | 0x22 | 0x23 => 1,
                                0x52..=0x6d => 2,
                                _ => 3,
                            };
                            pools.operand(self, kind, *operand)?
                        } else {
                            match op {
                                0x1a => self.str_pool.index(*operand)?,
                                0x1c | 0x1f | 0x20 | 0x22 | 0x23 => {
                                    self.type_pool.index(*operand)?
                                }
                                0x52..=0x6d => self.field_pool.index(*operand)?,
                                _ => *self.method_map.get(usize::from(*operand)).ok_or_else(
                                    || bad("method reference outside its declaring DEX"),
                                )?,
                            }
                        };
                        if op == 0x1c {
                            pools.class_literals.insert(usize::from(*operand));
                        }
                        if matches!(op, 0x72 | 0x78) {
                            pools.interface_refs.insert(usize::from(*operand));
                        }
                    }
                    _ => {}
                }
            }
            at += span;
        }
        Ok(code)
    }
    #[cfg(test)]
    pub fn primitive_static_values(&self, class: &DexClass) -> Result<Vec<i64>> {
        self.exact_static_values(class, &[])
    }
    pub fn exact_static_values(
        &self,
        class: &DexClass,
        object_owners: &[&str],
    ) -> Result<Vec<i64>> {
        let mut fields = Vec::new();
        for field in &class.fields {
            if field.access & FIELD_STATIC != 0 {
                fields.push(field.descriptor.as_str());
            }
        }
        if fields.len() > MAX_PRIMITIVE_STATIC_VALUES {
            return Err(limit());
        }
        for &descriptor in &fields {
            if super::static_kind(descriptor, object_owners).is_none() {
                return Err(unsupported(
                    "DEX static value has unsupported primitive field type",
                ));
            }
        }
        if class.static_values_offset == 0 {
            return Ok(vec![0; fields.len()]);
        }
        let section = self
            .encoded_arrays
            .ok_or_else(|| bad("DEX static values offset has no mapped section"))?;
        if !section.contains(class.static_values_offset) {
            return Err(bad("DEX static values offset outside its declaring file"));
        }
        // A pointer into another encoded array or interior element is not
        // a class static_values item. Check actual mapped record boundaries.
        let (start, end) = encoded_static_extent(self.data, section, class.static_values_offset)?;
        let raw = sub(self.data, start, end - start)?;
        let mut at = 0;
        let encoded = uleb(raw, &mut at)? as usize;
        if encoded > fields.len() {
            return Err(bad("DEX static value array exceeds static field count"));
        }
        let mut values = Vec::with_capacity(fields.len());
        for &descriptor in &fields[..encoded] {
            if matches!(
                super::static_kind(descriptor, object_owners),
                Some(ManagedFieldKind::ObjectRef(_))
            ) {
                // The only encoded reference constant modeled here is VALUE_NULL with value_arg=0.
                if sub(raw, at, 1)?[0] != 0x1e {
                    return Err(unsupported(
                        "encoded ordinary reference static value must be exact null",
                    ));
                }
                at += 1;
                values.push(0);
            } else {
                values.push(decode_primitive_static_value(descriptor, raw, &mut at)?);
            }
        }
        if at != raw.len() {
            return Err(bad("DEX static value array extent mismatch"));
        }
        values.resize(fields.len(), 0);
        Ok(values)
    }
}

fn encoded_static_extent(data: &[u8], section: Section, wanted: usize) -> Result<(usize, usize)> {
    let raw = sub(data, section.start, section.end - section.start)?;
    let mut at = 0;
    let mut values = 0usize;
    let mut found = None;
    if section.count > 16_384 {
        return Err(limit());
    }
    for _ in 0..section.count {
        let start = at;
        skip_encoded_values(raw, &mut at, 0, &mut values, false)?;
        if section.start + start == wanted {
            found = Some((wanted, section.start + at));
        }
    }
    if raw[at..].iter().any(|&v| v != 0) {
        return Err(bad("DEX encoded-array mapped extent mismatch"));
    }
    found.ok_or_else(|| bad("DEX static values offset is not an encoded-array boundary"))
}
fn skip_encoded_values(
    data: &[u8],
    at: &mut usize,
    depth: usize,
    budget: &mut usize,
    annotation: bool,
) -> Result<()> {
    if depth >= 16 {
        return Err(limit());
    }
    if annotation {
        uleb(data, at)?; // annotation type_idx, unused structural metadata
    }
    let count = uleb(data, at)? as usize;
    *budget = budget
        .checked_add(count)
        .filter(|n| *n <= 65_536)
        .ok_or_else(limit)?;
    for _ in 0..count {
        if annotation {
            uleb(data, at)?; // element name_idx
        }
        let h = sub(data, *at, 1)?[0];
        *at += 1;
        let a = h >> 5;
        let t = h & 0x1f;
        let max_arg = match t {
            0x00 => 0,
            0x02 | 0x03 => 1,
            0x04 | 0x10 | 0x15..=0x1b => 3,
            0x06 | 0x11 => 7,
            0x1c | 0x1d if a == 0 => {
                skip_encoded_values(data, at, depth + 1, budget, t == 0x1d)?;
                continue;
            }
            0x1e if a == 0 => continue,
            0x1f if a <= 1 => continue,
            _ => return Err(bad("invalid DEX encoded-array value header")),
        };
        if a > max_arg {
            return Err(bad("invalid DEX encoded-array value width"));
        }
        sub(data, *at, usize::from(a) + 1)?;
        *at += usize::from(a) + 1;
    }
    Ok(())
}
fn encoded_unsigned(data: &[u8], at: &mut usize, width: usize) -> Result<u64> {
    let raw = sub(data, *at, width)?;
    *at += width;
    let mut value = 0u64;
    for (i, &byte) in raw.iter().enumerate() {
        value |= u64::from(byte) << (i * 8);
    }
    Ok(value)
}

fn sign_extend_encoded(value: u64, width: usize) -> i64 {
    let bits = width * 8;
    if bits == 64 {
        value as i64
    } else if value & (1u64 << (bits - 1)) != 0 {
        (value | (!0u64 << bits)) as i64
    } else {
        value as i64
    }
}

fn decode_primitive_static_value(descriptor: &str, data: &[u8], at: &mut usize) -> Result<i64> {
    let header = sub(data, *at, 1)?[0];
    *at += 1;
    let arg = header >> 5;
    let ty = header & 0x1f;
    match (descriptor, ty) {
        ("B", 0x00) => {
            if arg != 0 {
                return Err(bad("invalid DEX byte encoded value"));
            }
            Ok(sign_extend_encoded(encoded_unsigned(data, at, 1)?, 1))
        }
        ("S", 0x02) => {
            if arg > 1 {
                return Err(bad("invalid DEX short encoded value width"));
            }
            let width = usize::from(arg) + 1;
            Ok(sign_extend_encoded(
                encoded_unsigned(data, at, width)?,
                width,
            ))
        }
        ("C", 0x03) => {
            if arg > 1 {
                return Err(bad("invalid DEX char encoded value width"));
            }
            let width = usize::from(arg) + 1;
            Ok(encoded_unsigned(data, at, width)? as i64)
        }
        ("I", 0x04) => {
            if arg > 3 {
                return Err(bad("invalid DEX int encoded value width"));
            }
            let width = usize::from(arg) + 1;
            Ok(sign_extend_encoded(
                encoded_unsigned(data, at, width)?,
                width,
            ))
        }
        ("J", 0x06) => {
            let width = usize::from(arg) + 1;
            Ok(sign_extend_encoded(
                encoded_unsigned(data, at, width)?,
                width,
            ))
        }
        ("Z", 0x1f) => {
            if arg > 1 {
                return Err(bad("invalid DEX boolean encoded value"));
            }
            Ok(i64::from(arg))
        }
        (_, 0x00 | 0x02 | 0x03 | 0x04 | 0x06 | 0x1f) => {
            Err(bad("DEX static value type does not match field type"))
        }
        (_, 0x10 | 0x11 | 0x15..=0x1e) => {
            Err(unsupported("unsupported DEX encoded static value type"))
        }
        _ => Err(bad("invalid DEX encoded value type")),
    }
}

/// The existing metadata parser envelope bounds retained source input. Sparse
/// linking does not admit more executable methods/classes/operands. The old
/// eager global-pool path remains for controlled comparisons only.
pub(super) fn collect<'a>(parts: &[&'a [u8]], sparse: bool) -> Result<Linked<'a>> {
    let fail = || unsupported("managed app exceeds bounded multi-DEX declaration pool");
    let (member_cap, total_cap) = if sparse {
        (DEX_METADATA_FILE_CAP, DEX_METADATA_FILE_CAP)
    } else {
        (4 * 1024 * 1024, 6 * 1024 * 1024)
    };
    let total = parts
        .iter()
        .try_fold(0usize, |n, p| n.checked_add(p.len()))
        .ok_or_else(fail)?;
    if !(1..=4).contains(&parts.len())
        || parts.iter().any(|p| p.len() > member_cap)
        || total > total_cap
    {
        return Err(fail());
    }
    let mut joined = Linked {
        meta: DexMetadata::default(),
        units: Vec::new(),
        owners: BTreeMap::new(),
        pools: Pools::default(),
        stats: SourceStats {
            bytes: total,
            ..SourceStats::default()
        },
    };
    for (index, &data) in parts.iter().enumerate() {
        if !(data.starts_with(b"dex\n035\0") || data.starts_with(b"dex\n038\0")) {
            return Err(unsupported("managed app requires bounded DEX 035/038"));
        }
        let (meta, table) = decode_tables(data)?;
        if !sparse
            && (meta.len() + joined.meta.len() > 2048
                || table.strings.len() + joined.pools.strings.len() > 16384
                || table.methods.len() > 16384
                || table.types.len() + joined.pools.types.len() > 65535
                || table.fields.len() + joined.pools.field_refs.len() > 65535)
        {
            return Err(fail());
        }
        joined.stats.classes += meta.len();
        joined.stats.strings += table.strings.len();
        joined.stats.types += table.types.len();
        joined.stats.fields += table.fields.len();
        joined.stats.methods += table.methods.len();
        for c in meta.classes() {
            if joined.owners.insert(c.name.clone(), index).is_some() {
                return Err(bad("duplicate class definition across DEX files"));
            }
        }
        let mut starts: Vec<_> = meta
            .classes()
            .flat_map(|c| c.methods.iter().map(|m| m.code_offset).filter(|&a| a != 0))
            .collect();
        if !sparse && starts.len() > 16384 {
            return Err(fail());
        }
        starts.sort_unstable();
        starts.dedup();
        joined.stats.code_items += starts.len();
        let end = match table.code {
            Some(section)
                if section.count == starts.len()
                    && starts.first() == Some(&section.start)
                    && starts.last().is_some_and(|a| *a < section.end) =>
            {
                section.end
            }
            None if starts.is_empty() => 0,
            _ => return Err(bad("ambiguous file-local DEX code item extents")),
        };
        let str_pool = Pool {
            base: joined.pools.strings.len(),
            len: table.strings.len(),
        };
        let type_pool = Pool {
            base: joined.pools.types.len(),
            len: table.types.len(),
        };
        let field_pool = Pool {
            base: joined.pools.field_refs.len(),
            len: table.fields.len(),
        };
        let mut method_map = Vec::new();
        let encoded_arrays = table.encoded_arrays;
        let local = if sparse {
            Some(LocalTables {
                strings: table.strings,
                protos: table.protos,
                fields: table.fields,
                methods: table.methods,
            })
        } else {
            for s in &table.strings {
                if s.len() > 4096 {
                    return Err(limit());
                }
                let text = String::from_utf16(s).map_err(|_| {
                    unsupported("unpaired UTF16 literal not supported in managed pilot")
                })?;
                budget(&mut joined.pools.bytes, text.len())?;
                joined.pools.strings.push(text);
            }
            for ty in &table.types {
                budget(&mut joined.pools.bytes, ty.len())?;
                joined.pools.types.push(ty.clone());
            }
            for f in &table.fields {
                let class = object_type(&table.types, u32::from(f.class))?;
                let name = string(&table.strings, f.name)?;
                let ty = get_type(&table.types, u32::from(f.ty))?;
                budget(&mut joined.pools.bytes, class.len() + name.len() + ty.len())?;
                joined
                    .pools
                    .field_refs
                    .push((class.to_owned(), name, ty.to_owned()));
            }
            method_map.reserve(table.methods.len());
            for m in &table.methods {
                let ty = get_type(&table.types, u32::from(m.class))?;
                let owner = class_name(ty).unwrap_or(ty);
                let name = string(&table.strings, m.name)?;
                let sig = &table.protos[m.proto as usize];
                method_map.push(joined.pools.method(ManagedRef {
                    class: owner.to_owned(),
                    name,
                    signature: sig.clone(),
                })?);
            }
            None
        };
        joined.meta.merge(meta)?;
        joined.units.push(Unit {
            data,
            file: index,
            local,
            starts,
            end,
            types: table.types,
            str_pool,
            type_pool,
            field_pool,
            method_map,
            encoded_arrays,
        });
    }
    joined.meta.validate_hierarchy()?;
    Ok(joined)
}
/// Preserve reserved namespace refusal for executable admission, independent
/// of which bodies are selected. Read-only inspection may report the names.
pub(super) fn validate_executable_names(meta: &DexMetadata) -> Result<()> {
    if meta.classes().any(|c| {
        ["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|p| c.name.starts_with(p))
    }) {
        return Err(unsupported(
            "managed package declares a reserved platform class",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod invoke_range_tests {
    use super::*;

    #[test]
    fn relocate_range_invoke_method_index() {
        for op in [0x74u8, 0x75, 0x76, 0x77] {
            let unit = Unit {
                data: &[],
                file: 0,
                local: None,
                starts: Vec::new(),
                end: 0,
                types: Vec::new(),
                str_pool: Pool { base: 0, len: 0 },
                type_pool: Pool { base: 0, len: 0 },
                field_pool: Pool { base: 0, len: 0 },
                method_map: vec![7],
                encoded_arrays: None,
            };
            let raw = [op, 0x01, 0, 0, 0x10, 0];
            assert_eq!(
                unit.relocate(&raw, &mut Pools::default()).unwrap(),
                vec![u16::from(op) | 0x0100, 7, 0x0010]
            );
        }
    }
}

#[cfg(test)]
mod primitive_static_values_tests {
    use super::*;

    fn make_unit(data: &[u8], encoded_arrays: Option<Section>) -> Unit<'_> {
        Unit {
            data,
            file: 0,
            local: None,
            starts: Vec::new(),
            end: 0,
            types: Vec::new(),
            str_pool: Pool { base: 0, len: 0 },
            type_pool: Pool { base: 0, len: 0 },
            field_pool: Pool { base: 0, len: 0 },
            method_map: Vec::new(),
            encoded_arrays,
        }
    }

    fn field(name: &str, descriptor: &str) -> DexField {
        DexField {
            name: name.into(),
            descriptor: descriptor.into(),
            access: 0x0008,
        }
    }

    fn make_class(fields: Vec<DexField>, static_values_offset: usize) -> DexClass {
        DexClass {
            name: "test/Owner".into(),
            superclass: Some("java/lang/Object".into()),
            interfaces: Vec::new(),
            access: 0x0001,
            fields,
            methods: Vec::new(),
            static_values_offset,
        }
    }

    #[test]
    fn decodes_primitive_values_and_defaults() {
        let data = vec![
            0xaa, 0xbb, 6, // prefix and array size
            0x00, 0xfe, // byte -2
            0x02, 0x80, // short -128, sign-extended from one byte
            0x23, 0x34, 0x12, // char 0x1234, zero-extended
            0x64, 0xfe, 0xff, 0xff, 0xff, // int -2
            0xe6, 0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, // long -2
            0x3f, // boolean true
        ];
        let unit = make_unit(
            &data,
            Some(Section {
                start: 2,
                end: data.len(),
                count: 1,
            }),
        );
        let owner = make_class(
            vec![
                field("b", "B"),
                field("s", "S"),
                field("c", "C"),
                field("i", "I"),
                field("j", "J"),
                field("z", "Z"),
                field("defaulted", "I"),
            ],
            2,
        );
        assert_eq!(
            unit.primitive_static_values(&owner).unwrap(),
            vec![-2, -128, 0x1234, -2, -2, 1, 0]
        );
        let absent = make_class(owner.fields.clone(), 0);
        let empty = make_unit(&[], None);
        assert_eq!(empty.primitive_static_values(&absent).unwrap(), vec![0; 7]);
    }

    #[test]
    fn exact_array_boundary_and_unused_encoded_value_types() {
        let data = [0, 0, 1, 0x17, 0, 1, 0x04, 7];
        let unit = make_unit(
            &data,
            Some(Section {
                start: 2,
                end: data.len(),
                count: 2,
            }),
        );
        assert_eq!(
            unit.primitive_static_values(&make_class(vec![field("i", "I")], 5))
                .unwrap(),
            vec![7]
        );
        assert!(unit
            .primitive_static_values(&make_class(vec![field("i", "I")], 6))
            .is_err());
    }

    #[test]
    fn exact_ordinary_static_reference_allows_only_encoded_null() {
        let owner = make_class(vec![field("ref", "Ltest/Node;"), field("count", "I")], 2);
        for (header, ok) in [(0x1e, true), (0x3e, false), (0x04, false), (0x17, false)] {
            let data = vec![0, 0, 2, header, 0x04, 3];
            let unit = make_unit(
                &data,
                Some(Section {
                    start: 2,
                    end: data.len(),
                    count: 1,
                }),
            );
            let values = unit.exact_static_values(&owner, &["test/Node"]);
            if ok {
                assert_eq!(values.unwrap(), vec![0, 3]);
            } else {
                assert!(values.is_err());
            }
            assert!(unit.exact_static_values(&owner, &[]).is_err());
        }
        let absent = make_class(owner.fields, 0);
        assert_eq!(
            make_unit(&[], None)
                .exact_static_values(&absent, &["test/Node"])
                .unwrap(),
            vec![0, 0]
        );
    }
    #[test]
    fn rejects_invalid_or_unsupported_static_values() {
        let cases = vec![
            (vec![1, 0x1e], "I"),       // null for a primitive field
            (vec![1, 0x5f], "Z"),       // invalid boolean value_arg
            (vec![1, 0x06, 0x00], "I"), // long encoded for int field
            (vec![2], "I"),             // more values than fields
            (vec![1, 0x04], "I"),       // truncated int
            (vec![1, 0x00], "B"),       // truncated byte
        ];
        for (data, descriptor) in cases {
            let data = [vec![0, 0], data].concat();
            let unit = make_unit(
                &data,
                Some(Section {
                    start: 2,
                    end: data.len(),
                    count: 1,
                }),
            );
            let owner = make_class(vec![field("x", descriptor)], 2);
            assert!(
                unit.primitive_static_values(&owner).is_err(),
                "accepted {descriptor} values {data:?}"
            );
        }
        let empty = make_unit(&[], None);
        assert!(empty
            .primitive_static_values(&make_class(vec![field("f", "F")], 0))
            .is_err());
        assert!(empty
            .primitive_static_values(&make_class(vec![field("i", "I")], 1))
            .is_err());
    }
}

#[cfg(test)]
mod sparse_pool_tests {
    use super::*;

    fn unit(file: usize, owner: &str, literal: Vec<u16>) -> Unit<'static> {
        Unit {
            data: &[],
            file,
            local: Some(LocalTables {
                strings: vec![
                    literal,
                    "f".encode_utf16().collect(),
                    "m".encode_utf16().collect(),
                ],
                protos: vec!["()V".into()],
                fields: vec![FieldId {
                    class: 0,
                    ty: 1,
                    name: 1,
                }],
                methods: vec![MethodId {
                    class: 0,
                    proto: 0,
                    name: 2,
                }],
            }),
            starts: vec![],
            end: 0,
            types: vec![format!("L{owner};"), "I".into()],
            str_pool: Pool { base: 0, len: 0 },
            type_pool: Pool { base: 0, len: 0 },
            field_pool: Pool { base: 0, len: 0 },
            method_map: vec![],
            encoded_arrays: None,
        }
    }
    fn relocate(unit: &Unit<'_>, pools: &mut Pools) -> Vec<u16> {
        // Same local indices in different files; data words not instructions.
        let words = [
            0x001au16, 0, 0x001f, 0, 0x0052, 0, 0x0071, 0, 0, 0x000e, 0x0100, 1, 0, 0, 0x006e, 0,
        ];
        unit.relocate(
            &words
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
            pools,
        )
        .unwrap()
    }
    #[test]
    fn sparse_file_identity_and_exact_method_canonicalization() {
        let mut pool = Pools::default();
        let a = unit(0, "app/A", vec![65]);
        let b = unit(1, "app/B", vec![66]);
        let c = unit(2, "app/A", vec![67]);
        let x = relocate(&a, &mut pool);
        let y = relocate(&b, &mut pool);
        let z = relocate(&c, &mut pool);
        assert_eq!([x[1], x[3], x[5], x[7]], [0, 0, 0, 0]);
        assert_eq!([y[1], y[3], y[5], y[7]], [1, 1, 1, 1]);
        assert_eq!([z[1], z[3], z[5], z[7]], [2, 2, 2, 0]);
        assert_eq!(&x[10..], &[0x0100, 1, 0, 0, 0x006e, 0]);
        assert_eq!(pool.strings, ["A", "B", "C"]);
        assert_eq!(pool.field_refs[1].0, "app/B");
        assert_eq!(pool.refs.len(), 2);
        assert_eq!(pool.refs[0].class, "app/A");
        assert_eq!(relocate(&a, &mut pool), x);
        assert_eq!(pool.strings.len(), 3);
    }
    #[test]
    fn sparse_selected_operand_and_literal_validation() {
        let mut pool = Pools::default();
        let a = unit(0, "app/A", vec![0xd800]);
        assert!(a.relocate(&[0x1a, 0, 0, 0], &mut pool).is_err());
        assert!(a.relocate(&[0x1f, 0, 2, 0], &mut pool).is_err());
        assert!(a.relocate(&[0x52, 0, 1, 0], &mut pool).is_err());
        assert!(a.relocate(&[0x71, 0, 1, 0, 0, 0], &mut pool).is_err());
        assert!(
            pool.strings.is_empty()
                && pool.refs.is_empty()
                && pool.field_refs.is_empty()
                && pool.types.is_empty()
        );
    }
}
