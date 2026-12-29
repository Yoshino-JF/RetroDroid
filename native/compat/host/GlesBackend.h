#pragma once
#include <algorithm>
#include <cstdint>
#include <string_view>

namespace rd::gles {
// Adjacent clips must use identical rounded edges. Callers retain their own
// saturation/error policy and choose whether a framebuffer needs scaling.
struct Span { int64_t start, size; };
template<class Edge>
constexpr Span project(int32_t origin,int32_t size,Edge edge){
    const int64_t first=edge(origin);
    return {first,int64_t(edge(int64_t(origin)+size))-first};
}
constexpr int64_t pixel(int64_t value,int extent,int units){
    return (value*extent+(value<0?-units/2:units/2))/units;
}

struct Window {
    uint64_t calls=0,draws=0,uploads=0,submitNs=0,swaps=0,swapNs=0,maxSwapNs=0,failed=0,units=0;
    void call(std::string_view op,uint64_t elapsed){
        ++calls;
        draws+=op=="glDrawArrays" || op=="glDrawElements";
        uploads+=op=="glTexImage2D" || op=="glTexSubImage2D" ||
                 op=="glCompressedTexImage2D" || op=="glCompressedTexSubImage2D";
        submitNs+=elapsed;
    }
    void swap(uint64_t elapsed,bool ok){
        ++swaps;
        failed+=!ok;
        swapNs+=elapsed;
        maxSwapNs=std::max(maxSwapNs,elapsed);
    }
    template<class Emit> void end(Emit emit){
        if(++units<120)return;
        emit(*this);
        *this={};
    }
};
}

#ifdef RD_GLES_STATS
#include <chrono>
#ifdef __ANDROID__
#include <android/log.h>
#endif
namespace rd::gles {
inline thread_local Window submission,presentation;
inline uint64_t now(){
    using namespace std::chrono;
    return duration_cast<nanoseconds>(steady_clock::now().time_since_epoch()).count();
}
struct Call {
    std::string_view op;
    uint64_t start=now();
    ~Call(){submission.call(op,now()-start);}
};
inline void end(const char* unit,Window& window=submission){
    window.end([&](const Window& w){
#ifdef __ANDROID__
        if(w.swaps){
            __android_log_print(ANDROID_LOG_INFO,"RDGLES",
                "%s=%llu swapMs=%.3f maxSwapMs=%.3f failed=%llu",
                unit,(unsigned long long)w.swaps,w.swapNs/1e6,w.maxSwapNs/1e6,(unsigned long long)w.failed);
        }else{
            __android_log_print(ANDROID_LOG_INFO,"RDGLES",
                "%s=%llu calls=%llu draws=%llu uploads=%llu submitMs=%.3f",
                unit,(unsigned long long)w.units,(unsigned long long)w.calls,
                (unsigned long long)w.draws,(unsigned long long)w.uploads,w.submitNs/1e6);
        }
#else
        (void)unit;(void)w;
#endif
    });
}
}
#endif

namespace rd::gles {
template<class Swap> inline bool present(Swap swap){
#ifdef RD_GLES_STATS
    const auto start=now();
    const bool ok=swap();
    presentation.swap(now()-start,ok);
    end("present",presentation);
    return ok;
#else
    return swap();
#endif
}
}
