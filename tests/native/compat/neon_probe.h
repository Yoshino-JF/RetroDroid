// Shared by the synthetic ARM, Thumb and WASM guest plans. Volatile byte
// checks keep the compiler from using the vector operations under test.
#include <stdint.h>

static int neon_transfer_ok(const volatile uint8_t *src, volatile uint8_t *dst,
                            unsigned start, unsigned bytes) {
    for (unsigned i=0; i<48; ++i) {
        uint8_t value=(uint8_t)(0x31+3*i);
        if (src[i]!=value) return 0;
        if (dst[i]!=(i>=start && i<start+bytes ? value : 0xed)) return 0;
        dst[i]=0xed;
    }
    return 1;
}

static unsigned neon_probe(void) {
    volatile uint32_t words[18] __attribute__((aligned(8)));
    for (unsigned i=0; i<18; ++i) words[i]=0xdeadbeefu;
    volatile uint32_t *out=words+1;
    __asm__ volatile(
        ".fpu neon\n\t"
        "vmov.i32 q1, #0\n\t"
        "vmov.i32 q2, #0x5a00\n\t"
        "vst1.32 {d2-d5}, [%0]!\n\t"
        "vmov.i32 d16, #0x81\n\t"
        "vmov.i32 d17, #0xa200\n\t"
        "vmov.i32 d18, #0xc30000\n\t"
        "vmov.i32 d19, #0xd4000000\n\t"
        "vst1.32 {d16-d19}, [%0]!"
        : "+r"(out) : : "d2","d3","d4","d5","d16","d17","d18","d19","memory");
    CHECK(out==words+17 && words[0]==0xdeadbeefu && words[17]==0xdeadbeefu);
    for (unsigned i=0; i<4; ++i) CHECK(!words[1+i] && words[5+i]==0x5a00);
    for (unsigned i=0; i<2; ++i) {
        CHECK(words[9+i]==0x81 && words[11+i]==0xa200);
        CHECK(words[13+i]==0xc30000 && words[15+i]==0xd4000000u);
    }

    volatile uint8_t src[48] __attribute__((aligned(8)));
    volatile uint8_t dst[48] __attribute__((aligned(8)));
    for (unsigned i=0; i<48; ++i) {
        src[i]=(uint8_t)(0x31+3*i);
        dst[i]=0xed;
    }
    // Byte and halfword transfers start off a word boundary. No explicit
    // alignment hints. The register increments differ from the byte counts.
    volatile uint8_t *from=src+1, *to=dst+1;
    __asm__ volatile(
        ".fpu neon\n\t"
        "vld1.8 {d0}, [%0]\n\t"
        "vst1.8 {d0}, [%1]"
        : "+&r"(from),"+&r"(to) : : "d0","memory");
    CHECK(from==src+1 && to==dst+1);
    CHECK(neon_transfer_ok(src,dst,1,8));

    from=src+2; to=dst+2;
    __asm__ volatile(
        ".fpu neon\n\t"
        "vld1.16 {d2-d3}, [%0]!\n\t"
        "vst1.16 {d2-d3}, [%1], %2"
        : "+&r"(from),"+&r"(to) : "r"(7) : "d2","d3","memory");
    CHECK(from==src+18 && to==dst+9);
    CHECK(neon_transfer_ok(src,dst,2,16));

    from=src+4; to=dst+4;
    __asm__ volatile(
        ".fpu neon\n\t"
        "vld1.32 {d4-d6}, [%0], %2\n\t"
        "vst1.32 {d4-d6}, [%1]!"
        : "+&r"(from),"+&r"(to) : "r"(13) : "d4","d5","d6","memory");
    CHECK(from==src+17 && to==dst+28);
    CHECK(neon_transfer_ok(src,dst,4,24));

    from=src+8; to=dst+8;
    __asm__ volatile(
        ".fpu neon\n\t"
        "vld1.64 {d16-d19}, [%0]!\n\t"
        "vst1.64 {d16-d19}, [%1]!"
        : "+&r"(from),"+&r"(to) : : "d16","d17","d18","d19","memory");
    CHECK(from==src+40 && to==dst+40);
    CHECK(neon_transfer_ok(src,dst,8,32));
    return 0;
}
