//! Data accesses from Dynarmic. Instruction fetch never uses these zero pages.
use crate::{
    elf::Graph,
    heap::{Cache, Heap, WritePolicy},
};
use std::sync::RwLock;
const TERMINAL: u64 = 0x7fff_ffff_f000;
fn fits(address: u64, length: usize, end: u64) -> bool {
    address
        .checked_add(length as u64)
        .is_some_and(|limit| limit <= end)
}

pub fn read(
    heap: &Heap,
    graph: &RwLock<Graph>,
    a: u64,
    out: &mut [u8],
    cache: Option<&mut Cache>,
    generation: Option<&mut u64>,
) -> u32 {
    if heap.contains(a) {
        return match cache {
            Some(c) => heap.cpu_load(a, out, c),
            None => heap.load(a, out, None, false, generation),
        };
    }
    if fits(a, out.len(), 65536) || (a >= TERMINAL && fits(a, out.len(), TERMINAL + 4096)) {
        out.fill(0);
        return 4;
    }
    if graph
        .read()
        .unwrap()
        .at(a)
        .is_some_and(|image| image.read(a, out, false))
    {
        3
    } else {
        0
    }
}

pub fn write(
    heap: &Heap,
    graph: &RwLock<Graph>,
    a: u64,
    bytes: &[u8],
    cache: Option<&mut Cache>,
) -> u32 {
    if heap.contains(a) {
        let fast = cache.is_some();
        let result = heap.store(a, bytes, cache, WritePolicy::Checked, None, None);
        if result == 0
            && fast
            && heap.store(a, bytes, None, WritePolicy::CommittedOnly, None, None) != 0
        {
            return 3;
        }
        return result;
    }
    if fits(a, bytes.len(), 65536) {
        return 4;
    }
    if graph
        .read()
        .unwrap()
        .at(a)
        .is_some_and(|image| image.write(a, bytes))
    {
        3
    } else {
        0
    }
}

#[test]
fn data_windows_and_permissions() {
    use crate::heap::Kind;
    let heap = Heap::new(0x10000, 8192, [0; 3]).unwrap();
    let graph = RwLock::new(Graph::default());
    let mut cache = Cache::default();
    let mut bytes = [7; 4];
    for a in [0, TERMINAL] {
        assert_eq!(read(&heap, &graph, a, &mut bytes, None, None), 4);
        assert_eq!(bytes, [0; 4]);
    }
    for a in [65535, TERMINAL + 4094, u64::MAX, 0x11fff] {
        assert_eq!(
            read(&heap, &graph, a, &mut bytes, Some(&mut cache), None),
            0
        );
        assert_eq!(write(&heap, &graph, a, &bytes, Some(&mut cache)), 0);
    }
    let a = heap.write().alloc(4096, 4096, Kind::Mapping(3), 0);
    assert_eq!(write(&heap, &graph, a, &[1; 4], Some(&mut cache)), 1);
    assert_eq!(
        read(&heap, &graph, a, &mut bytes, Some(&mut cache), None),
        1
    );
    assert_eq!(
        read(&heap, &graph, a, &mut bytes, Some(&mut cache), None),
        2
    );
    assert_eq!(bytes, [1; 4]);
    heap.write().protect(a, 4096, 0, false).unwrap();
    assert_eq!(
        read(&heap, &graph, a, &mut bytes, Some(&mut cache), None),
        0
    );
    assert_eq!(write(&heap, &graph, a, &bytes, Some(&mut cache)), 0);
    assert_eq!(
        read(&heap, &graph, a + 4096, &mut bytes, Some(&mut cache), None),
        5
    );
    assert_eq!(bytes, [0; 4]);
}
