// Link against a staged portable or memory-only CPU and fast_imports.rs.
#include "cpu.h"
#include <array>
#include <cassert>
#include <cstdio>
#include <cstring>
#include <vector>
int main(int argc,char **argv){
    assert(argc==2);
    const bool portable=std::strcmp(argv[1],"Portable")==0;
    assert(portable || std::strcmp(argv[1],"Memory")==0);
    std::vector<uint8_t> mem(4u<<20);
    const uint16_t code[]={0x47a0,0x4728}; // BLX r4 then BX r5
    std::memcpy(mem.data()+0x110000,code,sizeof code);
    auto cpu=rd_create_live(mem.data(),mem.size(),0x100000,0x200000);
    assert(cpu);
    for(unsigned k=1;k<=33;k++){
        bool expected=k<=4 || (21<=k && k<=23) ||
            (portable && ((5<=k && k<=15) || (18<=k && k<=20)));
        assert(rd_bind_compare(cpu,0x10000+4*k,k)==int(expected));
    }
    auto invoke=[&](unsigned k,unsigned a,unsigned b,unsigned c,bool hit){
        rd_state r{};
        r.cpsr=0x30;
        r.r[0]=a;r.r[1]=b;r.r[2]=c;r.r[4]=0x10000+4*k;
        r.r[5]=0x1fff0;r.r[15]=0x110000;
        assert(rd_run(cpu,&r,1000)==RD_HOST);
        assert(r.r[15]==(hit?0x1fff0:r.r[4]));
        if(!hit) assert(r.r[0]==a && r.r[1]==b && r.r[2]==c);
        return r.r[0];
    };
    assert(invoke(5,0x40000000,0x40400000,0,portable)==(portable?0x40c00000:0x40000000));
    invoke(16,0x7fc00000,0,0,false);
    invoke(17,10,0,0,false);
    assert(invoke(23,0x230000,0xab,16,true)==0x230000);
    assert(invoke(21,0x240000,0x230000,16,true)==0x240000);
    for(unsigned j=0;j<16;j++)assert(mem[0x240000+j]==0xab);
    mem[0x240000]=0xff;
    invoke(22,0x240001,0x240000,15,true);
    assert(mem[0x240001]==0xff && mem[0x240002]==0xab);
    invoke(23,mem.size()-1,0xcd,2,false);
    invoke(21,0x240000,0xffffffff,3,false);
    assert(mem.back()==0 && mem[0x240000]==0xff);
    rd_destroy(cpu);
    printf("PASS %s: slots, Thumb return, multiply, overlap, bounds, host fallback\n",argv[1]);
}
