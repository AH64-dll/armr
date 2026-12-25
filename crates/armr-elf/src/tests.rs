use super::*;
fn put16(b: &mut [u8], i: usize, n: u16) {
    b[i..i + 2].copy_from_slice(&n.to_le_bytes());
}
fn put32(b: &mut [u8], i: usize, n: u32) {
    b[i..i + 4].copy_from_slice(&n.to_le_bytes());
}
fn put64(b: &mut [u8], i: usize, n: u64) {
    b[i..i + 8].copy_from_slice(&n.to_le_bytes());
}
fn image() -> Vec<u8> {
    let mut b = vec![0; 512];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put16(&mut b, 16, 3);
    put16(&mut b, 18, 183);
    put32(&mut b, 20, 1);
    put64(&mut b, 24, 256);
    put64(&mut b, 32, 64);
    put16(&mut b, 52, 64);
    put16(&mut b, 54, 56);
    put16(&mut b, 56, 3);
    for (idx, (tag, flags, off, addr, file, mem)) in [
        (1, 5, 0, 0, 384, 384),
        (1, 6, 384, 512, 128, 256),
        (2, 4, 288, 288, 16, 16),
    ]
    .into_iter()
    .enumerate()
    {
        let i = 64 + idx * 56;
        put32(&mut b, i, tag);
        put32(&mut b, i + 4, flags);
        put64(&mut b, i + 8, off);
        put64(&mut b, i + 16, addr);
        put64(&mut b, i + 32, file);
        put64(&mut b, i + 40, mem);
        put64(&mut b, i + 48, 16);
    }
    b[511] = 9;
    b
}
#[test]
fn map_read_execute_bss() {
    let b = image();
    let p = LoadPlan::parse(&b, 0x10000).unwrap();
    assert_eq!(p.entry(), Some(0x10100));
    let mut out = [255; 3];
    p.read(0x10000 + 639, &mut out, READ).unwrap();
    assert_eq!(out, [9, 0, 0]);
    assert_eq!(
        p.read(0x10000 + 638, &mut out, EXECUTE),
        Err(Error::Permission)
    );
    assert_eq!(p.read(0x10000 + 382, &mut out, READ), Err(Error::NoSegment));
    assert_eq!(p.read(0x10000 + 510, &mut out, 0), Err(Error::Permission));
}
#[test]
fn reject_ranges_before_allocation() {
    for (field, value) in [
        (32, u64::MAX),
        (64 + 40, u64::MAX),
        (64 + 48, 24),
        (120 + 16, 256),
        (176 + 16, 384),
        (24, 512),
    ] {
        let mut b = image();
        put64(&mut b, field, value);
        assert!(LoadPlan::parse(&b, 0x10000).is_err(), "{field}");
    }
    let b = image();
    for end in 0..b.len() {
        assert!(LoadPlan::parse(&b[..end], 0x10000).is_err());
    }
}
#[test]
fn load_bias_and_pc_alignment() {
    let mut b = image();
    put64(&mut b, 64 + 48, 0x10000);
    assert!(matches!(
        LoadPlan::parse(&b, 0x11000),
        Err(Error::Alignment)
    ));
    put64(&mut b, 24, 257);
    assert!(matches!(
        LoadPlan::parse(&b, 0x10000),
        Err(Error::Alignment)
    ));
}

