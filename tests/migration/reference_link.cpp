// QA driver only, using the C++ baseline loader. External imports map to a
// deterministic synthetic address; no host function, service, or guest runs.
#include "elf64_loader.h"
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>
#include <vector>
namespace fs = std::filesystem;
int main(int argc, char** argv) {
    if (argc != 4) return 2;
    bool bind=std::string(argv[3])=="bind";
    auto image=isomr::LoadElf64File(fs::path(argv[1]).wstring(),0x4800000000ULL,
        [bind](std::string_view)->std::optional<std::uint64_t>{
            if (bind) return 0x6a00000000ULL;
            return {};
        },[](const auto&,auto*) { return true; });
    if (!image.image) { std::cout << "reject\n"; return 0; }
    const auto& v=*image.image;
    std::cout << "linked\n";
    for (const auto& name : v.needed()) std::cout<<"needed "<<name<<"\n";
    for (auto addr : v.initializers()) std::cout<<"init "<<addr<<"\n";
    for(auto s : {"isomr_tls_export","isomr_absolute_export","isomr_end_marker","isomr_host_double","isomr_provider","not_present"})
        std::cout<<"export "<<s<<" "<<v.FindExport(s).value_or(0)<<"\n";
    int n=0;
    for(auto seg : v.segments()) {
        if(seg.memory_size>(2<<20)) return 2;
        std::vector<std::uint8_t> data(seg.memory_size);
        if(!v.Read(v.load_bias()+seg.virtual_address,data.data(),data.size())) return 3;
        std::ofstream f(fs::path(argv[2])/(std::to_string(n++)+".bin"),std::ios::binary);
        f.exceptions(std::ios::badbit|std::ios::failbit);
        f.write(reinterpret_cast<const char*>(data.data()),data.size());
    }
    return 0;
}
