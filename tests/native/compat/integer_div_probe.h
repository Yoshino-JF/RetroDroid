// Keep the division opcodes explicit even when the guest's general
// compilation target uses helper calls. Expected quotients are constants.
#include <stdint.h>
static unsigned integer_div_probe(void) {
    static const uint32_t vectors[][4]={
        {-127,9,-14,477218574u}, {127,-9,-14,0}, {-127,-9,14,0},
        {-1,65537,0,65535}, {0x80000000u,3,-715827882,715827882},
        {0x80000000u,-1,0x80000000u,0}, {-1,-1,1,1}, {27,0,0,0},
        {0,3,0,0}, {0xffffffffu,1,0xffffffffu,0xffffffffu},
    };
    for (unsigned i=0;i<sizeof(vectors)/sizeof(vectors[0]);i++) {
        uint32_t x=vectors[i][0],y=vectors[i][1],s,u;
        __asm__ volatile(".arch_extension idiv\n\t"
                         "sdiv %0,%2,%3\n\tudiv %1,%2,%3"
                         : "=&r"(s),"=&r"(u) : "r"(x),"r"(y));
        CHECK(s==vectors[i][2] && u==vectors[i][3]);
        __asm__ volatile(".arch_extension idiv\n\tsdiv %0,%0,%1"
                         : "+r"(x) : "r"(y));
        CHECK(x==s);
        __asm__ volatile(".arch_extension idiv\n\tudiv %0,%1,%0"
                         : "+r"(y) : "r"(vectors[i][0]));
        CHECK(y==u);
    }
    return 0;
}
