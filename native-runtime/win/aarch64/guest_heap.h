#pragma once

#include "armr_runtime.h"
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <shared_mutex>
#include <string>
#include <string_view>
#include <vector>

namespace isomr {

class Aarch64ImportRegistry;

class GuestHeap {
public:
    enum class AllocationFailureReason : std::uint8_t {
        kInvalidRequest,
        kNoFittingExtent,
        kMetadataIndexInconsistency,
        kMetadataAllocationFailure,
        kHostCommitFailure,
        kWatchAllocationFailure,
        kExtractionFailure,
    };

    struct AllocationFailureSnapshot {
        AllocationFailureReason reason =
            AllocationFailureReason::kInvalidRequest;
        std::uint64_t requested_size = 0;
        std::size_t normalized_size = 0;
        std::uint64_t alignment = 0;
        std::size_t allocated_bytes = 0;
        std::size_t capacity = 0;
        std::size_t committed_bytes = 0;
        std::size_t allocation_count = 0;
        std::size_t free_extent_count = 0;
        std::size_t largest_free_extent = 0;
    };

    enum class AccessSpanResult : std::uint8_t {
        kFailed,
        kValidated,
        kCacheHit,
    };

    class AccessSpanCache {
    public:
        AccessSpanCache() = default;

    private:
        friend class GuestHeap;
        ArmrHeapCache raw_{};
    };

    explicit GuestHeap(std::uint64_t guest_base, std::size_t capacity,
                       std::size_t watch_allocation_size = 0,
                       std::size_t watch_range_offset = 0,
                       std::size_t watch_range_size = 0);
    ~GuestHeap();

    std::uint64_t Allocate(std::uint64_t size);
    std::uint64_t AllocateAligned(std::uint64_t size,
                                  std::uint64_t alignment);
    std::uint64_t Callocate(std::uint64_t count, std::uint64_t size);
    std::uint64_t CallocateAligned(std::uint64_t size,
                                   std::uint64_t alignment);
    // `preferred` is a non-MAP_FIXED placement hint: when nonzero and
    // page-aligned, the reservation is carved at that exact guest address if
    // the extent is free (Boehm GC scratch-arena contiguous growth), otherwise
    // it falls back to ordinary first-fit placement.
    // A private view is allowed only over existing, unpinned mapping pages.
    bool MapPrivateFile(std::uint64_t address, std::uint64_t bytes,
                        std::uint64_t offset, int descriptor);
    std::uint64_t ReserveMappingAligned(std::uint64_t size,
                                        std::uint64_t alignment,
                                        bool readable, bool writable,
                                        std::string* error,
                                        std::uint64_t preferred = 0);
    // Runtime-internal allocation that survives a guest mprotect/munmap/
    // decommit over its range: the block stays committed and readable+writable
    // so host-side objects (function tables, tokens, loader metadata) remain
    // reachable even when the guest tears down the enclosing mapping.
    std::uint64_t AllocatePinned(std::uint64_t size);
    bool ReleasePinned(std::uint64_t address, std::string* error);
    // Label the watch kind of subsequent allocations until cleared with
    // nullptr (diagnostics only; no effect when watch instrumentation is off).
    void SetAllocDebugTag(const char* tag);
    bool Reallocate(std::uint64_t address, std::uint64_t size,
                    std::uint64_t* result, std::string* error);
    bool Release(std::uint64_t address, std::string* error);
    bool ReleaseMappingRange(std::uint64_t address, std::uint64_t size,
                             std::string* error);
    bool DiscardMappingRange(std::uint64_t address, std::uint64_t size,
                             std::string* error);

