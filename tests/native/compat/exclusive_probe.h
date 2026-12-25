// Synthetic single-thread guest. Each monitor sequence stays in one asm
// block with no branches, stack traffic or compiler-inserted memory accesses.
#include <stdint.h>

static unsigned exclusive_probe(void) {
    volatile uint32_t words[6] __attribute__((aligned(8)));
    volatile uint8_t *base=(volatile uint8_t *)&words[2];
    uint32_t value, status;
    words[0]=0x01020304u;
    words[1]=0x89abcdefu;
    words[2]=0xffffffe1u;
    words[3]=0xa5b6c7d8u;
    words[4]=0x76543210u;
    words[5]=0xf0e0d0c0u;

    // A byte and a halfword away from the start of the word. The loaded
    // value is zero-extended; only the low bits of the sum are stored.
    __asm__ volatile(
        "ldrexb %0, [%2]\n\t"
        "add %0, %0, #1\n\t"
        "strexb %1, %0, [%2]"
        : "=&r"(value), "=&r"(status) : "r"(base+1) : "cc","memory");
    CHECK(status==0 && value==0x100u);
    CHECK(words[2]==0xffff00e1u && words[3]==0xa5b6c7d8u);
    __asm__ volatile(
        "ldrexh %0, [%2]\n\t"
        "add %0, %0, #1\n\t"
        "strexh %1, %0, [%2]"
        : "=&r"(value), "=&r"(status) : "r"(base+2) : "cc","memory");
    CHECK(status==0 && value==0x10000u);
    CHECK(words[2]==0x000000e1u && words[3]==0xa5b6c7d8u);

    __asm__ volatile(
        "ldrex %0, [%2]\n\t"
        "add %0, %0, #1\n\t"
        "strex %1, %0, [%2]"
        : "=&r"(value), "=&r"(status) : "r"(base+4) : "cc","memory");
    CHECK(status==0 && value==0xa5b6c7d9u);
    CHECK(words[2]==0xe1u && words[3]==value);

    // The doubleword is eight-byte aligned. Pin an even/odd pair for A32
    // and use the same two explicitly named registers in T32.
    words[2]=UINT32_MAX;
    register uint32_t lo __asm__("r2"), hi __asm__("r3");
    __asm__ volatile(
        "ldrexd %0, %1, [%3]\n\t"
        "adds %0, %0, #1\n\t"
        "adc %1, %1, #0\n\t"
        "strexd %2, %0, %1, [%3]"
        : "=&r"(lo), "=&r"(hi), "=&r"(status) : "r"(base) : "cc","memory");
    CHECK(status==0 && lo==0 && hi==0xa5b6c7dau);
    CHECK(words[2]==0 && words[3]==0xa5b6c7dau);

    __asm__ volatile(
        "ldrex %0, [%2]\n\t"
        "add %0, %0, #1\n\t"
        "clrex\n\t"
        "strex %1, %0, [%2]"
        : "=&r"(value), "=&r"(status) : "r"(base) : "cc","memory");
    CHECK(status==1 && value==1 && words[2]==0 && words[3]==0xa5b6c7dau);
    CHECK(words[0]==0x01020304u && words[1]==0x89abcdefu);
    CHECK(words[4]==0x76543210u && words[5]==0xf0e0d0c0u);

    // Compatibility policy: match the desktop conditional-write callback's
    // value comparison. These intervening stores are intentional, not an
    // example of a portable atomic update loop.
    const uint32_t replacement=0x11223344u;
    uint32_t retry;
#define INTERPOSE(suffix,overwrite) \
    __asm__ volatile( \
        "ldrex" suffix " %0, [%3]\n\t" \
        overwrite "\n\t" \
        "strex" suffix " %1, %4, [%3]\n\t" \
        "strex" suffix " %2, %4, [%3]" \
        : "=&r"(value), "=&r"(status), "=&r"(retry) \
        : "r"(base), "r"(replacement), "r"(0x5au) : "cc","memory")
    words[2]=0x80706050u;
    INTERPOSE("", "str %5, [%3]");
    CHECK(value==0x80706050u && status==1 && retry==1 && words[2]==0x5au);
    words[2]=0x80706050u;
    INTERPOSE("", "strb %5, [%3,#3]");
    CHECK(value==0x80706050u && status==1 && retry==1 && words[2]==0x5a706050u);
    INTERPOSE("h", "strb %5, [%3,#1]");
    CHECK(value==0x6050u && status==1 && retry==1 && words[2]==0x5a705a50u);
    INTERPOSE("b", "strb %5, [%3]");
    CHECK(value==0x50u && status==1 && retry==1 && words[2]==0x5a705a5au);
    INTERPOSE("h", "strb %5, [%3,#2]");
    CHECK(value==0x5a5au && status==0 && retry==1 && words[2]==0x5a5a3344u);
    INTERPOSE("", "str %5, [%3,#4]");
    CHECK(value==0x5a5a3344u && status==0 && retry==1 && words[2]==replacement && words[3]==0x5au);
#undef INTERPOSE
    __asm__ volatile(
        "ldrexd %0, %1, [%3]\n\t"
        "strb %4, [%3,#7]\n\t"
        "strexd %2, %0, %1, [%3]"
        : "=&r"(lo), "=&r"(hi), "=&r"(status) : "r"(base), "r"(0x7fu) : "cc","memory");
    CHECK(lo==replacement && hi==0x5au && status==1);
    CHECK(words[2]==replacement && words[3]==0x7f00005au);
    CHECK(words[1]==0x89abcdefu && words[4]==0x76543210u);
    return 0;
}
