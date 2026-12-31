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

#[cfg(feature = "mapped-memory")]
#[test]
fn sibling_dynamic_stage_constructor_visibility_and_rollback() {
    use armr_memory::{AddressSpace, Permissions};
    use modules::runtime::{Open, OpenError, Registry};
    use std::collections::{BTreeMap, BTreeSet};
    let base = linker_fixture();
    let mut child = base.clone();
    child[0x401..0x406].copy_from_slice(b"base1"); // catalogued existing sibling, not host DLL
    child[0x409..0x411].copy_from_slice(b"f\0\0\0\0\0\0\0"); // resolve original base export f
    let input = BTreeMap::from([("base1", base.as_slice()), ("child", child.as_slice())]);
    let allowed = BTreeSet::from(["owned"]);
    let mut mem = AddressSpace::new(1 << 20, 64);
    let mut r = Registry::new(0x10000).unwrap();
    let host = |s: &[u8]| (s == b"service").then_some(0x8000);
    let Open::Staged(t) = r.stage("base1", &input, &allowed, host, &mut mem).unwrap() else {
        panic!()
    };
    assert!(r.export("base1", b"f").is_none());
    assert!(matches!(r.commit(t, &mem), Err(OpenError::NotInitialized)));
    assert!(matches!(
        r.stage("other", &input, &allowed, host, &mut mem),
        Err(OpenError::Busy)
    ));
    let init = r.next_initializer(t).unwrap().unwrap();
    assert_eq!(init, 0x10800);
    assert!(r.initializer_returned(t, init + 4).is_err());
    r.initializer_returned(t, init).unwrap();
    r.commit(t, &mem).unwrap();
    assert_eq!(r.export("base1", b"f"), Some(0x10800));
    assert_eq!(
        r.stage("base1", &input, &allowed, host, &mut mem).unwrap(),
        Open::Existing
    );
    let was = mem.mapped_bytes();
    let Open::Staged(c) = r.stage("child", &input, &allowed, host, &mut mem).unwrap() else {
        panic!()
    };
    assert!(mem.mapped_bytes() > was);
    assert!(r.export("child", b"f").is_none());
    let bind = 0x10000 + (1_u64 << 32) + 0x1030;
    let mut target = [0; 8];
    mem.read(bind, &mut target).unwrap();
    assert_eq!(u64::from_le_bytes(target), 0x10800);
    r.rollback(c, &mut mem).unwrap();
    assert_eq!(mem.mapped_bytes(), was);
    assert!(mem.read(bind, &mut target).is_err());
    let Open::Staged(c2) = r.stage("child", &input, &allowed, host, &mut mem).unwrap() else {
        panic!()
    };
    assert_ne!(c, c2);
    assert!(r.rollback(c, &mut mem).is_err());
    assert!(r.next_initializer(c).is_err());
    let pc = r.next_initializer(c2).unwrap().unwrap();
    assert_eq!(pc, 0x10800 + (1_u64 << 32));
    r.initializer_returned(c2, pc).unwrap();
    r.commit(c2, &mem).unwrap();
    assert_eq!(r.committed_names().collect::<Vec<_>>(), ["base1", "child"]);
    mem.unmap(0x10000).unwrap();
    mem.map(0x10000, 0x1000, Permissions::RX, &[]).unwrap();
    assert!(r.stage("base1", &input, &allowed, host, &mut mem).is_err());
}

#[test]
fn never_bind_an_unimplemented_version_ifunc_or_tls_as_a_plain_address() {
    // Replace the first optional DT_NEEDED with a VERSYM table of three entries.
    let mut b = linker_fixture();
    put64(&mut b, 0x250, 0x6ffffff0);
    put64(&mut b, 0x258, 0x690);
    put16(&mut b, 0x692, 1);
    put16(&mut b, 0x694, 1);
    let p = LoadPlan::parse(&b, 0x10000).unwrap();
    assert!(p.dynamic().is_ok());
    for value in [2, 0x8001] {
        put16(&mut b, 0x694, value);
        let p = LoadPlan::parse(&b, 0x10000).unwrap();
        assert!(matches!(p.dynamic(), Err(Error::Unsupported(0x6ffffff0))));
    }
    for kind in [6, 10] {
        let mut b = linker_fixture();
        b[0x474] = 0x10 | kind;
        let p = LoadPlan::parse(&b, 0x10000).unwrap();
        assert!(matches!(
            p.dynamic().unwrap().relocate(|_| Some(0x8000)),
            Err(Error::Symbol)
        ));
    }
}
#[cfg(feature = "mapped-memory")]
#[test]
fn guest_dynamic_handles_refcount_error_isolation_scopes_and_unknown_names() {
    use armr_memory::AddressSpace;
    use modules::{
        handles::{DlError, Handles, OpenReply},
        runtime::{Open, Registry},
    };
    use std::collections::{BTreeMap, BTreeSet};
    let b = linker_fixture();
    let cat = BTreeMap::from([("root", b.as_slice()), ("sibling", b.as_slice())]);
    let lib = BTreeMap::from([(
        "owned".to_owned(),
        BTreeMap::from([(b"service".to_vec(), 0xc800u64)]),
    )]);
    let mut m = AddressSpace::new(4 << 20, 64);
    let mut r = Registry::new(0x10000).unwrap();
    let Open::Staged(t) = r
        .stage(
            "root",
            &cat,
            &BTreeSet::from(["owned"]),
            |_| Some(0xc800),
            &mut m,
        )
        .unwrap()
    else {
        panic!()
    };
    r.initializer_returned(t, r.next_initializer(t).unwrap().unwrap())
        .unwrap();
    r.commit(t, &m).unwrap();
    let mut dl = Handles::new(r, lib, 0xf0000, 6, 4096).unwrap();
    dl.attach_thread(7).unwrap();
    dl.attach_thread(8).unwrap();
    let OpenReply::Handle(root) = dl
        .open(7, Some(b"/some/packed/root"), 2, &cat, &mut m)
        .unwrap()
    else {
        panic!()
    };
    let OpenReply::Handle(global) = dl.open(8, None, 1, &cat, &mut m).unwrap() else {
        panic!()
    };
    assert_eq!(
        dl.open(8, Some(b"root"), 2, &cat, &mut m).unwrap(),
        OpenReply::Handle(root)
    );
    assert_eq!(dl.symbol(7, root, b"f", &m), Ok(0x10800));
    assert_eq!(dl.symbol(7, root, b"service", &m), Err(DlError::Missing));
    assert_eq!(dl.take_error(8).unwrap(), None);
    assert_eq!(dl.take_error(7).unwrap(), Some(DlError::Missing.message()));
    assert_eq!(dl.take_error(7).unwrap(), None);
    assert_eq!(dl.symbol(8, global, b"service", &m), Ok(0xc800));
    let OpenReply::CallInitializer { token, address } =
        dl.open(7, Some(b"sibling"), 2, &cat, &mut m).unwrap()
    else {
        panic!()
    };
    assert_eq!(dl.registry().export("sibling", b"f"), None);
    assert_eq!(
        dl.initializer_returned(8, token, address, &m),
        Err(DlError::WrongOwner)
    );
    assert_eq!(dl.abort(8, token, &mut m), Err(DlError::WrongOwner));
    dl.abort(7, token, &mut m).unwrap();
    assert!(dl.registry().export("sibling", b"f").is_none());
    let OpenReply::CallInitializer { token, address } =
        dl.open(7, Some(b"sibling"), 1, &cat, &mut m).unwrap()
    else {
        panic!()
    };
    let OpenReply::Handle(sibling) = dl.initializer_returned(7, token, address, &m).unwrap() else {
        panic!()
    };
    assert_eq!(dl.symbol(7, sibling, b"f", &m), Ok(address));
    assert_eq!(dl.symbol(7, global, b"f", &m), Ok(0x10800));
    dl.close(7, root, &mut m).unwrap();
    assert!(dl.symbol(8, root, b"f", &m).is_ok());
    dl.close(8, root, &mut m).unwrap();
    assert_eq!(dl.symbol(7, root, b"f", &m), Err(DlError::Stale));
    let OpenReply::Handle(new) = dl.open(7, Some(b"root"), 2, &cat, &mut m).unwrap() else {
        panic!()
    };
    assert_ne!(new, root);
    assert_eq!(
        dl.open(7, Some(b"../root"), 2, &cat, &mut m),
        Err(DlError::Name)
    );
    assert_eq!(
        dl.open(7, Some(b"missing.so"), 2, &cat, &mut m),
        Err(DlError::Missing)
    );
    assert_eq!(dl.open(7, None, 0x400, &cat, &mut m), Err(DlError::Flags));
    dl.detach_thread(8).unwrap();
    assert_eq!(dl.close(8, sibling, &mut m), Err(DlError::NoThread));
}

