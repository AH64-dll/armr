// Compile the frozen C++ BionicSignals source and original headers unchanged.
// Only registry transport and deterministic inert memory/thread attachment
// services are substituted: no Windows runtime or actual signal delivery.
#include "bionic_signals.h"
#include "bionic_thread_state.h"
#include "guest_address_space.h"
#include "import_registry.h"
#include <array>
#include <algorithm>
#include <cstring>
#include <iomanip>
#include <iostream>
#include <string>
#include <vector>

namespace {
struct Region { uint64_t start; std::size_t n; bool writable; };
constexpr Region regions[] = {
    {0x1000,128,true},{0x2000,512,true},{0x3000,8,true},
    {0x4000,16,true},{0x4018,16,true},{0x5000,8,false}
};
std::array<unsigned char,0x6000> bytes{};
unsigned tid=1;
int current_errno[3]{};
bool covers(uint64_t addr, size_t n, bool write) {
    return std::any_of(std::begin(regions),std::end(regions),[&](const auto& r){
        return (!write || r.writable) && addr >= r.start &&
               addr-r.start <= r.n && n <= r.n-(addr-r.start);
    });
}
}
namespace isomr {
GuestAddressSpace::GuestAddressSpace(GuestHeap*, std::size_t, std::size_t) {}
GuestAddressSpace::~GuestAddressSpace() = default;
bool GuestAddressSpace::Read(uint64_t addr, void* dst, std::size_t n) const {
    if (!covers(addr,n,false)) return false;
    std::memcpy(dst,bytes.data()+addr,n); return true;
}
bool GuestAddressSpace::Write(uint64_t addr, const void* src, std::size_t n) {
    if (!covers(addr,n,true)) return false;
    std::memcpy(bytes.data()+addr,src,n); return true;
}
std::optional<uint32_t> BionicThreadState::CurrentGuestThreadId() const {return tid;}
bool BionicThreadState::SetCurrentErrno(int32_t val,std::string*) {
    current_errno[tid]=val; return true;
}
bool BionicThreadState::IsAttachedStorage(uint64_t ptr) const {
    return ptr==0x1000 || ptr==0x1040;
}
Aarch64ImportRegistry::Aarch64ImportRegistry(std::uint64_t,std::size_t,bool) {}
bool Aarch64ImportRegistry::Register(std::string name, Handler handler,std::string*) {
    if (!names_.emplace(std::move(name),handlers_.size()).second) return false;
    handlers_.push_back(std::move(handler)); return true;
}
bool Aarch64ImportRegistry::Dispatch(std::string_view name,Registers* r,std::string* e) const {
    auto it=names_.find(std::string(name));
    return it!=names_.end() && handlers_[it->second](r,e);
}
}
int main() {
    isomr::GuestAddressSpace mem(nullptr);
    isomr::BionicThreadState thread_state(nullptr);
    isomr::Aarch64ImportRegistry registry(1);
    isomr::BionicSignals service(&mem,&thread_state);
    std::string error;
    if (!service.RegisterImports(&registry,&error)) return 1;
    char op;
    while (std::cin >> op) {
        if (op=='w') {
            uint64_t address; std::string hex; std::cin>>address>>hex;
            if (hex.empty() || hex.size()%2 || hex.size()>1024) return 1;
            std::vector<unsigned char> v;
            for(size_t i=0;i<hex.size();i+=2) v.push_back(std::stoul(hex.substr(i,2),nullptr,16));
            if (!mem.Write(address,v.data(),v.size())) return 1;
        } else if (op=='c') {
            std::string name; isomr::Aarch64ImportRegistry::Registers r;
            if (!(std::cin>>tid>>name>>r[0]>>r[1]>>r[2]) || tid<1 || tid>2) return 1;
            current_errno[tid]=77;
            if (!registry.Dispatch(name,&r,&error)) return 1;
            std::cout<<"c "<<r[0]<<" "<<current_errno[tid]<<"\n";
        } else if (op=='r') {
            uint64_t address; size_t n; std::cin>>address>>n;
            if (n==0 || n>512) return 1;
            std::vector<unsigned char> v(n);
            if (!mem.Read(address,v.data(),n)) return 1;
            std::cout<<"r ";
            for(auto x:v) std::cout<<std::hex<<std::setw(2)<<std::setfill('0')<<unsigned(x);
            std::cout<<std::dec<<"\n";
        } else return 1;
    }
}
