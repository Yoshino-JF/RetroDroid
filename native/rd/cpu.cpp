#include "cpu.h"
#include <algorithm>
#include <array>
#include <cstring>
#include <memory>
#include <optional>
#if defined(RD_TRACE_JIT)
#include <cstdlib>
#endif
#include <dynarmic/interface/A32/a32.h>
#include <dynarmic/interface/A32/config.h>
#if (defined(RD_GLYPH_STUDY) && defined(_WIN32)) || defined(RD_GLYPH_PHONE)
#include "glyph-study.h"
#endif

using namespace Dynarmic;
using Config=A32::UserConfig;
struct rd_cpu final : A32::UserCallbacks {
    uint8_t* memory;
    uint32_t size, stop;
    const uint8_t* valid;
    uint64_t remaining=0;
    uint64_t elapsed=0;
    uint32_t begin=0,end=0,trap=0;
    bool live=false;
#if defined(RD_COMPARE_PROBE) || defined(RD_SHORT_COMPARE)
    std::array<uint8_t,(0x1f000-0x10000)/4> compareSlots{};
#if defined(RD_COMPARE_PROBE)
    uint64_t compareCount=0;
#endif
    // A pure import can return through the SVC dispatcher without committing
    // the entire CPU state to the outer scheduler. Leave all misses untouched.
    bool compareImport(uint32_t pc){
        if(pc<0x10000 || pc>=0x1f000 || (pc&3) || !remaining)return false;
        const auto kind=compareSlots[(pc-0x10000)/4];
        if(!kind)return false;
        auto& r=jit->Regs();
        const uint32_t lr=r[14],dest=lr&~1u;
        if(dest<begin || dest>=end || (!(lr&1) && (dest&3)))return false;
        const auto flags=jit->Cpsr();
        if(flags&0x0600fc00)return false;
        const bool fold=kind>=3;
        const uint32_t count=(kind&1)?UINT32_MAX:r[2];
        constexpr uint32_t limit=256;
        const uint32_t bound=std::min(limit,count);
        auto lower=[](uint8_t x){return x>='A' && x<='Z'?x+32:int(x);};
        int result=0;
        for(uint32_t i=0;i<bound;i++){
            // Reject aliases, wraparound and crossing the guest boundary.
            // The original masked guest-memory reader handles those cases.
            if(r[0]>=size-i || r[1]>=size-i)return false;
            const auto a=memory[r[0]+i],b=memory[r[1]+i];
            result=fold?lower(a)-lower(b):int(a)-int(b);
            if(result || !a)break;
            if(i+1==limit && count>limit)return false;
        }
        r[0]=uint32_t(result);
        r[15]=dest;
        jit->SetCpsr((flags&~32u)|((lr&1)<<5));
#if defined(RD_COMPARE_PROBE)
        ++compareCount;
#endif
        return true;
    }
#endif
    int result=RD_BUDGET;
    using Pages=std::array<uint8_t*,Config::NUM_PAGE_TABLE_ENTRIES>;
    std::unique_ptr<Pages> pages;
    std::unique_ptr<A32::Jit> jit;