#[cfg(feature = "mapped-memory")]
#[test]
fn catalog_callback_gate_accepts_real_dependency_but_not_other_executable_regions() {
    use armr_memory::{AddressSpace, Permissions};
    use std::collections::{BTreeMap, BTreeSet};
    let base = linker_fixture();
    let mut root = base.clone();
    root[0x401..0x406].copy_from_slice(b"base1");
    let cat = BTreeMap::from([("base1", base.as_slice()), ("root", root.as_slice())]);
    let plan = modules::PreparedModules::prepare("root", &cat, 0x10000, &BTreeSet::from(["owned"]))
        .unwrap();
    let linked = plan.link(|_| Some(0x8200)).unwrap();
    let mut image = linked.catalog_image(b"f", 65536, 16).unwrap();
    let root = 0x10800;
    let dep = (1u64 << 32) + root;
    assert_eq!(image.entry, root);
    assert_eq!(image.initializers, [dep, root]);
    assert!(image.code.accepts(&image.memory, dep));
    let cloned = image.code.clone();
    assert!(cloned.accepts(&image.memory, dep));
    assert!(!image.code.accepts(&image.memory, dep + 1));
    image.memory.map(0x2000, 16, Permissions::RX, &[]).unwrap();
    assert!(!image.code.accepts(&image.memory, 0x2000));
    assert!(image.code.accepts(&image.memory, dep));
    image.memory.protect(root - 0x800, Permissions::RW).unwrap();
    image.memory.write(root, &[0; 4]).unwrap();
    image.memory.protect(root - 0x800, Permissions::RX).unwrap();
    assert!(!image.code.accepts(&image.memory, root));
    assert!(!cloned.accepts(&image.memory, root));
    assert!(image.code.accepts(&image.memory, dep));

    let fake = AddressSpace::new(65536, 16);
    assert!(!image.code.accepts(&fake, dep));
    image.memory.unmap(dep - 0x800).unwrap();
    image
        .memory
        .map(dep - 0x800, 4096, Permissions::RX, &[])
        .unwrap();
    assert!(!image.code.accepts(&image.memory, dep));
    assert!(!cloned.accepts(&image.memory, dep));
    assert!(!cloned.accepts(&fake, dep));
}

