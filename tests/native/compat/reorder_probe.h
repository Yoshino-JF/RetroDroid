// Explicit instructions keep compiler optimizations from replacing the test.
static unsigned reorder_probe(void) {
    uint32_t source=0x12345680, actual;
    __asm__ volatile("rev %0,%1":"=r"(actual):"r"(source));
    CHECK(actual==0x80563412);
    __asm__ volatile("rev16 %0,%1":"=r"(actual):"r"(source));
    CHECK(actual==0x34128056);
    __asm__ volatile("revsh %0,%1":"=r"(actual):"r"(source));
    CHECK(actual==0xffff8056);
    source=0x80000010;
    __asm__ volatile("rbit %0,%1":"=r"(actual):"r"(source));
    CHECK(actual==0x08000001);
#if !defined(__thumb__)
    uint32_t taken=0, skipped=0xfeed, flags=0;
    __asm__ volatile("cmp %3,%3\n\treveq %0,%3\n\trevne %1,%3\n\t"
        "addeq %2,%2,#1\n\taddcs %2,%2,#2\n\taddpl %2,%2,#4\n\taddvc %2,%2,#8"
        : "+&r"(taken), "+&r"(skipped), "+&r"(flags) : "r"(source) : "cc");
    CHECK(taken==0x10000080 && skipped==0xfeed && flags==15);
#endif
    return 0;
}
