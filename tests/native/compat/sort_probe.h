#include <stdint.h>
#include <stdlib.h>
#include <string.h>

// The comparator may use the element's position to index parallel metadata.
// Both arguments must be aligned to a record within the original array.
enum { SORT_STRIDE=7, SORT_COUNT=13 };
static uintptr_t sort_base;
static volatile unsigned sort_calls[2], sort_bad, sort_nested;

__attribute__((noinline,target("thumb")))
static int sort_int_thumb(const void *lhs, const void *rhs) {
    int a=*(const int *)lhs, b=*(const int *)rhs;
    return (a>b)-(a<b);
}

static int sort_compare(const void *lhs, const void *rhs, unsigned mode) {
    ++sort_calls[mode];
    uintptr_t a=(uintptr_t)lhs-sort_base, b=(uintptr_t)rhs-sort_base;
    if (a>=SORT_COUNT*SORT_STRIDE || b>=SORT_COUNT*SORT_STRIDE ||
        a%SORT_STRIDE || b%SORT_STRIDE) sort_bad|=1;
    if (mode && !sort_nested) {
        int inner[5]={3,-4,2,0,2};
        const int expected[5]={-4,0,2,2,3};
        qsort(inner,5,sizeof(int),sort_int_thumb);
        if (memcmp(inner,expected,sizeof(inner))) sort_bad|=2;
        sort_nested=1;
    }
    const unsigned char *x=lhs,*y=rhs;
    return mode ? (int)y[0]-x[0] : (int)x[0]-y[0];
}

__attribute__((noinline,target("arm")))
static int sort_arm(const void *a,const void *b) { return sort_compare(a,b,0); }
__attribute__((noinline,target("thumb")))
static int sort_thumb(const void *a,const void *b) { return sort_compare(a,b,1); }

static unsigned sort_probe(void) {
    const unsigned char keys[SORT_COUNT]={5,3,3,0,255,1,5,9,2,2,8,0,5};
    unsigned char storage[SORT_COUNT*SORT_STRIDE+2], *data=storage+1;
    sort_base=(uintptr_t)data;
    sort_calls[0]=sort_calls[1]=sort_bad=sort_nested=0;
    CHECK(!((uintptr_t)sort_arm&1) && ((uintptr_t)sort_thumb&1));
    for (unsigned mode=0; mode<2; ++mode) {
        memset(storage,0xa5,sizeof(storage));
        for (unsigned i=0; i<SORT_COUNT; ++i) {
            unsigned char *p=data+i*SORT_STRIDE;
            p[0]=keys[i];
            for (unsigned j=1; j<SORT_STRIDE; ++j) p[j]=(unsigned char)(i+j-1);
        }
        int (*cmp)(const void *,const void *)=mode ? sort_thumb : sort_arm;
        qsort(data,0,SORT_STRIDE,cmp);
        qsort(data,1,SORT_STRIDE,cmp);
        CHECK(!sort_calls[mode]);
        qsort(data,SORT_COUNT,SORT_STRIDE,cmp);
        CHECK(sort_calls[mode] && !sort_bad);
        CHECK(storage[0]==0xa5 && storage[sizeof(storage)-1]==0xa5);
        unsigned seen=0;
        for (unsigned i=0; i<SORT_COUNT; ++i) {
            const unsigned char *p=data+i*SORT_STRIDE;
            unsigned id=p[1];
            CHECK(id<SORT_COUNT && p[0]==keys[id] && !(seen&(1u<<id)));
            seen|=1u<<id;
            for (unsigned j=1; j<SORT_STRIDE; ++j) CHECK(p[j]==id+j-1);
            if (i) CHECK(mode ? p[-SORT_STRIDE]>=p[0] : p[-SORT_STRIDE]<=p[0]);
        }
        CHECK(seen==(1u<<SORT_COUNT)-1);
    }
    CHECK(sort_nested==1);
    return 0;
}

// Bounded recursion. The runtime must reject the ninth nested comparator and
// propagate the failure to the outer caller instead of treating R0 as a key.
static unsigned sort_depth;
__attribute__((noinline)) static int sort_reenter(const void *a,const void *b) {
    int inner[2]={1,0};
    if (++sort_depth<10) qsort(inner,2,sizeof(int),sort_reenter);
    --sort_depth;
    return *(const int *)a-*(const int *)b;
}

static unsigned sort_limit_probe(void) {
    int data[2]={1,0};
    sort_depth=0;
    qsort(data,2,sizeof(int),sort_reenter);
    return 1;
}