#[cfg(feature = "mapped-memory")]
#[test]
fn dynamic_introspection_root_first_reentrant_current_snapshot_and_writable_contract() {
    use armr_memory::{AddressSpace, Permissions};
    use modules::runtime::{inspect::PhdrSnapshot, Open, Registry};
    use std::collections::{BTreeMap, BTreeSet};
    let base = linker_fixture();
    let mut root = base.clone();
    root[0x401..0x406].copy_from_slice(b"base1");
    let cat = BTreeMap::from([
        ("root", root.as_slice()),
        ("base1", base.as_slice()),
        ("late", base.as_slice()),
    ]);
    let mut r = Registry::new(0x10000).unwrap();
    let mut mem = AddressSpace::new(4 << 20, 64);
    let out = 0xd000u64;
    mem.map(out, 128, Permissions::RW, &[0xaa; 128]).unwrap();
    let stage = |r: &mut Registry, m: &mut AddressSpace, name: &str| {
        let Open::Staged(t) = r
            .stage(name, &cat, &BTreeSet::from(["owned"]), |_| Some(0x8200), m)
            .unwrap()
        else {
            panic!()
        };
        while let Some(pc) = r.next_initializer(t).unwrap() {
            r.initializer_returned(t, pc).unwrap();
        }
        r.commit(t, m).unwrap();
    };
    stage(&mut r, &mut mem, "root");
    let snap = r.phdr_snapshot(&mem).unwrap();
    assert_eq!(snap.len(), 2);
    stage(&mut r, &mut mem, "late");
    assert_eq!(r.phdr_snapshot(&mem).unwrap().len(), 3);
    let mut root_name_ptr = 0;
    for (index, expected, pc) in [
        (0, "root", 0x10000u64),
        (1, "base1", (1u64 << 32) + 0x10000),
    ] {
        assert_eq!(
            snap.stage_next(index, &mut mem, out, 0xfeedbeef).unwrap(),
            Some([out, 64, 0xfeedbeef])
        );
        let mut row = [0; 64];
        mem.read(out, &mut row).unwrap();
        assert_eq!(u64at(&row, 0), pc);
        assert_eq!(u16at(&row, 24), 3);
        assert_eq!(u64at(&row, 32), 2);
        assert_eq!(&row[40..], &[0; 24]);
        let name = u64at(&row, 8);
        let hdr = u64at(&row, 16);
        if index == 0 {
            root_name_ptr = name
        }
        let mut got = vec![0xff; expected.len() + 1];
        mem.read(name, &mut got).unwrap();
        assert_eq!(&got[..got.len() - 1], expected.as_bytes());
        assert_eq!(got[got.len() - 1], 0);
        let mut ph = [0; 3 * 56];
        mem.read(hdr, &mut ph).unwrap();
        assert_eq!(&ph, &base[64..64 + 3 * 56]);
        assert!(mem.write(hdr, &[17]).is_err());
        assert!(mem.write(name, &[17]).is_err());
        assert!(r.dladdr(&mut mem, pc + 0x800, out + 64).unwrap());
        let mut info = [0xaa; 32];
        mem.read(out + 64, &mut info).unwrap();
        assert_eq!(u64at(&info, 0), name);
        assert_eq!(u64at(&info, 8), pc);
        assert_eq!(&info[16..], &[0; 16]);
    }
    assert_eq!(snap.stage_next(2, &mut mem, out, 0).unwrap(), None);
    assert_eq!(PhdrSnapshot::callback_result(1u64 << 32), None);
    assert_eq!(
        PhdrSnapshot::callback_result(0xffff_fffd),
        Some((-3i64) as u64)
    );
    assert!(!r.dladdr(&mut mem, 0x7fff, out).unwrap());
    let mut miss = [0xdd; 32];
    mem.read(out, &mut miss).unwrap();
    assert_eq!(miss, [0; 32]);
    assert!(r.dladdr(&mut mem, 0x10800, root_name_ptr).is_err());
    let mut other = AddressSpace::new(4 << 20, 64);
    assert!(snap.stage_next(0, &mut other, out, 0).is_err());
    mem.unmap(root_name_ptr).unwrap();
    mem.map(root_name_ptr, 256, Permissions::R, &[]).unwrap();
    assert!(snap.stage_next(0, &mut mem, out, 0).is_err());
    assert!(r.phdr_snapshot(&mem).is_err());
}

#[cfg(feature = "mapped-memory")]
#[test]
fn pending_dependencies_and_self_handles_are_visible_only_to_constructor_thread() {
    use armr_memory::AddressSpace;
    use modules::{
        handles::{DlError, Handles, OpenReply},
        runtime::{Open, Registry},
    };
    use std::collections::{BTreeMap, BTreeSet};
    let base = linker_fixture();
    let mut plugin = base.clone();
    plugin[0x401..0x406].copy_from_slice(b"extra");
    let cat = BTreeMap::from([
        ("root", base.as_slice()),
        ("plugin", plugin.as_slice()),
        ("extra", base.as_slice()),
    ]);
    let host = BTreeMap::from([(
        "owned".to_string(),
        BTreeMap::from([(b"service".to_vec(), 0xc800)]),
    )]);
    let mut mem = AddressSpace::new(1 << 20, 64);
    let mut reg = Registry::new(0x10000).unwrap();
    let Open::Staged(root) = reg
        .stage(
            "root",
            &cat,
            &BTreeSet::from(["owned"]),
            |_| Some(0xc800),
            &mut mem,
        )
        .unwrap()
    else {
        panic!()
    };
    reg.initializer_returned(root, reg.next_initializer(root).unwrap().unwrap())
        .unwrap();
    reg.commit(root, &mem).unwrap();
    let mut dl = Handles::new(reg, host, 0xf0000, 8, 4096).unwrap();
    dl.attach_thread(1).unwrap();
    dl.attach_thread(2).unwrap();
    let used = mem.mapped_bytes();
    let OpenReply::CallInitializer { token, address } =
        dl.open(1, Some(b"plugin"), 2, &cat, &mut mem).unwrap()
    else {
        panic!()
    };
    let OpenReply::Handle(p) = dl.open(1, Some(b"plugin"), 2, &cat, &mut mem).unwrap() else {
        panic!()
    };
    let OpenReply::Handle(dep) = dl.open(1, Some(b"extra"), 2, &cat, &mut mem).unwrap() else {
        panic!()
    };
    assert_eq!(dl.symbol(1, dep, b"f", &mem), Ok(address));
    assert_eq!(dl.symbol(1, p, b"f", &mem), Ok(0x10800 + (1u64 << 32)));
    assert_eq!(
        dl.open(2, Some(b"extra"), 2, &cat, &mut mem),
        Err(DlError::Busy)
    );
    assert_eq!(dl.symbol(2, p, b"f", &mem), Err(DlError::Busy));
    assert_eq!(dl.close(2, dep, &mut mem), Err(DlError::Busy));
    dl.close(1, p, &mut mem).unwrap();
    assert_eq!(dl.close(1, p, &mut mem), Err(DlError::Stale)); // outer ref unreturned
    dl.abort(1, token, &mut mem).unwrap();
    assert_eq!(mem.mapped_bytes(), used);
    assert_eq!(dl.symbol(1, dep, b"f", &mem), Err(DlError::Stale));
    let OpenReply::CallInitializer { token, address } =
        dl.open(2, Some(b"plugin"), 2, &cat, &mut mem).unwrap()
    else {
        panic!()
    };
    let OpenReply::Handle(reentry) = dl.open(2, Some(b"plugin"), 2, &cat, &mut mem).unwrap() else {
        panic!()
    };
    let OpenReply::CallInitializer { token, address } =
        dl.initializer_returned(2, token, address, &mem).unwrap()
    else {
        panic!()
    };
    let OpenReply::Handle(outer) = dl.initializer_returned(2, token, address, &mem).unwrap() else {
        panic!()
    };
    assert_ne!(outer, p);
    assert_eq!(outer, reentry);
    assert_eq!(dl.symbol(1, outer, b"f", &mem), Ok(address));
    dl.close(1, outer, &mut mem).unwrap();
    assert!(dl.symbol(1, outer, b"f", &mem).is_ok());
    dl.close(2, outer, &mut mem).unwrap();
    assert_eq!(dl.symbol(1, outer, b"f", &mem), Err(DlError::Stale));
    assert_eq!(
        dl.open(1, Some(b"/ambient/owned"), 2, &cat, &mut mem),
        Err(DlError::Missing)
    );
}

