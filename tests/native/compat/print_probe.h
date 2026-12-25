#include <errno.h>
#include <limits.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

__attribute__((noinline)) static int print_list(char *s, size_t cap, const char *fmt, ...) {
    va_list args;
    va_start(args,fmt);
    int n = vsnprintf(s,cap,fmt,args);
    va_end(args);
    return n;
}

// Use the same call through R3+stack and through an ARM32 va_list.
#define PRINT_BOTH(expected,...) do { \
    memset(b,'!',sizeof(b)); \
    CHECK(snprintf(b,sizeof(b),__VA_ARGS__)==(int)sizeof(expected)-1); \
    CHECK(!memcmp(b,expected,sizeof(expected)) && b[sizeof(expected)]=='!'); \
    memset(b,'!',sizeof(b)); \
    CHECK(print_list(b,sizeof(b),__VA_ARGS__)==(int)sizeof(expected)-1); \
    CHECK(!memcmp(b,expected,sizeof(expected)) && b[sizeof(expected)]=='!'); \
} while(0)

static unsigned print_probe(void) {
    char b[128];
    memset(b,'!',sizeof(b));
    CHECK(snprintf(NULL,0,"a%d",123)==4 && print_list(NULL,0,"%s","AB")==2);
    CHECK(snprintf(b+1,1,"%d",42)==2 && !memcmp(b,"!\0!",3));
    CHECK(print_list(b+1,4,"%s-%u","AB",42)==5 && !memcmp(b,"!AB-\0!",6));
    CHECK(snprintf(b+1,5,"%s","ABCD")==4 && !memcmp(b,"!ABCD\0!",7));
    PRINT_BOTH("A\0B","A%cB",0);
    PRINT_BOTH("12/-2.50/1234567887654321/7","%d/%.2f/%llx/%d",12,-2.5,0x1234567887654321ULL,7);
    PRINT_BOTH("1.25 9 -9223372036854775808 3.5","%.2f %d %lld %.1f",1.25,9,LLONG_MIN,3.5);
    PRINT_BOTH("[ab   ][7]","[%*.*s][%.*d]",-5,2,"abcdef",-1,7);
    PRINT_BOTH("+00042 0X00AB -002","%+06d %#06X %04d",42,171u,-2);
    PRINT_BOTH("1.23e+02 1E-05","%.2e %.1G",123.0,0.00001);
    PRINT_BOTH("1. 2.e+00 3.","%#.0f %#.0e %#.1g",1.0,2.0,3.0);
    PRINT_BOTH("-0.00e+00/-0/-0.0","%.2e/%g/%.1f",-0.0,-0.0,-0.0);
    PRINT_BOTH("0/001/00/","%#.0o/%#.3o/%#.2o/%.0x",0u,1u,0u,0u);
    PRINT_BOTH("0x1.8p+0 0X1.40P+3","%a %.2A",1.5,10.0);
    PRINT_BOTH("-0x0p+0 0x1.p-1","%a %#.0a",-0.0,0.5);
    PRINT_BOTH("+0x0001.8p+0","%+012.1a",1.5);
    PRINT_BOTH("0x1.2p+0 0x1.4p+0","%.1a %.1a",0x1.28p0,0x1.38p0);
    PRINT_BOTH("0x1.0000000000001p+0","%a",0x1.0000000000001p0);
    PRINT_BOTH("0x1.e000000000000000p+0","%.16a",0x1.ep0);
    PRINT_BOTH("0x1p-1074","%a",0x1p-1074);
    PRINT_BOTH("0x1.fffffffffffffp+1023","%a",0x1.fffffffffffffp+1023);
    PRINT_BOTH("0x2p+0 0x1p+0","%.0a %.0a",1.5,1.25);
    PRINT_BOTH("0x1p+1 0x1.000p+1","%a %.3a",2.0,2.0);
    PRINT_BOTH("0.0001 1.e+02","%.1g %#.1g",0.0001,100.0);
    return 0;
}
#undef PRINT_BOTH

static unsigned print_limits_probe(void) {
    char b[16];
    memset(b,'!',sizeof(b));
    volatile int huge=INT_MAX, negative=INT_MIN, precision=1100000;
    CHECK(snprintf(NULL,0,"%*s",huge,"a")==INT_MAX);
    CHECK(print_list(b,6,"%+0*d",huge,42)==INT_MAX && !memcmp(b,"+0000\0!",7));
    CHECK(snprintf(b,5,"%.*d",huge,1)==INT_MAX && !memcmp(b,"0000\0",5));
    CHECK(print_list(b,7,"%.*a",precision,1.875)==precision+7 && !memcmp(b,"0x1.e0\0",7));
    CHECK(snprintf(b,7,"%.*f",precision,1.25)==precision+2 && !memcmp(b,"1.2500\0",7));
    CHECK(print_list(NULL,0,"%.*e",precision,1.25)==precision+6);
    CHECK(snprintf(NULL,0,"%#.*g",precision,1.25)==precision+1);
    CHECK(snprintf(NULL,0,"%.*g",precision,1.25)==4);
    memset(b,'!',sizeof(b));
    errno=0;
    CHECK(snprintf(b,4,"%*d",negative,1)==-1 && errno==EOVERFLOW && b[0]=='!');
    errno=0;
    CHECK(print_list(b,4,"%*s!",huge,"a")==-1 && errno==EOVERFLOW && b[0]=='!');
    errno=0;
    CHECK(print_list(b,4,"%999999999999999999999999999u",3u)==-1 && errno==EOVERFLOW);
    errno=0;
    CHECK(snprintf((char *)(uintptr_t)0x1ffffffe,3,"ab")==-1 && errno==EFAULT);
    errno=0;
    CHECK(print_list((char *)(uintptr_t)4,1,"abc")==-1 && errno==EFAULT);
    errno=0;
    CHECK(print_list(NULL,0,"%.3s","xyz")==3 && !errno);
    wchar_t w[5] = {0,0,0,0,99};
    CHECK(swprintf(w,4,L"%03d",8)==3 && w[0]=='0' && w[2]=='8' && w[3]==0 && w[4]==99);
    CHECK(swprintf(w,4,L"%05d",8)==-1 && w[3]==0 && w[4]==99);
    FILE *file=tmpfile();
    CHECK(file && fprintf(file,"%#.0f",3.0)==2 && ftell(file)==2);
    errno=0;
    CHECK(fprintf(file,"%*s",precision,"xy")==-1 && errno==EOVERFLOW);
    CHECK(ferror(file) && ftell(file)==2 && !fclose(file));
    return 0;
}

static unsigned print_roundtrip_probe(void) {
    union { uint64_t bits; double d; } input, output;
    char b[48], *end;
    uint64_t fraction=1;
    for (unsigned biased=0; biased<2047; ++biased) {
        input.bits=((uint64_t)(biased&1)<<63) | ((uint64_t)biased<<52) | fraction;
        int n=snprintf(b,sizeof(b),"%a",input.d);
        CHECK(n>0 && n<(int)sizeof(b));
        output.d=strtod(b,&end);
        CHECK(end==b+n && !*end && input.bits==output.bits);
        n=print_list(b,sizeof(b),"%.17g",input.d);
        CHECK(n>0 && n<(int)sizeof(b));
        output.d=strtod(b,&end);
        CHECK(end==b+n && !*end && input.bits==output.bits);
        fraction=(fraction+0x9e3779b97f4a7ULL)&0xfffffffffffffULL;
    }
    errno=0;
    return 0;
}
