// Guest-only AAPCS calls. In particular, the 64-bit divmod helpers return
// four registers, unlike a C function returning an ordinary 16-byte struct.
// Avoid C division, compiler-rt references and hidden result pointers.
#include <stdint.h>

// Keep the word array in a callee-saved register and SP eight-byte aligned
// across each imported call. Basic asm only, valid in both A32 and T32.
#define DIV_STUB(name,store) \
    __attribute__((naked,noinline)) static void probe_##name(uint32_t *words) { \
        __asm__ volatile( \
            ".type __aeabi_" #name ", %function\n\t" \
            "push {r4, lr}\n\t" \
            "mov r4, r0\n\t" \
            "ldmia r4, {r0-r3}\n\t" \
            "bl __aeabi_" #name "\n\t" \
            store "\n\t" \
            "pop {r4, pc}"); \
    }
DIV_STUB(idiv,      "str r0, [r4]")
DIV_STUB(uidiv,     "str r0, [r4]")
DIV_STUB(idivmod,   "stmia r4, {r0-r1}")
DIV_STUB(uidivmod,  "stmia r4, {r0-r1}")
DIV_STUB(ldivmod,   "stmia r4, {r0-r3}")
DIV_STUB(uldivmod,  "stmia r4, {r0-r3}")
#undef DIV_STUB

static unsigned aeabi_div_probe(void) {
    // For 32-bit operands R0 is the numerator and R1 the denominator.
    // Run quotient-only and divmod independently on each literal vector.
#define CHECK_DIV32(prefix,a,b,q,r) do { \
        uint32_t w[4]={(uint32_t)(a),(uint32_t)(b),0x12345678u,0x87654321u}; \
        probe_##prefix##div(w); \
        CHECK(w[0]==(uint32_t)(q)); \
        w[0]=(uint32_t)(a); w[1]=(uint32_t)(b); \
        probe_##prefix##divmod(w); \
        CHECK(w[0]==(uint32_t)(q) && w[1]==(uint32_t)(r)); \
    } while (0)
    CHECK_DIV32(i, 17, 5, 3, 2);
    CHECK_DIV32(i, -17, 5, -3, -2);
    CHECK_DIV32(i, 17, -5, -3, 2);
    CHECK_DIV32(i, -17, -5, 3, -2);
    CHECK_DIV32(i, INT32_MIN, 3, -0x2aaaaaaa, -2);
    CHECK_DIV32(ui, 0x80000009u, 3, 0x2aaaaaadu, 2);
    CHECK_DIV32(ui, UINT32_MAX, 0x80000001u, 1, 0x7ffffffeu);
    CHECK_DIV32(ui, 0x80000005u, UINT32_MAX, 0, 0x80000005u);
    CHECK_DIV32(ui, 0xfffffffdu, 1, 0xfffffffdu, 0);
#undef CHECK_DIV32

    // R0:R1 and R2:R3 are low word first for both inputs and results.
    // Vectors cover a high quotient word and a high remainder word.
#define CHECK_DIV64(name,a,b,q,r) do { \
        const uint64_t n=(uint64_t)(a), d=(uint64_t)(b); \
        uint32_t w[4]={(uint32_t)n,(uint32_t)(n>>32),(uint32_t)d,(uint32_t)(d>>32)}; \
        probe_##name(w); \
        CHECK(w[0]==(uint32_t)(q) && w[1]==(uint32_t)((uint64_t)(q)>>32)); \
        CHECK(w[2]==(uint32_t)(r) && w[3]==(uint32_t)((uint64_t)(r)>>32)); \
    } while (0)
    CHECK_DIV64(ldivmod, -0x2468acf1369d0369LL, 0x200000003LL, -0x12345678LL, -0x100000001LL);
    CHECK_DIV64(ldivmod, 0xbb2a1890cLL, -7, -0x1abcdef01LL, 5);
    CHECK_DIV64(ldivmod, -0xbb2a1890cLL, -7, 0x1abcdef01LL, -5);
    CHECK_DIV64(ldivmod, INT64_MIN, 3, -0x2aaaaaaaaaaaaaaaLL, -2);
    CHECK_DIV64(uldivmod, 0x8888888f33333335ULL, 0x800000003ULL, 0x11111111, 0x700000002ULL);
    CHECK_DIV64(uldivmod, 0x8ffffffffffffffcULL, 9, 0x0fffffffffffffffULL, 5);
    CHECK_DIV64(uldivmod, UINT64_MAX, 0x8000000000000001ULL, 1, 0x7ffffffffffffffeULL);
    CHECK_DIV64(uldivmod, UINT64_MAX, 1, UINT64_MAX, 0);
#undef CHECK_DIV64
    return 0;
}