#[cfg(feature = "mapped-memory")]
#[test]
fn guest_libdl_errors_are_per_thread_and_faulting_ctor_quarantined_with_handles() {
    use armr_memory::{AddressSpace, Permissions};
    use modules::{
        handles::{DlError, Handles},
        libdl::{GuestLibDl, Import, Reply},
        runtime::{Open, Registry},
    };
    use std::collections::{BTreeMap, BTreeSet};
    let b = linker_fixture();
    let cat = BTreeMap::from([("root", b.as_slice()), ("plugin", b.as_slice())]);
    let mut mem = AddressSpace::new(1 << 20, 64);
    let mut reg = Registry::new(0x10000).unwrap();
    let Open::Staged(t) = reg
        .stage(
            "root",
            &cat,
            &BTreeSet::from(["owned"]),
            |_| Some(0xc800),
            &mut mem,
        )
        .unwrap()
    else {
        panic!()
    };
    reg.initializer_returned(t, reg.next_initializer(t).unwrap().unwrap())
        .unwrap();
    reg.commit(t, &mem).unwrap();
    let mut loader = GuestLibDl::new(
        Handles::new(
            reg,
            BTreeMap::from([(
                "owned".into(),
                BTreeMap::from([(b"service".to_vec(), 0xc800)]),
            )]),
            0xee000,
            16,
            4096,
        )
        .unwrap(),
    );
    mem.map(0xd000, 4096, Permissions::RW, b"plugin\0missing\0f\0")
        .unwrap();
    loader.attach_thread(1, 0xd100, &mem).unwrap();
    loader.attach_thread(2, 0xd200, &mem).unwrap();
    assert_eq!(loader.attach_thread(3, 0xd180, &mem), Err(DlError::Storage));
    let used = mem.mapped_bytes();
    let Reply::Initializer { token, pc } = loader
        .dispatch(1, Import::Open, [0xd000, 2], &cat, &mut mem)
        .unwrap()
    else {
        panic!()
    };
    assert!(loader.handles().callback_allowed(1, &mem, pc).unwrap());
    assert!(!loader.handles().callback_allowed(2, &mem, pc).unwrap());
    let pending_map = loader.handles().code_map(1, &mem).unwrap();
    let other_map = loader.handles().code_map(2, &mem).unwrap();
    assert!(pending_map.accepts(&mem, pc));
    assert!(!other_map.accepts(&mem, pc));
    mem.map(0xe000, 4, Permissions::RX, &[]).unwrap();
    assert!(!pending_map.accepts(&mem, 0xe000));
    assert!(!pending_map.accepts(&AddressSpace::new(1 << 20, 64), pc));
    assert_eq!(loader.handles().phdr_snapshot(1, &mem).unwrap().len(), 2);
    assert_eq!(loader.handles().phdr_snapshot(2, &mem).unwrap().len(), 1);
    let Reply::Return(h) = loader
        .dispatch(1, Import::Open, [0xd000, 2], &cat, &mut mem)
        .unwrap()
    else {
        panic!()
    };
    assert_ne!(h, 0);
    assert!(matches!(
        loader
            .dispatch(2, Import::Open, [0xd000, 2], &cat, &mut mem)
            .unwrap(),
        Reply::Return(0)
    ));
    assert!(matches!(
        loader
            .dispatch(2, Import::Error, [0, 0], &cat, &mut mem)
            .unwrap(),
        Reply::Return(0xd200)
    ));
    assert!(matches!(
        loader
            .dispatch(1, Import::Error, [0, 0], &cat, &mut mem)
            .unwrap(),
        Reply::Return(0)
    ));
    mem.unmap(0xe000).unwrap();
    loader.fail_initializer(1, token, &mut mem).unwrap();
    assert_eq!(mem.mapped_bytes(), used);
    assert!(!pending_map.accepts(&mem, pc));
    assert!(mem.instruction(pc).is_err());
    assert!(matches!(
        loader
            .dispatch(1, Import::Error, [0, 0], &cat, &mut mem)
            .unwrap(),
        Reply::Return(0xd100)
    ));
    assert!(matches!(
        loader
            .dispatch(1, Import::Error, [0, 0], &cat, &mut mem)
            .unwrap(),
        Reply::Return(0)
    ));
    assert!(matches!(
        loader
            .dispatch(1, Import::Open, [0xd000, 2], &cat, &mut mem)
            .unwrap(),
        Reply::Return(0)
    ));
    assert!(matches!(
        loader
            .dispatch(1, Import::Symbol, [h, 0xd00f], &cat, &mut mem)
            .unwrap(),
        Reply::Return(0)
    ));
    assert!(matches!(
        loader
            .dispatch(1, Import::Close, [h, 0], &cat, &mut mem)
            .unwrap(),
        Reply::Return(u64::MAX)
    ));
    let Reply::Return(global) = loader
        .dispatch(1, Import::Open, [0, 2], &cat, &mut mem)
        .unwrap()
    else {
        panic!()
    };
    assert_ne!(global, 0);
    assert!(
        matches!(loader.dispatch(1,Import::Open,[0,2],&cat,&mut mem).unwrap(),Reply::Return(g)if g==global)
    );
    assert_eq!(loader.discard_for_exit(&mut mem), Err(DlError::Busy));
    loader.detach_thread(1).unwrap();
    loader.detach_thread(2).unwrap();
    assert_eq!(loader.discard_for_exit(&mut mem), Ok(1));
    assert_eq!(mem.mapped_bytes(), used);
}

