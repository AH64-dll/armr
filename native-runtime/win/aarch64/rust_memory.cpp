#include <algorithm>
#include <functional>
#include <thread>

#include "elf64_modules.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "import_registry.h"

namespace isomr {
namespace {
using U = std::uint64_t;
using S = std::size_t;
using V = std::string_view;
using Error = std::string*;
enum Change : uint32_t {
    AllocateBlock,
    ZeroBlock,
    Pin,
    Reserve,
    FreeBlock,
    Unpin,
    Resize,
    Unmap,
    Discard,
    Protect,
    Writable,
    Execute,
    FileView,
    Check,
    Inject,
    Flush,
    Build,
    SelectJitTable
};
enum Query : uint32_t {
    Committed,
    Count,
    Allocated,
    Generation,
    Visits,
    Executable,
    CanRead,
    CanWrite,
    Table,
    Bits,
    Watched
};
std::optional<U> change(const ArmrHeap* h, Change op, U a = 0, U b = 0, U c = 0,
                        U d = 0, Error e = nullptr) {
    char buf[256];
    U result = 0;
    if (armr_heap_change(h, op, a, b, c, d, &result, buf, sizeof buf))
        return result;
    if (e) *e = buf;
    return {};
}
std::string describe(const ArmrHeap* h, U a, S n, int failure) {
    std::string s(512, '\0');
    S len = armr_heap_text(h, a, n, failure, s.data(), s.size());
    if (len >= s.size()) {
        s.resize(len + 1);
        len = armr_heap_text(h, a, n, failure, s.data(), s.size());
    }
    s.resize(std::min(len, s.size() - 1));
    return s;
}
ArmrHeapView view(V v) {
    return {reinterpret_cast<const uint8_t*>(v.data()), v.size()};
}
U threadId() {
    return std::hash<std::thread::id>{}(std::this_thread::get_id());
}
}  // namespace
GuestHeap::GuestHeap(U base, S size, S block, S offset, S len)
    : state_(armr_heap_create(base, size, block, offset, len)),
      guest_base_(base),
      capacity_(size),
      watch_allocation_size_(block) {}
GuestHeap::~GuestHeap() { armr_heap_destroy(state_); }
U GuestHeap::Allocate(U n) { return AllocateAligned(n, 16); }
U GuestHeap::AllocateAligned(U n, U align) {
    return change(state_, AllocateBlock, n, align).value_or(0);
}
U GuestHeap::Callocate(U n, U size) {
    return change(state_, ZeroBlock, n, 16, size).value_or(0);
}
U GuestHeap::CallocateAligned(U n, U align) {
    return change(state_, ZeroBlock, n, align, 1).value_or(0);
}
U GuestHeap::AllocatePinned(U n) { return change(state_, Pin, n).value_or(0); }
U GuestHeap::ReserveMappingAligned(U n, U align, bool r, bool w, Error e,
                                   U hint) {
    return change(state_, Reserve, n, align, U(r) | U(w) << 1, hint, e)
        .value_or(0);
}
bool GuestHeap::MapPrivateFile(U a, U n, U offset, int fd) {
    return change(state_, FileView, a, n, offset, static_cast<U>(fd))
               .value_or(0) != 0;
}
bool GuestHeap::Release(U a, Error e) {
    return change(state_, FreeBlock, a, 0, 0, 0, e).has_value();
}
bool GuestHeap::ReleasePinned(U a, Error e) {
    return change(state_, Unpin, a, 0, 0, 0, e).has_value();
}
bool GuestHeap::Reallocate(U a, U n, U* out, Error e) {
    if (!out) return false;
    auto result = change(state_, Resize, a, n, 0, 0, e);
    *out = result.value_or(0);
    return result.has_value();
}
bool GuestHeap::ReleaseMappingRange(U a, U n, Error e) {
    return change(state_, Unmap, a, n, 0, 0, e).has_value();
}
bool GuestHeap::DiscardMappingRange(U a, U n, Error e) {
    return change(state_, Discard, a, n, 0, 0, e).has_value();
}
bool GuestHeap::SetProtection(U a, U n, bool r, bool w, Error e) {
    return change(state_, Protect, a, n, U(r) | U(w) << 1, 0, e).has_value();
}
bool GuestHeap::SetWritable(U a, U n, bool w, Error e) {
    return change(state_, Writable, a, n, 1 | U(w) << 1, 0, e).has_value();
}
void GuestHeap::SetExecutable(U a, U n, bool on) {
    change(state_, Execute, a, n, on);
}
bool GuestHeap::IsExecutable(U a) const {
    return armr_heap_query(state_, Executable, a, 0) != 0;
}
bool GuestHeap::IsWritableRange(U a, S n) const {
    return armr_heap_query(state_, CanWrite, a, n) != 0;
}
bool GuestHeap::IsReadableRange(U a, S n) const {
    return armr_heap_query(state_, CanRead, a, n) != 0;
}
bool GuestHeap::ContainsAddress(U a) const {
    return a >= guest_base_ && a - guest_base_ < capacity_;
}
S GuestHeap::committed_bytes() const {
    return armr_heap_query(state_, Committed, 0, 0);
}
S GuestHeap::allocated_bytes() const {
    return armr_heap_query(state_, Allocated, 0, 0);
}
S GuestHeap::allocation_count() const {
    return armr_heap_query(state_, Count, 0, 0);
}
U GuestHeap::MetadataGenerationForTesting() const {
    return armr_heap_query(state_, Generation, 0, 0);
}
S GuestHeap::LastNormalQueryNodeVisitsForTesting() const {
    return armr_heap_query(state_, Visits, 0, 0);
}
void GuestHeap::FailMetadataAllocationAfterForTesting(S n) {
    change(state_, Inject, n);
}
bool GuestHeap::CheckMetadataInvariants(Error e) {
    return change(state_, Check, 0, 0, 0, 0, e).has_value();
}
void GuestHeap::FlushQuarantineForTesting() { change(state_, Flush); }
U GuestHeap::GlobalMetadataGenerationAdvanceCount() {
    return armr_heap_generations();
}
U GuestHeap::MetadataGenerationAdvanceDelta(U before, U after) {
    return after > before ? after - before : 0;
}
void GuestHeap::SetDeviceAllocatorFidelityForTesting(bool on) {
    armr_heap_fidelity(on);
}
bool GuestHeap::BuildDirectPageTable(S bits) {
    return change(state_, Build, bits).value_or(0) != 0;
}
S GuestHeap::SelectJitPageTable() {
    return static_cast<S>(change(state_, SelectJitTable).value_or(0));
}
void** GuestHeap::direct_page_table_entries() const noexcept {
    return reinterpret_cast<void**>(armr_heap_query(state_, Table, 0, 0));
}
S GuestHeap::direct_page_table_address_space_bits() const noexcept {
    return armr_heap_query(state_, Bits, 0, 0);
}
void GuestHeap::SetAllocDebugTag(const char* tag) {
    armr_heap_label(state_, tag, 0);
}
void GuestHeap::DumpLiveAllocations(const char* tag) const {
    armr_heap_label(state_, tag, 1);
}
std::string GuestHeap::DescribeRange(U a, S n) const {
    return describe(state_, a, n, 0);
}
std::string GuestHeap::DescribeLastAllocationFailure() const {
    return describe(state_, 0, 0, 1);
}
std::optional<GuestHeap::AllocationFailureSnapshot>
GuestHeap::LastAllocationFailureSnapshot() const {
    U v[10]{};
    if (!armr_heap_failure(state_, v)) return {};
    return AllocationFailureSnapshot{static_cast<AllocationFailureReason>(v[0]),
                                     v[1],
                                     v[2],
                                     v[3],
                                     v[4],
                                     v[5],
                                     v[6],
                                     v[7],
                                     v[8],
                                     v[9]};
}
bool GuestHeap::Read(U a, void* p, S n, U* g) const {
    return armr_heap_read(state_, a, p, n, nullptr, 0, g) != 0;
}
bool GuestHeap::ReadCommittedUntracked(U a, void* p, S n) const {
    return armr_heap_read(state_, a, p, n, nullptr, 1, nullptr) != 0;
}
bool GuestHeap::ReadPhys(U a, void* p, S n) const {
    return ReadCommittedUntracked(a, p, n);
}
GuestHeap::AccessSpanResult GuestHeap::ReadWithAccessSpanCache(
    U a, void* p, S n, AccessSpanCache* cache) const {
    if (!cache) return AccessSpanResult::kFailed;
    return static_cast<AccessSpanResult>(
        armr_heap_read(state_, a, p, n, &cache->raw_, 0, nullptr));
}
GuestHeap::AccessSpanResult GuestHeap::WriteWithAccessSpanCache(
    U a, const void* p, S n, AccessSpanCache* cache) {
    if (!cache) return AccessSpanResult::kFailed;
    return static_cast<AccessSpanResult>(
        armr_heap_write(state_, a, p, n, &cache->raw_, 0, nullptr, nullptr));
}
bool GuestHeap::WriteCommittedUntracked(U a, const void* p, S n) {
    return armr_heap_write(state_, a, p, n, nullptr, 1, nullptr, nullptr) != 0;
}
bool GuestHeap::WriteUntrackedChecked(U a, const void* p, S n) {
    return armr_heap_write(state_, a, p, n, nullptr, 0, nullptr, nullptr) != 0;
}
bool GuestHeap::Write(U a, const void* p, S n) {
    if (!heap_watch_diagnostics_configured())
        return WriteUntrackedChecked(a, p, n);
    ArmrHeapEvent event{
        {},
        threadId(),
        ActiveAarch64ImportSequenceForCurrentThread().value_or(0),
        0,
        view(ActiveAarch64ImportNameForCurrentThread().value_or("host")),
        {},
        {},
        {},
        0};
    return armr_heap_write(state_, a, p, n, nullptr, 0, &event, nullptr) != 0;
}
bool GuestHeap::WriteFromGuest(U a, const void* p, S n, U pc, U lr, U tp, U sp,
                               V name, V jni, V note, U seq, U jseq, U* g) {
    ArmrHeapEvent event{{pc, lr, tp, sp}, threadId(), seq, jseq, view(name),
                        view(jni),        view(note), {},  1};
    return armr_heap_write(state_, a, p, n, nullptr, 0, &event, g) != 0;
}
void GuestHeap::AnnotateAllocationFromGuest(U a, U lr, U fp, U sp, V jni,
                                            V note, U seq, U jseq, V recent) {
    ArmrHeapEvent event{{0, lr, fp, sp}, threadId(), seq,          jseq, {},
                        view(jni),       view(note), view(recent), 1};
    armr_heap_annotate(state_, a, &event);
}
void GuestHeap::AnnotateAllocationFromGuest(
    std::uint64_t address, std::uint64_t guest_link_register,
    std::uint64_t guest_frame_pointer, std::uint64_t guest_stack_pointer,
    const Aarch64ImportRegistry* imports) {
    if (imports == nullptr) return;
    if (!armr_heap_query(state_, Watched, address, 0)) return;
    const std::string recent_imports =
        imports->RecentDispatchedNamesForCurrentThread(16);
    AnnotateAllocationFromGuest(
        address, guest_link_register, guest_frame_pointer, guest_stack_pointer,
        imports->LastJniDispatchedNameForCurrentThread().value_or("none"),
        imports->LastJniSemanticNoteForCurrentThread().value_or("none"),
        imports->CurrentDispatchSequenceForCurrentThread().value_or(0),
        imports->LastJniDispatchSequenceForCurrentThread().value_or(0),
        recent_imports);
}
namespace {
int moduleAccess(void* context, uint32_t op, U a, void* p, S n) noexcept {
    auto* m = static_cast<Elf64ModuleSet*>(context);
    if (!m) return 0;
    try {
        if (op == 0) return m->Read(a, p, n);
        if (op == 1) return m->Write(a, p, n);
        return m->IsWritableRange(a, n);
    } catch (...) {
        return 0;
    }
}
bool operation(const ArmrSpace& s, uint32_t op, U a, U b, U n, U* out,
               Error e) {
    if (!out) return false;
    char buf[256];
    if (armr_space_call(&s, op, a, b, n, out, buf, sizeof buf)) return true;
    if (e) *e = buf;
    return false;
}
bool compare(const ArmrSpace& s, uint32_t op, U a, U b, U n, int* out,
             Error e) {
    U v = 0;
    if (!out || !operation(s, op, a, b, n, &v, e)) return false;
    *out = static_cast<int>(v) - 1;
    return true;
}
}  // namespace
GuestAddressSpace::GuestAddressSpace(GuestHeap* h, S n, S limit)
    : heap_(h),
      space_{h ? h->get() : nullptr, nullptr, moduleAccess, n, limit} {}
GuestAddressSpace::~GuestAddressSpace() = default;
bool GuestAddressSpace::AttachModules(Elf64ModuleSet* m, Error e) {
    if (!m || space_.context) {
        if (e) *e = "guest module set is null or already attached";
        return false;
    }
    space_.context = m;
    return true;
}
bool GuestAddressSpace::Read(U a, void* p, S n) const {
    return armr_space_access(&space_, 0, a, p, n) != 0;
}
bool GuestAddressSpace::Write(U a, const void* p, S n) {
    if (heap_ && heap_->heap_watch_diagnostics_configured() &&
        heap_->ContainsAddress(a) && heap_->Write(a, p, n))
        return true;
    return armr_space_access(&space_, 1, a, const_cast<void*>(p), n) != 0;
}
bool GuestAddressSpace::IsWritableRange(U a, S n) const {
    return armr_space_access(&space_, 2, a, nullptr, n) != 0;
}
bool GuestAddressSpace::IsElfCodeAddress(U a) const noexcept {
    try {
        if (!a || (a & 3) || (heap_ && heap_->ContainsAddress(a))) return false;
        auto* modules = static_cast<const Elf64ModuleSet*>(space_.context);
        std::uint32_t instruction = 0;
        return modules && modules->ReadCode(a, &instruction, sizeof(instruction));
    } catch (...) {
        return false;
    }
}
std::string GuestAddressSpace::DescribeRange(U a, S n) const {
    return heap_ && heap_->ContainsAddress(a) ? heap_->DescribeRange(a, n)
                                              : "not-guest-heap";
}
bool GuestAddressSpace::Copy(U a, U b, U n, Error e) {
    U v;
    return operation(space_, 0, a, b, n, &v, e);
}
bool GuestAddressSpace::Fill(U a, uint8_t b, U n, Error e) {
    U v;
    return operation(space_, 1, a, b, n, &v, e);
}
bool GuestAddressSpace::Compare(U a, U b, U n, int* out, Error e) const {
    return compare(space_, 2, a, b, n, out, e);
}
bool GuestAddressSpace::FindByte(U a, uint8_t b, U n, U* out, Error e) const {
    return operation(space_, 3, a, b, n, out, e);
}
bool GuestAddressSpace::StringLength(U a, U* out, Error e) const {
    return operation(space_, 4, a, 0, 0, out, e);
}
bool GuestAddressSpace::BoundedStringLength(U a, U n, U* out, Error e) const {
    return operation(space_, 5, a, 0, n, out, e);
}
bool GuestAddressSpace::StringCompare(U a, U b, int* out, Error e) const {
    return compare(space_, 6, a, b, 0, out, e);
}
bool GuestAddressSpace::BoundedStringCompare(U a, U b, U n, int* out,
                                             Error e) const {
    return compare(space_, 7, a, b, n, out, e);
}
}  // namespace isomr
