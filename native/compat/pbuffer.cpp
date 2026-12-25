// Built only for the Windows desktop diagnostic. The staged renderer is the
// existing preview GL dispatcher, without its game loop or HUD hooks.
#include <cstdlib>
#include <cstring>
#include <stdexcept>
#include <EGL/egl.h>
#include "../../tests/native/angle-display.h"
#include "staged_gl.h"
#include "read_pixels.h"
#include "shader_queries.h"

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
    GLint pack=0;
    glGetIntegerv(GL_PACK_ALIGNMENT,&pack);
    glPixelStorei(GL_PACK_ALIGNMENT,1);
    glReadPixels(0,0,gl.width,gl.height,GL_RGBA,GL_UNSIGNED_BYTE,out);
    glPixelStorei(GL_PACK_ALIGNMENT,pack);
    gl.draws=0; // Each later read requires a new guest draw.
    return glGetError()==GL_NO_ERROR;
}
extern "C" void compat_drop(void* ctx) noexcept {delete static_cast<GL*>(ctx);}

extern "C" unsigned compat_shader_object(unsigned op,unsigned id,unsigned* result) noexcept {
    return shaderObject(op,id,*result);
}

extern "C" unsigned compat_shader_query(unsigned op,unsigned id,unsigned param,
        const char* key,unsigned char* out,unsigned* bytes) noexcept {
    return shaderQuery(op,id,param,key,out,*bytes);
}

extern "C" unsigned compat_shader_log(unsigned op,unsigned id,char* out,unsigned capacity,
        unsigned* bytes) noexcept {
    return shaderInfoLog(op,id,out,capacity,*bytes);
}

extern "C" unsigned compat_pack_alignment() noexcept {
    GLint pack=0;
    glGetIntegerv(GL_PACK_ALIGNMENT,&pack);
    return unsigned(pack);
}
extern "C" unsigned compat_read_rgba(int x,int y,unsigned w,unsigned h,void* dst,unsigned n) noexcept {
    return readRgba8(x,y,w,h,dst,n);
}

// A null destination requests the length. Copy only into a validated bridge
// slice of exactly that size; neither mapped ANGLE pointers nor GL names escape.
extern "C" unsigned compat_read_buffer(GLenum target,void* dst,unsigned len) noexcept {
    if(target!=GL_ARRAY_BUFFER && target!=GL_ELEMENT_ARRAY_BUFFER)return ~0u;
    GLint size=-1;
    glGetBufferParameteriv(target,GL_BUFFER_SIZE,&size);
    if(glGetError()!=GL_NO_ERROR || size<0 || size>(16<<20))return ~0u;
    if(!dst)return unsigned(size);
    if(len!=unsigned(size) || !len)return ~0u;
    using Map=void* (GL_APIENTRY *)(GLenum,GLintptr,GLsizeiptr,GLbitfield);
    using Unmap=GLboolean (GL_APIENTRY *)(GLenum);
    auto map=reinterpret_cast<Map>(eglGetProcAddress("glMapBufferRange"));
    auto unmap=reinterpret_cast<Unmap>(eglGetProcAddress("glUnmapBuffer"));
    if(!map || !unmap)return ~0u;
    void* p=map(target,0,len,1); // GL_MAP_READ_BIT
    if(!p)return ~0u;
    std::memcpy(dst,p,len);
    const auto ok=unmap(target);
    return glGetError()==GL_NO_ERROR && ok==GL_TRUE ? 0 : ~0u;
}
