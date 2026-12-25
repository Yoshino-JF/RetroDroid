// AArch32 VFP multiple transfers. Use distinct bytes and volatile scalar
// accesses so the expected values do not rely on a second vector operation.
#include <stdint.h>

static int vfp_transfer_ok(const volatile uint8_t *src, volatile uint8_t *dst,
                           unsigned from, unsigned to, unsigned count) {
    for (unsigned i=0; i<152; ++i) {
        if (src[i]!=(uint8_t)(i+17)) return 0;
        uint8_t expected=(i>=to && i<to+count) ? (uint8_t)(from+i-to+17) : 0xed;
        if (dst[i]!=expected) return 0;
        dst[i]=0xed;
    }
    return 1;
}

static unsigned vfp_probe(void) {
    volatile uint8_t src[152] __attribute__((aligned(8)));
    volatile uint8_t dst[152] __attribute__((aligned(8)));
    for (unsigned i=0; i<152; ++i) {
        src[i]=(uint8_t)(i+17);
        dst[i]=0xed;
    }

    // D30 and D31 exercise the high D bit at the top of the register bank.
    volatile uint8_t *in=src+8, *out=dst+16;
    __asm__ volatile(
        ".fpu vfpv3\n\t"
        "vldmia %0, {d30-d31}\n\t"
        "vstmia %1!, {d30-d31}"
        : "+&r"(in),"+&r"(out) : : "d30","d31","memory");
    CHECK(in==src+8 && out==dst+32);
    CHECK(vfp_transfer_ok(src,dst,8,16,16));

    in=src+40; out=dst+24;
    __asm__ volatile(
        ".fpu vfpv3\n\t"
        "vldmdb %0!, {d30-d31}\n\t"
        "vstmdb %1!, {d30-d31}"
        : "+&r"(in),"+&r"(out) : : "d30","d31","memory");
    CHECK(in==src+24 && out==dst+8);
    CHECK(vfp_transfer_ok(src,dst,24,8,16));

    // S registers are four bytes each. A word-aligned base is sufficient.
    in=src+44; out=dst+12;
    __asm__ volatile(
        ".fpu vfpv3\n\t"
        "vldmia %0!, {s30-s31}\n\t"
        "vstmia %1, {s30-s31}"
        : "+&r"(in),"+&r"(out) : : "d15","memory");
    CHECK(in==src+52 && out==dst+12);
    CHECK(vfp_transfer_ok(src,dst,44,12,8));

    // The same 128 bytes are visible through S0-S31 and D0-D15. Mix the
    // two register lists and addressing modes to check order and aliasing.
    in=src+8; out=dst+144;
    __asm__ volatile(
        ".fpu vfpv3\n\t"
        "vldmia %0!, {d0-d15}\n\t"
        "vstmdb %1!, {s0-s31}"
        : "+&r"(in),"+&r"(out) : :
          "d0","d1","d2","d3","d4","d5","d6","d7",
          "d8","d9","d10","d11","d12","d13","d14","d15","memory");
    CHECK(in==src+136 && out==dst+16);
    CHECK(vfp_transfer_ok(src,dst,8,16,128));

    in=src+144; out=dst+8;
    __asm__ volatile(
        ".fpu vfpv3\n\t"
        "vldmdb %0!, {s0-s31}\n\t"
        "vstmia %1!, {d0-d15}"
        : "+&r"(in),"+&r"(out) : :
          "d0","d1","d2","d3","d4","d5","d6","d7",
          "d8","d9","d10","d11","d12","d13","d14","d15","memory");
    CHECK(in==src+16 && out==dst+136);
    CHECK(vfp_transfer_ok(src,dst,16,8,128));
    return 0;
}
