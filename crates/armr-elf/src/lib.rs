//! Checked, non-executing AArch64 ET_DYN load plans. Parsing does not allocate
//! memory proportional to guest virtual size, resolve imports, or run constructors.
#![forbid(unsafe_code)]
pub const EXECUTE: u32 = 1;
pub const WRITE: u32 = 2;
pub const READ: u32 = 4;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Header,
    Architecture,
    Truncated,
    Overflow,
    Limit,
    Program,
    Alignment,
    Overlap,
    NoSegment,
    Permission,
    Dynamic,
    Relocation,
    Unsupported(u32),
    Symbol,
    Unresolved(Vec<u8>),
}
type Result<T> = std::result::Result<T, Error>;
fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).ok_or(Error::Overflow)
}
fn block(data: &[u8], off: u64, len: u64) -> Result<&[u8]> {
    let end = add(off, len)?;
    data.get(
        usize::try_from(off).map_err(|_| Error::Overflow)?
            ..usize::try_from(end).map_err(|_| Error::Overflow)?,
    )
    .ok_or(Error::Truncated)
}
fn u16at(data: &[u8], i: usize) -> u16 {
    u16::from_le_bytes(data[i..i + 2].try_into().unwrap())
}
fn u32at(data: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(data[i..i + 4].try_into().unwrap())
}
fn u64at(data: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(data[i..i + 8].try_into().unwrap())
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub virtual_address: u64,
    pub guest_start: u64,
    pub memory_size: u64,
    pub file_size: u64,
    pub file_offset: u64,
    pub flags: u32,
}
#[derive(Debug, Clone, Copy)]
pub struct TlsSegment<'a> {
    pub virtual_address: u64,
    pub memory_size: u64,
    pub alignment: u64,
    pub initialized: &'a [u8],
}
#[derive(Debug)]
pub struct LoadPlan<'a> {
    bytes: &'a [u8],
    segments: Vec<Segment>,
    tls: Option<TlsSegment<'a>>,
    relro: Vec<(u64, u64)>,
    program_headers: &'a [u8],
    guest_base: u64,
    bias: u64,
    entry: Option<u64>,
    dynamic: (u64, u64),
}
impl<'a> LoadPlan<'a> {
    pub fn parse(bytes: &'a [u8], guest_base: u64) -> Result<Self> {
        if bytes.len() as u64 > 1 << 30 {
            return Err(Error::Limit);
        }
        let h = block(bytes, 0, 64)?;
        if h[..7] != *b"\x7fELF\x02\x01\x01"
            || u16at(h, 16) != 3
            || u32at(h, 20) != 1
            || u16at(h, 52) != 64
            || u16at(h, 54) != 56
            || u16at(h, 56) == 0
        {
            return Err(Error::Header);
        }
        if u16at(h, 18) != 183 {
            return Err(Error::Architecture);
        }
        if guest_base & 0xfff != 0 {
            return Err(Error::Alignment);
        }
        let mut low = u64::MAX;
        let mut high = 0;
        let mut largest_alignment = 1;
        let mut segments = Vec::new();
        let mut dynamic = None;
        let mut tls = None;
        let mut relro = Vec::new();
        let program_headers = block(bytes, u64at(h, 32), u64::from(u16at(h, 56)) * 56)?;
        for p in program_headers.chunks_exact(56) {
            let tag = u32at(p, 0);
            let (offset, addr, filesz, memsz, align) = (
                u64at(p, 8),
                u64at(p, 16),
                u64at(p, 32),
                u64at(p, 40),
                u64at(p, 48),
            );
            if tag == 2 {
                if dynamic.is_some() || filesz < 16 || filesz > memsz || filesz % 16 != 0 {
                    return Err(Error::Dynamic);
                }
                dynamic = Some((addr, filesz));
            }
            if tag == 7 {
                if tls.is_some()
                    || filesz > memsz
                    || memsz == 0
                    || memsz > 1 << 20
                    || addr.checked_add(memsz).is_none()
                    || !align.max(1).is_power_of_two()
                    || align > 4096
                    || addr % align.max(1) != 0
                    || offset % align.max(1) != 0
                {
                    return Err(Error::Program);
                }
                let seed = block(bytes, offset, filesz)?;
                tls = Some((
                    TlsSegment {
                        virtual_address: addr,
                        memory_size: memsz,
                        alignment: align.max(1),
                        initialized: seed,
                    },
                    addr,
                    offset,
                ));
            }
            if tag == 0x6474e551 && u32at(p, 4) & EXECUTE != 0 {
                return Err(Error::Unsupported(tag));
            }
            if tag == 0x6474e552 {
                if filesz > memsz || relro.len() >= 32 {
                    return Err(Error::Program);
                }
                if memsz != 0 {
                    block(bytes, offset, filesz)?;
                    relro.push((addr, memsz, offset, filesz));
                }
            }
            if tag != 1 {
                continue;
            }
            if filesz > memsz {
                return Err(Error::Program);
            }
            block(bytes, offset, filesz)?;
            if align > 1 && (!align.is_power_of_two() || addr % align != offset % align) {
                return Err(Error::Alignment);
            }
            largest_alignment = largest_alignment.max(align);
            low = low.min(addr);
            high = high.max(add(addr, memsz)?);
            if memsz != 0 {
                segments.push(Segment {
                    virtual_address: addr,
                    guest_start: 0,
                    memory_size: memsz,
                    file_size: filesz,
                    file_offset: offset,
                    flags: u32at(p, 4),
                });
            }
        }
        if segments.is_empty() || low > guest_base {
            return Err(Error::Program);
        }
        if high - low > 2 << 30 {
            return Err(Error::Limit);
        }
        let bias = guest_base - low;
        if bias % largest_alignment != 0 {
            return Err(Error::Alignment);
        }
        add(bias, high)?;
        segments.sort_unstable_by_key(|s| s.virtual_address);
        for pair in segments.windows(2) {
            if add(pair[0].virtual_address, pair[0].memory_size)? > pair[1].virtual_address {
                return Err(Error::Overlap);
            }
        }
        for s in &mut segments {
            s.guest_start = add(bias, s.virtual_address)?;
        }
        let dynamic = dynamic.ok_or(Error::Dynamic)?;
        let mut plan = Self {
            bytes,
            segments,
            relro: Vec::new(),
            tls: tls.as_ref().map(|t| t.0),
            program_headers,
            guest_base,
            bias,
            entry: if u64at(h, 24) == 0 {
                None
            } else {
                Some(add(bias, u64at(h, 24))?)
            },
            dynamic,
        };
        if let Some(entry) = plan.entry {
            if entry & 3 != 0 {
                return Err(Error::Alignment);
            }
            plan.region(entry, 4, EXECUTE)?;
        }
        plan.region(add(bias, dynamic.0)?, dynamic.1, READ)?;
        if let Some((t, va, offset)) = tls {
            // PT_TLS is a template, not an ordinary memory mapping. Its
            // initialized bytes must originate in the corresponding PT_LOAD.
            if !t.initialized.is_empty() {
                let (s, d) = plan.region(add(bias, va)?, t.initialized.len() as u64, READ)?;
                if add(d, t.initialized.len() as u64)? > s.file_size
                    || add(s.file_offset, d)? != offset
                {
                    return Err(Error::Program);
                }
            }
        }
        for (addr, len, file_at, file_len) in relro {
            if bias & 4095 != 0 {
                return Err(Error::Alignment);
            }
            let start = add(bias, addr)?;
            let end = add(start, len)?;
            let file_end = add(start, file_len)?;
            let mut cursor = start;
            // A RELRO extent can be backed by contiguous LOAD segments. Its
            // initialized bytes must refer to the original readable,
            // non-executable LOAD bytes. Linkers may round the memory end up
            // to the end of the final guest page even if the LOAD's exact
            // p_memsz stops within that page. That tail is protection-only,
            // not additional readable or writable image bytes.
            for (index, segment) in plan.segments.iter().enumerate() {
                let segment_end = add(segment.guest_start, segment.memory_size)?;
                if segment_end <= cursor {
                    continue;
                }
                if segment.guest_start > cursor
                    || segment.flags & READ == 0
                    || segment.flags & EXECUTE != 0
                {
                    return Err(Error::Program);
                }
                let next = segment_end.min(end);
                if cursor < file_end {
                    let off = cursor - segment.guest_start;
                    let n = next.min(file_end) - cursor;
                    if add(off, n)? > segment.file_size
                        || add(segment.file_offset, off)? != add(file_at, cursor - start)?
                    {
                        return Err(Error::Program);
                    }
                }
                cursor = next;
                if cursor == end {
                    break;
                }
                // Accept only terminal, file-free padding within the last
                // covered 4KiB page; never skip an intervening LOAD or hole
                // into another page, synthesize bytes or weaken RELRO.
                if cursor >= file_end
                    && end <= (add(cursor, 4095)? & !4095)
                    && plan
                        .segments
                        .get(index + 1)
                        .is_none_or(|next| next.guest_start >= end)
                {
                    cursor = end;
                    break;
                }
            }
            if cursor != end {
                return Err(Error::Program);
            }
            // Android's normal 4KiB guest page semantics protect every page
            // touched by GNU_RELRO, after applying all relocations.
            let page_start = start & !4095;
            let page_end = add(add(start, len)?, 4095)? & !4095;
            if plan.segments.iter().any(|s| {
                s.flags & EXECUTE != 0
                    && s.guest_start < page_end
                    && page_start < s.guest_start + s.memory_size
            }) {
                return Err(Error::Permission);
            }
            plan.relro.push((page_start, page_end));
        }
        plan.relro.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (start, end) in plan.relro.drain(..) {
            if let Some(last) = merged.last_mut() {
                if start <= last.1 {
                    last.1 = last.1.max(end);
                    continue;
                }
            }
            merged.push((start, end));
        }
        plan.relro = merged;
        Ok(plan)
    }
    pub fn relro_pages(&self) -> &[(u64, u64)] {
        &self.relro
    }
    pub fn tls(&self) -> Option<TlsSegment<'a>> {
        self.tls
    }
    pub fn entry(&self) -> Option<u64> {
        self.entry
    }
    /// Original validated Elf64_Phdr bytes, independent of any relocated segments.
    pub fn program_headers(&self) -> &[u8] {
        self.program_headers
    }
    pub fn guest_base(&self) -> u64 {
        self.guest_base
    }
    pub fn load_bias(&self) -> u64 {
        self.bias
    }
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }
    pub fn dynamic_range(&self) -> (u64, u64) {
        self.dynamic
    }
    fn region(&self, guest: u64, n: u64, flags: u32) -> Result<(&Segment, u64)> {
        let i = self.segments.partition_point(|s| s.guest_start <= guest);
        let s = i
            .checked_sub(1)
            .and_then(|i| self.segments.get(i))
            .ok_or(Error::NoSegment)?;
        let d = guest - s.guest_start;
        if add(d, n)? > s.memory_size {
            return Err(Error::NoSegment);
        }
        if s.flags & flags != flags {
            return Err(Error::Permission);
        }
        Ok((s, d))
    }
    /// Read the pre-relocation image, checking read/execute permissions and BSS
    /// zero-fill. A range must fit one segment; a writable mapping is not necessarily readable.
    pub fn read(&self, guest: u64, out: &mut [u8], required_flags: u32) -> Result<()> {
        if required_flags & (READ | EXECUTE) == 0 || required_flags & !(READ | WRITE | EXECUTE) != 0
        {
            return Err(Error::Permission);
        }
        let (s, d) = self.region(guest, out.len() as u64, required_flags)?;
        let from_file = (out.len() as u64).min(s.file_size.saturating_sub(d));
        if from_file != 0 {
            out[..from_file as usize].copy_from_slice(block(
                self.bytes,
                add(s.file_offset, d)?,
                from_file,
            )?);
        }
        out[from_file as usize..].fill(0);
        Ok(())
    }
}
pub mod inspection;
mod link;
mod versions;
pub use versions::VersionRequirement;
mod packed;
pub use link::{Dynamic, LinkedImage};
pub mod modules;
#[cfg(test)]
mod tests;
