#define RD_GLES_STATS
#include "GlesBackend.h"
#include <cstdlib>
#include <thread>
#include <climits>
using namespace rd::gles;
static void check(bool value){if(!value)std::abort();}
int main(){
    for(int extent:{589,720,1280,2436}){
        auto edge=[&](int64_t x){return pixel(x,extent,800);};
        for(int i=-800;i<800;i++){
            auto a=project(i,1,edge),b=project(i+1,1,edge);
            check(a.start+a.size==b.start && a.size>=0 && edge(-i)==-edge(i));
        }
        check(project(0,800,edge).size==extent);
        check(project(INT32_MAX,1,edge).size>=0);
    }
    check(pixel(-1,1,2)==-1 && pixel(1,1,2)==1);
    Window w;
    w.call("glDrawArrays",10);w.call("glDrawElements",20);
    w.call("glTexSubImage2D",30);w.call("glEnable",5);
    w.swap(12,true);w.swap(7,false);
    int reports=0;
    for(int i=1;i<=120;i++){
        w.end([&](const Window& data){
            check(i==120 && data.calls==4 && data.draws==2 && data.uploads==1);
            check(data.submitNs==65 && data.maxSwapNs==12 && data.swapNs==19 && data.failed==1);
            ++reports;
        });
    }
    check(reports==1 && !w.units && !w.calls && !w.maxSwapNs);
    std::thread worker([]{
        {Call call{"glDrawArrays"};}
        check(present([]{return true;}));
        check(submission.draws==1 && presentation.swaps==1);
    });
    worker.join();
    check(!submission.calls && !presentation.swaps);
    int count=0;
    {Call call{"glDrawElements"};}
    check(!present([&]{++count;return false;}));
    check(count==1 && submission.draws==1 && !submission.swaps && !presentation.calls && presentation.failed==1);
}
