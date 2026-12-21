#pragma once
#include <cstddef>
#include <cstdint>
#ifdef RD_HUD_PROBE
struct HudControls;
#endif

struct Live {
    void* window;
    void* user;
    // Return 0 to stop, 1 for scripted time, 2 for a live clock, 3 to suspend.
    // Low and high 32-bit words are slots 0 and 1. Zero means no change.
    // Final argument requests a temporary 60 Hz ceiling at the prison drop.
    int (*next)(void*,uint32_t,uint32_t*,uint64_t*,uint32_t);
    const char* profile=nullptr;
    void (*status)(void*,const char*)=nullptr;
    int width=800,height=480;
    bool enhanceText=false;
    const char* textures=nullptr;
    // Block only the rendering thread. A positive result retries the same frame.
    int (*resume)(void*)=nullptr;
    // Optional 60 Hz guest clock. next returns 4 for 90 Hz or 5 for 60 Hz
    // output. view receives nanoseconds before tick end, then -1 after swap.
    bool (*view)(void*,int,bool,uint32_t,int64_t)=nullptr;
    void (*swapTime)(void*,int64_t)=nullptr;
    bool parallel=false;
    int64_t (*deadline)(void*)=nullptr;
    bool (*attach)(void*)=nullptr;
    void (*detach)(void*)=nullptr;
#ifdef RD_HUD_CONTROLS
    unsigned customControls=0; // 0 original, 1 grouped, 2..4 independent sight sizes, 5 guest editor
    bool weaponGesture=false;
    uint64_t buttonSizes=0,weaponBounds=0,stickBounds=0;
    void (*saveButtonSizes)(void*,uint64_t)=nullptr;
#ifdef RD_HUD_PROBE
    void (*observeControls)(void*,const HudControls&,uint32_t,uint64_t,uint64_t)=nullptr;
#endif
#endif
#ifdef RD_LIVE_DRAW
    unsigned auditEnd=0;
#endif
};
inline bool validSurface(int w,int h){
    return w>=h && h>=320 && w<=8192 && h<=4320 && w<=3*h && int64_t(w)*h<=16777216;
}
extern "C" int render_session(const uint8_t*,size_t,const uint8_t*,size_t,uint32_t,uint32_t*,size_t,char*,size_t,Live*);
