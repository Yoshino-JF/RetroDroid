// Local synthetic guest only. All paths belong to its private VFS.
#include <jni.h>
#include <stdio.h>
#include <errno.h>
#include <unistd.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/mman.h>
#include <stdint.h>
#include <fcntl.h>
#include <stdlib.h>

_Static_assert(O_DIRECTORY==0x4000,"guest ARM O_DIRECTORY");

#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)
#include "time_probe.h"
#include "neon_probe.h"
#include "vfp_probe.h"
#include "exclusive_probe.h"
#include "multiple_probe.h"
#include "scalar_probe.h"
#include "integer_div_probe.h"
#include "aeabi_div_probe.h"
#include "long_probe.h"
#include "float_probe.h"
#include "scan_probe.h"
#include "print_probe.h"
#include "sort_probe.h"
#include "jump_probe.h"
#include "tls_probe.h"
#include "mutex_probe.h"
#include "guard_probe.h"
#include "once_probe.h"
#include "reorder_probe.h"
#include "seek_probe.h"
#include "exit_probe.h"
#include "calloc_probe.h"
#include "alloc_errno_probe.h"
static void tls_nested_failure(void *p) {
    (void)p;
    (void)sort_limit_probe();
}

// Thumb ITT EQ with a skipped UDF followed by a skipped MOV. Keep the
// exact halfwords independent of assembler implicit IT handling.
__attribute__((naked,noinline,target("thumb")))
static unsigned skipped_thumb_trap(unsigned seed) {
    __asm__ volatile("cmp r0,#0\n\t.inst.n 0xbf04\n\t.inst.n 0xde00\n\t"
                     ".inst.n 0x2001\n\tbx lr");
}

// Exactly one guest data instruction touches the watched allocation.
// Use Thumb encodings for exclusive loads. The C wrapper runs in ARM mode.
__attribute__((noinline,target("thumb")))
static void exclusive_read(unsigned char *p, int pair) {
    if (pair) __asm__ volatile("ldrexd r2,r3,[%0]\n\tclrex"::"r"(p):"r2","r3","memory");
    else __asm__ volatile("ldrex r2,[%0]\n\tclrex"::"r"(p):"r2","memory");
}

// Ask for one extra byte so that an old suffix cannot pass a prefix check.
static int exact_contents(FILE *stream, const char *expected) {
    char bytes[16];
    size_t n = strlen(expected);
    return stream && n < sizeof(bytes) && !fseek(stream, 0, SEEK_SET) &&
           fread(bytes, 1, n+1, stream) == n && !memcmp(bytes, expected, n) &&
           feof(stream) && !ferror(stream);
}

static int reopened_as(const char *path, const char *expected) {
    FILE *stream = fopen(path, "rb");
    return exact_contents(stream, expected) && !fclose(stream);
}