    rd_cpu(uint8_t* m,uint32_t n,uint32_t end,const uint8_t* v):memory(m),size(n),stop(end),valid(v) {
        Config cfg{};
        cfg.callbacks=this;
        cfg.arch_version=A32::ArchVersion::v7;
        // ARM64 supports up to 128 MiB. Only the live session translates a
        // complete game. Bounded instruction replays keep their small cache.
        std::size_t cacheMiB=valid?16:128;
#if defined(RD_TRACE_JIT) && defined(_WIN32)
        if(const char* setting=std::getenv("RD_JIT_MIB")){
            const auto n=std::strtoul(setting,nullptr,10);
            if(n!=16 && n!=32 && n!=64 && n!=128)std::abort();
            cacheMiB=n;
        }
#endif
        cfg.code_cache_size=cacheMiB*1024*1024;
        cfg.check_halt_on_memory_access=true;
        if(!valid){
            pages=std::make_unique<Pages>();
            for(size_t i=0;i<(n>>Config::PAGE_BITS);++i)
                (*pages)[i]=m+(i<<Config::PAGE_BITS);
            cfg.page_table=pages.get();
            cfg.detect_misaligned_access_via_page_table=16|32|64;
            cfg.only_detect_misalignment_via_page_table_on_page_boundary=true;
        }
        jit=std::make_unique<A32::Jit>(cfg);
    }
    void halt(int code){
        if(result==RD_BUDGET)result=code;
        jit->HaltExecution();
    }
    static bool host_slot(uint32_t a){
        return (!(a&3) && a>=0x10000 && a<0x1f000) || a==0x1fff0 || a==0x1ffe0;
    }
    bool allowed(uint32_t a,uint32_t len) const {
        return a<=size-len && (!valid || (valid[a/32] && valid[(a+len-1)/32]));
    }
    template<class T>T read(uint32_t a){
        T value{};
        if(allowed(a,sizeof(T)))std::memcpy(&value,memory+a,sizeof(T));
        else halt(RD_FAULT);
        return value;
    }
    template<class T>void write(uint32_t a,T value){
        if(allowed(a,sizeof(T)))std::memcpy(memory+a,&value,sizeof(T));
        else halt(RD_FAULT);
    }
    // A fetch-only Thumb SVC at the end of a window. Guest bytes remain unchanged.
    std::optional<uint32_t> MemoryReadCode(uint32_t a) override {
        if((a&3) || a>size-4)return std::nullopt;
        if(live){
            // Same word decodes as ARM SVC #0xdfad or Thumb SVC #0xad.
            if(host_slot(a))return 0xef00dfad;
            if(a<begin || a>=end)return std::nullopt;
            return read<uint32_t>(a);
        }
        uint32_t word=0;
        if(allowed(a,4))std::memcpy(&word,memory+a,4);
        else if((stop&~3u)!=a)return std::nullopt;
        if((stop&~3u)==a){
            const auto shift=(stop&2)*8;
            word=(word&~(0xffffu<<shift))|(0xdfadu<<shift);
        }
        return word;
    }
    uint8_t MemoryRead8(uint32_t a) override{return read<uint8_t>(a);}
    uint16_t MemoryRead16(uint32_t a) override{return read<uint16_t>(a);}
    uint32_t MemoryRead32(uint32_t a) override{return read<uint32_t>(a);}
    uint64_t MemoryRead64(uint32_t a) override{return read<uint64_t>(a);}
    void MemoryWrite8(uint32_t a,uint8_t v) override{write(a,v);}
    void MemoryWrite16(uint32_t a,uint16_t v) override{write(a,v);}
    void MemoryWrite32(uint32_t a,uint32_t v) override{write(a,v);}
    void MemoryWrite64(uint32_t a,uint64_t v) override{write(a,v);}
    void InterpreterFallback(uint32_t,size_t) override{halt(RD_UNSUPPORTED);}
#if (defined(RD_GLYPH_STUDY) && defined(_WIN32)) || defined(RD_GLYPH_PHONE)
    bool glyphEnabled=false;
    bool PreCodeReadHook(bool thumb,uint32_t pc,A32::IREmitter& ir) override{
        return !glyphEnabled || !live || !thumb || glyphstudy::translate(pc,ir,memory,size);
    }
    void PreCodeTranslationHook(bool thumb,uint32_t pc,A32::IREmitter& ir) override{
        if(glyphEnabled && live && thumb)glyphstudy::observe(pc,ir,memory,size);
    }
#endif
    void ExceptionRaised(uint32_t,A32::Exception) override{halt(RD_FAULT);}
    void CallSVC(uint32_t op) override{
        if(live){
            const bool thumb=(jit->Cpsr()&32)!=0;
            trap=jit->Regs()[15]-(thumb?2:4);
#if defined(RD_COMPARE_PROBE) || defined(RD_SHORT_COMPARE)
            if(op==(thumb?0xad:0xdfad) && compareImport(trap))return;
#endif
            halt(host_slot(trap) && op==(thumb?0xad:0xdfad) ? RD_HOST : RD_UNSUPPORTED);
            return;
        }
        halt(op==0xad && jit->Regs()[15]==stop+2 ? RD_STOP : RD_UNSUPPORTED);
    }
    void AddTicks(uint64_t n) override{elapsed+=n;remaining-=std::min(remaining,n);}
    uint64_t GetTicksRemaining() override{return remaining;}
};
static_assert(sizeof(rd_state)==82*4);
rd_cpu* rd_create(uint8_t* m,uint32_t n,uint32_t end,const uint8_t* v){
    if(!m || n<4096 || (n&4095) || (end&1) || end>=n)return nullptr;
    try{return new rd_cpu(m,n,end,v);}catch(...){return nullptr;}
}
rd_cpu* rd_create_live(uint8_t* m,uint32_t n,uint32_t lo,uint32_t hi){
    if(!m || (n&4095) || lo<0x20000 || lo>=hi || hi>n || ((lo|hi)&3))return nullptr;
    try{
        auto c=std::make_unique<rd_cpu>(m,n,0,nullptr);
        c->live=true;c->begin=lo;c->end=hi;
#if (defined(RD_GLYPH_STUDY) && defined(_WIN32)) || defined(RD_GLYPH_PHONE)
        // A second emulator on this thread must not replace callbacks or
        // a scratch page still in use by the first one.
        c->glyphEnabled=!glyphstudy::owner && glyphstudy::reset(m,n,lo,hi);
        if(c->glyphEnabled)glyphstudy::owner=c.get();
#endif
        return c.release();
    }catch(...){return nullptr;}
}
uint64_t rd_ticks(const rd_cpu* c){return c?c->elapsed:0;}
#if defined(RD_COMPARE_PROBE) || defined(RD_SHORT_COMPARE)
int rd_bind_compare(rd_cpu* c,uint32_t slot,uint32_t kind){
    if(!c || !c->live || slot<0x10000 || slot>=0x1f000 || (slot&3) || kind<1 || kind>4)return 0;
    auto& binding=c->compareSlots[(slot-0x10000)/4];
    if(binding && binding!=kind)return 0;
    binding=uint8_t(kind);
    return 1;
}
#endif
#if defined(RD_COMPARE_PROBE)
uint64_t rd_compare_count(const rd_cpu* c){return c?c->compareCount:0;}
#endif
int rd_run(rd_cpu* c,rd_state* s,uint32_t ticks){
    if(c)c->elapsed=0;
    if(!c || !s || !ticks || s->r[15]>=c->size || (s->cpsr&0x0100021f)!=0x10)return RD_INVALID;
#if (defined(RD_GLYPH_STUDY) && defined(_WIN32)) || defined(RD_GLYPH_PHONE)
    if(c->glyphEnabled && glyphstudy::owner!=c)return RD_INVALID;
#endif
    const bool thumb=(s->cpsr&32)!=0;
    if((s->r[15]&(thumb?1:3)) || (!thumb && (s->cpsr&0x0600fc00)) ||
       (!c->live && !thumb))return RD_INVALID;
    if(c->live && (s->r[15]<c->begin || s->r[15]>=c->end)){
        return c->host_slot(s->r[15]) ? RD_HOST : RD_FAULT;
    }
    try {
        auto& j=*c->jit;
        j.Reset();
        c->remaining=ticks;
        c->result=RD_BUDGET;
        std::copy_n(s->r,16,j.Regs().begin());
        std::copy_n(s->s,64,j.ExtRegs().begin());
        j.SetCpsr(s->cpsr);
        j.SetFpscr(s->fpscr);
        const auto reason=j.Run();
        if(c->result==RD_BUDGET && (uint32_t(reason)!=0 || !c->elapsed))return RD_FAULT;
        if(c->result!=RD_STOP && c->result!=RD_BUDGET && c->result!=RD_HOST)return c->result;
        std::copy_n(j.Regs().begin(),16,s->r);
        std::copy_n(j.ExtRegs().begin(),64,s->s);
        if(c->result==RD_STOP)s->r[15]=c->stop;
        if(c->result==RD_HOST)s->r[15]=c->trap;
        s->cpsr=j.Cpsr();
        s->fpscr=j.Fpscr();
#if defined(RD_COMPARE_PROBE) || defined(RD_SHORT_COMPARE) || defined(RD_BOUNDARY_ONLY)
        // A budget stop at a synthetic import PC precedes its one-instruction
        // SVC. The outer scheduler handles this PC directly, so the JIT will
        // never fetch the SVC. Commit the same host exit and cycle exactly once.
        if(c->live && c->result==RD_BUDGET && rd_cpu::host_slot(s->r[15])){
            c->AddTicks(1);
            c->result=RD_HOST;
        }
#endif
        return c->result;
    }catch(...){return RD_FAULT;}
}
void rd_destroy(rd_cpu* cpu){
#if (defined(RD_GLYPH_STUDY) && defined(_WIN32)) || defined(RD_GLYPH_PHONE)
    if(cpu && cpu->glyphEnabled)glyphstudy::release(cpu);
#endif
    delete cpu;
}
