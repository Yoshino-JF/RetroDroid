#include "cpu.h"
#include <algorithm>
#include <array>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iostream>
#include <memory>
#include <sstream>
#include <stdexcept>
#include <vector>
using Bytes=std::array<uint8_t,32>;
struct Chunk { uint32_t base; Bytes before,after; };
constexpr uint32_t size=512u<<20;
static void require(bool b,const char* msg){if(!b)throw std::runtime_error(msg);}
static Bytes parse(std::string s){
    require(s.size()==64 && s.find_first_not_of("0123456789abcdef")==s.npos,"invalid chunk");
    Bytes b{};
    for(unsigned i=0;i<32;i++)b[i]=std::stoul(s.substr(i*2,2),nullptr,16);
    return b;
}
static void state(std::istream& in,rd_state& s){
    for(auto& r:s.r)in>>r;
    for(auto& r:s.s)in>>r;
    in>>s.cpsr>>s.fpscr;
    require(in.good() && s.r[15]<size,"invalid state");
}
static void compare(const rd_state& actual,const rd_state& expected){
    uint32_t got[82],want[82];
    std::memcpy(got,&actual,sizeof got);std::memcpy(want,&expected,sizeof want);
    for(int i=0;i<82;i++)if(got[i]!=want[i]){
        std::fprintf(stderr,"field=%d got=%08x want=%08x ",i,got[i],want[i]);
        throw std::runtime_error("state mismatch");
    }
}
using Core=std::unique_ptr<rd_cpu,decltype(&rd_destroy)>;
extern "C" int rd_session_test();
static void selftest(){
    if(int rc=rd_session_test())throw std::runtime_error("session check "+std::to_string(rc));
    std::cerr<<"PASS budget resume, memory, ARM/Thumb host calls and exits\n";
    std::array<uint8_t,4096> mem{};
    rd_state s{};s.cpsr=0x30;
    require(!rd_create(mem.data(),4095,4,nullptr),"unaligned size");
    require(!rd_create(mem.data(),4096,3,nullptr),"odd exit");
    auto core=[&](){return Core(rd_create(mem.data(),4096,4,nullptr),rd_destroy);};
    // movs r0,#5; adds r0,#3
    mem[0]=5;mem[1]=0x20;mem[2]=3;mem[3]=0x30;
    auto c=core();
    require(rd_run(c.get(),&s,0)==RD_INVALID,"zero budget");
    require(rd_run(c.get(),&s,64)==RD_STOP && s.r[0]==8 && s.r[15]==4,"Thumb add");
    mem[0]=0xfe;mem[1]=0xe7; // b .
    c=core();s.r[15]=0;
    require(rd_run(c.get(),&s,64)==RD_BUDGET,"budget exit");
    mem[0]=8;mem[1]=0x68; // ldr r0,[r1]
    c=core();s.r[1]=4095;
    require(rd_run(c.get(),&s,64)==RD_FAULT,"cross-boundary load");
    mem[0]=1;mem[1]=0xdf;
    c=core();
    require(rd_run(c.get(),&s,64)==RD_UNSUPPORTED,"unexpected syscall");
    std::cerr<<"PASS CPU boundary checks\n";
}
int main(int argc,char**argv)try{
    selftest();
    if(argc==1)return 0;
    std::ifstream file(argv[1]);
    require(file.good(),"open fixture");
    std::unique_ptr<uint8_t,decltype(&std::free)> buf(static_cast<uint8_t*>(std::calloc(size,1)),std::free);
    require(buf!=nullptr,"allocate guest");
    std::vector<uint8_t> valid(size/32);
    int id=0,failed=0;
    std::string line;
    while(std::getline(file,line)){
        std::istringstream in(line);
        int k,blocks,ops,n;
        std::string tag;
        in>>tag>>k>>blocks>>ops>>n;
        require(in && tag=="RD1" && k>=0 && k<4 && blocks>0 && blocks<=512 && ops>0 && ops<=32768 && n>0 && n<=400,"invalid header");
        rd_state start{},end{};
        in>>std::hex;
        state(in,start);state(in,end);
        std::vector<Chunk> chunks,dirty;
        for(int i=0;i<n;i++){
            uint32_t a;std::string l,r;
            in>>a>>l>>r;
            require(in && a<size && !(a&31) && !valid[a/32],"invalid range");
            valid[a/32]=1;
            chunks.push_back({a,parse(l),parse(r)});
            if(l!=r)dirty.push_back(chunks.back());
        }
        require(!(in>>tag),"extra input");
        auto restore=[&](const auto& list){for(auto& d:list)std::memcpy(buf.get()+d.base,d.before.data(),32);};
        try{
            for(bool check:{true,false}){
                restore(chunks);
                Core c(rd_create(buf.get(),size,end.r[15],check?valid.data():nullptr),rd_destroy);
                require(c!=nullptr,"create CPU");
                auto run=[&](){
                    restore(dirty);
                    auto s=start;
                    int rc=rd_run(c.get(),&s,ops*4+64);
                    if(rc!=RD_STOP){std::fprintf(stderr,"exit=%d ",rc);throw std::runtime_error("unexpected exit");}
                    return s;
                };
                auto verify=[&](const rd_state& s){
                    compare(s,end);
                    for(auto& d:chunks)require(!std::memcmp(buf.get()+d.base,d.after.data(),32),"memory mismatch");
                };
                verify(run());
                // Compare interrupted execution with a continuous run in both memory modes.
                restore(dirty);
                auto sliced=start;
                for(int i=0;;i++){
                    const int status=rd_run(c.get(),&sliced,1);
                    if(status==RD_STOP)break;
                    if(status!=RD_BUDGET || !rd_ticks(c.get()) || i>=ops+4){
                        std::fprintf(stderr,"slice=%d status=%d pc=%x cpsr=%x ",i,status,sliced.r[15],sliced.cpsr);
                        throw std::runtime_error("resume failed");
                    }
                }
                verify(sliced);
                if(check)continue;
                const int reps=std::max(500,150000/ops);
                std::array<double,7> ns{};
                for(auto& v:ns){
                    auto t=std::chrono::steady_clock::now();
                    rd_state last{};
                    for(int j=0;j<reps;j++)last=run();
                    v=std::chrono::duration<double,std::nano>(std::chrono::steady_clock::now()-t).count()/reps;
                    verify(last);
                }
                std::sort(ns.begin(),ns.end());
                std::cout<<id<<" "<<k<<" "<<ops<<" "<<ns[3]<<"\n";
            }
        }catch(const std::exception& e){
            std::cerr<<"case "<<id<<" kind "<<k<<" "<<e.what()<<"\n";failed++;
        }
        for(auto& d:chunks){valid[d.base/32]=0;std::memset(buf.get()+d.base,0,32);}
        id++;
    }
    std::cerr<<"replay "<<id-failed<<"/"<<id<<" matched\n";
    return failed || !id;
}catch(const std::exception& e){std::cerr<<e.what()<<"\n";return 2;}
