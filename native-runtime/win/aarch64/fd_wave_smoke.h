#pragma once
#include "guest_heap.h"
#include "import_registry.h"
#include "rust_files.h"
#include "host_platform.h"
#include <array>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <thread>

namespace isomr::test {
// The caller mounts the directory produced by the owned Python fixture.
// fd, path and media descriptors are Android values; only guest-call
// trampolines dispatch the interface methods below.
template<class GuestCall>
const char* RunFdWaveSmoke(GuestHeap& heap, BionicFileSystem& files,
                          Aarch64ImportRegistry& imports, GuestCall&& guest,
                          std::uint64_t engine, std::uint64_t output_mix,
                          std::uint64_t callback,
                          const std::atomic<std::uint64_t>& count,
                          const std::atomic<std::uint64_t>& caller,
                          const std::atomic<std::uint64_t>& context,
                          const std::atomic<std::uint64_t>& event,
                          const std::atomic<std::uint64_t>& markers,
                          const std::atomic<std::uint64_t>& positions) {
    using U = std::uint64_t;
    const U m = heap.Allocate(512);
    if (!m) return "wave-storage";
    struct Storage { GuestHeap& heap; U m; ~Storage(){std::string error;heap.Release(m,&error);} } storage{heap,m};
    const auto call = [&](U self, U slot, std::array<U,8> args) -> U {
        U table=0,fn=0;
        if (!heap.Read(self,&table,8) || !heap.Read(table+slot*8,&fn,8) || !fn) return UINT64_MAX;
        args[0]=self;
        const auto result=guest(0x1000,args,fn);
        return result.first ? result.second : UINT64_MAX;
    };
    const auto iid = [&](const char* name) {
        U v=0; const auto a=imports.Resolve(name); if(a) heap.Read(*a,&v,8);return v;
    };
    const U seek_iid=iid("SL_IID_SEEK"), play_iid=iid("SL_IID_PLAY"), volume_iid=iid("SL_IID_VOLUME");
    const bool pan=host::EnvFlag("ARMR_SMOKE_OWNED_WAVE_PAN");
    struct Fd { std::uint32_t type; std::int32_t fd; std::int64_t offset, length; };
    std::array<U,3> mime{1,0,15};
    const std::array<U,2> source{m+32,m+64},sink{m+112,0},mix{4,output_mix};
    const std::array<U,2> requested{seek_iid,volume_iid};
    const std::array<std::uint32_t,2> required{1,1};
    constexpr char path[]="/armr-wave/clip.container";
    if (!seek_iid || !play_iid || !heap.Write(m+64,mime.data(),sizeof(mime)) ||
        !heap.Write(m+88,source.data(),16)||!heap.Write(m+112,mix.data(),16)||
        !heap.Write(m+136,sink.data(),16)||!heap.Write(m+160,requested.data(),sizeof(requested))||
        !heap.Write(m+176,required.data(),sizeof(required))||!heap.Write(m+184,path,sizeof(path))) return "wave-args";
    const bool ogg_mode=host::EnvFlag("ARMR_SMOKE_OWNED_WAVE_OGG");
    const bool mp3_mode=host::EnvFlag("ARMR_SMOKE_OWNED_WAVE_MP3");
    if(ogg_mode && mp3_mode) return "wave-compressed-mode-conflict";
    const bool compressed=ogg_mode || mp3_mode;
    const bool position_mode=host::EnvFlag("ARMR_SMOKE_OWNED_WAVE_POSITIONS");
    const bool uri_mode=host::EnvFlag("ARMR_SMOKE_OWNED_WAVE_URI") || compressed || position_mode;
    const bool events=host::EnvFlag("ARMR_SMOKE_OWNED_WAVE_EVENTS");
    std::uint64_t expected=count.load();
    for (unsigned pass=0;pass<((compressed||position_mode)?3U:2U);++pass) {
        const bool position_clip=pass==2 && position_mode;
        const bool use_uri=(pass==1 && uri_mode) || position_clip;
        int descriptor=-1;
        const std::array<U,8> create{0,m,m+88,m+136,pan?2ULL:1ULL,m+160,m+176,0};
        if (use_uri) {
            const std::array<U,2> locator{1,m+256};
            if (!heap.Write(m+32,locator.data(),sizeof(locator))) return "wave-uri-locator";
            for (const auto* invalid : {
                "https://example.invalid/mono.wav",
                "file://remote/armr-wave/mono%20cue.wav",
                "file:///armr-wave/%2e%2e/mono%20cue.wav",
                "file:///armr-wave/mono%2fcue.wav",
                "file:///outside/mono%20cue.wav",
                "file:///armr-wave/mono%20cue.wav#fragment"}) {
                if (!heap.Write(m+256,invalid,std::char_traits<char>::length(invalid)+1) ||
                    call(engine,2,create)==0) return "wave-uri-invalid-accepted";
            }
            constexpr char wav_uri[]="file:///armr-wave/mono%20cue.wav";
            constexpr char position_uri[]="file:///armr-wave/position%20cue.wav";
            constexpr char ogg_uri[]="file:///armr-wave/mono%20cue.ogg";
            if(compressed) {
                constexpr char mp3_uri[]="file:///armr-wave/stereo%20cue.mp3";
                const auto* media_uri=mp3_mode?mp3_uri:ogg_uri;
                if(!heap.Write(m+256,media_uri,std::char_traits<char>::length(media_uri)+1) ||
                   call(engine,2,create)==0) return "wave-compressed-wrong-mime-accepted";
                const auto* media_type=mp3_mode?"audio/mpeg":"audio/ogg";
                const std::array<U,3> media_mime{1,m+400,mp3_mode?9U:29U};
                if(!heap.Write(m+400,media_type,std::char_traits<char>::length(media_type)+1) ||
                   !heap.Write(m+64,media_mime.data(),sizeof(media_mime)) ||
                   call(engine,2,create)!=0) return "wave-compressed-uri-player";
            } else if (!(position_clip ? heap.Write(m+256,position_uri,sizeof(position_uri))
                                       : heap.Write(m+256,wav_uri,sizeof(wav_uri))) ||
                call(engine,2,create)!=0) return "wave-uri-player";
        } else {
            if(pass==2) {
                const auto* clip=mp3_mode?"/armr-wave/clip.mp3.container":"/armr-wave/clip.ogg.container";
                if(!heap.Write(m+184,clip,std::char_traits<char>::length(clip)+1)) return "wave-compressed-fd-path";
            }
            descriptor=files.Open(m+184,0,0);
            if (descriptor<0||files.Lseek64(descriptor,3,0)!=3) return "wave-vfs-open";
            // The surrounding bytes are never played. For Ogg, use an owned
            // offset/length inside a separate mounted regular file.
            Fd fd{0x800007bcU,descriptor,pass==0?7:17719,pass==0?17684:4454};
            auto bad=fd; --bad.length;
            if(pass==2) {
                const auto end=files.Lseek64(descriptor,0,2);
                if(end<=11 || files.Lseek64(descriptor,3,0)!=3) return "wave-compressed-fd-size";
                fd={0x800007bcU,descriptor,7,end-11};
                bad={0x800007bcU,descriptor,7,end}; // exceeds retained region
            }
            if(!heap.Write(m+32,&bad,sizeof(bad))||call(engine,2,create)==0) return "wave-fd-bounds";
            if(!heap.Write(m+32,&fd,sizeof(fd))||call(engine,2,create)!=0) return "wave-player";
        }
        U obj=0,play=0,seek=0;
        if((!use_uri && (files.Lseek64(descriptor,0,1)!=3 || files.Close(descriptor)!=0)) ||
           !heap.Read(m,&obj,8)||!obj ||call(obj,0,{})!=0 ||
           call(obj,3,{0,play_iid,m+8})!=0 ||call(obj,3,{0,seek_iid,m+16})!=0 ||
           !heap.Read(m+8,&play,8)||!heap.Read(m+16,&seek,8)) return "wave-realize";
        const auto value = [&](U o,U slot) {
            std::uint32_t v=UINT32_MAX;
            return call(o,slot,{0,m+24})==0&&heap.Read(m+24,&v,4)? v:UINT32_MAX;
        };
        const std::uint32_t duration=position_clip?350U:100U;
        if(value(play,2)!=duration || value(play,3)!=0)return "wave-duration";
        U volume=0;
        const auto stereo_position=[&] {
            std::int16_t pos=-32768;
            return call(volume,8,{0,m+24})==0 && heap.Read(m+24,&pos,sizeof(pos))
                ? int(pos) : -32768;
        };
        if (pan) {
            if (!volume_iid || call(obj,3,{0,volume_iid,m+224})!=0 ||
                !heap.Read(m+224,&volume,8)|| !volume || value(volume,6)!=0 ||
                stereo_position()!=0 || call(volume,7,{0,1001})!=2 ||
                call(volume,5,{0,2})!=2) return "wave-pan-default";
            const auto position=pass==0?500:-1000;
            if(call(volume,7,{0,static_cast<U>(position)})!=0 ||
                stereo_position()!=position || value(volume,6)!=0 ||
                call(volume,5,{0,1})!=0 || value(volume,6)!=1)
                return "wave-pan-start";
        }
        const U expected_context=m+448;
        if (events && (value(play,6)!=0 || call(play,5,{0,8})!=12 ||
            call(play,4,{0,callback,expected_context})!=0 ||
            call(play,5,{0,1})!=0 || value(play,6)!=1)) return "wave-event-register";
        std::uint64_t marker_before=markers.load(), period_before=positions.load(), first_updates=0;
        if(position_clip) {
            std::uint32_t unknown=0;
            if (call(play,9,{0,m+24})!=1 || !heap.Read(m+24,&unknown,4) || unknown!=UINT32_MAX ||
                value(play,11)!=1000 || call(play,7,{0,UINT32_MAX})!=2 || call(play,10,{0,0})!=2 ||
                call(seek,0,{0,0,9})!=2 || call(seek,1,{0,1,250,50})!=2 ||
                call(seek,1,{0,1,50,250})!=12 ||
                call(play,7,{0,150})!=0 || value(play,9)!=150 ||
                call(play,10,{0,40})!=0 || value(play,11)!=40 ||
                call(play,5,{0,7})!=0 || value(play,6)!=7)
                return "wave-position-event-configuration";
        }
        const auto wait_head=[&] {
            if(!events) return true;
            ++expected;
            const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(1);
            while(count.load()<expected && std::chrono::steady_clock::now()<deadline)
                std::this_thread::sleep_for(std::chrono::milliseconds(1));
            return count.load()==expected && caller.load()==play &&
                context.load()==expected_context && event.load()==1;
        };
        for(unsigned playback=0;playback<((pass==0||compressed||position_clip)?2U:1U);++playback) {
            if(pan && pass==0 && playback==1 &&
               (call(volume,5,{0,0})!=0 || value(volume,6)!=0 || stereo_position()!=500))
                return "wave-pan-disable";
            const U ms=position_clip ? (playback==0?0:200) :
                (playback==0 && (pass==0||compressed) ? 50 : 0);
            if(call(seek,0,{0,ms,2})!=0 || value(play,3)!=ms ||
               call(play,0,{0,3})!=0) return "wave-start";
            const auto until=std::chrono::steady_clock::now()+std::chrono::seconds(3);
            while(value(play,1)==3 && std::chrono::steady_clock::now()<until)
                std::this_thread::sleep_for(std::chrono::milliseconds(1));
            if(value(play,1)!=2 ||value(play,3)!=duration || !wait_head() ||
               call(play,0,{0,1})!=0 ||
               value(play,3)!=0) return "wave-eof-stop";
            if(position_clip) {
                const auto n=positions.load()-period_before;
                if(markers.load()-marker_before!=1) return "wave-marker-seek-boundary";
                if(playback==0) {
                    if(n<1 || n>3) return "wave-period-first-pass";
                    first_updates=n;
                } else if(n!=first_updates+1) {
                    return "wave-period-seek-rearm";
                }
            }
        }
        if(position_clip) {
            // A virtual ALSA sink may advance several periods at once. The
            // callback mailbox coalesces overdue period ticks but must not
            // duplicate the one marker, including after seek beyond it.
            const auto updates=positions.load()-period_before;
            std::uint32_t unknown=0;
            if(markers.load()-marker_before!=1 || updates<2 || updates>4 ||
                call(play,8,{})!=0 || call(play,9,{0,m+24})!=1 ||
                !heap.Read(m+24,&unknown,4) || unknown!=UINT32_MAX)
                return "wave-position-event-count";
            std::printf("ARMR_OPENSL_WAVE_POSITIONS=pass marker=1 updates=%llu seek=200 coalesced=bounded\n",
                static_cast<unsigned long long>(updates));
        }
        if(pass==0 && host::EnvFlag("ARMR_SMOKE_OWNED_WAVE_LOOP")) {
            const auto enabled = [&](std::uint32_t want) {
                std::uint32_t on=2, first=1, last=0;
                return call(seek,2,{0,m+24,m+28,m+32})==0 &&
                    heap.Read(m+24,&on,4) && heap.Read(m+28,&first,4) && heap.Read(m+32,&last,4)
                    && on==want && first==0 && last==UINT32_MAX;
            };
            if(!enabled(0) || call(seek,1,{0,1,0,UINT32_MAX})!=0 || !enabled(1) ||
               call(play,0,{0,3})!=0) return "wave-loop-start";
            const auto until=std::chrono::steady_clock::now()+std::chrono::seconds(3);
            std::uint32_t last=0; bool wrapped=false;
            while(std::chrono::steady_clock::now()<until) {
                const auto pos=value(play,3);
                if(pos>=100 || value(play,1)!=3 || (events && count.load()!=expected))
                    return "wave-loop-position";
                if(pos<last) { wrapped=true; break; }
                last=pos;std::this_thread::sleep_for(std::chrono::milliseconds(1));
            }
            if(!wrapped || call(seek,1,{0,0,0,UINT32_MAX})!=0 || !enabled(0)) return "wave-loop-disable";
            while(value(play,1)==3 && std::chrono::steady_clock::now()<until)
                std::this_thread::sleep_for(std::chrono::milliseconds(1));
            if(value(play,1)!=2 || value(play,3)!=100 || !wait_head()) return "wave-loop-final-drain";
            std::puts("ARMR_OPENSL_FD_LOOP=pass wrapped=1 disabled=1 eof=1");
        }
        if(call(obj,6,{})==UINT64_MAX || (events && count.load()!=expected)) return "wave-destroy";
    }
    if(ogg_mode) std::puts("ARMR_OPENSL_OGG=pass mounted_vorbis=mono uri=1 retained_fd=1 seek=50ms replay=0 eof=paused");
    if(mp3_mode) std::puts("ARMR_OPENSL_MP3=pass mounted_mp3=stereo uri=1 retained_fd=1 seek=50ms replay=0 eof=paused");
    if(pan) std::puts("ARMR_OPENSL_WAVE_PAN=pass stereo_balance=500 mono_left=-1000 disabled=restored");
    if(events) std::printf("ARMR_OPENSL_WAVE_EVENTS=pass head_at_end=%llu\n",
        static_cast<unsigned long long>(expected));
    if(uri_mode) std::puts("ARMR_OPENSL_URI_WAVE=pass guest_file=mounted local_uri=percent-decoded");
    std::puts(mp3_mode
        ? "ARMR_OPENSL_FD_WAVE=pass seek=50ms eof=paused stereo_wav=44100 stereo_mp3=44100"
        : ogg_mode ? "ARMR_OPENSL_FD_WAVE=pass seek=50ms eof=paused stereo_wav=44100 mono_ogg=44100"
        : "ARMR_OPENSL_FD_WAVE=pass seek=50ms eof=paused stereo=44100 mono=22050");
    return nullptr;
}
} // namespace isomr::test
