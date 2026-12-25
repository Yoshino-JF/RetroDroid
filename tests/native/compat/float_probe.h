#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static uint64_t float_bits(double v) {
    union { double d; uint64_t u; } x = { .d = v };
    return x.u;
}

static unsigned float_probe(void) {
    char *end = NULL;
    const char *bad = " \t-.ep";
    errno = 0;
    CHECK(strtod(" \t-.125E+2;",&end) == -12.5 && *end == ';');
    CHECK(strtod("12e-!",&end) == 12 && *end == 'e');
    CHECK(strtod(bad,&end) == 0 && end == bad);
    CHECK(float_bits(strtod("-0.e-9",&end)) == 0x8000000000000000ULL && !*end && !errno);
    CHECK(float_bits(strtod("-InFiNiTy;",&end)) == 0xfff0000000000000ULL && *end == ';' && !errno);
    CHECK(float_bits(strtod("+infinX",&end)) == 0x7ff0000000000000ULL && *end == 'i');
    double n = strtod("NaN(A_1)!",&end);
    CHECK(n != n && *end == '!');
    n = strtod("NAN(no-close",&end);
    CHECK(n != n && *end == '(');
    CHECK(strtod(" -0X.8p+4?",&end) == -8 && *end == '?');
    CHECK(strtod("0x1.8p-!",&end) == 1.5 && *end == 'p');
    CHECK(strtod("0x.p2",&end) == 0 && *end == 'x');
    CHECK(atof("0x1.2p4") == 18);
    CHECK(float_bits(strtod("0x1.00000000000008p0",NULL)) == 0x3ff0000000000000ULL);
    CHECK(float_bits(strtod("0x1.0000000000000800000001p0",NULL)) == 0x3ff0000000000001ULL);
    CHECK(float_bits(strtod("0x1.fffffffffffff8p0",NULL)) == 0x4000000000000000ULL);
    CHECK(float_bits(strtod("0x1.fffffffffffffp1023",NULL)) == 0x7fefffffffffffffULL && !errno);
    CHECK(float_bits(strtod("0x1p-1074",NULL)) == 1 && !errno);
    CHECK(float_bits(strtod("-0x1p-1075",NULL)) == 0x8000000000000000ULL && errno == ERANGE);
    errno = 0;
    CHECK(float_bits(strtod("0x1.8p-1074",NULL)) == 2 && errno == ERANGE);
    errno = 0;
    CHECK(float_bits(strtod("0x1p999999999999999999999!",&end)) == 0x7ff0000000000000ULL && errno == ERANGE && *end == '!');
    errno = 0;
    CHECK(float_bits(strtod("1e309!",&end)) == 0x7ff0000000000000ULL && errno == ERANGE && *end == '!');
    errno = 0;
    CHECK(float_bits(strtod("-1e-9999",NULL)) == 0x8000000000000000ULL && errno == ERANGE);
    errno = 0;
    CHECK(strtod("0e-9999",NULL) == 0 && !errno);
    double d = 0;
    float f = 0;
    int used = -1;
    char suffix = 0;
    CHECK(sscanf(" 0x1.8p2,2.5!", "%la,%f%n%c", &d, &f, &used, &suffix) == 3);
    CHECK(d == 6 && f == 2.5f && used == 12 && suffix == '!');
    CHECK(sscanf("12.25X","%4lf%c",&d,&suffix) == 2 && d == 12.2 && suffix == '5');
    CHECK(sscanf("0XAp-1 3.5","%lA%F",&d,&f) == 2 && d == 5 && f == 3.5f);
    return 0;
}
