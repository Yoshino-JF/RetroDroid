// Host regression for GLES state that survives a window swap. Use the
// GLES2 and KHR directories from the NDK as the only extra headers.
#include <algorithm>
#include <array>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <string_view>
#include <unordered_map>
#include <GLES2/gl2.h>
using Rect=std::array<int,4>;
static Rect viewport,scissor;
static constexpr unsigned capacity=1<<22;
struct GL {
    using Rect=::Rect;
    unsigned framebuffer=0;
    int logicalW=854,logicalH=480,width=1564,height=720;
    Rect viewport={0,0,854,480},scissor=viewport;
    std::string error;
    void applyRect(const Rect& r,bool view){
        if(r!=Rect{0,0,854,480})std::abort();
        (view ? ::viewport : ::scissor)={0,0,width,height};
    }
};
#define __android_log_print(...) ((void)0)
#define glViewport(x,y,w,h) (viewport=Rect{x,y,w,h})
#define glScissor(x,y,w,h) (scissor=Rect{x,y,w,h})
#define glGetIntegerv(...) std::abort()
static bool clipped=false,masked=false,failLarge=false;
static int storage=0,allocations=0;
static GLuint bound=0;
#define glGetBooleanv(k,p) std::fill_n(p,4,masked?GL_FALSE:GL_TRUE)
#define glGetFloatv(...) std::abort()
#define glIsEnabled(...) clipped
#define glEnable(...) std::abort()
#define glDisable(...) std::abort()
#define glColorMask(...) std::abort()
#define glClearColor(...) std::abort()
#define glClear(...) std::abort()
#define glBindTexture(k,v) (bound=(v))
#define glBindRenderbuffer(...) std::abort()
#define glTexImage2D(t,l,f,w,h,...) (storage=(w),++allocations)
#define glRenderbufferStorage(...) std::abort()
#define glCheckFramebufferStatus(...) (failLarge && storage>1024 ? 0 : GL_FRAMEBUFFER_COMPLETE)
#define glGetError() GL_NO_ERROR
#include "../../../../native/compat/art_display.h"

int main(){
    GL gl;
    art_display::Display d;
    d.limit=8192;
    unsigned failures=0;
    auto start=[&]{d.begin(true);d.firstWindowWrite=false;};
    auto use=[&](unsigned program){d.track(gl,"glUseProgram",&program,nullptr);};
    auto check=[&](const char* label,int w){
        if(viewport[2]!=w || scissor[2]!=w){
            std::printf("FAIL %s wanted %d got %d/%d\n",label,w,viewport[2],scissor[2]);
            ++failures;
        }
    };
    auto draw=[&](const char* name,int w){
        const unsigned args[]={GL_TRIANGLES,6,GL_UNSIGNED_SHORT,0x100000};
        d.before(gl,"glDrawElements",args);
        check(name,w);
    };
    auto projection=[&]{
        float m[16]={1,0,0,0,0,2,0,0,0,0,-1.001f,-1,2,3,4,0};
        if(!d.matrix(gl,m,3))std::abort();
    };
    start();use(7);projection();draw("first perspective",1564);
    use(9);draw("centered HUD",1281);
    d.finish(gl);check("window after HUD",1564);
    draw("still HUD",1281);
    start();use(7);draw("unchanged camera",1564);
    float ortho[16]={1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1};
    d.matrix(gl,ortho,3);draw("orthographic replacement",1281);
    projection();draw("perspective replacement",1564);
    unsigned array[]={2,2};
    d.track(gl,"glUniformMatrix4fv",array,nullptr);draw("array replacement",1281);
    projection();d.resetWindow();draw("window replacement",1281);
    projection();
    unsigned program=7;
    d.track(gl,"glLinkProgram",&program,nullptr);draw("relink",1281);
    start();use(20);
    auto& t=d.targets[3];t.color=31;t.depth=41;t.baseW=640;t.baseH=360;
    d.textures[0]=31;d.scene=true;
    draw("fresh composite",1564);
    start();draw("same scene texture",1564);
    use(21);draw("different shader with stale texture",1281);
    use(20);d.track(gl,"glDeleteProgram",&d.program,nullptr);
    draw("deleted shader",1281);
    gl.framebuffer=4;
    auto& menu=d.targets[4];
    menu.color=33;d.colors[33]={GL_RGBA,GL_UNSIGNED_BYTE,1024,1024};
    d.noteText(gl);
    if(d.textTarget(gl,menu,false) || allocations)return 1;
    clipped=true;
    if(d.textTarget(gl,menu,true) || allocations)return 1;
    clipped=false;masked=true;
    if(d.textTarget(gl,menu,true) || allocations)return 1;
    masked=false;
    if(!d.textTarget(gl,menu,true) || storage!=2048 || bound!=31 || allocations!=1)return 1;
    check("offscreen menu viewport and clip",1708);
    if(!d.textTarget(gl,menu,true) || allocations!=1)return 1;
    d.colors[33]={GL_RGBA,GL_UNSIGNED_BYTE,1024,1024};
    if(d.textTarget(gl,menu,true))return 1;
    d.noteText(gl);failLarge=true;
    if(d.textTarget(gl,menu,true) || storage!=1024 || bound!=31 || allocations!=3 || !gl.error.empty())return 1;
    if(d.textTarget(gl,menu,true) || allocations!=3)return 1;
    std::puts("PASS menu target, partial clears, one allocation, binding and size fallback");
    if(failures)return 1;
    std::puts("PASS direct and texture reuse, HUD, projection replacement and program lifecycle");
}
