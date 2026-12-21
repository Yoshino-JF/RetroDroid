#pragma once
#include <algorithm>
#include <cstdint>
#include <cstring>
#include <vector>

// The stock Flash text renderer updates a single-channel coverage atlas.
// Keep normalized UVs, positions and advances intact, reconstruct coverage only.
// Horizontal and vertical phases are +/- 1/4 texel around each original centre.
struct GlyphAtlas {
    static constexpr int W=1024,H=512;
    std::vector<uint8_t> original,alpha;
    std::vector<int16_t> rows;
    struct Range {int start,end;};
    static int cubic(int a,int b,int c,int d){
        return -9*a+111*b+29*c-3*d;
    }
    static uint8_t coverage(int scaled){
        int a=std::clamp((scaled+4096)/8192,0,255);
        // Symmetric, bounded contrast curve. Pure backgrounds remain transparent.
        return uint8_t(a+(a-128)*std::min(a,255-a)/256);
    }
    Range update(const uint8_t* src,int x,int y,int w,int h,int stride){
        bool fresh=original.empty();
        if(fresh){
            original.resize(W*H);
            rows.resize(W*H*2);
            alpha.resize(W*H*4);
        }
        int lo=H,hi=0;
        for(int j=y;j<y+h;++j,src+=stride){
            auto dst=original.data()+W*j;
            if(!fresh && !std::memcmp(dst+x,src,w))continue;
            std::memcpy(dst+x,src,w);
            lo=std::min(lo,j);hi=j+1;
            auto out=rows.data()+2*W*j;
            for(int i=0;i<W;++i){
                int a=dst[std::max(0,i-2)],b=dst[std::max(0,i-1)],c=dst[i];
                int d=dst[std::min(W-1,i+1)],e=dst[std::min(W-1,i+2)];
                // Full coverage reaches 32640 and cubic overshoot can exceed int16.
                out[i*2]=int16_t(cubic(d,c,b,a)/2);
                out[i*2+1]=int16_t(cubic(b,c,d,e)/2);
            }
        }
        if(lo>=hi)return {0,0};
        lo=std::max(0,lo-2);hi=std::min(H,hi+2);
        auto row=[&](int j){return rows.data()+2*W*std::clamp(j,0,H-1);};
        for(int j=lo;j<hi;++j){
            const auto a=row(j-2),b=row(j-1),c=row(j),d=row(j+1),e=row(j+2);
            auto dst=alpha.data()+j*4*W;
            for(int i=0;i<2*W;++i){
                dst[i]=coverage(cubic(d[i],c[i],b[i],a[i]));
                dst[2*W+i]=coverage(cubic(b[i],c[i],d[i],e[i]));
            }
        }
        return {lo*2,hi*2};
    }
};
