#include <cstring>
#include <limits>
#include <mutex>

#include "elf64_modules.h"
#include "host_platform.h"
namespace isomr {
namespace {
using U = std::uint64_t;
using S = std::size_t;
using V = std::string_view;
using Error = std::string*;
using Loaded = std::vector<Elf64LoadedModule>;
using Pair = std::array<std::uint32_t, 2>;
ArmrElfView bytes(V name) {
    return {reinterpret_cast<const uint8_t*>(name.data()), name.size()};
}
std::string string(ArmrElfView v) {
    return {reinterpret_cast<const char*>(v.p), v.n};
}
struct Callbacks {
    const Elf64ImportResolver& resolve;
    const Elf64DependencyPreparer* prepare;
    std::string error;
    static U Resolve(void* p, const uint8_t* name, S n) noexcept {
        auto& c = *static_cast<Callbacks*>(p);
        try {
            return c.resolve
                       ? c.resolve(V(reinterpret_cast<const char*>(name), n))
                             .value_or(0)
                       : 0;
        } catch (...) {
            return 0;
        }
    }
    static int Prepare(void* p, const ArmrElfView* list, S n) noexcept {
        auto& c = *static_cast<Callbacks*>(p);
        if (!c.prepare || !*c.prepare) return 1;
        try {
            std::vector<std::string> names;
            for (S i = 0; i < n; ++i) names.push_back(string(list[i]));
            return (*c.prepare)(names, &c.error);
        } catch (...) {
            return 0;
        }
    }
};
enum Query : uint32_t {
    Symbol,
    RootSymbol,
    Count,
    Used,
    Root,
    Named,
    Allowed,
    Code,
    Settled
};
std::optional<U> query(const ArmrGraph* g, Query op, V name = {}, U a = 0,
                       const ArmrImage* m = nullptr) {
    U out = 0;
    if (!armr_elf_query(g, m, op, bytes(name), a, &out)) return {};
    return out;
}
bool fail(Error error, const char* message) {
    if (error) *error = message;
    return false;
}
}  // namespace
Elf64Image::Elf64Image(const ArmrImage* image)
    : image_(image, armr_image_destroy) {
    ArmrImageInfo info{};
    armr_image_info(image, &info);
    name_ = string(info.name);
    guest_base_ = info.base;
    low_vaddr_ = info.base - info.bias;
    entry_point_ = info.entry;
    size_ = info.size;
    const auto* s = info.stats;
    relocations_ = {s[0], s[1], s[2], s[3], s[4]};
    program_headers_.resize(info.header_bytes / sizeof(Elf64ProgramHeader));
    std::memcpy(program_headers_.data(), info.headers, info.header_bytes);
    if (info.init_count)
        initializers_.assign(info.init, info.init + info.init_count);
    for (S i = 0; i < info.segments; ++i) {
        U seg[3]{};
        armr_image_segment(image, i, seg);
        segments_.push_back({seg[0], seg[1], static_cast<uint32_t>(seg[2])});
    }
    for (S i = 0; i < info.needed; ++i) {
        ArmrElfView view{};
        armr_image_needed(image, i, &view);
        needed_.push_back(string(view));
    }
}
Elf64LoadResult LoadElf64File(const std::wstring& path, U base,
                              const Elf64ImportResolver& resolver,
                              const Elf64DependencyPreparer& prepare) {
    Callbacks c{resolver, &prepare, {}};
    const ArmrImage* image = nullptr;
    char error[512]{};
    if (!armr_image_load(bytes(host::PathToUtf8(path)), base, &c,
                         Callbacks::Resolve, Callbacks::Prepare, &image, error,
                         sizeof error))
        return {std::nullopt, c.error.empty() ? error : c.error};
    return {Elf64Image(image), {}};
}
std::optional<U> Elf64Image::GuestAddress(U va) const {
    return query(nullptr, RootSymbol, {}, va, image_.get());
}
std::optional<U> Elf64Image::FindExport(V name) const {
    return query(nullptr, Symbol, name, 0, image_.get());
}
bool Elf64Image::PatchCode(U a, const Pair& expected, const Pair& replacement,
                           Error error) {
    char buf[256]{};
    return armr_image_substitute(image_.get(), a, expected.data(),
                                 replacement.data(), buf, sizeof buf) != 0 ||
           fail(error, buf);
}
Elf64ModuleSet::Elf64ModuleSet(Elf64ImportResolver resolve,
                               std::unordered_set<std::string> allowed)
    : host_resolver_(std::move(resolve)) {
    if (!graph_) throw std::bad_alloc();
    for (const auto& name : allowed) armr_graph_allow(get(), bytes(name));
}
Elf64Image* Elf64ModuleSet::View(std::optional<U> base) const {
    if (base)
        for (const auto& image : views_)
            if (image->guest_base() == *base) return image.get();
    return nullptr;
}
void Elf64ModuleSet::AppendViews() {
    while (const auto* image = armr_graph_image(get(), views_.size())) {
        views_.push_back(std::unique_ptr<Elf64Image>(new Elf64Image(image)));
    }
}
Elf64ModuleLoadResult Elf64ModuleSet::LoadRoot(const std::wstring& path,
                                               U base) {
    std::unique_lock lock(mutex_);
    views_.clear();
    U root = 0;
    char error[512]{};
    Callbacks c{host_resolver_, nullptr, {}};
    if (!armr_graph_load(get(), bytes(host::PathToUtf8(path)), base, 0, &c,
                         Callbacks::Resolve, &root, error, sizeof error))
        return {nullptr, error, 0};
    AppendViews();
    return {View(root), {}, views_.size()};
}
Elf64DynamicLoadResult Elf64ModuleSet::LoadSibling(V name) {
    std::unique_lock lock(mutex_);
    U module = 0;
    char error[512]{};
    Callbacks c{host_resolver_, nullptr, {}};
    if (!armr_graph_load(get(), bytes(name), 0, 1, &c, Callbacks::Resolve,
                         &module, error, sizeof error))
        return {nullptr, {}, error};
    const S old = views_.size();
    AppendViews();
    Loaded added;
    for (S i = old; i < views_.size(); ++i)
        added.push_back({views_[i].get(), views_[i]->name_});
    return {View(module), std::move(added), {}};
}
bool Elf64ModuleSet::Finish(const Loaded& added, bool commit, Error error) {
    std::unique_lock lock(mutex_);
    std::vector<U> bases;
    if (added.size() > views_.size())
        return fail(error, "unexpected ELF transaction length");
    for (S i = 0; i < added.size(); ++i) {
        const auto* image = views_[views_.size() - added.size() + i].get();
        if (image != added[i].image)
            return fail(error, "ELF transaction mismatch");
        bases.push_back(image->guest_base());
    }
    char buf[256]{};
    if (!armr_graph_finish(get(), bases.data(), bases.size(), commit, buf,
                           sizeof buf))
        return fail(error, buf);
    if (!commit) views_.resize(views_.size() - added.size());
    return true;
}
bool Elf64ModuleSet::CommitDynamicLoad(const Loaded& added, Error e) {
    return Finish(added, true, e);
}
bool Elf64ModuleSet::RollbackDynamicLoad(const Loaded& added, Error e) {
    return Finish(added, false, e);
}
std::optional<U> Elf64ModuleSet::FindExport(V name) const {
    return query(get(), Symbol, name);
}
std::optional<U> Elf64ModuleSet::FindRootExport(V name) const {
    return query(get(), RootSymbol, name);
}
S Elf64ModuleSet::size() const { return query(get(), Count).value_or(0); }
S Elf64ModuleSet::host_dependency_count() const {
    return query(get(), Used).value_or(0);
}
bool Elf64ModuleSet::IsHostDependencyAllowed(V name) const {
    return query(get(), Allowed, name).has_value();
}
const Elf64Image* Elf64ModuleSet::FindModuleByBasename(V name) const {
    std::shared_lock lock(mutex_);
    return View(query(get(), Named, name));
}
Loaded Elf64ModuleSet::LoadedModulesRootFirst() const {
    std::shared_lock lock(mutex_);
    Loaded result;
    const auto* root = View(query(get(), Root));
    if (root) result.push_back({root, root->name_});
    for (const auto& m : views_)
        if (m.get() != root) result.push_back({m.get(), m->name_});
    return result;
}
std::vector<U> Elf64ModuleSet::Initializers() const {
    std::shared_lock lock(mutex_);
    std::vector<U> output;
    for (const auto& m : views_)
        output.insert(output.end(), m->initializers().begin(),
                      m->initializers().end());
    return output;
}
std::optional<Elf64ResolvedCodeAddress> Elf64ModuleSet::ResolveCodeAddress(
    U address) const {
    std::shared_lock lock(mutex_);
    const auto* m = View(query(get(), Code, {}, address));
    if (!m) return {};
    std::string name;
    constexpr char hex[] = "0123456789ABCDEF";
    for (unsigned char c : m->name_) {
        bool safe = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
                    (c >= '0' && c <= '9') || c == '_' || c == '.' || c == '-';
        if (name.size() + (safe ? 1U : 3U) > 96) break;
        if (safe)
            name += static_cast<char>(c);
        else {
            name += '%';
            name += hex[c >> 4];
            name += hex[c & 15];
        }
    }
    return Elf64ResolvedCodeAddress{std::move(name), address - m->guest_base()};
}
bool Elf64ModuleSet::InstallCodeSubstitution(V name, U offset,
                                             const Pair& expected,
                                             const Pair& replacement, Error e) {
    std::unique_lock lock(mutex_);
    if (!query(get(), Settled))
        return fail(e, "ELF module set is not ready for code substitution");
    auto* m = View(query(get(), name.empty() ? Root : Named, name));
    if (!m || offset > std::numeric_limits<U>::max() - m->guest_base())
        return fail(e, "ELF substitution target unavailable");
    return m->PatchCode(m->guest_base() + offset, expected, replacement, e);
}
bool Elf64Image::Read(U a, void* p, S n) const {
    return armr_elf_access(nullptr, image_.get(), 0, a, p, n) != 0;
}
bool Elf64Image::ReadCode(U a, void* p, S n) const {
    return armr_elf_access(nullptr, image_.get(), 1, a, p, n) != 0;
}
bool Elf64Image::Write(U a, const void* p, S n) {
    return armr_elf_access(nullptr, image_.get(), 2, a, const_cast<void*>(p),
                           n) != 0;
}
bool Elf64Image::IsWritableRange(U a, S n) const {
    return armr_elf_access(nullptr, image_.get(), 3, a, nullptr, n) != 0;
}
bool Elf64ModuleSet::Read(U a, void* p, S n) const {
    return armr_elf_access(get(), nullptr, 0, a, p, n) != 0;
}
bool Elf64ModuleSet::ReadCode(U a, void* p, S n) const {
    return armr_elf_access(get(), nullptr, 1, a, p, n) != 0;
}
bool Elf64ModuleSet::Write(U a, const void* p, S n) {
    return armr_elf_access(get(), nullptr, 2, a, const_cast<void*>(p), n) != 0;
}
bool Elf64ModuleSet::IsWritableRange(U a, S n) const {
    return armr_elf_access(get(), nullptr, 3, a, nullptr, n) != 0;
}
}  // namespace isomr
