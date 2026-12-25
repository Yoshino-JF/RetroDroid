// AArch32 integer LDM/STM, with distinct base registers outside the list.
// The four payload words occupy [1,5). The two adjacent words are guards
// and also provide valid bases for increment-before and decrement-before.
#include <stdint.h>

static unsigned multiple_probe(void) {
    volatile uint32_t src[6], dst[6];
    unsigned round=0;

    // Give each register a different mask so even two reversed transfers
    // cannot cancel one another. Vary the source to catch stale registers.
#define CHECK_MULTIPLE(load,from,next_in,store,to,next_out) do { \
        const uint32_t seed=0x81234560u + (++round << 12); \
        for (unsigned i=0; i<6; ++i) { \
            src[i]=seed + i*0x01010101u; \
            dst[i]=0xdead0000u+i; \
        } \
        volatile uint32_t *in=src+(from), *out=dst+(to); \
        __asm__ volatile( \
            load ", {r1,r3,r5,r12}\n\t" \
            "eor r1, r1, #1\n\t" \
            "eor r3, r3, #2\n\t" \
            "eor r5, r5, #4\n\t" \
            "eor r12, r12, #8\n\t" \
            store ", {r1,r3,r5,r12}" \
            : "+&r"(in), "+&r"(out) : : "r1","r3","r5","r12","cc","memory"); \
        CHECK(in==src+(next_in) && out==dst+(next_out)); \
        CHECK(dst[0]==0xdead0000u && dst[5]==0xdead0005u); \
        for (unsigned i=0; i<6; ++i) CHECK(src[i]==seed+i*0x01010101u); \
        for (unsigned i=1; i<=4; ++i) CHECK(dst[i]==(src[i]^(1u<<(i-1)))); \
    } while (0)

    CHECK_MULTIPLE("ldmia %0!",1,5, "stmdb %1!",5,1);
    CHECK_MULTIPLE("ldmdb %0!",5,1, "stmia %1!",1,5);
#if !defined(__thumb__)
    CHECK_MULTIPLE("ldmib %0!",0,4, "stmda %1!",4,0);
    CHECK_MULTIPLE("ldmda %0!",4,0, "stmib %1!",0,4);
#endif
    CHECK_MULTIPLE("ldmia %0",1,1, "stmdb %1",5,5);
    CHECK_MULTIPLE("ldmdb %0",5,5, "stmia %1",1,1);
#undef CHECK_MULTIPLE
    return 0;
}
