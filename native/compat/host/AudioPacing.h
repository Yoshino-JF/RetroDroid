#pragma once
#include <cstdint>
#include <algorithm>

// Leave two 60 Hz service intervals plus a callback of phase uncertainty.
// A stalled backend must not put the guest worker to sleep indefinitely.
inline unsigned pcmWaitUs(unsigned queuedFrames, unsigned hz, unsigned callbackFrames){
    const unsigned target=(hz+29)/30+callbackFrames;
    if(queuedFrames<=target || !hz)return 0;
    const auto us=(uint64_t(queuedFrames-target)*1000000+hz-1)/hz;
    return us>50000 ? 50000 : unsigned(us);
}

// Producer only. AAudio may request different sizes on consecutive callbacks.
// Remember the peak for this stream and absorb stalls without permanently
// paying the latency of a loading screen. Add a 60 Hz interval on underrun,
// then remove half an interval per two seconds of uninterrupted PCM.
struct PcmReserve {
    unsigned burst=0, extra=0, lastPad=0, stable=0;
    unsigned update(unsigned hz,unsigned frames,unsigned padded,unsigned written){
        burst=std::max(burst,frames);
        const unsigned step=(hz+119)/120;
        if(padded!=lastPad){
            lastPad=padded;
            extra=std::min(extra+2*step,4*step);
            stable=0;
        }else if(extra && (stable+=written)>=2*hz){
            extra-=step;
            stable=0;
        }
        return burst+extra;
    }
};
