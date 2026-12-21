#pragma once
#include <chrono>
#include <cstdint>
#include <iterator>
#if defined(__ANDROID__)
#include <jni.h>
#endif

// The renderer owns both the JIT and this thread-local binding.
namespace rdwarm {
constexpr std::uint64_t plan[]={
#include "plan.inc"
};
static_assert(std::size(plan)==3435);
struct Binding {
    void* owner;
    int (*compile)(void*,std::uint64_t);
    std::size_t cursor;
};
inline thread_local Binding active{};
constexpr int done=1<<16;
inline int slice(int budgetUs){
    auto& b=active;
    if(!b.owner || !b.compile || budgetUs<=0 || budgetUs>750)return -1;
    if(b.cursor==std::size(plan))return done;
    using Clock=std::chrono::steady_clock;
    const auto until=Clock::now()+std::chrono::microseconds(budgetUs);
    int counts=0;
    for(int n=0;n<8;++n){
        const int result=b.compile(b.owner,plan[b.cursor]);
        if(result<0)return result;
        counts+=result;
        if(++b.cursor==std::size(plan))return counts|done;
        if(Clock::now()>=until)break;
    }
    return counts;
}
}

#if defined(__ANDROID__)
extern "C" JNIEXPORT jint JNICALL
Java_local_retrodroid_lab_LiveMenu_warmSlice(JNIEnv* env,jclass,jint budgetUs){
    try{return rdwarm::slice(budgetUs);}
    catch(...){
        // Stop the session rather than resuming a half-emitted block.
        if(auto ex=env->FindClass("java/lang/IllegalStateException"))
            env->ThrowNew(ex,"JIT warm compilation failed");
        return -1;
    }
}
#endif
