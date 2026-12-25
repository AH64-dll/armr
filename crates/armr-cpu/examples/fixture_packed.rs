//! Four genuine linker encodings of identical original source, no ambient libraries.
use armr_cpu::owned::{Exit, OwnedCpu};
use armr_elf::{modules::PreparedModules, LoadPlan, READ};
use armr_memory::{stack::GuestStack, AddressSpace, Permissions};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
};
const BASE: u64 = 0x1000_0000;
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    File::open(path)
        .map_err(err)?
        .take((1 << 20) + 1)
        .read_to_end(&mut b)
        .map_err(err)?;
    if b.len() > 1 << 20 {
        return Err("oversize original fixture".into());
    }
    Ok(b)
}
fn word(b: &[u8]) -> u64 {
    u64::from_le_bytes(b.try_into().unwrap())
}
fn tags(p: &LoadPlan<'_>) -> Result<BTreeMap<u64, u64>, String> {
    let (va, len) = p.dynamic_range();
    let mut b = vec![0; usize::try_from(len).map_err(err)?];
    p.read(p.load_bias() + va, &mut b, READ).map_err(err)?;
    Ok(b.chunks_exact(16)
        .map(|r| (word(&r[..8]), word(&r[8..])))
        .take_while(|&(k, _)| k != 0)
        .collect())
}
fn offset(p: &LoadPlan<'_>, va: u64, n: u64) -> Result<usize, String> {
    p.segments()
        .iter()
        .find_map(|s| {
            va.checked_sub(s.virtual_address)
                .filter(|d| d.checked_add(n).is_some_and(|end| end <= s.file_size))
                .map(|d| s.file_offset + d)
        })
        .and_then(|at| usize::try_from(at).ok())
        .ok_or("fixture metadata not file-backed".into())
}
fn get(m: &AddressSpace, addr: u64) -> Result<u64, String> {
    let mut b = [0; 8];
    m.read(addr, &mut b).map_err(err)?;
    Ok(word(&b))
}
fn entry(root: &[u8], prov: &[u8]) -> Result<u64, String> {
    let cat = BTreeMap::from([("root.so", root), ("provider.so", prov)]);
    let set = PreparedModules::prepare("root.so", &cat, BASE, &BTreeSet::new()).map_err(err)?;
    let linked = set.link(|_| None).map_err(err)?;
    let p = linked
        .modules()
        .iter()
        .find(|m| m.name == "provider.so")
        .ok_or("missing provider")?;
    let data = p
        .metadata
        .export(b"dep_values")
        .ok_or("missing provider data")?;
    let function = p
        .metadata
        .export(b"transform")
        .ok_or("missing provider fn")?;
    let root = linked
        .modules()
        .iter()
        .find(|m| m.name == "root.so")
        .ok_or("missing root")?;
    let export = |name: &[u8]| {
        root.metadata
            .export(name)
            .ok_or("missing root export".to_owned())
    };
    let owned = export(b"owned_ptrs")?;
    let imported = export(b"imported_ptrs")?;
    let table = export(b"call_table")?;
    let weak = export(b"weak_ptr")?;
    let relro = export(b"relro_pointer")?;
    let mut image = linked
        .catalog_image(b"fixture_packed", 2 << 20, 128)
        .map_err(err)?;
    if !image.initializers.is_empty() || !image.finalizers.is_empty() {
        return Err("unexpected lifecycle".into());
    }
    for (i, v) in [22, 44, 11, 33].iter().enumerate() {
        if get(&image.memory, get(&image.memory, owned + i as u64 * 8)?)? != *v {
            return Err("relative pointer mismatch".into());
        }
    }
    for (i, v) in [2, 0, 1].iter().enumerate() {
        if get(&image.memory, imported + i as u64 * 8)? != data + v * 8 {
            return Err("ABS64 provider addend mismatch".into());
        }
    }
    if get(&image.memory, table)? != function
        || get(&image.memory, weak) != Ok(0)
        || get(&image.memory, relro)? != get(&image.memory, owned + 16)?
        || image.memory.permissions(relro, 8) != Ok(Permissions::R)
    {
        return Err("function/weak/RELRO binding mismatch".into());
    }
    let gate = 0x7ff00000;
    image
        .memory
        .map(gate, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
        .map_err(err)?;
    let stack = GuestStack::map(&mut image.memory, 0x7fe00000, 32768).map_err(err)?;
    let mut cpu = OwnedCpu::new(image.memory).map_err(err)?;
    let mut regs = cpu
        .prepare_call(image.entry, gate, &stack, &[], 0)
        .map_err(err)?;
    if cpu.run(&mut regs, 16384).map_err(err)?.exit != Exit::Svc(7)
        || regs.pc != gate + 4
        || regs.sp != stack.top()
        || regs.x[0] != 1165
    {
        return Err(format!("unexpected result {}", regs.x[0]));
    }
    Ok(regs.x[0])
}
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 1 {
        return Err("fixture_packed <directory of original provider and four roots>".into());
    }
    let dir = Path::new(&args[0]);
    let prov = read(&dir.join("provider.so"))?;
    let mut malformed = 0;
    for (f, expected) in [
        ("root-rela.so", [true, false, false, false]),
        ("root-aps2.so", [false, true, false, false]),
        ("root-relr.so", [false, true, true, false]),
        ("root-android-relr.so", [false, true, false, true]),
    ] {
        let b = read(&dir.join(f))?;
        let p = LoadPlan::parse(&b, BASE).map_err(err)?;
        let t = tags(&p)?;
        let actual = [7, 0x60000011, 36, 0x6fffe000].map(|k| t.contains_key(&k));
        if actual != expected {
            return Err(format!("unexpected {f} relocation tags {actual:?}"));
        }
        if entry(&b, &prov)? != 1165 {
            return Err("format result mismatch".into());
        }
        if let Some(&va) = t.get(&0x60000011) {
            let at = offset(&p, va, 4)?;
            if &b[at..at + 4] != b"APS2" {
                return Err("not actual APS2".into());
            }
            let mut trial = b.clone();
            trial[at] = b'X';
            if entry(&trial, &prov).is_ok() {
                return Err("invalid APS2 accepted".into());
            }
            malformed += 1;
        }
        if let Some(&va) = t.get(&36).or_else(|| t.get(&0x6fffe000)) {
            let at = offset(&p, va, 8)?;
            let mut trial = b.clone();
            trial[at..at + 8].copy_from_slice(&3u64.to_le_bytes());
            if entry(&trial, &prov).is_ok() {
                return Err("RELR bitmap before address accepted".into());
            }
            malformed += 1;
        }
    }
    if malformed != 5 {
        return Err("missing malformed controls".into());
    }
    println!("ARMR_OWNED_PACKED rela=1165 aps2=1165 relr=1165 android_relr=1165 symbols=true relative=true weak=true relro=true malformed_refused=5 synthetic=true");
    Ok(())
}
