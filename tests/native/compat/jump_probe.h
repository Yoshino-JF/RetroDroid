#include <limits.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>

_Static_assert(sizeof(jmp_buf)==256,"Android ARM32 jump buffer");
static struct { uint32_t before; jmp_buf env; uint32_t after; } jump_slot;
static volatile unsigned jump_visits;
static int jump_numbers[3];

__attribute__((noinline,target("thumb"),noreturn))
static void jump_from_thumb(int v) {
    volatile unsigned stack[40];
    stack[5]=17;
    jump_visits+=stack[5];
    longjmp(jump_slot.env,v);
}

__attribute__((noinline,target("arm"),noreturn))
static void jump_from_arm(int v) {
    volatile unsigned stack[41];
    stack[29]=23;
    jump_visits+=stack[29];
    _longjmp(jump_slot.env,v);
}

__attribute__((noinline,target("arm")))
static unsigned jump_to_arm(void) {
    uintptr_t before,after;
    __asm__ volatile("mov %0,sp":"=r"(before));
    if (setjmp(jump_slot.env)==0) jump_from_thumb(0);
    __asm__ volatile("mov %0,sp":"=r"(after));
    CHECK(before==after && jump_visits==17);
    switch(setjmp(jump_slot.env)) {
        case 0: jump_from_thumb(0);
        case 1: break;
        default: return __LINE__;
    }
    CHECK(jump_visits==34);
    return 0;
}

__attribute__((noinline,target("thumb")))
static unsigned jump_to_thumb(void) {
    switch (_setjmp(jump_slot.env)) {
        case 0: jump_from_arm(INT_MIN);
        case INT_MIN: break;
        default: return __LINE__;
    }
    CHECK(jump_visits==57);
    return 0;
}

static unsigned jump_probe(void) {
    jump_slot.before=0x51abccda;
    jump_slot.after=0x3057fabe;
    jump_visits=0;
    unsigned error=jump_to_arm();
    if (error) return error;
    error=jump_to_thumb();
    if (error) return error;
    CHECK(jump_slot.before==0x51abccda && jump_slot.after==0x3057fabe);
    return 0;
}

__attribute__((noinline,target("thumb")))
static int jump_compare(const void *a,const void *b) {
    ++jump_visits;
    longjmp(jump_slot.env,37);
}

__attribute__((noinline,target("arm")))
static int jump_nested_compare(const void *a,const void *b) {
    int pair[2]={2,1};
    qsort(pair,2,sizeof(int),jump_compare);
    jump_visits+=100;
    return 0;
}

static unsigned jump_out_of_sort(int nested) {
    jump_numbers[0]=8;
    jump_numbers[1]=3;
    jump_numbers[2]=5;
    jump_visits=0;
    switch(setjmp(jump_slot.env)) {
        case 0:
            qsort(jump_numbers,3,sizeof(int),nested?jump_nested_compare:jump_compare);
            return __LINE__;
        case 37: break;
        default: return __LINE__;
    }
    CHECK(jump_visits==1);
    CHECK(jump_numbers[0]==8 && jump_numbers[1]==3 && jump_numbers[2]==5);
    return 0;
}

// Only the inner sort is abandoned. The enclosing comparator still has to
// compare its own records and return normally to its caller.
__attribute__((noinline,target("arm")))
static int jump_local_compare(const void *a,const void *b) {
    int pair[2]={1,0};
    if (setjmp(jump_slot.env)==0) {
        qsort(pair,2,sizeof(int),jump_compare);
        jump_visits+=100;
    }
    return *(const int *)a-*(const int *)b;
}

static unsigned jump_between_sorts(void) {
    int items[3]={3,1,2};
    jump_visits=0;
    qsort(items,3,sizeof(int),jump_local_compare);
    CHECK(items[0]==1 && items[1]==2 && items[2]==3);
    CHECK(jump_visits>=2 && jump_visits<=3);
    return 0;
}

// Save a real call frame, then replace all preserved integer and VFP
// registers, change the rounding mode and move SP before the nonlocal exit.
__attribute__((naked,noinline,target("arm")))
static unsigned jump_registers(jmp_buf env, const uint32_t *input, uint32_t *output) {
    __asm__ volatile(
        ".fpu vfpv3\n"
        "push {r4-r11,r12,lr}\n"
        "vpush {d8-d15}\n"
        "sub sp,sp,#16\n"
        "str r0,[sp]\n"
        "str r2,[sp,#4]\n"
        "vmrs r12,fpscr\n"
        "str r12,[sp,#8]\n"
        "str sp,[sp,#12]\n"
        "mov r12,#0x00400000\n"
        "vmsr fpscr,r12\n"
        "vldmia r1!,{d8-d15}\n"
        "ldmia r1,{r4-r11}\n"
        "bl setjmp\n"
        "cmp r0,#0\n"
        "bne 1f\n"
        "ldr r2,[sp,#4]\n"
        "vldmia r2!,{d8-d15}\n"
        "ldmia r2,{r4-r11}\n"
        "mov r12,#0x00800000\n"
        "vmsr fpscr,r12\n"
        "ldr r0,[sp]\n"
        "mov r1,#123\n"
        "sub sp,sp,#32\n"
        "bl longjmp\n"
        "udf #0\n"
        "1: ldr r2,[sp,#4]\n"
        "vstmia r2!,{d8-d15}\n"
        "stmia r2!,{r4-r11}\n"
        "vmrs r12,fpscr\n"
        "str r12,[r2]\n"
        "ldr r12,[sp,#12]\n"
        "cmp sp,r12\n"
        "movne r0,#0\n"
        "ldr r12,[sp,#8]\n"
        "vmsr fpscr,r12\n"
        "add sp,sp,#16\n"
        "vpop {d8-d15}\n"
        "pop {r4-r11,r12,pc}\n");
}

static unsigned jump_register_probe(void) {
    uint32_t in[24] __attribute__((aligned(8)));
    uint32_t out[25] __attribute__((aligned(8)))={0};
    for (unsigned i=0;i<24;i++) in[i]=0x31415926u+i*12347u;
    CHECK(jump_registers(jump_slot.env,in,out)==123);
    for (unsigned i=0;i<24;i++) CHECK(in[i]==out[i]);
    CHECK((out[24]&0x00c00000u)==0x00400000u);
    return 0;
}
