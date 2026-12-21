// No real threads, OS links or host commands. Run inside the ARM guest only.
#include <errno.h>
#include <jni.h>
#include <limits.h>
#include <pthread.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/stat.h>

#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)

// Both names translate to the key "app/slot" in their respective stores.
static const char *asset_path="/sdcard/vendor/title/app/slot";
static const char *slot_path="/data/data/org.synthetic.one/slot";
static FILE *pending;
__attribute__((visibility("default"))) unsigned mount_probe(void) {
    char buf[9];
    FILE *f = fopen(slot_path,"wb");
    CHECK(f && fwrite("save",1,4,f)==4 && !fclose(f));
    CHECK(!fopen(asset_path,"rb+") && errno==EROFS);
    CHECK(!fopen("/sdcard/vendor/title/app/../app/slot","wb") && errno==EROFS);
    CHECK(!fopen("/sdcard/vendor/title/new","ab") && errno==EROFS);
    CHECK(access(asset_path,W_OK)==-1 && errno==EROFS);
    CHECK(remove(asset_path)==-1 && errno==EROFS);
    CHECK(rename(slot_path,asset_path)==-1 && errno==EROFS);
    CHECK(rename(asset_path,slot_path)==-1 && errno==EROFS);
    CHECK(!rename(slot_path,slot_path));
    f=fopen(asset_path,"rb");
    struct stat st;
    CHECK(f && !fstat(fileno(f),&st) && !(st.st_mode & 0222));
    CHECK(!stat(asset_path,&st) && !(st.st_mode & 0222));
    CHECK(!fseek(f,131068,SEEK_SET));
    buf[8]='!';
    CHECK(fread(buf,1,8,f)==8 && !memcmp(buf,"abcdefgh",8) && buf[8]=='!');
    CHECK(fread(buf,1,8,f)==4 && feof(f) && !fclose(f));
    f=fopen(slot_path,"rb");
    CHECK(f && fread(buf,1,4,f)==4 && !memcmp(buf,"save",4) && !fclose(f));
    const char *tmp="/data/data/org.synthetic.one/temp";
    const char *renamed="/data/data/org.synthetic.one/new";
    f=fopen(tmp,"wb");
    CHECK(f && fwrite("xy",1,2,f)==2 && !rename(tmp,renamed));
    CHECK(fwrite("z",1,1,f)==1 && !fclose(f) && !fopen(tmp,"rb"));
    f=fopen(renamed,"rb+");
    CHECK(f && fread(buf,1,3,f)==3 && !memcmp(buf,"xyz",3));
    CHECK(!remove(renamed) && fwrite("!",1,1,f)==1 && !fclose(f) && !fopen(renamed,"rb"));
    pending=fopen("/data/data/org.synthetic.one/pending","wb");
    CHECK(pending && fwrite("open",1,4,pending)==4);
    return 0;
}
__attribute__((visibility("default"))) unsigned mount_finish(void) {
    CHECK(!fclose(pending));
    FILE *f=fopen(slot_path,"wb");
    CHECK(f && fwrite("next",1,4,f)==4 && !fclose(f));
    return 0;
}
extern unsigned __gnu_Unwind_Find_exidx(unsigned pc, int *count);
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t gate = PTHREAD_COND_INITIALIZER;
static pthread_cond_t other = PTHREAD_COND_INITIALIZER;
static volatile unsigned waiting, passed, inside;
static pthread_t worker[3];

// Same simple class and method names in different packages. Include one
// name previously handled unconditionally by the game's original bridge.
__attribute__((visibility("default"))) unsigned jni_probe(JNIEnv *env) {
    jclass a = (*env)->FindClass(env, "sample/one/Game");
    jclass b = (*env)->FindClass(env, "sample/two/Game");
    jmethodID first = (*env)->GetStaticMethodID(env, a, "GetCurrentTime", "()J");
    jmethodID second = (*env)->GetStaticMethodID(env, b, "GetCurrentTime", "()J");
    CHECK(first && second && first != second);
    CHECK((*env)->CallStaticLongMethod(env, a, first) == 111);
    CHECK((*env)->CallStaticLongMethod(env, b, second) == 222);
    jmethodID method = (*env)->GetStaticMethodID(env, a, "input", "(BZSI)I");
    jvalue args[4];
    args[0].b = -3;
    args[1].z = JNI_TRUE;
    args[2].s = -300;
    args[3].i = 42;
    CHECK((*env)->CallStaticIntMethodA(env, a, method, args) == 123);
    return 0;
}

