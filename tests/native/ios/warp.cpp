#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <stdexcept>
#include <string>
#include <vector>
#include <EGL/egl.h>
#include "../angle-display.h"
#include "draw.h"

static void check(bool ok,const char* message){
    if(!ok)throw std::runtime_error(message);
}

int main(int argc,char** argv) try {
    check(argc==2,"expected frame file");
    std::ifstream file(argv[1],std::ios::binary);
    check(file.good(),"no frame file");
    auto display=displayForTest();
    check(eglInitialize(display,nullptr,nullptr),"EGL init");
    EGLint configAttrs[]={EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,
        EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,EGL_NONE};
    EGLConfig cfg;
    EGLint found;
    check(eglChooseConfig(display,configAttrs,&cfg,1,&found) && found==1,"EGL config");
    EGLint contextAttrs[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    auto context=eglCreateContext(display,cfg,EGL_NO_CONTEXT,contextAttrs);
    check(context!=EGL_NO_CONTEXT,"EGL context");
    size_t pixels=0;
    for(int frame=0;frame<20;frame++){
        U32 head[3]={};
        file.read(reinterpret_cast<char*>(head),sizeof(head));
        width=head[0];height=head[1];submitted=0;
        check(file.good() && width && height && width<=2624 && height<=2624 && head[2]==36,"frame header");
        Rect list[36];
        file.read(reinterpret_cast<char*>(list),sizeof(list));
        check(file.good(),"short draw list");
        EGLint dims[]={EGL_WIDTH,(int)width,EGL_HEIGHT,(int)height,EGL_NONE};
        auto surface=eglCreatePbufferSurface(display,cfg,dims);
        check(surface!=EGL_NO_SURFACE && eglMakeCurrent(display,surface,surface,context),"EGL surface");
        if(!frame){
            std::string renderer=(const char*)glGetString(GL_RENDERER);
            check(renderer.find("Basic Render")!=std::string::npos || renderer.find("WARP")!=std::string::npos,"not WARP");
            std::printf("renderer %s\n",renderer.c_str());
            Rect invalid={width,0,1,1,0};
            check(present(&invalid,1)==-4 && present(list,65)==-3 && !submitted,"invalid submit");
        }
        check(present(list,36)==36 && present(list,36)==-3,"submit count");
        std::vector<U32> actual(width*height),ref(width*height);
        glReadPixels(0,0,width,height,GL_RGBA,GL_UNSIGNED_BYTE,actual.data());
        check(glGetError()==GL_NO_ERROR,"read pixels");
        for(auto r:list) {
            U32 color=0xff000000u | (r.rgb>>16) | (r.rgb&0xff00) | ((r.rgb&255)<<16);
            for(U32 y=r.y;y<r.y+r.h;++y)
                std::fill_n(ref.begin()+y*width+r.x,r.w,color);
        }
        for(U32 y=0;y<height;++y)
            check(std::equal(ref.begin()+y*width,ref.begin()+(y+1)*width,
                             actual.begin()+(height-1-y)*width),"pixel mismatch");
        pixels+=actual.size();
        check(eglMakeCurrent(display,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT) &&
              eglDestroySurface(display,surface),"release surface");
    }
    check(file.peek()==std::char_traits<char>::eof(),"unexpected frames");
    check(eglDestroyContext(display,context) && eglTerminate(display),"EGL cleanup");
    std::printf("PASS WARP 20 surfaces, %zu RGBA pixels matched\n",pixels);
    return 0;
} catch(const std::exception& error) {
    std::fprintf(stderr,"FAIL %s\n",error.what());
    return 1;
}
