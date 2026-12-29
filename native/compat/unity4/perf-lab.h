#pragma once
#include <stdint.h>
#include <time.h>

// One owner per window loop. Mode 0 always runs the original dispatcher.
namespace dtperf {
#ifdef DT_AVD_HOST
inline constexpr uint64_t earlyEnd=310, tailEnd=768;
constexpr uint64_t warmBudgetNs(uint64_t sample, bool tail) {
    if(sample<14)return 0;
    if(sample<=earlyEnd)return 1350000;
    return tail && sample<=tailEnd ? 550000 : 0;
}
#endif
struct Counters {
    uint64_t mode, page, emits, changes, ns, skins, mixes, values, full, fallback;
    uint64_t skinTries, mixTries, skinNs, mixNs;
    uint64_t audioWaitUs, drawUploadNs;
    uint64_t audioBlocks, audioReserve, audioPeak, audioBlocked, audioPad;
#ifdef DT_AVD_HOST
    uint64_t coldBlocks, coldNs, emitNs;
    uint64_t samples, warmRequestNs;
    uint64_t mixYields, mixYieldUs;
#endif
};
// The zero-initialized POD has no dynamic TLS initializer. Make this visible
// at call sites too, so x86_64 PIC never calls a missing weak TLS thunk.
#if defined(__ANDROID__) && defined(__x86_64__)
extern __attribute__((visibility("hidden"))) constinit thread_local Counters trace;
#else
extern __attribute__((visibility("hidden"))) thread_local Counters trace;
#endif

static inline uint64_t now(){
    timespec ts{};
    clock_gettime(CLOCK_MONOTONIC,&ts);
    return uint64_t(ts.tv_sec)*1000000000ull+ts.tv_nsec;
}
}
