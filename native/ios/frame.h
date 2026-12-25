#pragma once
// Private, synchronous ABI for the locally built probe. No iOS framework types.
typedef unsigned int U32;
typedef struct { U32 x, y, w, h, rgb; } Rect;
enum { RD_ABI = 1, RD_LIMIT = 64 };
typedef struct {
    U32 abi, width, height, x, y;
    int (*present)(const Rect *, U32);
} Frame;
_Static_assert(sizeof(U32)==4 && sizeof(Rect)==20, "rect layout");
_Static_assert(__builtin_offsetof(Frame, present)==24 && sizeof(Frame)==32, "arm64 frame ABI");
int rd_frame(const Frame *frame);