#[cfg(feature = "mapped-memory")]
#[test]
fn initial_graph_only_owner_reenters_until_dependency_then_root_complete() {
    use armr_memory::AddressSpace;
    use modules::{
        handles::{DlError, Handles, OpenReply},
        runtime::{Open, Registry},
    };
    use std::collections::{BTreeMap, BTreeSet};
    let dep = linker_fixture();
    let mut root = dep.clone();
    root[0x401..0x406].copy_from_slice(b"base1");
    let cat = BTreeMap::from([("base1", dep.as_slice()), ("root", root.as_slice())]);
    let host = BTreeMap::from([(
        "owned".to_owned(),
        BTreeMap::from([(b"service".to_vec(), 0xc800)]),
    )]);
    let mut m = AddressSpace::new(1 << 20, 64);
    let mut r = Registry::new(0x10000).unwrap();
    let Open::Staged(token) = r
        .stage(
            "root",
            &cat,
            &BTreeSet::from(["owned"]),
            |_| Some(0xc800),
            &mut m,
        )
        .unwrap()
    else {
        panic!()
    };
    let mut dl = Handles::new_startup(r, token, 1, host, 0xf0000, 16, 4096).unwrap();
    dl.attach_thread(1).unwrap();
    assert_eq!(dl.attach_thread(2), Err(DlError::Busy));
    let OpenReply::CallInitializer { address, token } =
        dl.start_initializers(1, token, &m).unwrap()
    else {
        panic!()
    };
    assert_eq!(address, 0x10800 + (1u64 << 32));
    let OpenReply::Handle(global) = dl.open(1, None, 2, &cat, &mut m).unwrap() else {
        panic!()
    };
    assert_eq!(dl.symbol(1, global, b"f", &m), Ok(0x10800));
    assert_eq!(dl.phdr_snapshot(1, &m).unwrap().len(), 2);
    let OpenReply::Handle(root) = dl.open(1, Some(b"root"), 2, &cat, &mut m).unwrap() else {
        panic!()
    };
    assert_eq!(dl.symbol(1, root, b"f", &m), Ok(0x10800));
    let OpenReply::CallInitializer { address, token } =
        dl.initializer_returned(1, token, address, &m).unwrap()
    else {
        panic!()
    };
    assert_eq!(address, 0x10800);
    assert_eq!(dl.attach_thread(2), Err(DlError::Busy));
    assert_eq!(
        dl.initializer_returned(1, token, address, &m),
        Ok(OpenReply::Handle(0))
    );
    dl.attach_thread(2).unwrap();
    assert_eq!(dl.symbol(2, root, b"f", &m), Ok(address));
    assert_eq!(
        dl.open(2, Some(b"root"), 2, &cat, &mut m).unwrap(),
        OpenReply::Handle(root)
    );
    dl.close(2, root, &mut m).unwrap();
    dl.close(1, root, &mut m).unwrap();
    dl.close(1, global, &mut m).unwrap();
}

#[cfg(feature = "mapped-memory")]
#[test]
fn owner_nested_fresh_graph_is_transactional_across_descendant_initializers() {
    use armr_memory::AddressSpace;
    use modules::{
        handles::{DlError, Handles, OpenReply},
        runtime::{Open, Registry},
    };
    use std::collections::{BTreeMap, BTreeSet};
    let b = linker_fixture();
    let mut child = b.clone();
    child[0x401..0x406].copy_from_slice(b"outer");
    child[0x409..0x411].copy_from_slice(b"f\0\0\0\0\0\0\0");
    let cat = BTreeMap::from([
        ("root", b.as_slice()),
        ("outer", b.as_slice()),
        ("child", child.as_slice()),
    ]);
    let mut mem = AddressSpace::new(1 << 20, 64);
    let host = BTreeMap::from([(
        "owned".into(),
        BTreeMap::from([(b"service".to_vec(), 0xc800)]),
    )]);
    let mut r = Registry::new(0x10000).unwrap();
    let Open::Staged(t) = r
        .stage(
            "root",
            &cat,
            &BTreeSet::from(["owned"]),
            |_| Some(0xc800),
            &mut mem,
        )
        .unwrap()
    else {
        panic!()
    };
    r.initializer_returned(t, r.next_initializer(t).unwrap().unwrap())
        .unwrap();
    r.commit(t, &mem).unwrap();
    let mut dl = Handles::new(r, host, 0xf0000, 16, 4096).unwrap();
    dl.attach_thread(1).unwrap();
    dl.attach_thread(2).unwrap();
    let used = mem.mapped_bytes();
    let OpenReply::CallInitializer {
        token: outer,
        address: op,
    } = dl.open(1, Some(b"outer"), 2, &cat, &mut mem).unwrap()
    else {
        panic!()
    };
    let OpenReply::CallInitializer {
        token: inner,
        address: ip,
    } = dl.open(1, Some(b"child"), 2, &cat, &mut mem).unwrap()
    else {
        panic!()
    };
    assert_ne!(outer, inner);
    assert_ne!(op, ip);
    assert_eq!(
        dl.initializer_returned(1, outer, op, &mem),
        Err(DlError::Stale)
    );
    assert!(dl.callback_allowed(1, &mem, ip).unwrap());
    assert!(!dl.callback_allowed(2, &mem, ip).unwrap());
    assert_eq!(
        dl.open(2, Some(b"child"), 2, &cat, &mut mem),
        Err(DlError::Busy)
    );
    let OpenReply::Handle(child_handle) = dl.initializer_returned(1, inner, ip, &mem).unwrap()
    else {
        panic!()
    };
    assert_eq!(dl.symbol(1, child_handle, b"f", &mem), Ok(ip));
    assert_eq!(dl.symbol(2, child_handle, b"f", &mem), Err(DlError::Busy));
    assert!(!dl.registry().committed_names().any(|n| n == "child"));
    assert_eq!(dl.phdr_snapshot(1, &mem).unwrap().len(), 3);
    assert_eq!(dl.phdr_snapshot(2, &mem).unwrap().len(), 1);
    let mapped = dl.code_map(1, &mem).unwrap();
    assert!(mapped.accepts(&mem, ip));
    // Faulting outer constructor must roll back the already initialized nested
    // child and its retained handles as one transaction.
    dl.fail_initializer(1, outer, &mut mem).unwrap();
    assert_eq!(mem.mapped_bytes(), used);
    assert!(!mapped.accepts(&mem, ip));
    assert!(!mapped.accepts(&mem, op));
    assert_eq!(dl.symbol(1, child_handle, b"f", &mem), Err(DlError::Stale));
    assert_eq!(
        dl.open(1, Some(b"child"), 2, &cat, &mut mem),
        Err(DlError::Guest)
    );
    assert!(matches!(
        dl.open(1, Some(b"outer"), 2, &cat, &mut mem),
        Err(DlError::Guest)
    ));
}

