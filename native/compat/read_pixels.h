#pragma once
#include <GLES2/gl2.h>
#include <cstdint>

// Diagnostic contexts expose only ES2 pack alignment, never row skips or a
// pixel pack buffer. Keep the caller's FBO bound, including offscreen FBOs.
static GLenum readRgba8(GLint x,GLint y,unsigned w,unsigned h,void* dst,unsigned n) {
    if(!dst || !w || !h || w>4096 || h>4096 || n>65532 || n!=4*w*h ||
       int64_t(x)+w>INT32_MAX || int64_t(y)+h>INT32_MAX)return GL_INVALID_VALUE;
    GLint pack=0;
    glGetIntegerv(GL_PACK_ALIGNMENT,&pack);
    if(pack!=1 && pack!=2 && pack!=4 && pack!=8)return GL_INVALID_OPERATION;
    glPixelStorei(GL_PACK_ALIGNMENT,1);
    glReadPixels(x,y,w,h,GL_RGBA,GL_UNSIGNED_BYTE,dst);
    glPixelStorei(GL_PACK_ALIGNMENT,pack);
    return glGetError();
}