JNIEXPORT jint JNICALL Java_demo_Save_probe(JNIEnv *env,jclass cls,jint op) {
    const char *a="/data/data/org.synthetic.save/slot";
    const char *b="/data/data/org.synthetic.save/moved";
    const unsigned char data[4]={0,127,255,17};
    unsigned char buf[5]={0};
    FILE *f;
    struct stat st;
    switch (op) {
    case 0:
        CHECK(!fopen(a,"rb") && errno==ENOENT);
        CHECK(!fopen(b,"rb") && errno==ENOENT);
        CHECK(!stat("/data/data/org.synthetic.save",&st) && S_ISDIR(st.st_mode));
        CHECK(!access("/data/data/org.synthetic.save/.",R_OK|W_OK|X_OK));
        CHECK(!fopen("/data/data/org.synthetic.save/","wb") && errno==EISDIR);
        f=fopen("/data/data/org.synthetic.save","rb");
        CHECK(f && !fstat(fileno(f),&st) && S_ISDIR(st.st_mode));
        CHECK(fread(buf,1,1,f)==0 && errno==EISDIR && ferror(f) && !feof(f));
        clearerr(f);
        CHECK(!ferror(f) && fgetc(f)==EOF && errno==EISDIR && ferror(f));
        CHECK(!fclose(f));
        int dir=open("/sdcard/synthetic/.",O_RDONLY|O_DIRECTORY);
        CHECK(dir>=3 && !fstat(dir,&st) && S_ISDIR(st.st_mode) && (st.st_mode&0777)==0555);
        CHECK(read(dir,buf,1)==-1 && errno==EISDIR && !close(dir));
        CHECK(!fopen("/sdcard/synthetic/","wb") && errno==EROFS);
        CHECK(!fopen("","rb") && errno==ENOENT);
        break;
    case 1:
        f=fopen(a,"wb");
        CHECK(f && fwrite(data,1,4,f)==4 && !fclose(f));
        break;
    case 2:
        f=fopen(a,"rb");
        CHECK(f && fread(buf,1,5,f)==4 && !memcmp(buf,data,4) && !fclose(f));
        break;
    case 3:
        CHECK(!rename(a,b));
        CHECK(!fopen(a,"rb") && errno==ENOENT);
        f=fopen(b,"rb");
        CHECK(f && fread(buf,1,4,f)==4 && !memcmp(buf,data,4) && !fclose(f));
        CHECK(!unlink(b));
        break;
    case 4: case 5: case 6: case 7: case 8: case 9: case 10: {
        enum { size = 8192 };
        unsigned char *src = malloc(size);
        unsigned char *dst = op == 6 ? malloc(size) : NULL;
        CHECK(src && (op != 6 || dst));
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        CHECK(f);
        if (op == 10) {
            CHECK(read(fileno(f), src, size) == size);
        } else if (op == 8) {
            CHECK(fread(src, size, 1, f) == 1);
        } else {
            CHECK(fread(src, 1, size, f) == size);
        }
        if (op != 8) CHECK(!fclose(f));
        if (op == 6) memcpy(dst, src, size);
        if (op == 7) CHECK(strlen((const char *)src) == 1);
        if (op == 9) {
            unsigned char *smaller = realloc(src, size-16);
            CHECK(smaller);
            src = smaller;
        }
        // Case 5 never touches the delivered bytes; case 6 reads only the copy.
        if (op == 4 || op == 6 || op == 10) {
            const volatile unsigned char *p = dst ? dst : src;
            CHECK(p[0] == 0x37 && p[size-1] == 0xa9);
        }
        free(src);
        if (op == 8) CHECK(!fclose(f));
        if (dst) free(dst);
        break;
    }
    case 11: case 12: case 13: {
        // The stream's pending byte and EOF state are not part of a mapping.
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        CHECK(f);
        if (op == 11) {
            CHECK(fgetc(f) == 0x37 && ungetc(0x55, f) == 0x55 && ftell(f) == 0);
        } else if (op == 12) {
            CHECK(!fseek(f, 0, SEEK_END) && fgetc(f) == EOF && feof(f));
        }
        unsigned char *p = mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, fileno(f), 4096);
        CHECK(p != MAP_FAILED && ((uintptr_t)p & 4095) == 0);
        if (op == 11) {
            CHECK(ftell(f) == 0 && !feof(f) && !ferror(f));
            CHECK(fgetc(f) == 0x55 && ftell(f) == 1 && fgetc(f) == 0);
        } else if (op == 12) {
            CHECK(ftell(f) == 8192 && feof(f) && !ferror(f));
        } else {
            CHECK(ftell(f) == 0 && !feof(f) && !ferror(f));
        }
        CHECK(!fclose(f));
        // A closed fd must not invalidate an existing private mapping.
        CHECK(p[0] == 0x42);
        if (op == 13) {
            CHECK(p[2] == 0xa9);
            for (int i=3; i<4096; ++i) CHECK(p[i] == 0);
        } else {
            CHECK(p[4095] == 0xa9);
        }
        CHECK(!munmap(p, 4096));
        break;
    }
    case 14: {
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        CHECK(f);
        int fd = fileno(f);
        CHECK(fd >= 0);
        errno = 0;
        CHECK(mmap(NULL, 0, PROT_READ, MAP_PRIVATE, fd, 0) == MAP_FAILED && errno == EINVAL);
        errno = 0;
        CHECK(mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, fd, 1) == MAP_FAILED && errno == EINVAL);
        CHECK(!fclose(f));
        errno = 0;
        CHECK(mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, fd, 0) == MAP_FAILED && errno == EBADF);
        errno = 0;
        CHECK(mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, -1, 0) == MAP_FAILED && errno == EBADF);
        break;
    }
    case 15: {
        for (int i=0; i<2; ++i) {
            unsigned char *p = mmap(NULL, 4096, PROT_READ|PROT_WRITE,
                                    MAP_ANONYMOUS|MAP_PRIVATE, -1, 0);
            CHECK(p != MAP_FAILED && ((uintptr_t)p & 4095) == 0);
            CHECK(p[0] == 0 && p[4095] == 0);
            p[0] = 0x42;
            p[4095] = 0xa9;
            CHECK(!munmap(p, 4096));
        }
        break;
    }
    case 16: {
        // The compatibility layer currently supports whole mappings only.
        unsigned char *p = mmap(NULL, 8192, PROT_READ|PROT_WRITE,
                                MAP_ANONYMOUS|MAP_PRIVATE, -1, 0);
        CHECK(p != MAP_FAILED);
        p[0] = 0x37;
        p[8191] = 0xa9;
        errno = 0;
        CHECK(munmap(p, 0) == -1 && errno == EINVAL);
        errno = 0;
        CHECK(munmap(p, 4096) == -1 && errno == EINVAL);
        errno = 0;
        CHECK(munmap(p+4096, 4096) == -1 && errno == EINVAL);
        CHECK(p[0] == 0x37 && p[8191] == 0xa9);
        CHECK(!munmap(p, 8192));
        break;
    }
    case 17: {
        // Rounding applies to both ends of the full-map lifecycle.
        unsigned char *p = mmap(NULL, 1, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0);
        CHECK(p != MAP_FAILED);
        unsigned char *q = malloc(64);
        CHECK(q && ((uintptr_t)q < (uintptr_t)p || (uintptr_t)q >= (uintptr_t)p + 4096));
        CHECK(!munmap(p, 1));
        CHECK(munmap(p, 1) == -1 && errno == EINVAL);
        CHECK(munmap(q, 64) == -1 && errno == EINVAL);
        free(q);
        CHECK(mmap(NULL, (size_t)-1, PROT_READ, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0) == MAP_FAILED && errno == ENOMEM);
        break;
    }
    case 18: {
        int fd = open("/sdcard/synthetic/range.bin", O_RDONLY);
        CHECK(fd >= 0);
        CHECK(mmap(NULL, 4096, PROT_READ|PROT_WRITE, MAP_SHARED, fd, 0) == MAP_FAILED && errno == EACCES);
        CHECK(mmap(NULL, 4096, PROT_READ, 0, fd, 0) == MAP_FAILED && errno == EINVAL);
        CHECK(!close(fd));
        fd = open("/sdcard/synthetic/", O_DIRECTORY|O_RDONLY);
        CHECK(fd >= 0);
        CHECK(mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, fd, 0) == MAP_FAILED && errno == ENODEV);
        CHECK(!close(fd));
        break;
    }
    case 19: {
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        CHECK(f);
        for(int i=0; i<2; ++i) {
            CHECK(!fseek(f, 0, SEEK_SET));
            CHECK(fread(buf, 1, 2, f) == 2);
            const volatile unsigned char *s = buf;
            CHECK(s[0] == 0x37 && s[1] == 0);
            unsigned char *p = malloc(4096);
            CHECK(p && fread(p, 1, 4096, f) == 4096);
            free(p);
        }
        CHECK(!fclose(f));
        break;
    }
    case 20: {
        // Cross the mapper's scratch-buffer bound, then prove that writing
        // a private page cannot change the stream or a later mapping.
        enum { size = 128 * 1024 + 3 };
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        CHECK(f);
        int fd = fileno(f);
        unsigned char *p = mmap(NULL, size, PROT_READ|PROT_WRITE, MAP_PRIVATE, fd, 0);
        CHECK(p != MAP_FAILED && p[0] == 0x37 && p[4096] == 0x42 && p[size-1] == 0xa9);
        p[0] = 0;
        p[size-1] = 0;
        CHECK(ftell(f) == 0 && fgetc(f) == 0x37);
        unsigned char *q = mmap(NULL, 3, PROT_READ, MAP_PRIVATE, fd, size-3);
        CHECK(q != MAP_FAILED && q[2] == 0xa9 && p[size-1] == 0);
        CHECK(ftell(f) == 1 && !feof(f) && !ferror(f) && !fclose(f));
        CHECK(!munmap(q, 3) && !munmap(p, size));
        break;
    }
    case 21:
        CHECK(sysconf(_SC_PAGESIZE) == 4096);
        CHECK(sysconf(_SC_PAGE_SIZE) == sysconf(_SC_PAGESIZE));
        break;
    case 22: {
        // Closing the underlying fd must not redirect an old FILE to a
        // different file after the integer descriptor has been recycled.
        FILE *old = tmpfile();
        CHECK(old);
        int fd = fileno(old);
        CHECK(fd >= 3 && !close(fd));
        f = tmpfile();
        CHECK(f && fileno(f) == fd && f != old);
        CHECK(fwrite(data, 1, 4, f) == 4 && !fseek(f, 0, SEEK_SET));
        errno = 0;
        CHECK(fileno(old) == -1 && errno == EBADF);
        errno = 0;
        CHECK(!fread(buf, 1, 1, old) && errno == EBADF && !ftell(f));
        errno = 0;
        CHECK(fgetc(old) == EOF && errno == EBADF && !ftell(f));
        errno = 0;
        CHECK(!fgets((char *)buf, sizeof(buf), old) && errno == EBADF && !ftell(f));
        errno = 0;
        CHECK(fflush(old) == EOF && errno == EBADF && !ftell(f));
        errno = 0;
        CHECK(fclose(old) == EOF && errno == EBADF);
        CHECK(fread(buf, 1, 4, f) == 4 && !memcmp(buf, data, 4) && !fclose(f));
        break;
    }
    case 23: {
        errno = 0;
        CHECK(read(-1, buf, 1) == -1 && errno == EBADF);
        errno = 0;
        CHECK(write(-1, data, 1) == -1 && errno == EBADF);
        errno = 0;
        CHECK(close(-1) == -1 && errno == EBADF);
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        CHECK(f && fgetc(f) == 0x37);
        errno = 0;
        CHECK(fputs("x", f) == EOF && errno == EBADF && ferror(f) && ftell(f) == 1);
        CHECK(!fseek(f, 2, SEEK_SET) && ferror(f));
        rewind(f);
        CHECK(!ferror(f) && !feof(f) && !ftell(f));
        errno = 0;
        CHECK(fprintf(f, "%d", 42) < 0 && errno == EBADF && ferror(f));
        CHECK(!fclose(f));
        break;
    }
    case 24: {
        f = fopen(a, "wb+");
        CHECK(f && fwrite(data, 1, 4, f) == 4);
        CHECK(!fseek(f, 1024*1024, SEEK_SET));
        errno = 0;
        CHECK(fputc('!', f) == EOF && errno == EFBIG && ferror(f));
        CHECK(ftell(f) == 1024*1024);
        rewind(f);
        CHECK(!ferror(f) && fread(buf,1,5,f)==4 && !memcmp(buf,data,4) && feof(f));
        CHECK(!fclose(f));
        break;
    }
    case 25: {
        volatile size_t big = (SIZE_MAX/2)+2;
        f = tmpfile();
        CHECK(f);
        errno = 0;
        CHECK(fwrite(data, big, 2, f) == 0 && errno == EOVERFLOW && ferror(f));
        rewind(f);
        CHECK(!ferror(f) && fgetc(f) == EOF && feof(f));
        rewind(f);
        CHECK(fprintf(f, "%d", 42) == 2 && !fseek(f, 0, SEEK_SET));
        errno = 0;
        CHECK(fread(buf, 2, big, f) == 0 && errno == EOVERFLOW && ferror(f) && !ftell(f));
        clearerr(f);
        CHECK(fread(buf, 1, 2, f) == 2 && !memcmp(buf, "42", 2));
        CHECK(!fclose(f));
        break;
    }
    case 26: {
        FILE *first = fopen(a, "wb");
        FILE *second = fopen(b, "wb");
        CHECK(first && second && fputc('A', first) == 'A' && fputc('B', second) == 'B');
        errno = 0;
        CHECK(!fflush(NULL) && errno == 0);
        f = fopen(a, "rb");
        CHECK(f && fgetc(f) == 'A' && !fclose(f));
        f = fopen(b, "rb");
        CHECK(f && fgetc(f) == 'B' && !fclose(f));
        CHECK(!fclose(first) && !fclose(second));
        break;
    }
    case 27: case 32: {
        // Opening a second stream must not require closing the creating one.
        FILE *left = fopen(a, "wb+");
        FILE *right = fopen(a, "rb+");
        CHECK(left && right && left != right);
        CHECK(fwrite("abcd", 1, 4, left) == 4 && !fflush(left));
        CHECK(ftell(left) == 4 && ftell(right) == 0 && fgetc(right) == 'a');
        CHECK(!fseek(right, 1, SEEK_SET) && fputc('X', right) == 'X' && !fflush(right));
        CHECK(ftell(left) == 4 && ftell(right) == 2);
        CHECK(!fseek(left, 3, SEEK_SET) && fputc('Y', left) == 'Y' && !fflush(left));
        CHECK(ftell(right) == 2 && reopened_as(a, "aXcY"));
        CHECK(exact_contents(right, "aXcY") && exact_contents(left, "aXcY"));
        if (op == 27) CHECK(!fclose(right) && !fclose(left));
        else CHECK(!fclose(left) && !fclose(right));
        CHECK(reopened_as(a, "aXcY"));
        break;
    }
    case 28: {
        f = fopen(a, "wb");
        CHECK(f && fputc('A', f) == 'A' && !fclose(f));
        FILE *first = fopen(a, "ab");
        FILE *second = fopen(a, "ab");
        CHECK(first && second);
        CHECK(fputc('B', first) == 'B' && !fflush(first));
        CHECK(!fseek(second, 0, SEEK_SET) && fputc('C', second) == 'C' && !fflush(second));
        CHECK(ftell(first) == 2 && ftell(second) == 3);
        CHECK(fputc('D', first) == 'D' && !fflush(first) && ftell(first) == 4);
        CHECK(!fclose(first) && !fclose(second) && reopened_as(a, "ABCD"));
        break;
    }
    case 29: {
        FILE *old = fopen(a, "wb+");
        CHECK(old && fwrite("old!", 1, 4, old) == 4 && !fflush(old));
        f = fopen(a, "wb+");
        CHECK(f && ftell(old) == 4 && ftell(f) == 0);
        CHECK(!fstat(fileno(old), &st) && st.st_size == 0 && exact_contents(old, ""));
        CHECK(fwrite("xy", 1, 2, f) == 2 && !fflush(f));
        CHECK(exact_contents(old, "xy"));
        CHECK(!fclose(f) && !fclose(old) && reopened_as(a, "xy"));
        break;
    }
    case 30: {
        FILE *source = fopen(a, "wb+");
        FILE *target = fopen(b, "wb+");
        CHECK(source && target);
        CHECK(fwrite("src", 1, 3, source) == 3 && !fflush(source));
        CHECK(fwrite("old", 1, 3, target) == 3 && !fflush(target));
        FILE *peer = fopen(b, "rb+");
        CHECK(peer && !rename(a, b));
        CHECK(!fopen(a, "rb") && errno == ENOENT && reopened_as(b, "src"));
        CHECK(fputc('!', source) == '!' && !fflush(source));
        CHECK(fputc('?', target) == '?' && !fflush(target));
        CHECK(exact_contents(peer, "old?") && reopened_as(b, "src!"));
        CHECK(!fseek(peer, 1, SEEK_SET) && fputc('X', peer) == 'X' && !fflush(peer));
        CHECK(exact_contents(target, "oXd?"));
        f = fopen(a, "wb");
        CHECK(f && fputc('N', f) == 'N' && !fclose(f));
        CHECK(!fclose(source) && !fclose(peer) && !fclose(target));
        CHECK(reopened_as(a, "N") && reopened_as(b, "src!"));
        break;
    }
    case 31: {
        FILE *old = fopen(a, "wb+");
        CHECK(old && fwrite("old", 1, 3, old) == 3 && !fflush(old));
        FILE *peer = fopen(a, "rb+");
        CHECK(peer && !unlink(a) && !fopen(a, "rb") && errno == ENOENT);
        f = fopen(a, "wb+");
        CHECK(f && fwrite("new", 1, 3, f) == 3 && !fflush(f));
        CHECK(fputc('!', old) == '!' && !fflush(old) && exact_contents(peer, "old!"));
        CHECK(!fseek(peer, 0, SEEK_SET) && fputc('O', peer) == 'O' && !fflush(peer));
        CHECK(exact_contents(old, "Old!") && exact_contents(f, "new"));
        CHECK(!fclose(f) && !fclose(old) && !fclose(peer));
        CHECK(reopened_as(a, "new"));
        break;
    }
    case 33: {
        // Test exclusion both while a descriptor exists and after reopening
        // from the isolated store. Neither rejection may truncate the file.
        f = fopen(a, "wbx");
        CHECK(f && fputs("keep", f) >= 0);
        CHECK(open(a, O_CREAT|O_EXCL|O_TRUNC|O_WRONLY, 0600) == -1 && errno == EEXIST);
        CHECK(!fclose(f));
        CHECK(!fopen(a, "wbx") && errno == EEXIST);
        CHECK(reopened_as(a, "keep"));
        CHECK(!unlink(a));
        int fd = open(a, O_CREAT|O_EXCL|O_RDWR, 0600);
        CHECK(fd >= 3 && write(fd, "new", 3) == 3 && !close(fd));
        CHECK(reopened_as(a, "new"));
        break;
    }
    case 34: {
        FILE *left = fopen(a, "wb+");
        CHECK(left && fwrite("abc", 1, 3, left) == 3);
        FILE *right = fopen(a, "rb+");
        CHECK(right && fgetc(right) == 'a' && ungetc('!', right) == '!');
        CHECK(!fseek(left, 0, SEEK_SET) && fputc('X', left) == 'X');
        CHECK(ftell(right) == 0 && fgetc(right) == '!' && fgetc(right) == 'b');
        CHECK(fgetc(right) == 'c' && fgetc(right) == EOF && feof(right));
        CHECK(!feof(left) && !ferror(left) && ftell(left) == 1);
        CHECK(!fseek(left, 0, SEEK_END) && fputc('d', left) == 'd');
        CHECK(feof(right) && !fseek(right, 0, SEEK_CUR) && fgetc(right) == 'd');
        CHECK(!fclose(left) && !fclose(right) && reopened_as(a, "Xbcd"));
        break;
    }
    case 35: case 36: case 37: case 38: case 39: case 40:
    case 41: case 42: case 43:
        return time_case(op-35);
    case 44: return neon_probe();
    case 45: return vfp_probe();
    case 54: return exclusive_probe();
    case 63: return multiple_probe();
    case 66: return scalar_probe();
    case 67: return (int)skipped_thumb_trap(9)-9;
    case 68: return integer_div_probe();
    case 69: return aeabi_div_probe();
    case 70: return long_probe();
    case 71: return float_probe();
    case 72: return scan_probe("/data/data/org.synthetic.save/scan");
    case 73: return print_probe();
    case 74: return print_limits_probe();
    case 75: return print_roundtrip_probe();
    case 76: return sort_probe();
    case 77: return sort_limit_probe();
    case 78: return jump_probe();
    case 79: return jump_out_of_sort(0);
    case 80: return jump_out_of_sort(1);
    case 81: return jump_between_sorts();
    case 82: return jump_register_probe();
    case 86: return mutex_probe();
    case 87: case 88: case 89: case 90: case 91: return guard_probe(op-86);
    case 93: return once_probe();
    case 94: return once_exit_probe();
    case 95: return once_recursive_probe();
    case 96: return reorder_probe();
    case 97: return seek_probe("/data/data/org.synthetic.save/seek-fixture");
    case 98: case 99: return exit_callback_probe(op-97);
    case 100: return calloc_probe();
    case 101: return alloc_errno_probe();
    case 92: {
        unsigned char b[2];
        f=fopen("/sdcard/synthetic/range.bin","rb");
        CHECK(f && fread(b,1,2,f)==2 && b[0]==0x37);
        CHECK(!fseek(f,4096,SEEK_SET) && fread(b,1,2,f)==2 && b[0]==0x42);
        CHECK(!fseek(f,4097,SEEK_SET) && fread(b,1,2,f)==2 && !b[0] && !b[1]);
        CHECK(!fclose(f));
        break;
    }
    case 83: return tls_probe();
    case 84: {
        unsigned error=tls_begin();
        return error ? error : tls_finish();
    }
    case 85: {
        pthread_t id;
        tls_mode=0;
        CHECK(!pthread_key_create(&tls_key,tls_nested_failure));
        CHECK(!pthread_create(&id,0,tls_worker,&tls_worker_object));
        CHECK(!pthread_join(id,0));
        return 1;
    }
    case 55: case 56: case 57: case 58: {
        // Both stack buffers are consumed. Only the timing of the first
        // volatile load relative to the second delivery changes.
        const int split = op >= 57;
        const int delayed = op == 56 || op == 58;
        unsigned char first[2], second[2];
        const volatile unsigned char *x = first, *y = second;
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        FILE *other = split ? fopen("/sdcard/synthetic/peer.bin", "rb") : f;
        CHECK(f && other && fread(first, 1, 2, f) == 2);
        if (!delayed) CHECK(x[0] == 0x37 && x[1] == 0);
        if (!split) CHECK(!fseek(other, 4096, SEEK_SET));
        CHECK(fread(second, 1, 2, other) == 2);
        CHECK(y[0] == (split ? 0x63 : 0x42) && y[1] == 0);
        if (delayed) CHECK(x[0] == 0x37 && x[1] == 0);

        // A large delivery per slot makes each leading run observable in
        // the normal handoff report, independently of the other slot.
        for (int i=0; i<=split; ++i) {
            FILE *stream = i ? other : f;
            unsigned char *p = malloc(4096);
            CHECK(p && !fseek(stream, 0, SEEK_SET) && fread(p, 1, 4096, stream) == 4096);
            free(p);
        }
        if (split) CHECK(!fclose(other));
        CHECK(!fclose(f));
        break;
    }
    case 64: case 65: {
        // The final result is identical. Only the extent of the first
        // store that overlaps the delivery differs.
        volatile uint32_t word;
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        CHECK(f && fread((void *)&word,1,4,f)==4);
        if (op==64) word=0x76543210u;
        else {
            volatile unsigned char *b=(volatile unsigned char *)&word;
            for (unsigned i=0;i<4;i++) b[i]=(unsigned char)(0x76543210u>>(8*i));
        }
        CHECK(word==0x76543210u);
        unsigned char *p=malloc(4096);
        CHECK(p && !fseek(f,0,SEEK_SET) && fread(p,1,4096,f)==4096);
        free(p);
        CHECK(!fclose(f));
        break;
    }
    case 59: case 60: case 61: case 62: {
        // A single byte immediately outside either edge leaves the watch
        // active. Touching either endpoint ends it before the middle load.
        unsigned char block[6];
        volatile unsigned char *s = block;
        s[0] = 0x55;
        s[5] = 0xaa;
        f = fopen("/sdcard/synthetic/range.bin", "rb");
        CHECK(f && !fseek(f, 4095, SEEK_SET));
        CHECK(fread(block+1, 1, 4, f) == 4);
        const unsigned index = op==59 ? 0 : op==60 ? 5 : op==61 ? 1 : 4;
        s[index] = 0x7e;
        // Read real data after the write even when the watch has stopped.
        CHECK(s[2] == 0x42 && s[3] == 0);
        CHECK(s[1] == (op==61 ? 0x7e : 0) && s[4] == (op==62 ? 0x7e : 0));
        CHECK(s[0] == (op==59 ? 0x7e : 0x55) && s[5] == (op==60 ? 0x7e : 0xaa));
        unsigned char *p = malloc(4096);
        CHECK(p && !fseek(f, 0, SEEK_SET) && fread(p, 1, 4096, f) == 4096);
        free(p);
        CHECK(!fclose(f));
        break;
    }
    case 46: case 47: case 48: case 49: case 50: case 51: case 52: case 53: {
        unsigned char *src=malloc(8192);
        f=fopen("/sdcard/synthetic/range.bin","rb");
        CHECK(f && src && fread(src,1,8192,f)==8192 && !fclose(f));
        unsigned char *p=src+8192-8;
        if (op==46) __asm__ volatile("ldrd r2,r3,[%0]"::"r"(p):"r2","r3","memory");
        if (op==47) __asm__ volatile("vldr d0,[%0]"::"r"(p):"d0","memory");
        if (op==48) __asm__ volatile("vldmia %0,{s0-s1}"::"r"(p):"d0","memory");
        if (op==49) {
            p+=8;
            __asm__ volatile("vldmdb %0!,{d0-d1}":"+r"(p)::"d0","d1","memory");
            CHECK(p==src+8192-16);
        }
        if (op==50 || op==51) exclusive_read(p,op==51);
        if (op==52) __asm__ volatile("swp r2,r3,[%0]"::"r"(p):"r2","memory");
        if (op==53) __asm__ volatile("vstmia %0,{d0}"::"r"(p):"memory");
        free(src);
        break;
    }
    default: return -1;
    }
    return 0;
}
