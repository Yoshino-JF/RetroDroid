// Only linked into the two synthetic ARM guests. The invalid addresses are
// guest ABI arguments, never dereferenced here or passed to a host syscall.
#include <time.h>
#include <sys/time.h>
#include <errno.h>
#include <stdint.h>
#include <string.h>

_Static_assert(sizeof(struct timespec)==8 && sizeof(struct timeval)==8 && sizeof(time_t)==4,
               "expected ARM32 time ABI");
_Static_assert(sizeof(struct tm)==44,"expected Bionic ARM32 tm");
static unsigned time_case(unsigned which) {
    struct timespec request={0,0}, remaining={19,23};
    struct timeval first, last;
    time_t wall;
    const uintptr_t edge=0x20000000u;
    errno=0;
    switch (which) {
    case 0:
        request.tv_sec=-1;
        CHECK(nanosleep(&request,&remaining)==-1 && errno==EINVAL);
        break;
    case 1:
        request.tv_nsec=1000000000;
        CHECK(nanosleep(&request,&remaining)==-1 && errno==EINVAL);
        request.tv_nsec=-1;
        CHECK(nanosleep(&request,&remaining)==-1 && errno==EINVAL);
        break;
    case 2: {
        volatile uintptr_t missing=0;
        CHECK(nanosleep((void *)missing,&remaining)==-1 && errno==EFAULT);
        CHECK(nanosleep((void *)(edge-4),&remaining)==-1 && errno==EFAULT);
        CHECK(nanosleep((void *)4,&remaining)==-1 && errno==EFAULT);
        CHECK(nanosleep((void *)UINTPTR_MAX,&remaining)==-1 && errno==EFAULT);
        break;
    }
    case 3:
        CHECK(gettimeofday((void *)(edge-4),NULL)==-1 && errno==EFAULT);
        CHECK(gettimeofday((void *)4,NULL)==-1 && errno==EFAULT);
        CHECK(gettimeofday((void *)UINTPTR_MAX,NULL)==-1 && errno==EFAULT);
        break;
    case 4:
        CHECK(time((void *)(edge-3))==(time_t)-1 && errno==EFAULT);
        CHECK(time((void *)4)==(time_t)-1 && errno==EFAULT);
        CHECK(time((void *)UINTPTR_MAX)==(time_t)-1 && errno==EFAULT);
        break;
    case 5: {
        time_t returned=time(&wall);
        CHECK(returned==wall && wall>0);
        CHECK(time(NULL)>=wall);
        CHECK(!gettimeofday(&first,NULL));
        CHECK(!nanosleep(&request,&remaining));
        request.tv_nsec=125000000;
        CHECK(!nanosleep(&request,&remaining));
        request.tv_sec=1;
        request.tv_nsec=999999999;
        CHECK(!nanosleep(&request,NULL));
        CHECK(!gettimeofday(&last,NULL));
        CHECK(last.tv_sec-first.tv_sec>=2 && last.tv_usec>=0 && last.tv_usec<1000000);
        break;
    }
    case 6: {
        struct tm d;
        // Keep this libc test independent of optional ARM NEON stores.
        memset(&d,0,sizeof d);
        d.tm_year=69; d.tm_mon=12; d.tm_mday=1; d.tm_isdst=-1;
        CHECK(mktime(&d)==0);
        CHECK(d.tm_year==70 && d.tm_mon==0 && d.tm_mday==1 && d.tm_wday==4 && !d.tm_yday && !d.tm_isdst);
        d.tm_year=101; d.tm_mon=-10; d.tm_mday=0; d.tm_sec=-1;
        CHECK(mktime(&d)==951782399 && d.tm_year==100 && d.tm_mon==1 && d.tm_mday==28);
        CHECK(d.tm_hour==23 && d.tm_min==59 && d.tm_sec==59 && d.tm_yday==58);
        d.tm_sec=60;
        CHECK(mktime(&d)==951782400 && d.tm_mday==29 && d.tm_yday==59 && d.tm_hour==0);
        break;
    }
    case 7: {
        time_t t=INT32_MAX;
        struct tm d;
        CHECK(localtime_r(&t,&d)==&d && mktime(&d)==INT32_MAX);
        d.tm_sec++;
        CHECK(mktime(&d)==-1 && errno==EOVERFLOW && d.tm_sec==8);
        t=INT32_MIN;
        CHECK(localtime_r(&t,&d)==&d && mktime(&d)==INT32_MIN);
        d.tm_sec--;
        errno=0;
        CHECK(mktime(&d)==-1 && errno==EOVERFLOW && d.tm_sec==51);
        t=-1; errno=0;
        CHECK(localtime_r(&t,&d)==&d && mktime(&d)==-1 && errno==0);
        // Sample every month in the signed 32-bit UTC range.
        for (t=INT32_MIN;t<INT32_MAX-1209600;t+=1209600) {
            CHECK(localtime_r(&t,&d)==&d && mktime(&d)==t);
        }
        break;
    }
    case 8: {
        time_t t=0;
        struct tm d;
        CHECK(!localtime_r(&t,(void *)(edge-sizeof(d)+4)) && errno==EFAULT);
        CHECK(!localtime_r((void *)4,&d) && errno==EFAULT);
        CHECK(!gmtime((void *)(edge-1)) && errno==EFAULT);
        CHECK(mktime((void *)(edge-24))==-1 && errno==EFAULT);
        break;
    }
    default: return __LINE__;
    }
    CHECK(remaining.tv_sec==19 && remaining.tv_nsec==23);
    return 0;
}
