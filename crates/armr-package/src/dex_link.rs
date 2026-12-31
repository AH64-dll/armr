//! Link the small managed instruction subset across the APK's own DEX files.
//! The wire format's u16 IDs, file offsets, and code items are file-local.
//! Relocate *only* index operands in selected code, never a literal, branch,
//! register or payload. Method identities are shared by full JVM signature.
use super::*;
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
                    0x1a | 0x1f | 0x20 | 0x22 | 0x23 | 0x52..=0x5f | 0x6e..=0x71 | 0x74..=0x77 => {
                        let operand = &mut code[at + 1];
                        *operand = match op {
                            0x1a => self.str_pool.index(*operand)?,
                            0x1f | 0x20 | 0x22 | 0x23 => self.type_pool.index(*operand)?,
                            0x52..=0x5f => self.field_pool.index(*operand)?,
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
            };
            let raw = [op, 0x01, 0, 0, 0x10, 0];
            assert_eq!(
                unit.relocate(&raw).unwrap(),
                vec![u16::from(op) | 0x0100, 7, 0x0010]
            );
        }
    }
}
