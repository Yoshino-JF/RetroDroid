// Built only for the Windows desktop diagnostic. The staged renderer is the
// existing preview GL dispatcher, without its game loop or HUD hooks.
#include <cstdlib>
#include <stdexcept>
#include <EGL/egl.h>
#include "../../tests/native/angle-display.h"
#include "staged_gl.h"

extern "C" void* compat_open(int width,int height) noexcept {
    try {
        auto ctx=std::make_unique<GL>();
        ctx->logicalW=ctx->width=width;
        ctx->logicalH=ctx->height=height;
        ctx->init();
        std::printf("GLES %dx%d renderer=%s\n",width,height,glGetString(GL_RENDERER));
        return ctx.release();
    } catch(const std::exception& e) {
        std::fprintf(stderr,"compat EGL: %s\n",e.what());
        return nullptr;
    }
}
extern "C" int compat_pixels(void* ctx,unsigned char* out,size_t len) noexcept {
    auto& gl=*static_cast<GL*>(ctx);
    if(!gl.error.empty()){
        std::fprintf(stderr,"compat GL: %s\n",gl.error.c_str());
        return 0;
    }
    if(len!=4ULL*gl.width*gl.height || gl.framebuffer || !gl.draws)return 0;
    glReadPixels(0,0,gl.width,gl.height,GL_RGBA,GL_UNSIGNED_BYTE,out);
    gl.draws=0; // Each later read requires a new guest draw.
    return glGetError()==GL_NO_ERROR;
}
extern "C" void compat_drop(void* ctx) noexcept {delete static_cast<GL*>(ctx);}
