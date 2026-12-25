#include "frame.h"

// Own freestanding iOS target. The exported entry is a frame, not UIApplicationMain.
// All draw commands live on the stack and are consumed before present returns.
int rd_frame(const Frame *f) {
    if (!f || f->abi!=RD_ABI || !f->present) return -1;
    U32 w=f->width, h=f->height;
    if(w<128 || h<128 || w>16384 || h>16384 || f->x>=w || f->y>=h) return -2;
    U32 r=(w<h?w:h)/18;
    U32 x=f->x<r?r:(f->x>w-r?w-r:f->x);
    U32 y=f->y<r?r:(f->y>h-r?h-r:f->y);
    Rect cmd[RD_LIMIT];
    U32 n=0;
#define BOX(X,Y,W,H,C) cmd[n++]=(Rect){X,Y,W,H,C}
    BOX(0,0,w,h,0x091421);
    for(U32 i=1;i<16;i++) { BOX(i*w/16,0,1,h,0x142d40); }
    for(U32 i=1;i<10;i++) { BOX(0,i*h/10,w,1,0x142d40); }
    BOX(0,y,w,1,0x287d80);
    BOX(x,0,1,h,0x287d80);
    U32 d=1+r/18, len=r/2;
    for(U32 i=0;i<4;i++) {
        U32 a=(i&1)?x+r:x-r, b=(i&2)?y+r:y-r;
        BOX((i&1)?a-len:a,(i&2)?b-d:b,len,d,0x62f6d5);
        BOX((i&1)?a-d:a,(i&2)?b-len:b,d,len,0x62f6d5);
    }
    BOX(x-d,y-d,2*d,2*d,0xffffff);
#undef BOX
    return f->present(cmd,n);
}
