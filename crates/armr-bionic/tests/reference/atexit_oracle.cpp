// The registered callback and all finalizer behavior come from the frozen
// bionic_atexit.cpp. Only the Win32 registry transport is replaced here.
#include "bionic_atexit.h"
#include "import_registry.h"
#include <iostream>
#include <string>
#include <utility>

namespace isomr {
Aarch64ImportRegistry::Aarch64ImportRegistry(std::uint64_t, std::size_t, bool) {}
bool Aarch64ImportRegistry::Register(std::string name, Handler handler, std::string*) {
    if (!names_.emplace(std::move(name), handlers_.size()).second) return false;
    handlers_.push_back(std::move(handler));
    return true;
}
bool Aarch64ImportRegistry::Dispatch(std::string_view name, Registers* r, std::string* error) const {
    auto it = names_.find(std::string(name));
    return it != names_.end() && handlers_[it->second](r, error);
}
}

int main() {
    isomr::BionicAtExit f(3);
    isomr::Aarch64ImportRegistry registry(1);
    std::string error;
    if (!f.RegisterImports(&registry, &error)) return 1;
    char op;
    while (std::cin >> op) {
        if (op == 'r') {
            isomr::Aarch64ImportRegistry::Registers r;
            if (!(std::cin >> r[0] >> r[1] >> r[2]) ||
                !registry.Dispatch("__cxa_atexit", &r, &error)) return 1;
            std::cout << "r " << r[0] << '\n';
        } else if (op == 'n') {
            const auto pending = f.DrainFinalizerPass();
            if (pending.empty()) std::cout << "n -\n";
            else { const auto& x=pending.front(); std::cout << "n " << x.function << " " << x.argument << " " << x.dso_handle << '\n'; }
        } else if (op == 'c') std::cout << "c " << f.CompleteFinalizer() << '\n';
        else if (op == 'd') std::cout << "d " << f.DiscardForProcessExit() << '\n';
        else return 1;
    }
}
