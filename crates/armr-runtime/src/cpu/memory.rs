//! Data accesses from Dynarmic. Instruction fetch never uses these zero pages.
use crate::{
    elf::{Graph, SessionMapping},
    heap::{Cache, CachePair, CachePairStats, Heap, WritePolicy},
};
use std::sync::RwLock;
const TERMINAL: u64 = 0x7fff_ffff_f000;
fn fits(address: u64, length: usize, end: u64) -> bool {
    address
        .checked_add(length as u64)
        .is_some_and(|limit| limit <= end)
}

fn heap_read(
    heap: &Heap,
    a: u64,
    out: &mut [u8],
    cache: Option<&mut Cache>,
    generation: Option<&mut u64>,
) -> u32 {
    match cache {
        Some(c) => heap.cpu_load(a, out, c),
        None => heap.load(a, out, None, false, generation),
    }
}
fn direct_read(graph: &RwLock<Graph>, a: u64, out: &mut [u8]) -> u32 {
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
fn heap_write(heap: &Heap, a: u64, bytes: &[u8], cache: Option<&mut Cache>) -> u32 {
    let fast = cache.is_some();
    let result = heap.store(a, bytes, cache, WritePolicy::Checked, None, None);
    if result == 0
        && fast
        && heap.store(a, bytes, None, WritePolicy::CommittedOnly, None, None) != 0
    {
        return 3;
    }
    result
}
fn direct_write(graph: &RwLock<Graph>, a: u64, bytes: &[u8]) -> u32 {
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
pub(crate) fn fast_read(
    mapping: Option<&mut SessionMapping>,
    heap: &Heap,
    graph: &RwLock<Graph>,
    a: u64,
    out: &mut [u8],
    cache: Option<&mut Cache>,
) -> u32 {
    if heap.contains(a) {
        return heap_read(heap, a, out, cache, None);
    }
    if (65536..TERMINAL).contains(&a) {
        if let Some(m) = mapping {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                m.read(graph, a, &mut *out) as u32
            }))
            .unwrap_or(0);
            if r != 0 {
                return 3;
            }
        }
    }
    direct_read(graph, a, out)
}
pub(crate) fn fast_write(
    mapping: Option<&mut SessionMapping>,
    heap: &Heap,
    graph: &RwLock<Graph>,
    a: u64,
    bytes: &[u8],
    cache: Option<&mut Cache>,
) -> u32 {
    if heap.contains(a) {
        return heap_write(heap, a, bytes, cache);
    }
    if (65536..TERMINAL).contains(&a) {
        if let Some(m) = mapping {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                m.write(graph, a, bytes) as u32
            }))
            .unwrap_or(0);
            if r != 0 {
                return 3;
            }
        }
    }
    direct_write(graph, a, bytes)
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
        heap_read(heap, a, out, cache, generation)
    } else {
        direct_read(graph, a, out)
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
        heap_write(heap, a, bytes, cache)
    } else {
        direct_write(graph, a, bytes)
    }
}

// Pair cache is a single transfer just like the old ABI. The C++ module
// mapping check still precedes this legacy graph fallback.
pub(crate) fn read_pair(
    heap: &Heap,
    graph: &RwLock<Graph>,
    a: u64,
    out: &mut [u8],
    pair: &mut CachePair,
    ways: u32,
    stats: Option<&mut CachePairStats>,
) -> u32 {
    if heap.contains(a) {
        heap.cpu_load_pair(a, out, pair, ways, stats)
    } else {
        direct_read(graph, a, out)
    }
}
pub(crate) fn write_pair(
    heap: &Heap,
    graph: &RwLock<Graph>,
    a: u64,
    bytes: &[u8],
    pair: &mut CachePair,
    ways: u32,
    stats: Option<&mut CachePairStats>,
) -> u32 {
    if heap.contains(a) {
        heap.cpu_store_pair(a, bytes, pair, ways, stats)
    } else {
        direct_write(graph, a, bytes)
    }
}

