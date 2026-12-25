#pragma once
#include <GLES2/gl2.h>
#include "frame.h"

// Each GL thread owns a surface. Exactly one synchronous callback per frame.
static _Thread_local U32 width, height, submitted;
#ifdef __ANDROID__
int rd_apple_draw(const Rect *list, U32 count, U32 height);
#endif

static int present(const Rect *list, U32 count) {
    if (!list || !count || count>RD_LIMIT || submitted) return -3;
    for (U32 i=0; i<count; ++i) {
        const Rect r=list[i];
        if (!r.w || !r.h || r.x>=width || r.y>=height ||
            r.w>width-r.x || r.h>height-r.y) return -4;
    }
    submitted=count;
#ifdef __ANDROID__
    return rd_apple_draw(list,count,height);
#else
    // Windows reference renderer for the captured, validated GLES stream.
    glDisable(GL_DITHER);
    glEnable(GL_SCISSOR_TEST);
    for (U32 i=0; i<count; ++i) {
        const Rect r=list[i];
        glScissor(r.x,height-r.y-r.h,r.w,r.h);
        glClearColor((r.rgb>>16 & 255)/255.f,(r.rgb>>8 & 255)/255.f,(r.rgb & 255)/255.f,1.f);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    glDisable(GL_SCISSOR_TEST);
    return glGetError()==GL_NO_ERROR ? (int)count : -5;
#endif
}
