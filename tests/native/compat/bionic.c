// All tests use only synthetic data. Return the failing source line to the host.
#include <wchar.h>
#include <wctype.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <sys/utsname.h>
#include <syslog.h>
#include <stdlib.h>
#include <libgen.h>
#include <math.h>

extern int __srget(FILE *);
// The current NDK annotates system's argument non-null. Probe the historical
// null availability query through the guest symbol without that assumption.
extern int guest_system(const char *) __asm__("system");
#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)

_Static_assert(sizeof(wchar_t) == 4 && sizeof(time_t) == 4, "ARM32 layout required");
_Static_assert(sizeof(struct utsname) == 390 && sizeof(struct tm) == 44, "ARM32 struct sizes");

static wchar_t a[8], b[8];
static char text[128], name[4096];
static struct tm civil;
static struct utsname uts;

__attribute__((visibility("default"))) unsigned bionic_probe(void) {
    CHECK(iswalpha('z') && !iswalpha(0x141) && !iswalpha(WEOF));
    CHECK(iswcntrl(127) && !iswcntrl(' ') && iswdigit('3') && !iswdigit('a'));
    CHECK(iswlower('x') && !iswlower('X') && iswupper('X') && !iswupper('x'));
    CHECK(iswprint(' ') && !iswprint(127) && iswpunct('_') && !iswpunct('z'));
    CHECK(iswspace(11) && !iswspace('!') && iswxdigit('F') && !iswxdigit('g'));
    CHECK(towlower('Q') == 'q' && towupper('y') == 'Y' && towupper(WEOF) == WEOF);
    CHECK(towlower(0x754c) == 0x754c);
    CHECK(wmemset(a, 0x1f680, 8) == a && a[7] == 0x1f680);
    CHECK(wcsncpy(a, L"世界", 5) == a && a[4] == 0 && a[5] == 0x1f680);
    CHECK(wcscmp(a, L"世界") == 0 && wcscmp(a, L"世") > 0);
    CHECK(wmemcpy(b, a, 8) == b && wmemcmp(a, b, 8) == 0);
    b[5] = 1;
    CHECK(wmemcmp(a, b, 6) > 0 && wcscmp(a, b) == 0);
    CHECK(wmemmove(b+1, b, 3) == b+1 && wcscmp(b, L"世世界") == 0);
    CHECK(wmemmove(b, b+1, 3) == b && wcscmp(b, a) == 0);
    CHECK(wcsncpy(b, L"123", 1) == b && b[1] == 0x754c);
    CHECK(wprintf(L"%ls:%d", a, 42) == 5);
    CHECK(strcoll("a", "b") < 0 && strcoll("a", "a") == 0);
    int exp = 0;
    union { float f; unsigned bits; } frac;
    frac.f = frexpf(-12.0f, &exp);
    CHECK(frac.bits == 0xbf400000 && exp == 4);
    union { double d; unsigned long long bits; } delta;
    delta.d = difftime(2147483647, -1);
    CHECK(delta.bits == 0x41e0000000000000ULL);
    time_t t = -1;
    CHECK(localtime_r(&t, &civil) == &civil && civil.tm_year == 69 && civil.tm_yday == 364);
    CHECK(strftime(text, sizeof(text), "%F %T %a %Z", &civil) == 27);
    CHECK(strcmp(text, "1969-12-31 23:59:59 Wed UTC") == 0);
    t = 951782400;
    CHECK(localtime_r(&t, &civil) == &civil && civil.tm_yday == 59);
    CHECK(strftime(text, 11, "%Y-%m-%d", &civil) == 10 && !strcmp(text, "2000-02-29"));
    text[0] = '!';
    CHECK(!strftime(text, 10, "%F", &civil) && text[0] == '!');
    CHECK(!strcmp(basename("/data/path///"), "path") && !strcmp(basename("///"), "/"));
    CHECK(!strcmp(basename(""), "."));
    // The legacy ABI must still be callable. Never use this name for host I/O.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    CHECK(tmpnam(name) == name && strcmp(tmpnam(NULL), name) != 0);
#pragma clang diagnostic pop
    FILE *f = tmpfile();
    CHECK(f && fwrite("xy", 1, 2, f) == 2 && !fseek(f, 0, SEEK_SET));
    CHECK(__srget(f) == 'x' && __srget(f) == 'y' && __srget(f) == EOF && feof(f));
    CHECK(freopen("/sdcard/vendor/title/data/file", "rb", f) == f);
    CHECK(!feof(f) && __srget(f) == 'a' && fclose(f) == 0);
    f = tmpfile();
    CHECK(f && !freopen("/sdcard/vendor/title/not-found", "rb", f));
    CHECK(!uname(&uts) && !strcmp(uts.sysname, "Linux") && !strcmp(uts.machine, "armv7l"));
    syslog(LOG_INFO, "probe %d", 27);
    CHECK(guest_system(NULL) == 0 && guest_system("") == -1);
    return 0;
}
