//! Genuine linker symbol-hash structures, actual versioned AArch64 calls, and
//! checked malformed metadata controls on original inputs only.
use armr_cpu::owned::{Exit, OwnedCpu};
use armr_elf::{modules::PreparedModules, LoadPlan, READ};
use armr_memory::{stack::GuestStack, Permissions};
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
        return Err("oversized fixture".into());
    }
    Ok(b)
}
fn u64word(b: &[u8]) -> u64 {
    u64::from_le_bytes(b.try_into().unwrap())
}
fn u32at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn tags(p: &LoadPlan<'_>) -> Result<BTreeMap<u64, u64>, String> {
    let (va, len) = p.dynamic_range();
    let mut b = vec![0; usize::try_from(len).map_err(err)?];
    p.read(p.load_bias() + va, &mut b, READ).map_err(err)?;
    Ok(b.chunks_exact(16)
        .map(|r| (u64word(&r[..8]), u64word(&r[8..])))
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
fn execute(root: &[u8], prov: &[u8]) -> Result<(), String> {
    let cat = BTreeMap::from([("root.so", root), ("provider.so", prov)]);
    let p = PreparedModules::prepare("root.so", &cat, BASE, &BTreeSet::new()).map_err(err)?;
    let linked = p.link(|_| None).map_err(err)?;
    let provider = linked
        .modules()
        .iter()
        .find(|m| m.name == "provider.so")
        .ok_or("absent provider")?;
    let v1 = provider
        .metadata
        .versioned_export(b"transform", b"ARMR_1")
        .ok_or("missing old version")?;
    let v2 = provider
        .metadata
        .versioned_export(b"transform", b"ARMR_2")
        .ok_or("missing new version")?;
    if v1 == v2 || provider.metadata.export(b"transform") != Some(v2) {
        return Err("version/default mismatch".into());
    }
    let root = linked
        .modules()
        .iter()
        .find(|m| m.name == "root.so")
        .ok_or("absent root")?;
    let weak = root
        .metadata
        .export(b"weak_ptr")
        .ok_or("missing weak pointer")?;
    for name in [
        b"fixture_gamma".as_slice(),
        b"fixture_delta",
        b"fixture_whale",
        b"fixture_leaf",
        b"fixture_bird",
        b"fixture_echo",
        b"fixture_slate",
        b"fixture_sky",
    ] {
        if root.metadata.export(name).is_none() {
            return Err("hash enumeration omitted symbol".into());
        }
    }
    let mut image = linked
        .catalog_image(b"fixture_hash", 2 << 20, 128)
        .map_err(err)?;
    let mut raw = [0xff; 8];
    image.memory.read(weak, &mut raw).map_err(err)?;
    if raw != [0; 8] {
        return Err("unresolved weak symbol is not zero".into());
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
        || regs.x[0] != 842
    {
        return Err(format!("invalid guest return {}", regs.x[0]));
    }
    Ok(())
}
fn reject(b: &[u8], at: usize, data: &[u8], label: &str) -> Result<(), String> {
    let mut trial = b.to_vec();
    let target = trial
        .get_mut(at..at + data.len())
        .ok_or("malformed control outside fixture")?;
    target.copy_from_slice(data);
    let plan = LoadPlan::parse(&trial, BASE).map_err(err)?;
    if plan.dynamic().is_ok() {
        return Err(format!("malformed {label} accepted"));
    }
    Ok(())
}
fn gnu_controls(b: &[u8], p: &LoadPlan<'_>, va: u64) -> Result<usize, String> {
    let at = offset(p, va, 16)?;
    let nb = u32at(b, at) as usize;
    let first = u32at(b, at + 4);
    let words = u32at(b, at + 8) as usize;
    let bucket_at = at + 16 + words * 8;
    let chain_at = bucket_at + nb * 4;
    let starts = (0..nb)
        .filter_map(|i| {
            let start = u32at(b, bucket_at + i * 4);
            (start != 0).then_some((start, i))
        })
        .collect::<Vec<_>>();
    if starts.len() < 3 || u32at(b, chain_at) & 1 != 0 {
        return Err("fixture lost required GNU group shape".into());
    }
    let mut controls = 0;
    let mut check = |off, val: u32, label: &str| -> Result<(), String> {
        reject(b, off, &val.to_le_bytes(), label)?;
        controls += 1;
        Ok(())
    };
    check(at, 0, "zero buckets")?;
    check(at + 8, 0, "zero bloom words")?;
    check(at + 8, 3, "non-power-of-two bloom")?;
    check(at + 12, 32, "out-of-range bloom shift")?;
    check(
        bucket_at + starts[0].1 * 4,
        first - 1,
        "bucket before symoffset",
    )?;
    check(
        bucket_at + starts[0].1 * 4,
        starts[1].0,
        "duplicate bucket start",
    )?;
    check(chain_at, u32at(b, chain_at) | 1, "early chain terminator")?;
    check(chain_at, u32at(b, chain_at) ^ 2, "wrong symbol hash")?;
    check(bucket_at + starts[0].1 * 4, 0, "omitted first group")?;
    reject(b, at + 16, &vec![0; words * 8], "false-negative bloom")?;
    controls += 1;
    Ok(controls)
}
fn main() -> Result<(), String> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 1 {
        return Err(
            "fixture_hash_styles <directory of original sysv/gnu/both roots and providers>".into(),
        );
    }
    let dir = Path::new(&args[0]);
    let mut malformed = 0;
    for (style, sysv, gnu) in [
        ("sysv", true, false),
        ("gnu", false, true),
        ("both", true, true),
    ] {
        let root = read(&dir.join(style).join("root.so"))?;
        let prov = read(&dir.join(style).join("provider.so"))?;
        let plan = LoadPlan::parse(&root, BASE).map_err(err)?;
        let t = tags(&plan)?;
        let other = LoadPlan::parse(&prov, BASE).map_err(err)?;
        let u = tags(&other)?;
        for tags in [&t, &u] {
            if tags.contains_key(&4) != sysv || tags.contains_key(&0x6ffffef5) != gnu {
                return Err("wrong actual linker hash style".into());
            }
        }
        execute(&root, &prov)?;
        let empty = read(&dir.join(style).join("empty.so"))?;
        let empty_plan = LoadPlan::parse(&empty, BASE).map_err(err)?;
        let empty_tags = tags(&empty_plan)?;
        if empty_tags.contains_key(&4) != sysv || empty_tags.contains_key(&0x6ffffef5) != gnu {
            return Err("wrong empty hash style".into());
        }
        let empty_dyn = empty_plan.dynamic().map_err(err)?;
        if empty_dyn.exports().next().is_some()
            || !empty_dyn.needed().is_empty()
            || empty_dyn
                .relocate(|_| None)
                .map_err(err)?
                .initializers()
                .len()
                != 1
        {
            return Err("valid no-export initializer DSO failed".into());
        }
        if let Some(&va) = t.get(&0x6ffffef5) {
            malformed += gnu_controls(&root, &plan, va)?;
        }
        if let Some(&va) = t.get(&4) {
            let at = offset(&plan, va, 8)?;
            let chains = u32at(&root, at + 4);
            reject(&root, at, &0u32.to_le_bytes(), "zero SysV buckets")?;
            reject(&root, at + 8, &chains.to_le_bytes(), "SysV table index OOB")?;
            malformed += 2;
            if gnu {
                reject(
                    &root,
                    at + 4,
                    &(chains + 1).to_le_bytes(),
                    "dual hash length disagreement",
                )?;
                malformed += 1;
            }
        }
    }
    if malformed != 25 {
        return Err(format!("missing malformed controls {malformed}"));
    }
    println!("ARMR_OWNED_HASH sysv=842 gnu=842 dual=842 versions=true weak=true exports=true empty_exports_valid=3 malformed_refused=25 synthetic=true");
    Ok(())
}