static void *waiter(void *arg) {
    if (pthread_mutex_lock(&lock)) return (void *)1;
    ++waiting;
    if (pthread_cond_wait(&gate, &lock)) return (void *)2;
    if (inside) return (void *)3;
    inside = 1;
    // Woken peers cannot enter until the returned mutex has been released.
    sched_yield();
    ++passed;
    inside = 0;
    pthread_mutex_unlock(&lock);
    return arg;
}

__attribute__((visibility("default"))) unsigned cond_probe(void) {
    CHECK(pthread_cond_wait(&gate, &lock) == EPERM);
    CHECK(!pthread_cond_broadcast(&gate)); // no queued notification
    for (unsigned i=0; i<3; ++i)
        CHECK(!pthread_create(&worker[i], NULL, waiter, (void *)(i+10)));
    sched_yield();
    CHECK(waiting == 3 && passed == 0);
    CHECK(!pthread_cond_broadcast(&other));
    sched_yield();
    CHECK(!inside && !passed);
    CHECK(!pthread_mutex_lock(&lock));
    CHECK(!pthread_cond_signal(&gate));
    sched_yield();
    CHECK(!inside && !passed);
    CHECK(!pthread_mutex_unlock(&lock));
    sched_yield();
    CHECK(inside == 1 && !passed);
    CHECK(pthread_mutex_trylock(&lock) == EBUSY);
    sched_yield();
    CHECK(passed == 1 && !inside);
    CHECK(!pthread_mutex_lock(&lock));
    CHECK(!pthread_cond_broadcast(&gate));
    sched_yield();
    CHECK(!inside && passed == 1);
    CHECK(!pthread_mutex_unlock(&lock));
    for (unsigned i=0; i<3; ++i) {
        void *result = NULL;
        CHECK(!pthread_join(worker[i], &result));
        CHECK(result == (void *)(i+10));
    }
    CHECK(passed == 3 && !inside);
    return 0;
}

__attribute__((visibility("default"))) unsigned aux_probe(void) {
#if defined(__arm__) && !defined(__thumb__)
    unsigned half = 0, data[12];
    data[4] = 0; // Keep the halfword test independent of NEON vector zeroing.
    __asm__ volatile("strh %1, [%2, #-18]\n\tldrh %0, [%3, #18]"
        : "=&r"(half) : "r"(0x1234fed4), "r"(data+9), "r"(data) : "memory");
    CHECK(half == 0xfed4 && data[4] == 0xfed40000);
#endif
    char *end = NULL;
    errno = 0;
    CHECK(strtoll("  -0x8000000000000000!", &end, 0) == LLONG_MIN && *end == '!' && !errno);
    CHECK(strtoll("9223372036854775807", NULL, 10) == LLONG_MAX && !errno);
    CHECK(strtoll("9223372036854775808", NULL, 10) == LLONG_MAX && errno == ERANGE);
    errno = 0;
    CHECK(strtoll("-9223372036854775809", NULL, 10) == LLONG_MIN && errno == ERANGE);
    errno = 0;
    CHECK(strtoull("18446744073709551615", NULL, 10) == ULLONG_MAX && !errno);
    CHECK(strtoull("184467440737095516166!", &end, 10) == ULLONG_MAX && errno == ERANGE && *end == '!');
    errno = 0;
    CHECK(strtoull("-2", NULL, 10) == ULLONG_MAX - 1 && !errno);
    CHECK(strtoull("+0123", NULL, 0) == 83);
    CHECK(strtoll("zz", NULL, 36) == 1295);
    const char *invalid = "  -?";
    CHECK(strtoll(invalid, &end, 0) == 0 && end == invalid);
    CHECK(strtoull("1", NULL, 37) == 0 && errno == EINVAL);
    int entries = 0;
    unsigned table = __gnu_Unwind_Find_exidx((unsigned)&aux_probe, &entries);
    CHECK(table && entries > 0 && !(table & 3));
    CHECK(!__gnu_Unwind_Find_exidx(1, &entries) && !entries);
    char buf[64], path[48];
    buf[4] = '!';
    CHECK(readlink("/proc/self/exe", buf, 4) == 4 && !memcmp(buf, "/sys", 4) && buf[4] == '!');
    const char *asset = "/sdcard/vendor/title/data/file";
    FILE *f = fopen(asset, "rb");
    CHECK(f && snprintf(path, sizeof(path), "/proc/self/fd/%d", fileno(f)) > 0);
    CHECK(readlink(path, buf, sizeof(buf)) == (int)strlen(asset) && !memcmp(buf, asset, strlen(asset)));
    CHECK(fclose(f) == 0);
    CHECK(readlink(path, buf, sizeof(buf)) == -1 && errno == ENOENT);
    CHECK(readlink("/etc/hosts", buf, sizeof(buf)) == -1 && errno == ENOENT);
    return 0;
}
