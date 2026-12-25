#pragma once
#include <cstdint>
#include <cstring>

namespace art_display {
// A screen-space, opaque, solid black strip against the top or bottom
// of an already composited scene. Match geometry, not texture/program IDs.
struct ScreenQuad {
    struct Vertex { float x,y,z; uint32_t color; };
    static bool matte(const Vertex (&v)[6],int w,int h){
        const float lo=v[1].y,hi=v[0].y;
        if(w<=0 || h<=0 || !(lo>=0 && lo<hi && hi<=h && hi-lo<=h/12.f))return false;
        if(lo!=0 && hi!=h)return false;
        for(unsigned j=0;j<6;++j){
            bool right=j==0 || j==1 || j==3;
            bool high=j==0 || j==2 || j==5;
            if(v[j].x!=(right?float(w):0.f) || v[j].y!=(high?hi:lo) ||
               v[j].z!=0 || v[j].color!=0xff000000u)return false;
        }
        return true;
    }

    // The two streams point into an interleaved 16-byte client array.
    // Bounds are checked before inspection. Unrecognized input must follow
    // the regular dispatcher's validation and draw path.
    static bool readMatte(const uint8_t* memory,uint64_t limit,uint32_t index,
                          uint32_t position,uint32_t color,int w,int h){
        if(!memory || index<0x100000 || index%2 || uint64_t(index)+12>limit ||
           position<0x100000 || color<0x100000 || position%4 || color%4)return false;
        Vertex v[6];
        for(unsigned k=0;k<6;k++){
            uint16_t id;
            std::memcpy(&id,memory+index+2*k,2);
            const uint64_t off=uint64_t(id)*16;
            if(position+off+12>limit || color+off+4>limit)return false;
            std::memcpy(&v[k],memory+position+off,12);
            std::memcpy(&v[k].color,memory+color+off,4);
        }
        return matte(v,w,h);
    }
};
}
