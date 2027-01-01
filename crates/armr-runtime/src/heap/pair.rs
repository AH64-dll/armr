//! Opt-in two-way guest permission cache. The old one-way Cache and its ABI
//! are unchanged. Only validated current-generation address intervals are
//! cached, never data, host pointers, or backing status.
use super::*;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct CachePair {
    entries: [Cache; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct CachePairStats {
    pub primary_hits: u64,
    pub secondary_hits: u64,
    pub capacity_fills: u64,
    pub empty_fills: u64,
    pub stale_fills: u64,
    pub noninstalls: u64,
    pub refused: u64,
}

const _: () = {
    assert!(std::mem::size_of::<Cache>() == 40);
    assert!(std::mem::size_of::<CachePair>() == 80);
    assert!(std::mem::align_of::<CachePair>() == 8);
    assert!(std::mem::size_of::<CachePairStats>() == 56);
};

fn increment(stats: Option<&mut CachePairStats>, member: fn(&mut CachePairStats) -> &mut u64) {
    if let Some(s) = stats {
        let count = member(s);
        *count = count.saturating_add(1);
    }
}

impl State {
    #[inline]
    fn pair_current(&self, c: &Cache, write: bool) -> bool {
        c.owner == self.id
            && c.generation == self.generation
            && c.generation != u64::MAX
            && c.write == write as u64
            && c.start < c.end
    }

    #[inline]
    fn pair_covers(c: &Cache, r: &Span) -> bool {
        c.start <= r.start && r.end <= c.end
    }

    /// None means invalid caller cache ownership/configuration, not a failed
    /// guest permission lookup. The CPU compatibility fallback must not hide it.
    fn validate_pair(
        &self,
        r: &Span,
        write: bool,
        pair: &mut CachePair,
        ways: u32,
        stats: Option<&mut CachePairStats>,
    ) -> Option<u32> {
        if !matches!(ways, 1 | 2)
            || pair
                .entries
                .iter()
                .any(|c| c.owner != 0 && c.owner != self.id)
        {
            increment(stats, |s| &mut s.refused);
            return None;
        }
        // Stick the session to its heap even if its first validatable
        // transfer does not install a permission range.
        if pair.entries[0].owner == 0 {
            pair.entries[0].owner = self.id;
        }
        if r.is_empty() {
            increment(stats, |s| &mut s.noninstalls);
            return Some(1);
        }
        let primary_current = self.pair_current(&pair.entries[0], write);
        if primary_current && Self::pair_covers(&pair.entries[0], r) {
            increment(stats, |s| &mut s.primary_hits);
            return Some(2);
        }
        let secondary_current = ways == 2 && self.pair_current(&pair.entries[1], write);
        if secondary_current && Self::pair_covers(&pair.entries[1], r) {
            pair.entries.swap(0, 1);
            increment(stats, |s| &mut s.secondary_hits);
            return Some(2);
        }

        // Authoritative slow path is exactly the existing permission validator.
        // Use a fresh slot to distinguish actual installs from a legal
        // cross-block read, empty/range edge, or saturated generation.
        let mut fresh = Cache::default();
        let status = self.validate(r, write, Some(&mut fresh));
        if status == 0 {
            increment(stats, |s| &mut s.refused);
        } else if status == 1 && self.pair_current(&fresh, write) && Self::pair_covers(&fresh, r) {
            if primary_current && (ways == 1 || secondary_current) {
                increment(stats, |s| &mut s.capacity_fills);
            } else if (!primary_current && pair.entries[0].start < pair.entries[0].end)
                || (ways == 2 && !secondary_current && pair.entries[1].start < pair.entries[1].end)
            {
                increment(stats, |s| &mut s.stale_fills);
            } else {
                increment(stats, |s| &mut s.empty_fills);
            }
            // Only validated install alters recency; never promote a failed or
            // non-installable range. Keep a prior live primary as second way.
            let second = if ways == 2 && primary_current {
                pair.entries[0]
            } else if secondary_current {
                pair.entries[1]
            } else {
                Cache::default()
            };
            pair.entries = [fresh, second];
        } else {
            increment(stats, |s| &mut s.noninstalls);
        }
        Some(status)
    }
}

impl Heap {
    pub(crate) fn cpu_load_pair(
        &self,
        a: u64,
        out: &mut [u8],
        pair: &mut CachePair,
        ways: u32,
        stats: Option<&mut CachePairStats>,
    ) -> u32 {
        let s = self.read();
        let Some(r) = s.span(a, out.len()) else {
            return 0;
        };
        let Some(status) = s.validate_pair(&r, false, pair, ways, stats) else {
            return 0;
        };
        s.cpu_read_validated(r, out, status)
    }

    pub(crate) fn cpu_store_pair(
        &self,
        a: u64,
        bytes: &[u8],
        pair: &mut CachePair,
        ways: u32,
        stats: Option<&mut CachePairStats>,
    ) -> u32 {
        let mut s = self.write();
        let Some(r) = s.span(a, bytes.len()) else {
            return 0;
        };
        let Some(status) = s.validate_pair(&r, true, pair, ways, stats) else {
            return 0;
        };
        // Same checked-write then committed-only mapping/free fallback as the
        // legacy CPU route; keep both decisions and transfer under one lock.
        // Fast CPU calls have no watch Origin, like the original path.
        if status != 0 && s.arena.write(r.start, bytes) {
            return status;
        }
        if s.allowed(&r, WRITE) && s.only_mapping_or_free(&r) && s.arena.write(r.start, bytes) {
            return 3;
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages() -> (Heap, [u64; 3]) {
        let h = Heap::new(0x10000, 5 * PAGE, [0; 3]).unwrap();
        let mut s = h.write();
        let p = [
            s.alloc(PAGE as u64, PAGE as u64, Kind::Mapping(RW), 0),
            s.alloc(PAGE as u64, PAGE as u64, Kind::Mapping(RW), 0),
            s.alloc(PAGE as u64, PAGE as u64, Kind::Mapping(RW), 0),
        ];
        assert!(p.iter().all(|&a| a != 0));
        assert_eq!(p[1], p[0] + PAGE as u64);
        assert_eq!(p[2], p[1] + PAGE as u64);
        drop(s);
        (h, p)
    }

    #[test]
    fn two_way_real_transfer_matches_legacy_and_mru() {
        let (h, [a, b, c]) = pages();
        let mut writes = CachePair::default();
        let mut stats = CachePairStats::default();
        for (addr, val, status) in [
            (a, 11, 1),
            (b, 22, 1),
            (a + 1, 33, 2),
            (a + 2, 44, 2),
            (c, 55, 1),
            (b, 66, 1),
        ] {
            assert_eq!(
                h.cpu_store_pair(addr, &[val], &mut writes, 2, Some(&mut stats)),
                status
            );
        }
        assert_eq!(
            (
                stats.empty_fills,
                stats.capacity_fills,
                stats.primary_hits,
                stats.secondary_hits
            ),
            (2, 2, 1, 1)
        );
        let mut old = Cache::default();
        let mut pair = CachePair::default();
        let mut pstats = CachePairStats::default();
        for (addr, expected) in [(a, 11), (b, 66), (a + 1, 33), (a + 2, 44), (c, 55), (b, 66)] {
            let mut x = [0u8];
            let mut y = [0u8];
            assert_ne!(h.cpu_load(addr, &mut x, &mut old), 0);
            assert_ne!(
                h.cpu_load_pair(addr, &mut y, &mut pair, 2, Some(&mut pstats)),
                0
            );
            assert_eq!(x, y);
            assert_eq!(y, [expected]);
        }
        assert_eq!(
            (
                pstats.empty_fills,
                pstats.capacity_fills,
                pstats.primary_hits,
                pstats.secondary_hits
            ),
            (2, 2, 1, 1)
        );
        let mut one = CachePair::default();
        let mut ostats = CachePairStats::default();
        for addr in [a, b, a, b] {
            assert_eq!(
                h.cpu_load_pair(addr, &mut [0u8], &mut one, 1, Some(&mut ostats)),
                1
            );
        }
        assert_eq!(
            (
                ostats.empty_fills,
                ostats.capacity_fills,
                ostats.secondary_hits
            ),
            (1, 3, 0)
        );
    }

    #[test]
    fn exact_permissions_and_generation_invalidate_both_ways() {
        let (h, [a, b, c]) = pages();
        let mut pair = CachePair::default();
        let mut stats = CachePairStats::default();
        assert_eq!(h.cpu_store_pair(a, &[1], &mut pair, 2, Some(&mut stats)), 1);
        assert_eq!(h.cpu_store_pair(b, &[2], &mut pair, 2, Some(&mut stats)), 1);
        h.write().protect(a, PAGE, READ, false).unwrap();
        assert_eq!(h.cpu_store_pair(a, &[7], &mut pair, 2, Some(&mut stats)), 0);
        assert_eq!(stats.refused, 1);
        assert_eq!(h.cpu_store_pair(b, &[3], &mut pair, 2, Some(&mut stats)), 1);
        assert_eq!(stats.stale_fills, 1);
        assert_eq!(h.cpu_store_pair(c, &[4], &mut pair, 2, Some(&mut stats)), 1);
        // Neither slot can authorize the now read-only range, including a
        // cross-allocation write from the writable page.
        assert_eq!(h.cpu_store_pair(a, &[8], &mut pair, 2, None), 0);
        assert_eq!(
            h.cpu_store_pair(a + PAGE as u64 - 1, &[8, 9], &mut pair, 2, None),
            0
        );
        let mut byte = [0u8];
        assert_eq!(h.load(a, &mut byte, None, false, None), 1);
        assert_eq!(byte, [1]);
        h.write().protect(b, PAGE, 0, false).unwrap();
        assert_eq!(
            h.cpu_load_pair(b, &mut byte, &mut CachePair::default(), 2, None),
            0
        );
        assert_eq!(h.cpu_store_pair(b, &[8], &mut pair, 2, None), 0);
        // Unmap/reallocation is a new lifetime even at the same address.
        h.write().unmap(c, PAGE, false).unwrap();
        let new = h
            .write()
            .alloc(PAGE as u64, PAGE as u64, Kind::Mapping(RW), 0);
        assert_eq!(new, c);
        assert_eq!(h.cpu_store_pair(new, &[9], &mut pair, 2, None), 1);
    }

    #[test]
    fn noninstall_and_refusal_do_not_evict_current_ways() {
        let (h, [a, b, c]) = pages();
        let mut pair = CachePair::default();
        let mut stats = CachePairStats::default();
        assert_eq!(
            h.cpu_load_pair(a, &mut [0u8], &mut pair, 2, Some(&mut stats)),
            1
        );
        assert_eq!(
            h.cpu_load_pair(b, &mut [0u8], &mut pair, 2, Some(&mut stats)),
            1
        );
        // The two mappings are readable; spanning their boundary is allowed
        // by legacy validation but no single-block cache entry is issued.
        assert_eq!(
            h.cpu_load_pair(
                a + PAGE as u64 - 1,
                &mut [0u8; 2],
                &mut pair,
                2,
                Some(&mut stats)
            ),
            1
        );
        assert_eq!(stats.noninstalls, 1);
        assert_eq!(
            h.cpu_load_pair(a, &mut [0u8], &mut pair, 2, Some(&mut stats)),
            2
        );
        assert_eq!(stats.secondary_hits, 1);
        // A rejected write crossing a live block can't replace a valid range
        // with a synthesized cross-block interval.
        let mut wp = CachePair::default();
        let mut ws = CachePairStats::default();
        assert_eq!(h.cpu_store_pair(a, &[1], &mut wp, 2, Some(&mut ws)), 1);
        assert_eq!(h.cpu_store_pair(c, &[2], &mut wp, 2, Some(&mut ws)), 1);
        // For mappings the historical committed fallback may succeed (3),
        // but it must not install a validated interval.
        assert_eq!(
            h.cpu_store_pair(a + PAGE as u64 - 1, &[1, 2], &mut wp, 2, Some(&mut ws)),
            3
        );
        assert_eq!(ws.refused, 1);
        assert_eq!(h.cpu_store_pair(a, &[3], &mut wp, 2, Some(&mut ws)), 2);
        assert_eq!(ws.secondary_hits, 1);
    }

    #[test]
    fn owner_direction_and_saturation_cannot_authorize_wrong_hit() {
        let (h, [a, b, _]) = pages();
        let (other, [other_a, _, _]) = pages();
        let mut p = CachePair::default();
        let mut stats = CachePairStats::default();
        assert_eq!(
            h.cpu_load_pair(a, &mut [0u8], &mut p, 2, Some(&mut stats)),
            1
        );
        assert_eq!(
            h.cpu_load_pair(b, &mut [0u8], &mut p, 2, Some(&mut stats)),
            1
        );
        let mut out = [77u8];
        assert_eq!(
            other.cpu_load_pair(other_a, &mut out, &mut p, 2, Some(&mut stats)),
            0
        );
        assert_eq!(out, [77]); // no compatibility fallback hides owner error
        assert_eq!(other.cpu_store_pair(other_a, &[8], &mut p, 2, None), 0);
        assert_eq!(h.cpu_store_pair(a, &[8], &mut p, 2, Some(&mut stats)), 1);
        assert_eq!(stats.secondary_hits, 0); // read entry cannot authorize store
        h.write().generation = u64::MAX;
        assert_eq!(h.cpu_store_pair(a, &[9], &mut p, 2, Some(&mut stats)), 1);
        assert_eq!(h.cpu_store_pair(a, &[10], &mut p, 2, Some(&mut stats)), 1);
        assert_eq!(stats.noninstalls, 2);
        assert_eq!(stats.primary_hits, 0);
        assert_eq!(h.cpu_load_pair(a, &mut out, &mut p, 0, None), 0);
    }
}
