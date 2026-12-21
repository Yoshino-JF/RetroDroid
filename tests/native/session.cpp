#include "cpu.h"
#include <array>
#include <cstring>
#include <memory>
#include <vector>

// Original ARMv7 test program. No game binary or captured memory is linked.
extern "C" int rd_session_test() {
    constexpr uint32_t base=0x20000;
    std::vector<uint8_t> mem(0x22000);
    // A Thumb loop changes memory every iteration, calls an ARM import via BLX,
    // then returns to a Thumb caller and branches to the scheduler in ARM mode.
    const uint16_t code[]={
        0x2000, // movs r0,#0
        0x3001, // adds r0,#1
        0x6008, // str r0,[r1]
        0x280b, // cmp r0,#11
        0xd1fb, // bne base+2
        0x4790, // blx r2
        0x3001, // adds r0,#1
        0x4718  // bx r3
    };
    std::memcpy(mem.data()+base,code,sizeof code);
    const uint32_t arm[]={0xe2800007,0xe12fff12}; // add r0,#7; bx r2
    std::memcpy(mem.data()+base+32,arm,sizeof arm);
    const uint16_t bad[]={0xdfad,0x4770};
    std::memcpy(mem.data()+base+64,bad,sizeof bad);
    auto c=std::unique_ptr<rd_cpu,decltype(&rd_destroy)>(
        rd_create_live(mem.data(),mem.size(),base,base+128),rd_destroy);
    if(!c)return 1;
    for(unsigned pass=0;pass<2;pass++){
        rd_state s{};
        s.r[1]=base+4096;s.r[2]=0x10004;s.r[3]=0x1fff0;s.r[15]=base;s.cpsr=0x30;
        s.s[17]=0x40600000;
        unsigned pauses=0;
        for(;;){
            int result=rd_run(c.get(),&s,pass?1000:1);
            if(result==RD_HOST)break;
            if(result!=RD_BUDGET || !rd_ticks(c.get()) || ++pauses>32)return 2;
            if(s.r[0]>11 || mem[base+4096]!=s.r[0])return 3;
        }
        if((!pass && pauses<2) || s.r[15]!=0x10004 || s.r[14]!=base+13 ||
            s.r[0]!=11 || (s.cpsr&32) || s.s[17]!=0x40600000)return 4;
        // Emulate a host function, returning via LR.
        s.r[0]*=2;s.r[15]=s.r[14]&~1u;s.cpsr|=32;
        if(rd_run(c.get(),&s,64)!=RD_HOST || s.r[15]!=0x1fff0 || s.r[0]!=23)return 5;
    }
    rd_state s{};
    s.r[15]=base+32;s.r[2]=0x10009;s.cpsr=0x10;
    if(rd_run(c.get(),&s,64)!=RD_HOST || s.r[15]!=0x10008 || s.r[0]!=7 || !(s.cpsr&32))return 6;
    s.r[15]=base+64;
    if(rd_run(c.get(),&s,64)!=RD_UNSUPPORTED)return 7;
    s.r[15]=0x10002;
    if(rd_run(c.get(),&s,64)!=RD_FAULT)return 8;
    s.r[15]=base+128;
    if(rd_run(c.get(),&s,64)!=RD_FAULT || rd_ticks(c.get()))return 9;
    s.r[15]=base+2;s.cpsr=0x10;
    if(rd_run(c.get(),&s,64)!=RD_INVALID)return 10;
    return 0;
}
