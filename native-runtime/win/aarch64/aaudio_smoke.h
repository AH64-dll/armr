#pragma once
#include "guest_heap.h"
#include "aarch64_guest_session.h"
#include "guest_address_space.h"
#include "elf64_modules.h"
#include "dynarmic/interface/A64/a64.h"
#include "dynarmic/interface/A64/config.h"
#include "host_platform.h"
#include "import_registry.h"
#include "native_aaudio.h"
#include "bionic_thread_state.h"
#include "bionic_threads.h"
#include "bionic_tls.h"
#include <array>
#include <chrono>
#include <cstdio>
#include <memory>
#include <utility>
#include <thread>

namespace isomr::test {
// Optional stage for the repository's freestanding, self-authored ARM64 ELF.
// Its PLT imports carry the official LIBAAUDIO version. No Android library
// or APK is staged or executed; the normal smoke remains self-contained.
template<class GuestCallbacks>
int RunLinkedAAudioFixture(const std::wstring& path) {
    std::string error;
    GuestHeap heap(0x722000000000ULL, 256U * 1024);
    GuestAddressSpace memory(&heap);
    Aarch64ImportRegistry imports(0x700000000ULL, 96);
    Elf64ModuleSet modules([&](std::string_view name) { return imports.Resolve(name); },
                           {"libaaudio.so"});
    uint64_t terminal=0, permitted_callback=0, permitted_error=0;
    BionicThreadState state(&heap); BionicTls tls(&state,&memory);
    // Exercise the same owning, stackful session used for production callbacks.
    // The main fixture is deliberately a freestanding leaf JIT, but its audio
    // callbacks now call nested imports and require real ABI stack/TLS state.
    BionicThreads workers(&heap,&memory,&state,&tls,
        [&](BionicThreads::GuestExecutorContext context,
            std::string* factory_error) -> BionicThreads::GuestCall {
            auto session = Aarch64GuestSession::Create(
                &modules, &imports, &heap, context.thread_handle,
                16U * 1024U, 1000000U, factory_error);
            if (!session) return {};
            std::shared_ptr<Aarch64GuestSession> owned(std::move(session));
            return [&, owned](uint64_t entry,const std::array<uint64_t,8>& args,
                              uint64_t* result,std::string* call_error) {
                if (!result || !terminal || !entry ||
                    (entry!=permitted_callback && entry!=permitted_error)) return false;
                if (!owned->Call(entry, args, result, call_error)) {
                    std::fprintf(stderr,"AAudio managed callback failed: %s\n",
                        call_error ? call_error->c_str() : "no diagnostic");
                    return false;
                }
                if (owned->stack_pointer() != owned->stack_top()) {
                    if (call_error) *call_error = "unbalanced guest callback stack";
                    return false;
                }
                return true;
            };
        });
    NativeAAudio audio(&memory,&heap,&workers);
    if (!audio.RegisterImports(&imports, &error) || !imports.Seal(&error)) {
        std::fprintf(stderr, "AAudio import setup: %s\n", error.c_str());
        return 1;
    }
    const auto loaded = modules.LoadRoot(path, 0x4320000000ULL);
    if (!loaded.root) {
        std::fprintf(stderr, "AAudio fixture load: %s\n", loaded.error.c_str());
        return 1;
    }
    const auto halt = modules.FindRootExport("guest_halt");
    const auto entry = modules.FindRootExport("guest_aaudio_play");
    const auto scratch = heap.Allocate(1056);
    if (!entry || !halt || !scratch || !memory.AttachModules(&modules, &error))
        return 1;
    terminal=*halt;
    permitted_callback=modules.FindRootExport("guest_aaudio_callback").value_or(0);
    permitted_error=modules.FindRootExport("guest_aaudio_error").value_or(0);
    if(!permitted_callback) return 1;
    GuestCallbacks callbacks(&modules, *halt, &imports, &heap);
    Dynarmic::A64::UserConfig config;
    config.callbacks = &callbacks;
    Dynarmic::A64::Jit jit(config);
    callbacks.Attach(&jit);
    jit.SetPC(*entry);
    jit.SetRegister(0, scratch);
    jit.Run();
    if (!callbacks.valid() || jit.GetRegister(0) != 0) {
        audio.Shutdown(); // No callback may mutate scratch while diagnostics are read.
        uint32_t completed=0; (void)heap.Read(scratch+24,&completed,sizeof(completed));
        uint32_t callback_stage=0;
        (void)heap.Read(scratch+40,&callback_stage,sizeof(callback_stage));
        std::fprintf(stderr, "AAudio fixture failed at guest offset %llx rc=%lld callbacks=%u polls_left=%llu callback_stage=%u\n",
                     static_cast<unsigned long long>(jit.GetPC() - *entry),
                     static_cast<long long>(jit.GetRegister(0)),completed,
                     static_cast<unsigned long long>(jit.GetRegister(22)),callback_stage);
        return 1;
    }
    audio.Shutdown();
    if(permitted_error) {
        int32_t reported=0; uint32_t calls=0;
        if(!heap.Read(scratch+32,&reported,sizeof(reported)) || reported!=-896 ||
           !heap.Read(scratch+36,&calls,sizeof(calls)) || calls!=1) return 1;
    }
    if (!workers.CheckCompletedWorkerFailure(&error) || !heap.Release(scratch,&error) ||
        heap.allocation_count()!=0) return 1;
    if(permitted_error) std::puts("ARMR_LINKED_AAUDIO_ERROR=pass");
    std::puts("ARMR_LINKED_AAUDIO_CALLBACK=pass");
    std::puts("ARMR_LINKED_AAUDIO=pass");
    return 0;
}
// Drive the private guest register trampoline, never call the Rust bridge
// directly. ARMR_REQUIRE_AAUDIO_OUTPUT turns a missing sink into a failure.
template<class GuestCall>
const char* RunAAudioGuestSmoke(GuestHeap& heap, Aarch64ImportRegistry& registry,
                                GuestCall&& guest_call) {
    const bool required = host::EnvFlag("ARMR_REQUIRE_AAUDIO_OUTPUT");
    if (!NativeAAudio::Available()) return required ? "aaudio-helper-not-present" : nullptr;
    const auto mem = heap.Allocate(1056);
    if (mem == 0) return "aaudio-guest-storage";
    struct Storage {
        GuestHeap& heap; std::uint64_t address;
        ~Storage() { (void)heap.Release(address, nullptr); }
    } storage{heap, mem};
    const auto call = [&](const char* name, std::array<std::uint64_t, 8> args) {
        const auto target = registry.ResolveCallable(name);
        if (!target) return INT64_MIN;
        const auto result = guest_call(0x1000, args, *target);
        return result.first ? static_cast<std::int64_t>(result.second) : INT64_MIN;
    };
    std::uint64_t builder = 0, stream = 0;
    if (call("AAudio_createStreamBuilder", {mem}) != 0 ||
        !heap.Read(mem, &builder, sizeof(builder)) || !builder)
        return "aaudio-builder";
    if (call("AAudioStreamBuilder_setDirection", {builder, 1}) != 0 ||
        call("AAudioStreamBuilder_openStream", {builder, mem + 8}) != -890 ||
        !heap.Read(mem + 8, &stream, sizeof(stream)) || stream)
        return "aaudio-input-refusal";
    if (call("AAudioStreamBuilder_setDirection", {builder, 0}) != 0 ||
        call("AAudioStreamBuilder_setChannelCount", {builder, 2}) != 0 ||
        call("AAudioStreamBuilder_setSampleRate", {builder, 44100}) != 0 ||
        call("AAudioStreamBuilder_setFormat", {builder, 1}) != 0)
        return "aaudio-pcm-configuration";
    const auto opened = call("AAudioStreamBuilder_openStream", {builder, mem + 8});
    if (call("AAudioStreamBuilder_delete", {builder}) != 0 ||
        !heap.Read(mem + 8, &stream, sizeof(stream))) return "aaudio-delete-builder";
    if (opened == -889 && !stream && !required) {
        std::puts("ARMR_AAUDIO_GUEST output=not-available input=refused");
        return nullptr;
    }
    if (opened != 0 || !stream) return "aaudio-output-not-available";
    if (call("AAudioStream_getFormat", {stream}) != 1 ||
        call("AAudioStream_getSampleRate", {stream}) != 44100 ||
        call("AAudioStream_getChannelCount", {stream}) != 2)
        return "aaudio-negotiated-format";
    std::array<std::int16_t,512> pcm{};
    for (std::size_t i=0; i<pcm.size(); i+=2) {
        pcm[i] = -8192; pcm[i+1] = 24576;
    }
    if (!heap.Write(mem + 32, pcm.data(), sizeof(pcm)) ||
        call("AAudioStream_write", {stream, mem+32, 256, 0}) != 256 ||
        call("AAudioStream_getFramesWritten", {stream}) != 256 ||
        call("AAudioStream_getFramesRead", {stream}) != 0 ||
        call("AAudioStream_requestStart", {stream}) != 0)
        return "aaudio-write-start";
    const auto until = std::chrono::steady_clock::now() + std::chrono::seconds(3);
    std::int64_t rendered = 0;
    do {
        rendered = call("AAudioStream_getFramesRead", {stream});
        if (rendered == 256) break;
        if (rendered < 0 || rendered > 256) return "aaudio-counter";
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    } while (std::chrono::steady_clock::now() < until);
    if (rendered != 256 || call("AAudioStream_requestStop", {stream}) != 0 ||
        call("AAudioStream_getState", {stream}) != 10 ||
        call("AAudioStream_close", {stream}) != 0 ||
        call("AAudioStream_requestStart", {stream}) != -892)
        return "aaudio-drain-close";
    std::puts("ARMR_AAUDIO_GUEST output=256-source-frames sink=host input=refused stale=refused");
    return nullptr;
}
} // namespace isomr::test
