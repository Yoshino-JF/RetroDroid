// Model the 4096-byte stereo writes and 16048-byte virtual track in first63.log.
// Measure the delay of the first sample of each block, excluding device latency.
#include <algorithm>
#include <cstdio>
#include <cstdint>
#include "AudioPacing.h"

static bool simulate(int fps, int burst, int drift) {
    PcmReserve reserve;
    constexpr int rate=44100, block=1024, capacity=4012;
    int queued=0, virtualFrames=0, maxAhead=0, gaps=0, writes=0;
    int64_t sum=0, wake=0, read=0, previous=0;
    for(int i=0;i<fps*60;i++){
        const int64_t now=int64_t(i)*1000000/fps;
        const int64_t played=now*(rate+drift)/1000000/burst*burst;
        if(played-read>queued)gaps++;
        queued=std::max(0,queued-int(played-read));
        read=played;
        const int64_t clock=now*rate/1000000;
        virtualFrames=std::max(0,virtualFrames-int(clock-previous));
        previous=clock;
        while(now>=wake){
            sum+=queued;
            maxAhead=std::max(maxAhead,queued);
            writes++;
            queued+=block;
            virtualFrames+=block;
            const unsigned guestWait=unsigned(std::max(0,virtualFrames-capacity))*1000000ULL/rate;
            wake=now+std::max(guestWait,pcmWaitUs(queued,rate,reserve.update(rate,burst,gaps,block)));
        }
    }
    double mean=1000.*sum/rate/writes;
    std::printf("%d fps burst=%d drift=%d mean=%.2f ms peak=%.2f ms gaps=%d\n",
                fps,burst,drift,mean,1000.*maxAhead/rate,gaps);
    return !gaps && mean<55 && maxAhead<rate*70/1000;
}
int main(){
    PcmReserve r;
    bool ok=pcmWaitUs(0,44100,0)==0 && pcmWaitUs(16384,44100,192)==50000;
    ok&=r.update(48000,960,0,1024)==960;
    for(unsigned i=1;i<=8;i++)r.update(48000,192,i,1024);
    ok&=r.extra==1600 && r.burst==960;
    r.update(48000,192,8,48000);
    ok&=r.extra==1600;
    for(unsigned i=0;i<7;i++)r.update(48000,192,8,48000);
    ok&=r.extra==0;
    for(int fps:{60,30})for(int burst:{192,441,882})for(int drift:{0,-4,4})
        ok=simulate(fps,burst,drift)&&ok;
    return ok?0:1;
}