// Original small ELF: R/X metadata with a separate R/W BSS region.
// Uses no Android payload or external compiler.
fn linker_fixture() -> Vec<u8> {
    let mut b = vec![0u8; 0x1100];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put16(&mut b, 16, 3);
    put16(&mut b, 18, 183);
    put32(&mut b, 20, 1);
    put64(&mut b, 24, 0x800);
    put64(&mut b, 32, 64);
    put16(&mut b, 52, 64);
    put16(&mut b, 54, 56);
    put16(&mut b, 56, 3);
    let entries = [
        (5, 0x400),
        (10, 17),
        (6, 0x440),
        (11, 24),
        (4, 0x4a0),
        (1, 1),
        (7, 0x500),
        (8, 48),
        (23, 0x540),
        (2, 24),
        (20, 7),
        (36, 0x560),
        (35, 16),
        (37, 8),
        (25, 0x1020),
        (27, 8),
        (0, 0),
    ];
    for (i, (k, flags, off, file, mem)) in [
        (1, 5, 0, 0x1000, 0x1000),
        (1, 6, 0x1000, 0x100, 0x180),
        (
            2,
            4,
            0x200,
            entries.len() as u64 * 16,
            entries.len() as u64 * 16,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let at = 64 + 56 * i;
        put32(&mut b, at, k);
        put32(&mut b, at + 4, flags);
        put64(&mut b, at + 8, off);
        put64(&mut b, at + 16, off);
        put64(&mut b, at + 32, file);
        put64(&mut b, at + 40, mem);
        put64(&mut b, at + 48, 8);
    }
    for (i, (k, v)) in entries.into_iter().enumerate() {
        put64(&mut b, 0x200 + 16 * i, k);
        put64(&mut b, 0x208 + 16 * i, v);
    }
    b[0x400..0x411].copy_from_slice(b"\0owned\0f\0service\0");
    // sym 1: defined global f at 0x800. sym 2: external service.
    put32(&mut b, 0x458, 7);
    b[0x45c] = 0x12;
    put16(&mut b, 0x45e, 1);
    put64(&mut b, 0x460, 0x800);
    put32(&mut b, 0x470, 9);
    b[0x474] = 0x12;
    put32(&mut b, 0x4a0, 1);
    put32(&mut b, 0x4a4, 3);
    for (at, target, info, a) in [
        (0x500, 0x1020, 1027, 0x800),
        (0x518, 0x1028, (1 << 32) | 257, 4),
        (0x540, 0x1030, (2 << 32) | 1026, 0),
    ] {
        put64(&mut b, at, target);
        put64(&mut b, at + 8, info);
        put64(&mut b, at + 16, a);
    }
    put64(&mut b, 0x560, 0x1040);
    put64(&mut b, 0x568, 0b1011);
    for (t, n) in [(0x1040, 0x800), (0x1048, 0x808), (0x1058, 0x820)] {
        put64(&mut b, t, n);
    }
    b
}
#[test]
fn dynamic_names_rela_relr_initializers() {
    let b = linker_fixture();
    let p = LoadPlan::parse(&b, 0x10000).unwrap();
    let d = p.dynamic().unwrap();
    assert_eq!(d.needed(), [b"owned" as &[u8]]);
    assert_eq!(d.export(b"f"), Some(0x10800));
    let img = d
        .relocate(|name| (name == b"service").then_some(0xbeef00))
        .unwrap();
    assert_eq!(img.initializers(), [0x10800]);
    assert!(img.finalizers().is_empty());
    for (va, val) in [
        (0x1020, 0x10800),
        (0x1028, 0x10804),
        (0x1030, 0xbeef00),
        (0x1040, 0x10800),
        (0x1048, 0x10808),
        (0x1050, 0),
        (0x1058, 0x10820),
    ] {
        let mut out = [0xff; 8];
        img.read(0x10000 + va, &mut out, READ).unwrap();
        assert_eq!(u64::from_le_bytes(out), val);
    }
    assert!(matches!(d.relocate(|_| None), Err(Error::Unresolved(_))));
}
#[test]
fn weak_import_and_relocation_failure_are_not_successes() {
    let mut b = linker_fixture();
    b[0x474] = 0x22;
    {
        let p = LoadPlan::parse(&b, 0x20000).unwrap();
        let d = p.dynamic().unwrap();
        let img = d.relocate(|_| None).unwrap();
        let mut out = [8; 8];
        img.read(0x21030, &mut out, READ).unwrap();
        assert_eq!(out, [0; 8]);
    }
    for (offset, value) in [(0x500, 0x100), (0x508, 999), (0x560, 3), (0x560, 0x1030)] {
        let mut trial = b.clone();
        put64(&mut trial, offset, value);
        let p = LoadPlan::parse(&trial, 0x20000).unwrap();
        assert!(
            p.dynamic().unwrap().relocate(|_| None).is_err(),
            "{offset:x}"
        );
    }
}

#[test]
fn dependency_order_root_shadowing_and_transactional_failures() {
    use super::modules::{ModuleError, PreparedModules};
    use std::collections::{BTreeMap, BTreeSet};
    let root = linker_fixture();
    let mut provider = linker_fixture();
    // No dependency in provider; define "service" in the provider text.
    put64(&mut provider, 0x250, 21);
    put16(&mut provider, 0x476, 1);
    put64(&mut provider, 0x478, 0x840);
    let catalog = BTreeMap::from([("root.so", root.as_slice()), ("owned", provider.as_slice())]);
    let set = PreparedModules::prepare("root.so", &catalog, 0x10000, &BTreeSet::new()).unwrap();
    let linked = set.link(|_| None).unwrap();
    assert_eq!(linked.modules().len(), 2);
    assert_eq!(linked.root().name, "root.so");
    let mut v = [0; 8];
    linked.root().image.read(0x11030, &mut v, READ).unwrap();
    assert_eq!(u64::from_le_bytes(v), 0x1_0001_0840);
    assert_eq!(linked.root().metadata.export(b"f"), Some(0x10800));
    assert_eq!(
        linked.initializers().collect::<Vec<_>>(),
        [0x1_0001_0800, 0x10800]
    );
    let t =
        PreparedModules::prepare("root.so", &catalog, 0x10000, &BTreeSet::from(["owned"])).unwrap();
    assert_eq!(t.host_dependencies().len(), 1);
    assert!(t.link(|_| None).is_err());
    let cyclic = BTreeMap::from([("owned", root.as_slice())]);
    assert!(matches!(
        PreparedModules::prepare("owned", &cyclic, 0x10000, &BTreeSet::new()),
        Err(ModuleError::Cycle(_))
    ));
    assert!(matches!(
        PreparedModules::prepare("../owned", &cyclic, 0x10000, &BTreeSet::new()),
        Err(ModuleError::BadName)
    ));
}