#[test]
fn explicit_host_versions_are_exact_library_symbol_contracts() {
    use modules::host::{Error as BindingError, HostBindings};
    use std::collections::BTreeMap;
    let mut h = HostBindings::new(BTreeMap::from([
        (
            "libc.so".to_owned(),
            BTreeMap::from([(b"malloc".to_vec(), 0x8000), (b"free".to_vec(), 0x8008)]),
        ),
        (
            "other.so".to_owned(),
            BTreeMap::from([(b"malloc".to_vec(), 0x9000)]),
        ),
    ]))
    .unwrap();
    assert_eq!(
        h.resolve(
            b"malloc",
            Some(VersionRequirement {
                library: b"libc.so",
                version: b"LIBC"
            })
        ),
        None
    );
    assert_eq!(
        h.authorize_version("libc.so", b"unregistered", b"LIBC"),
        Err(BindingError::Missing)
    );
    assert_eq!(
        h.authorize_version("unknown.so", b"malloc", b"LIBC"),
        Err(BindingError::Missing)
    );
    assert_eq!(
        h.authorize_version("libc.so", b"malloc", b"\0"),
        Err(BindingError::Invalid)
    );
    h.authorize_version("libc.so", b"malloc", b"LIBC").unwrap();
    assert_eq!(
        h.resolve(
            b"malloc",
            Some(VersionRequirement {
                library: b"libc.so",
                version: b"LIBC"
            })
        ),
        Some(0x8000)
    );
    assert_eq!(
        h.resolve(
            b"malloc",
            Some(VersionRequirement {
                library: b"other.so",
                version: b"LIBC"
            })
        ),
        None
    );
    assert_eq!(
        h.resolve(
            b"malloc",
            Some(VersionRequirement {
                library: b"libc.so",
                version: b"LIBC_NEW"
            })
        ),
        None
    );
    assert_eq!(
        h.resolve(
            b"free",
            Some(VersionRequirement {
                library: b"libc.so",
                version: b"LIBC"
            })
        ),
        None
    );
    assert_eq!(h.resolve(b"free", None), Some(0x8008));
    assert_eq!(h.resolve(b"malloc", None), None); // two distinct host providers are ambiguous without scope/version
}

#[cfg(feature = "mapped-memory")]
#[test]
fn host_version_capability_set_cannot_mutate_after_startup_relocation() {
    use armr_memory::AddressSpace;
    use modules::{
        handles::{DlError, Handles},
        host::HostBindings,
        runtime::{OpenError, Registry},
    };
    use std::collections::{BTreeMap, BTreeSet};
    let input = linker_fixture();
    let cat = BTreeMap::from([("root", input.as_slice())]);
    let mut good = HostBindings::new(BTreeMap::from([(
        "owned".to_string(),
        BTreeMap::from([(b"service".to_vec(), 0x8000)]),
    )]))
    .unwrap();
    good.authorize_version("owned", b"service", b"V1").unwrap();
    let mut changed = good.clone();
    changed
        .authorize_version("owned", b"service", b"V2")
        .unwrap();
    let mut mem = AddressSpace::new(1 << 20, 64);
    let mut r = Registry::new(0x10000).unwrap();
    let (token, _) = r
        .stage_static_tls_bound("root", &cat, &good, &mut mem)
        .unwrap();
    r.initializer_returned(token, r.next_initializer(token).unwrap().unwrap())
        .unwrap();
    r.commit(token, &mem).unwrap();
    assert!(matches!(
        r.stage_bound("root", &cat, &changed, &mut mem),
        Err(OpenError::Stale)
    ));
    assert!(matches!(
        r.stage(
            "root",
            &cat,
            &BTreeSet::from(["owned"]),
            |_| Some(0x8000),
            &mut mem
        ),
        Err(OpenError::Stale)
    ));
    assert!(matches!(
        Handles::new_bound(r, changed, 0xf0000, 8, 4096),
        Err(DlError::Stale)
    ));
}

fn relro_fixture() -> Vec<u8> {
    let mut b = linker_fixture();
    put16(&mut b, 56, 4);
    put64(&mut b, 64 + 56 + 40, 0x3000);
    let at = 64 + 3 * 56;
    put32(&mut b, at, 0x6474e552);
    put32(&mut b, at + 4, READ);
    put64(&mut b, at + 8, 0x1000);
    put64(&mut b, at + 16, 0x1000);
    put64(&mut b, at + 32, 0x100);
    put64(&mut b, at + 40, 0x1000);
    put64(&mut b, at + 48, 1);
    b
}

#[cfg(feature = "mapped-memory")]
#[test]
fn relocates_then_seals_relro_without_losing_adjacent_mutable_pages() {
    use armr_memory::Fault;
    let b = relro_fixture();
    let p = LoadPlan::parse(&b, 0x10000).unwrap();
    assert_eq!(p.relro_pages(), &[(0x11000, 0x12000)]);
    let img = p
        .dynamic()
        .unwrap()
        .relocate(|name| (name == b"service").then_some(0xbeef00))
        .unwrap();
    let mut mem = img.address_space(0x8000, 16).unwrap();
    let mut raw = [0; 8];
    mem.read(0x11030, &mut raw).unwrap();
    assert_eq!(u64::from_le_bytes(raw), 0xbeef00);
    assert_eq!(mem.write(0x11030, &[0; 8]), Err(Fault::Denied));
    mem.write(0x12000, &[4, 5]).unwrap();
    let mut across = [9; 4];
    mem.read(0x11ffe, &mut across).unwrap();
    assert_eq!(across, [0, 0, 4, 5]);
    assert_eq!(mem.write(0x11ffe, &[8; 4]), Err(Fault::Denied));
    mem.read(0x11ffe, &mut across).unwrap();
    assert_eq!(across, [0, 0, 4, 5]);
    // With a too-small region limit, splitting cannot publish a partial image.
    assert!(matches!(img.address_space(0x8000, 2), Err(Fault::Limit)));
}

