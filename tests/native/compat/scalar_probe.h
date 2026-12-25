// ARMv7 little-endian normal memory. Keep the C accesses byte-wide. Only
// the guest instructions perform unaligned halfword and word transfers.
#include <stdint.h>

static unsigned scalar_probe(void) {
    volatile uint8_t bytes[28] __attribute__((aligned(8)));
    for (unsigned i=0; i<sizeof(bytes); ++i) bytes[i]=(uint8_t)(0x20+i);
    volatile uint8_t *p=bytes+7;
    uint32_t value;

    // Pre-decrement and post-increment. Truncation to one byte and both
    // extensions must agree on the same address but not the upper bits.
    __asm__ volatile("strb %1, [%0, #-4]!"
                     : "+&r"(p) : "r"(0x12345683u) : "memory");
    CHECK(p==bytes+3 && bytes[3]==0x83 && bytes[2]==0x22 && bytes[4]==0x24);
    __asm__ volatile("ldrb %0, [%1], #2"
                     : "=&r"(value), "+&r"(p) : : "memory");
    CHECK(value==0x83u && p==bytes+5);
    __asm__ volatile("ldrsb %0, [%1, #-2]!"
                     : "=&r"(value), "+&r"(p) : : "memory");
    CHECK(value==0xffffff83u && p==bytes+3);

    // Halfword begins on the last byte of a word and crosses into the next.
    p=bytes+7;
    __asm__ volatile("strh %1, [%0], #-3"
                     : "+&r"(p) : "r"(0xaabb9156u) : "memory");
    CHECK(p==bytes+4 && bytes[7]==0x56 && bytes[8]==0x91);
    CHECK(bytes[6]==0x26 && bytes[9]==0x29);
    __asm__ volatile("ldrh %0, [%1, #3]!"
                     : "=&r"(value), "+&r"(p) : : "memory");
    CHECK(value==0x9156u && p==bytes+7);
    __asm__ volatile("ldrsh %0, [%1], #-2"
                     : "=&r"(value), "+&r"(p) : : "memory");
    CHECK(value==0xffff9156u && p==bytes+5);
    // Sign-bit clear controls at odd addresses.
    __asm__ volatile("ldrsb %0, [%1, #2]"
                     : "=&r"(value) : "r"(p) : "memory");
    CHECK(value==0x56u);
    __asm__ volatile("ldrsh %0, [%1]"
                     : "=&r"(value) : "r"(p) : "memory");
    CHECK(value==0x2625u);

    // The increment is deliberately independent of the transfer width.
    p=bytes+10;
    __asm__ volatile("str %1, [%0, #3]!"
                     : "+&r"(p) : "r"(0xf1a27344u) : "memory");
    CHECK(p==bytes+13 && bytes[12]==0x2c && bytes[17]==0x31);
    __asm__ volatile("ldr %0, [%1], #-5"
                     : "=&r"(value), "+&r"(p) : : "memory");
    CHECK(value==0xf1a27344u && p==bytes+8);
    p=bytes+19;
    __asm__ volatile("str %1, [%0], #5"
                     : "+&r"(p) : "r"(0x89abcdefu) : "memory");
    CHECK(p==bytes+24 && bytes[18]==0x32 && bytes[23]==0x37);
    __asm__ volatile("ldr %0, [%1, #-5]!"
                     : "=&r"(value), "+&r"(p) : : "memory");
    CHECK(value==0x89abcdefu && p==bytes+19);

    // Check every untouched byte too, independently of the scalar loads.
    for (unsigned i=0; i<sizeof(bytes); ++i) {
        uint8_t expected=(uint8_t)(0x20+i);
        if (i==3) expected=0x83;
        if (i>=7 && i<9) expected=(uint8_t)(0x9156u>>(8*(i-7)));
        if (i>=13 && i<17) expected=(uint8_t)(0xf1a27344u>>(8*(i-13)));
        if (i>=19 && i<23) expected=(uint8_t)(0x89abcdefu>>(8*(i-19)));
        CHECK(bytes[i]==expected);
    }
    return 0;
}
