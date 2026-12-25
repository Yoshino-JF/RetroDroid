#include "../../../../native/compat/art_screen_quad.h"
#include <cassert>
#include <cstdio>
#include <vector>

int main(){
    using art_display::ScreenQuad;
    constexpr uint32_t start=0x100000,base=start+12;
    std::vector<uint8_t> bytes(base+64);
    uint16_t indices[]={0,1,2,1,3,2};
    std::memcpy(bytes.data()+start,indices,sizeof indices);
    ScreenQuad::Vertex vertices[]={{854,20,0,0xff000000},{854,0,0,0xff000000},
                                   {0,20,0,0xff000000},{0,0,0,0xff000000}};
    auto match=[&](){
        std::memcpy(bytes.data()+base,vertices,sizeof vertices);
        return ScreenQuad::readMatte(bytes.data(),bytes.size(),start,base,base+12,854,480);
    };
    assert(match());
    for(auto& v:vertices)v.y+=460;
    assert(match());
    vertices[0].color=0xfe000000;
    assert(!match());
    vertices[0].color=0xff000000;
    vertices[1].x=853;
    assert(!match());
    vertices[1].x=854;
    vertices[1].y=vertices[3].y=0;
    assert(!match());
    vertices[1].y=vertices[3].y=473;
    assert(match());
    assert(!ScreenQuad::readMatte(bytes.data(),bytes.size()-1,start,base,base+12,854,480));
    assert(!ScreenQuad::readMatte(bytes.data(),bytes.size(),0,base,base+12,854,480));
    assert(!ScreenQuad::readMatte(bytes.data(),bytes.size(),start,0xfffffffc,base+12,854,480));
    bytes[start+1]=255;
    assert(!match());
    std::puts("PASS letterbox, animated strip, alpha, partial rectangle, full fade, guest bounds");
}