#[test]
fn accepts_only_terminal_relro_page_padding_without_mapping_extra_bytes() {
    let mut b = relro_fixture();
    // A linker's data LOAD ends before the boundary of its protected page.
    // The RELRO p_memsz is rounded, but its p_filesz still matches the LOAD.
    put64(&mut b, 64 + 56 + 40, 0x180);
    let p = LoadPlan::parse(&b, 0x10000).unwrap();
    assert_eq!(p.relro_pages(), &[(0x11000, 0x12000)]);
    let mut byte = [0x5a];
    assert_eq!(p.read(0x1117f, &mut byte, READ), Ok(()));
    assert_eq!(byte, [0]);
    byte = [0x5a];
    assert_eq!(p.read(0x11180, &mut byte, READ), Err(Error::NoSegment));
    assert_eq!(byte, [0x5a]);
    let linked = p
        .dynamic()
        .unwrap()
        .relocate(|name| (name == b"service").then_some(0xbeef00))
        .unwrap();
    let mut raw = [0; 8];
    linked.read(0x11030, &mut raw, READ).unwrap();
    assert_eq!(u64::from_le_bytes(raw), 0xbeef00);
    #[cfg(feature = "mapped-memory")]
    {
        use armr_memory::Fault;
        let mut mem = linked.address_space(0x8000, 16).unwrap();
        assert_eq!(mem.write(0x11030, &[0; 8]), Err(Fault::Denied));
        assert!(mem.read(0x11180, &mut byte).is_err());
    }
    let at = 64 + 3 * 56;
    // It is invalid to claim phantom file bytes, or pad into a whole
    // additional unmapped page, even when the file itself is large.
    for (field, value) in [(at + 32, 0x101), (at + 40, 0x1001)] {
        let mut trial = b.clone();
        trial.resize(0x1200, 0);
        put64(&mut trial, field, value);
        assert!(matches!(
            LoadPlan::parse(&trial, 0x10000),
            Err(Error::Program)
        ));
    }
    // Another real LOAD inside a separated interval is not page padding.
    let mut gap = b.clone();
    put16(&mut gap, 56, 5);
    let extra = 64 + 4 * 56;
    put32(&mut gap, extra, 1);
    put32(&mut gap, extra + 4, READ | WRITE);
    put64(&mut gap, extra + 8, 0x1100);
    put64(&mut gap, extra + 16, 0x1f00);
    put64(&mut gap, extra + 40, 0x80);
    put64(&mut gap, extra + 48, 8);
    assert!(matches!(
        LoadPlan::parse(&gap, 0x10000),
        Err(Error::Program)
    ));
}

#[test]
fn malformed_relro_and_unsafe_dynamic_declarations_refused() {
    let b = relro_fixture();
    let at = 64 + 3 * 56;
    for (offset, v) in [
        (at + 16, 0x800),
        (at + 16, 0x4300),
        (at + 40, 0),
        (at + 32, 0x1001),
        (at + 8, 0x1008),
    ] {
        let mut trial = b.clone();
        put64(&mut trial, offset, v);
        assert!(
            LoadPlan::parse(&trial, 0x10000).is_err(),
            "{offset:#x} {v:#x}"
        );
    }
    let mut stack = b.clone();
    put32(&mut stack, at, 0x6474e551);
    put32(&mut stack, at + 4, READ | WRITE | EXECUTE);
    assert!(matches!(
        LoadPlan::parse(&stack, 0x10000),
        Err(Error::Unsupported(0x6474e551))
    ));
    for (tag, val) in [(22, 0), (30, 4), (32, 0x1000), (33, 8)] {
        let mut trial = b.clone();
        put64(&mut trial, 0x250, tag);
        put64(&mut trial, 0x258, val);
        let p = LoadPlan::parse(&trial, 0x10000).unwrap();
        assert!(p.dynamic().is_err(), "{tag} {val}");
    }
}

