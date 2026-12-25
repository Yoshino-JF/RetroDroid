// The guest already mixes its music/effects. Use MC2's AAudio output model
// with the original PCM rate instead of decoding or mixing a second time.
#include <aaudio/AAudio.h>
#include <android/log.h>
#include <algorithm>
#include <atomic>
#include <cstring>
#include <memory>
#include <unordered_map>
#include "AudioPacing.h"

namespace {
struct Output {
    int hz,channels,format;
    // One producer (ARM owner) and one consumer (AAudio). All counts are
    // interleaved samples. Both cursors wrap modulo 2^32.
    static constexpr unsigned capacity=32768;
    int16_t samples[capacity]{};
    std::atomic<unsigned> head{0},tail{0},consumed{0},audible{0},silent{0};
    std::atomic<unsigned> callbackFrames{0};
    PcmReserve reserve;
    std::atomic<bool> disconnected{false};
    AAudioStream* stream=nullptr;
    bool playing=false,reported=false;
    unsigned dropped=0,writes=0;

    static aaudio_data_callback_result_t callback(AAudioStream*,void* p,void* data,int32_t frames){
        auto& s=*static_cast<Output*>(p);
        s.callbackFrames.store(unsigned(frames),std::memory_order_relaxed);
        auto out=static_cast<int16_t*>(data);
        unsigned h=s.head.load(std::memory_order_relaxed);
        const unsigned want=unsigned(frames)*s.channels;
        const unsigned n=std::min(want,s.tail.load(std::memory_order_acquire)-h);
        unsigned active=0;
        for(unsigned i=0;i<n;i++){
            out[i]=s.samples[(h+i)%capacity];
            active+=out[i]!=0;
        }
        std::fill(out+n,out+want,0);
        s.consumed.fetch_add(n,std::memory_order_relaxed);
        s.audible.fetch_add(active,std::memory_order_relaxed);
        s.silent.fetch_add(want-n,std::memory_order_relaxed);
        s.head.store(h+n,std::memory_order_release);
        return AAUDIO_CALLBACK_RESULT_CONTINUE;
    }
    static void error(AAudioStream*,void* p,aaudio_result_t){
        static_cast<Output*>(p)->disconnected.store(true);
    }
    void close(){
        if(stream){
            AAudioStream_requestStop(stream);
            AAudioStream_close(stream);
            stream=nullptr;
        }
    }
    ~Output(){close();}
    void start(){
        if(stream && !disconnected.load())return;
        close();
        disconnected.store(false);
        callbackFrames.store(0,std::memory_order_relaxed);
        reserve={};
        reserve.lastPad=silent.load(std::memory_order_relaxed);
        AAudioStreamBuilder* b=nullptr;
        auto rc=AAudio_createStreamBuilder(&b);
        if(rc==AAUDIO_OK){
            AAudioStreamBuilder_setDirection(b,AAUDIO_DIRECTION_OUTPUT);
            AAudioStreamBuilder_setUsage(b,AAUDIO_USAGE_GAME);
            AAudioStreamBuilder_setSharingMode(b,AAUDIO_SHARING_MODE_SHARED);
            AAudioStreamBuilder_setFormat(b,AAUDIO_FORMAT_PCM_I16);
            AAudioStreamBuilder_setChannelCount(b,channels);
            AAudioStreamBuilder_setSampleRate(b,hz);
            AAudioStreamBuilder_setPerformanceMode(b,AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
            AAudioStreamBuilder_setDataCallback(b,callback,this);
            AAudioStreamBuilder_setErrorCallback(b,error,this);
            rc=AAudioStreamBuilder_openStream(b,&stream);
            AAudioStreamBuilder_delete(b);
        }
        if(rc==AAUDIO_OK)rc=AAudioStream_requestStart(stream);
        if(rc!=AAUDIO_OK)close();
        __android_log_print(ANDROID_LOG_INFO,"ArtAudio","AAudio start=%d hz=%d channels=%d",rc,hz,channels);
    }
    unsigned write(const uint8_t* src,size_t bytes){
        // Never block the emulator on a full queue or retry on every write.
        if(playing && (!stream || disconnected.load()) && writes%64==0)start();
        unsigned t=tail.load(std::memory_order_relaxed);
        const unsigned count=unsigned(bytes/(format==2 ? 2:1));
        const unsigned room=capacity-(t-head.load(std::memory_order_acquire));
        unsigned n=std::min(count,room);
        n-=n%channels;
        for(unsigned i=0;i<n;i++){
            int16_t value;
            if(format==2)std::memcpy(&value,src+2*i,2);
            else value=int16_t((int(src[i])-128)*256);
            samples[(t+i)%capacity]=value;
        }
        dropped+=count-n;
        tail.store(t+n,std::memory_order_release);
        // Use the consumer cursor sampled before publication. Only the guest
        // writer yields; the host GL thread and callback never wait here.
        const unsigned queued=(capacity-room+n)/channels;
        const unsigned burst=callbackFrames.load(std::memory_order_relaxed);
        const unsigned wait=playing && stream && !disconnected.load()
            ? pcmWaitUs(queued,hz,reserve.update(hz,burst,silent.load(std::memory_order_relaxed),n/channels)) : 0;
        if(++writes%128==0 || (!reported && audible.load()!=0)){
            reported=audible.load()!=0;
            __android_log_print(ANDROID_LOG_INFO,"ArtAudio",
                "writes=%u consumed=%u nonzero=%u padded=%u dropped=%u queued_frames=%u callback=%u extra=%u wait_us=%u",
                writes,consumed.load(),audible.load(),silent.load(),dropped,queued,burst,reserve.extra,wait);
        }
        return wait;
    }
};
thread_local std::unordered_map<uint32_t,std::unique_ptr<Output>> tracks;
}
extern "C" void art_pcm_open(uint32_t id,int hz,int mask,int format){
    auto s=std::make_unique<Output>();
    s->hz=hz;s->channels=(mask==12 || mask==3)?2:1;s->format=format;
    tracks[id]=std::move(s);
}
extern "C" void art_pcm_control(uint32_t id,int event){
    auto it=tracks.find(id);
    if(it==tracks.end())return;
    auto& s=*it->second;
    switch(event){
        case 1: s.playing=true;s.start();break;
        case 2: s.playing=false;s.close();break;
        case 3: s.playing=false;s.close();[[fallthrough]];
        case 4: if(!s.playing)s.head.store(s.tail.load());break;
        case 5: tracks.erase(it);break;
    }
}
extern "C" uint32_t art_pcm_write(uint32_t id,const uint8_t* bytes,size_t count){
    auto it=tracks.find(id);
    return it==tracks.end()?0:it->second->write(bytes,count);
}
extern "C" void art_pcm_suspend(){
    for(auto& pair:tracks)art_pcm_control(pair.first,2);
}

extern "C" void art_pcm_reset(){ tracks.clear(); }
extern "C" void art_audio_log(const char* msg,size_t n){
    __android_log_print(ANDROID_LOG_INFO,"RDHost","%.*s",int(std::min<size_t>(4096,n)),msg);
}
