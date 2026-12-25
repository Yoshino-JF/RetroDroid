#include <limits.h>
#include <errno.h>
#include <stdlib.h>

static unsigned long_probe(void) {
    char *end=NULL;
    errno=0;
    CHECK(strtoul("4294967296!",&end,10)==ULONG_MAX && errno==ERANGE && *end=='!');
    errno=0;
    CHECK(strtol("2147483648?",&end,10)==LONG_MAX && errno==ERANGE && *end=='?');
    errno=0;
    CHECK(strtol(" -2147483649!",&end,0)==LONG_MIN && errno==ERANGE && *end=='!');
    errno=0;
    CHECK(strtol("18446744073709551615",NULL,10)==LONG_MAX && errno==ERANGE);
    errno=0;
    CHECK(strtoul("-4294967296",NULL,10)==ULONG_MAX && errno==ERANGE);
    errno=0;
    CHECK(strtoul("-4294967295",NULL,10)==1 && !errno);
    CHECK(strtol(" -0x80000000@", &end,0)==LONG_MIN && *end=='@' && !errno);
    CHECK(strtol("2147483647",NULL,10)==LONG_MAX && !errno);
    CHECK(strtoul("+037777777777",NULL,0)==ULONG_MAX && !errno);
    CHECK(strtoul("zz",NULL,36)==1295 && !errno);
    const char *bad="  +?";
    CHECK(strtol(bad,&end,0)==0 && end==bad);
    CHECK(strtol(bad,&end,1)==0 && end==bad && errno==EINVAL);
    errno=0;
    CHECK(strtoul(bad,&end,37)==0 && end==bad && errno==EINVAL);
    errno=0;
    return 0;
}