#[cfg(feature = "mapped-memory")]
#[test]
fn loader_callback_refresh_cannot_reauthorize_modified_executable_region() {
    use armr_memory::{AddressSpace, Permissions};
    use modules::{
        handles::{DlError, Handles},
        runtime::{Open, OpenError, Registry},
    };
    use std::collections::{BTreeMap, BTreeSet};
    let b = linker_fixture();
    let cat = BTreeMap::from([("root", b.as_slice())]);
    let host = BTreeMap::from([(
        "owned".into(),
        BTreeMap::from([(b"service".to_vec(), 0xc800)]),
    )]);
    let mut mem = AddressSpace::new(1 << 20, 64);
    let mut reg = Registry::new(0x10000).unwrap();
    let Open::Staged(t) = reg
        .stage(
            "root",
            &cat,
            &BTreeSet::from(["owned"]),
            |_| Some(0xc800),
            &mut mem,
        )
        .unwrap()
    else {
        panic!()
    };
    let pc = reg.next_initializer(t).unwrap().unwrap();
    reg.initializer_returned(t, pc).unwrap();
    reg.commit(t, &mem).unwrap();
    let mut loader = Handles::new(reg, host, 0xee000, 16, 4096).unwrap();
    loader.attach_thread(1).unwrap();
    let before = loader.code_map(1, &mem).unwrap();
    assert!(before.accepts(&mem, pc));
    assert!(loader.callback_allowed(1, &mem, pc).unwrap());
    mem.map(0xe000, 16, Permissions::RW, &[]).unwrap();
    mem.write(0xe000, b"unrelated").unwrap();
    assert!(before.accepts(&mem, pc));
    assert!(loader.code_map(1, &mem).unwrap().accepts(&mem, pc));
    mem.protect(pc - 0x800, Permissions::RW).unwrap();
    mem.write(pc, &0xd503201fu32.to_le_bytes()).unwrap();
    mem.protect(pc - 0x800, Permissions::RX).unwrap();
    assert!(!before.accepts(&mem, pc));
    assert!(matches!(loader.code_map(1, &mem), Err(DlError::Storage)));
    assert!(matches!(
        loader.callback_allowed(1, &mem, pc),
        Err(DlError::Storage)
    ));
    assert!(matches!(
        loader.registry().validate(&mem),
        Err(OpenError::Stale)
    ));
    let mut mem = AddressSpace::new(1 << 20, 64);
    let mut reg = Registry::new(0x10000).unwrap();
    let Open::Staged(t) = reg
        .stage(
            "root",
            &cat,
            &BTreeSet::from(["owned"]),
            |_| Some(0xc800),
            &mut mem,
        )
        .unwrap()
    else {
        panic!()
    };
    let pc = reg.next_initializer(t).unwrap().unwrap();
    mem.protect(pc - 0x800, Permissions::RW).unwrap();
    mem.protect(pc - 0x800, Permissions::RX).unwrap();
    reg.initializer_returned(t, pc).unwrap();
    assert!(matches!(reg.commit(t, &mem), Err(OpenError::Stale)));
    reg.rollback(t, &mut mem).unwrap();
    assert_eq!(mem.mapped_bytes(), 0);
}
#[cfg(feature = "mapped-memory")]
#[test]
fn writable_executable_elf_never_publishes() {
    let mut b = linker_fixture();
    put32(&mut b, 64 + 4, READ | WRITE | EXECUTE);
    let plan = LoadPlan::parse(&b, 0x10000).unwrap();
    let img = plan.dynamic().unwrap().relocate(|_| Some(0xc800)).unwrap();
    assert!(matches!(
        img.address_space(1 << 20, 64),
        Err(armr_memory::Fault::Denied)
    ));
}

#[test]
fn import_probe_reports_actual_relocations_and_never_binds_missing_symbols() {
    use crate::inspection::RelocationEncoding;
    use modules::{host::HostBindings, probe::Disposition, PreparedModules};
    use std::collections::{BTreeMap, BTreeSet};
    let b = linker_fixture();
    let cat = BTreeMap::from([("root", b.as_slice())]);
    let p = PreparedModules::prepare("root", &cat, 0x10000, &BTreeSet::from(["owned"])).unwrap();
    let no = HostBindings::new(BTreeMap::new()).unwrap();
    let r = p.inspect_bindings(&no).unwrap();
    let module = &r.modules[0];
    assert_eq!(
        module.relocations.encodings.get(&RelocationEncoding::Rela),
        Some(&2)
    );
    assert_eq!(
        module
            .relocations
            .encodings
            .get(&RelocationEncoding::PltRela),
        Some(&1)
    );
    assert_eq!(
        module.relocations.encodings.get(&RelocationEncoding::Relr),
        Some(&3)
    );
    assert_eq!(module.relocations.imports.len(), 1);
    assert_eq!(module.bindings[0].import.symbol, b"service");
    assert_eq!(module.bindings[0].import.uses, 1);
    assert_eq!(module.bindings[0].disposition, Disposition::Missing);
    assert!(p.link_bound(&no).is_err());
    let yes = HostBindings::new(BTreeMap::from([(
        "owned".into(),
        BTreeMap::from([(b"service".to_vec(), 0x8000)]),
    )]))
    .unwrap();
    assert_eq!(
        p.inspect_bindings(&yes).unwrap().modules[0].bindings[0].disposition,
        Disposition::HostGrant
    );
    assert!(p.link_bound(&yes).is_ok());
    let mut weak = b.clone();
    weak[0x474] = 0x22;
    let cat = BTreeMap::from([("root", weak.as_slice())]);
    let p = PreparedModules::prepare("root", &cat, 0x10000, &BTreeSet::from(["owned"])).unwrap();
    assert_eq!(
        p.inspect_bindings(&no).unwrap().modules[0].bindings[0].disposition,
        Disposition::WeakZero
    );
    let mut bad = b.clone();
    put64(&mut bad, 0x508, 999);
    let cat = BTreeMap::from([("root", bad.as_slice())]);
    let p = PreparedModules::prepare("root", &cat, 0x10000, &BTreeSet::from(["owned"])).unwrap();
    assert_eq!(
        p.inspect_bindings(&yes).unwrap().modules[0]
            .relocations
            .unsupported
            .get(&999),
        Some(&1)
    );
    assert!(p.link_bound(&yes).is_err());
    let mut duplicate = b.clone();
    put64(&mut duplicate, 0x540, 0x1020);
    let plan = LoadPlan::parse(&duplicate, 0x10000).unwrap();
    assert!(plan.dynamic().unwrap().inspect_relocations().is_err());
}
#[test]
fn probe_matches_zero_valued_guest_export_shadowing_host() {
    use modules::{host::HostBindings, probe::Disposition, PreparedModules};
    use std::collections::{BTreeMap, BTreeSet};
    let mut dep = linker_fixture();
    put16(&mut dep, 0x45e, 0xfff1);
    put64(&mut dep, 0x460, 0);
    let mut root = linker_fixture();
    root[0x401..0x406].copy_from_slice(b"base1");
    put32(&mut root, 0x470, 7);
    let cat = BTreeMap::from([("root", root.as_slice()), ("base1", dep.as_slice())]);
    let plans =
        PreparedModules::prepare("root", &cat, 0x10000, &BTreeSet::from(["owned"])).unwrap();
    let host = HostBindings::new(BTreeMap::from([(
        "owned".into(),
        BTreeMap::from([(b"service".to_vec(), 0x8000), (b"f".to_vec(), 0x9000)]),
    )]))
    .unwrap();
    let r = plans.inspect_bindings(&host).unwrap();
    let root = r.modules.last().unwrap();
    assert_eq!(root.bindings[0].import.symbol, b"f");
    assert_eq!(root.bindings[0].disposition, Disposition::Missing);
    assert!(plans.link_bound(&host).is_err());
}
