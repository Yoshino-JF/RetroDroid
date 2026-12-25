#include <malloc.h>

static unsigned alloc_errno_probe(void) {
    unsigned char *p=malloc(16);
    CHECK(p);
    p[0]=11; p[15]=53;
    unsigned char *expanded=realloc(p,32);
    CHECK(expanded && expanded[0]==11 && expanded[15]==53);

    volatile size_t over_capacity=0x70000000u;
    errno=0;
    CHECK(!realloc(expanded,over_capacity) && errno==ENOMEM);
    CHECK(expanded[0]==11 && expanded[15]==53);
    errno=EBUSY;
    CHECK(!realloc(expanded,0) && errno==EBUSY);

    errno=0;
    CHECK(!malloc(over_capacity) && errno==ENOMEM);
    errno=0;
    CHECK(!realloc(0,over_capacity) && errno==ENOMEM);
    errno=0;
    CHECK(!memalign(64,over_capacity) && errno==ENOMEM);
    unsigned char *aligned=memalign(64,31);
    CHECK(aligned && (uintptr_t)aligned%64==0);
    free(aligned);

    unsigned char sentinel;
    void *out=&sentinel;
    errno=EBUSY;
    CHECK(posix_memalign(&out,24,31)==EINVAL && out==&sentinel && errno==EBUSY);
    CHECK(posix_memalign(&out,2,31)==EINVAL && out==&sentinel && errno==EBUSY);
    CHECK(posix_memalign(&out,64,over_capacity)==ENOMEM && out==&sentinel && errno==EBUSY);
    CHECK(!posix_memalign(&out,4096,31) && out && (uintptr_t)out%4096==0 && errno==EBUSY);
    aligned=out;
    aligned[0]=11;
    aligned[30]=53;
    CHECK(aligned[0]==11 && aligned[30]==53);
    free(out);
    CHECK(!posix_memalign(&out,4,0) && (uintptr_t)out%4==0 && errno==EBUSY);
    free(out);
    return 0;
}
