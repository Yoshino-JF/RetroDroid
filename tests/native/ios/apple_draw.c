// Self-authored, fixed-signature arm64 iOS draw unit. No Apple SDK required.
#include "frame.h"
extern void glClear(U32);
extern void glClearColor(float,float,float,float);
extern void glDisable(U32);
extern void glEnable(U32);
extern U32 glGetError(void);
extern void glScissor(int,int,int,int);

// Host validates the list before entry. Keep all widths within the public C ABI.
int rd_apple_draw(const Rect *list, U32 count, U32 height) {
    glDisable(0x0bd0); // GL_DITHER
    glEnable(0x0c11); // GL_SCISSOR_TEST
    for(U32 i=0; i<count; ++i) {
        const Rect *r=&list[i];
        glScissor(r->x,height-r->y-r->h,r->w,r->h);
        glClearColor(((r->rgb>>16)&255)/255.f,((r->rgb>>8)&255)/255.f,(r->rgb&255)/255.f,1.f);
        glClear(0x4000); // GL_COLOR_BUFFER_BIT
    }
    glDisable(0x0c11);
    return glGetError() ? -5 : (int)count;
}