#[test]
fn pair_route_keeps_nonheap_and_legacy_compatibility_status() {
    use crate::heap::Kind;
    let heap = Heap::new(0x10000, 8192, [0; 3]).unwrap();
    let graph = RwLock::new(Graph::default());
    let mut legacy_read = Cache::default();
    let mut legacy_write = Cache::default();
    let mut pair_read = CachePair::default();
    let mut pair_write = CachePair::default();
    let mut stats = CachePairStats::default();
    // Null page, exclusive terminal page, invalid/overflow, and unbacked
    // heap ranges all retain the old route's precise status and bytes.
    for a in [0, 65535, TERMINAL, TERMINAL + 4094, u64::MAX, 0x11000] {
        let mut x = [7; 4];
        let mut y = [7; 4];
        assert_eq!(
            read(&heap, &graph, a, &mut x, Some(&mut legacy_read), None),
            read_pair(
                &heap,
                &graph,
                a,
                &mut y,
                &mut pair_read,
                2,
                Some(&mut stats)
            )
        );
        assert_eq!(x, y);
        assert_eq!(
            write(&heap, &graph, a, &[9; 4], Some(&mut legacy_write)),
            write_pair(
                &heap,
                &graph,
                a,
                &[9; 4],
                &mut pair_write,
                2,
                Some(&mut stats)
            )
        );
    }
    let a = heap.write().alloc(16, 16, Kind::Normal, 0);
    let b = heap.write().alloc(16, 16, Kind::Normal, 0);
    assert!(a != 0 && b > a);
    // No writable cache grants a cross-live-allocation write (the same
    // historical check prevents bypass through committed-only fallback).
    let crossing = b - 1;
    assert_eq!(
        write(&heap, &graph, crossing, &[1, 2], Some(&mut legacy_write)),
        0
    );
    assert_eq!(
        write_pair(&heap, &graph, crossing, &[1, 2], &mut pair_write, 2, None),
        0
    );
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

#[test]
fn fused_heap_zero_and_permission_results_match_legacy_fallback() {
    use crate::heap::Kind;
    fn run(fused: bool) -> Vec<(u32, [u8; 4])> {
        let heap = Heap::new(0x10000, 8192, [0; 3]).unwrap();
        let graph = RwLock::new(Graph::default());
        let mut mapping = SessionMapping::default();
        let mut cache = Cache::default();
        let mut result = Vec::new();
        for a in [0, TERMINAL, 65535, TERMINAL + 4094, u64::MAX, 0x11fff] {
            let mut bytes = [7; 4];
            let code = if fused {
                fast_read(
                    Some(&mut mapping),
                    &heap,
                    &graph,
                    a,
                    &mut bytes,
                    Some(&mut cache),
                )
            } else {
                read(&heap, &graph, a, &mut bytes, Some(&mut cache), None)
            };
            result.push((code, bytes));
            let code = if fused {
                fast_write(
                    Some(&mut mapping),
                    &heap,
                    &graph,
                    a,
                    &[1; 4],
                    Some(&mut cache),
                )
            } else {
                write(&heap, &graph, a, &[1; 4], Some(&mut cache))
            };
            result.push((code, [0; 4]));
        }
        let a = heap.write().alloc(4096, 4096, Kind::Mapping(3), 0);
        let code = if fused {
            fast_write(
                Some(&mut mapping),
                &heap,
                &graph,
                a,
                &[1; 4],
                Some(&mut cache),
            )
        } else {
            write(&heap, &graph, a, &[1; 4], Some(&mut cache))
        };
        result.push((code, [0; 4]));
        for _ in 0..2 {
            let mut bytes = [0; 4];
            let code = if fused {
                fast_read(
                    Some(&mut mapping),
                    &heap,
                    &graph,
                    a,
                    &mut bytes,
                    Some(&mut cache),
                )
            } else {
                read(&heap, &graph, a, &mut bytes, Some(&mut cache), None)
            };
            assert_eq!(bytes, [1; 4]);
            result.push((code, bytes));
        }
        heap.write().protect(a, 4096, 0, false).unwrap();
        let mut bytes = [7; 4];
        let code = if fused {
            fast_read(
                Some(&mut mapping),
                &heap,
                &graph,
                a,
                &mut bytes,
                Some(&mut cache),
            )
        } else {
            read(&heap, &graph, a, &mut bytes, Some(&mut cache), None)
        };
        assert_eq!(code, 0);
        result.push((code, bytes));
        let code = if fused {
            fast_write(
                Some(&mut mapping),
                &heap,
                &graph,
                a,
                &[2; 4],
                Some(&mut cache),
            )
        } else {
            write(&heap, &graph, a, &[2; 4], Some(&mut cache))
        };
        assert_eq!(code, 0);
        result.push((code, [0; 4]));
        let code = if fused {
            fast_read(None, &heap, &graph, a + 4096, &mut bytes, Some(&mut cache))
        } else {
            read(&heap, &graph, a + 4096, &mut bytes, Some(&mut cache), None)
        };
        assert_eq!(code, 5);
        result.push((code, bytes));
        result
    }
    assert_eq!(run(false), run(true));
}
