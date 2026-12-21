#include "cpu.h"
#include "warm.h"
#include <cassert>
#include <cstdio>
#include <cstring>
#include <thread>
#include <vector>

// Exercise the real translation entry with a tiny, independent Thumb program.
// If prewarming entered it, the store would change guest memory.
int main(){
    constexpr uint32_t pc=0x100000;
    constexpr uint64_t key=(1ull<<32)|pc;
    std::vector<uint8_t> memory(pc+4096);
    const uint16_t code[]={0x2007,0x6008,0x4718}; // movs r0,#7 / str r0,[r1] / bx r3
    std::memcpy(memory.data()+pc,code,sizeof code);
    const auto original=memory;
    for(int attempt=0;attempt<2;attempt++){
        assert(rdwarm::slice(750)==-1);
        auto* cpu=rd_create_live(memory.data(),memory.size(),pc,pc+8);
        assert(cpu);
        auto& b=rdwarm::active;
        assert(b.cursor==0 && b.owner && b.compile);
        std::thread other([]{assert(rdwarm::slice(750)==-1);});
        other.join();
        assert(b.compile(b.owner,key+1)==-2);
        assert(b.compile(b.owner,key+8)==-2);
        assert(b.compile(b.owner,key|(1ull<<34))==-2);
        assert(b.compile(b.owner,key)==1);
        assert(b.compile(b.owner,key)==256);
        assert(memory==original && rd_ticks(cpu)==0);
        rd_state s{};
        s.cpsr=0x30;s.r[1]=pc+32;s.r[3]=0x1fff0;s.r[15]=pc;
        assert(rd_run(cpu,&s,64)==RD_HOST);
        assert(s.r[0]==7 && memory[pc+32]==7 && rd_ticks(cpu)>0);
        rd_destroy(cpu);
        assert(rdwarm::slice(750)==-1);
        memory[pc+32]=0;
    }
    std::puts("PASS warm compile without execution, cache hit, invalid keys, thread isolation and teardown");
}