    bool Read(std::uint64_t address, void* destination,
              std::size_t size,
              std::uint64_t* watched_generation = nullptr) const;
    AccessSpanResult ReadWithAccessSpanCache(
        std::uint64_t address, void* destination, std::size_t size,
        AccessSpanCache* cache) const;
    bool Write(std::uint64_t address, const void* source, std::size_t size);
    bool WriteUntrackedChecked(std::uint64_t address, const void* source,
                               std::size_t size);
    // Host-side fallback for guest mmap-backed pages: writes directly into
    // committed arena pages that no tracked malloc block covers (bionic
    // mmap allocations). Refuses uncommitted or out-of-arena addresses.
    bool WriteCommittedUntracked(std::uint64_t address, const void* source,
                                 std::size_t size);
    // Read-side counterpart: committed arena pages without malloc-block
    // metadata (bionic mmap allocations) are readable host-side.
    bool ReadCommittedUntracked(std::uint64_t address, void* destination,
                                std::size_t size) const;
    // Diagnostic read of committed pages respecting guest read protection.
    bool ReadPhys(std::uint64_t address, void* destination,
                  std::size_t size) const;
    AccessSpanResult WriteWithAccessSpanCache(
        std::uint64_t address, const void* source, std::size_t size,
        AccessSpanCache* cache);
    bool WriteFromGuest(std::uint64_t address, const void* source,
                        std::size_t size, std::uint64_t guest_program_counter,
                        std::uint64_t guest_link_register,
                        std::uint64_t guest_thread_pointer,
                        std::uint64_t guest_stack_pointer,
                        std::string_view last_import,
                        std::string_view last_jni_import,
                        std::string_view last_jni_note,
                        std::uint64_t current_dispatch_sequence,
                        std::uint64_t last_jni_dispatch_sequence,
                        std::uint64_t* watched_generation = nullptr);
    void AnnotateAllocationFromGuest(
        std::uint64_t address, std::uint64_t guest_link_register,
        std::uint64_t guest_frame_pointer,
        std::uint64_t guest_stack_pointer,
        const Aarch64ImportRegistry* imports);
    void AnnotateAllocationFromGuest(
        std::uint64_t address, std::uint64_t guest_link_register,
        std::uint64_t guest_frame_pointer,
        std::uint64_t guest_stack_pointer,
        std::string_view last_jni_import,
        std::string_view last_jni_note,
        std::uint64_t current_dispatch_sequence,
        std::uint64_t last_jni_dispatch_sequence,
        std::string_view recent_imports);
    bool SetWritable(std::uint64_t address, std::uint64_t size,
                     bool writable, std::string* error);
    bool SetProtection(std::uint64_t address, std::uint64_t size,
                       bool readable, bool writable, std::string* error);
    bool IsWritableRange(std::uint64_t address, std::size_t size) const;
    bool IsReadableRange(std::uint64_t address, std::size_t size) const;
    // Tracks guest PROT_EXEC pages so the JIT's instruction fetch may read
    // code from mmap'd/decrypted memory (packers like pglarmor decrypt in
    // place and jump into it). Separate from the R/W protection map so the
    // merge/split logic is untouched.
    void SetExecutable(std::uint64_t address, std::uint64_t size,
                       bool executable);
    bool IsExecutable(std::uint64_t address) const;
    bool ContainsAddress(std::uint64_t address) const;
    std::string DescribeRange(std::uint64_t address,
                              std::size_t size) const;
    // Diagnostic: print every live (allocated) block with its watch kind to
    // stderr. Used by smoke fixtures when a leak check finds leftovers.
    void DumpLiveAllocations(const char* tag) const;

    std::uint64_t guest_base() const { return guest_base_; }
    std::size_t capacity() const { return capacity_; }
    std::size_t committed_bytes() const;
    std::size_t allocation_count() const;
    std::size_t allocated_bytes() const;
    std::optional<AllocationFailureSnapshot>
    LastAllocationFailureSnapshot() const;
    std::string DescribeLastAllocationFailure() const;
    // Structural diagnostic used by the zero-payload fixture. Drains the
    // free-quarantine first so the check verifies the settled free partition:
    // every free offset block must have exactly one (size, offset) index entry.
    bool CheckMetadataInvariants(std::string* error = nullptr);
    // Narrow zero-payload diagnostics for the augmented normal-allocation path.
    std::size_t LastNormalQueryNodeVisitsForTesting() const;
    std::uint64_t MetadataGenerationForTesting() const;
    // Fail the next metadata allocation after `successful_allocations` staged
    // allocations. Disabled until explicitly armed by a fixture.
    void FailMetadataAllocationAfterForTesting(
        std::size_t successful_allocations);
    // Return every extent held in the free-quarantine to the free index. The
    // quarantine deliberately withholds recently released memory from reuse so
    // guest use-after-free behaves like device allocators; fixtures that need
    // deterministic release-then-reuse or a fully indexed free partition call
    // this to drain it explicitly.
    void FlushQuarantineForTesting();
    // Process-wide metadata mutations across every GuestHeap. This is an
    // observation counter only; it never exposes heap storage or pointers.
    static std::uint64_t GlobalMetadataGenerationAdvanceCount();
    static std::uint64_t MetadataGenerationAdvanceDelta(
        std::uint64_t before, std::uint64_t after);
    // Device-allocator fidelity: every block carries a kOverflowRedzone slack
    // tail and released extents sit in a free-quarantine before recycling,
    // mimicking device allocators (jemalloc) so guest overruns/use-after-free
    // behave like hardware. This is a policy layer over the core allocator
    // algorithm (first-fit/coalesce/index/access/OOM), which is identical
    // either way. Enabled by default for guests. Diagnostic fixtures that
    // verify deterministic tight-packing internals disable it here so the
    // core algorithm is checked without the fidelity padding.
    static void SetDeviceAllocatorFidelityForTesting(bool enabled);
    bool heap_watch_diagnostics_configured() const {
        return watch_allocation_size_ != 0;
    }

    // Direct JIT page-table support. When built, direct_page_table_entries()
    // returns a dense array indexed by guest page number whose slots hold the
    // host page base for committed arena pages, and null for everything else.
    // Dynarmic emits inline guest loads/stores for non-null slots and calls
    // the checked memory callbacks for null slots, so allocation, metadata,
    // protection, and host-side checked access behavior are unchanged.
    // Refused while heap watch diagnostics are configured. In this mode
    // guest decommit zeroes the arena range instead of VirtualFree decommit,
    // so direct entries never reference decommitted host pages; guest content
    // semantics are identical and arena memory stays bounded by capacity.
    bool BuildDirectPageTable(std::size_t address_space_bits);
    std::size_t SelectJitPageTable();
    void** direct_page_table_entries() const noexcept;
    std::size_t direct_page_table_address_space_bits() const noexcept;

    GuestHeap(const GuestHeap&) = delete;
    GuestHeap& operator=(const GuestHeap&) = delete;
    ArmrHeap* get() const { return state_; }
private:
    ArmrHeap* state_;
    std::uint64_t guest_base_;
    std::size_t capacity_, watch_allocation_size_;
};
}  // namespace isomr
