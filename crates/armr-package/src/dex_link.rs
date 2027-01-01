//! Link the small managed instruction subset across the APK's own DEX files.
//! The wire format's u16 IDs, file offsets, and code items are file-local.
//! Relocate *only* index operands in selected code, never a literal, branch,
//! register or payload. Method identities are shared by full JVM signature.
use super::*;
const FIELD_STATIC: u32 = 0x0008;
const MAX_PRIMITIVE_STATIC_VALUES: usize = 32;
pub(super) struct Linked<'a> {
    pub meta: DexMetadata,
    pub units: Vec<Unit<'a>>,
    pub owners: BTreeMap<String, usize>,
    pub refs: Vec<ManagedRef>,
    pub strings: Vec<String>,
    pub types: Vec<String>,
    pub field_refs: Vec<(String, String, String)>,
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
    pub fn relocate(&self, raw: &[u8]) -> Result<Vec<u16>> {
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
                    0x1a | 0x1f | 0x20 | 0x22 | 0x23 | 0x52..=0x6d | 0x6e..=0x71 | 0x74..=0x77 => {
                        let operand = &mut code[at + 1];
                        *operand = match op {
                            0x1a => self.str_pool.index(*operand)?,
                            0x1f | 0x20 | 0x22 | 0x23 => self.type_pool.index(*operand)?,
                            0x52..=0x6d => self.field_pool.index(*operand)?,
                            _ => *self
                                .method_map
                                .get(usize::from(*operand))
                                .ok_or_else(|| bad("method reference outside its declaring DEX"))?,
                        };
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

pub(super) fn collect<'a>(parts: &[&'a [u8]]) -> Result<Linked<'a>> {
    let fail = || unsupported("managed app exceeds bounded multi-DEX declaration pool");
    if !(1..=4).contains(&parts.len())
        || parts.iter().any(|p| p.len() > 4 * 1024 * 1024)
        || parts.iter().map(|p| p.len()).sum::<usize>() > 6 * 1024 * 1024
    {
        return Err(fail());
    }
    let mut joined = Linked {
        meta: DexMetadata::default(),
        units: Vec::new(),
        owners: BTreeMap::new(),
        refs: Vec::new(),
        strings: Vec::new(),
        types: Vec::new(),
        field_refs: Vec::new(),
    };
    let mut method_ids = BTreeMap::<ManagedRef, u16>::new();
    let mut budget_bytes = 0;
    for (index, &data) in parts.iter().enumerate() {
        if !(data.starts_with(b"dex\n035\0") || data.starts_with(b"dex\n038\0")) {
            return Err(unsupported("managed app requires bounded DEX 035/038"));
        }
        let (meta, table) = decode_tables(data)?;
        if meta.len() + joined.meta.len() > 2048
            || table.strings.len() + joined.strings.len() > 16384
            || table.methods.len() > 16384
            || table.types.len() + joined.types.len() > 65535
            || table.fields.len() + joined.field_refs.len() > 65535
        {
            return Err(fail());
        }
        for c in meta.classes() {
            if ["java/", "javax/", "android/", "dalvik/"]
                .iter()
                .any(|p| c.name.starts_with(p))
            {
                return Err(unsupported(
                    "managed package declares a reserved platform class",
                ));
            }
            if joined.owners.insert(c.name.clone(), index).is_some() {
                return Err(bad("duplicate class definition across DEX files"));
            }
        }
        let mut starts: Vec<_> = meta
            .classes()
            .flat_map(|c| c.methods.iter().map(|m| m.code_offset).filter(|&a| a != 0))
            .collect();
        if starts.len() > 16384 {
            return Err(fail());
        }
        starts.sort_unstable();
        starts.dedup();
        let end = match table.code {
            Some(s)
                if s.count == starts.len()
                    && starts.first() == Some(&s.start)
                    && starts.last().is_some_and(|a| *a < s.end) =>
            {
                s.end
            }
            None if starts.is_empty() => 0,
            _ => return Err(bad("ambiguous file-local DEX code item extents")),
        };
        let str_pool = Pool {
            base: joined.strings.len(),
            len: table.strings.len(),
        };
        let type_pool = Pool {
            base: joined.types.len(),
            len: table.types.len(),
        };
        let field_pool = Pool {
            base: joined.field_refs.len(),
            len: table.fields.len(),
        };
        for s in &table.strings {
            if s.len() > 4096 {
                return Err(limit());
            }
            let text = String::from_utf16(s).map_err(|_| {
                unsupported("unpaired UTF16 literal not supported in managed pilot")
            })?;
            budget(&mut budget_bytes, text.len())?;
            joined.strings.push(text);
        }
        for ty in &table.types {
            budget(&mut budget_bytes, ty.len())?;
            joined.types.push(ty.clone());
        }
        for f in &table.fields {
            let class = object_type(&table.types, u32::from(f.class))?;
            let name = string(&table.strings, f.name)?;
            let ty = get_type(&table.types, u32::from(f.ty))?;
            budget(&mut budget_bytes, class.len() + name.len() + ty.len())?;
            joined
                .field_refs
                .push((class.to_owned(), name, ty.to_owned()));
        }
        let mut method_map = Vec::with_capacity(table.methods.len());
        for m in &table.methods {
            let ty = get_type(&table.types, u32::from(m.class))?;
            let owner = class_name(ty).unwrap_or(ty);
            let name = string(&table.strings, m.name)?;
            let sig = &table.protos[m.proto as usize];
            let key = ManagedRef {
                class: owner.to_owned(),
                name,
                signature: sig.clone(),
            };
            let id = if let Some(&id) = method_ids.get(&key) {
                id
            } else {
                if joined.refs.len() >= 16384 {
                    return Err(fail());
                }
                budget(
                    &mut budget_bytes,
                    2 * (owner.len() + key.name.len() + sig.len()),
                )?;
                let id = joined.refs.len() as u16;
                joined.refs.push(key.clone());
                method_ids.insert(key, id);
                id
            };
            method_map.push(id);
        }
        joined.meta.merge(meta)?;
        joined.units.push(Unit {
            data,
            starts,
            end,
            types: table.types,
            str_pool,
            type_pool,
            field_pool,
            method_map,
            encoded_arrays: table.encoded_arrays,
        });
    }
    joined.meta.validate_hierarchy()?;
    Ok(joined)
}

#[cfg(test)]
mod invoke_range_tests {
    use super::*;

    #[test]
    fn relocate_range_invoke_method_index() {
        for op in [0x74u8, 0x75, 0x76, 0x77] {
            let unit = Unit {
                data: &[],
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
                unit.relocate(&raw).unwrap(),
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
