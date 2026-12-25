// No real threads, OS links or host commands. Run inside the ARM guest only.
#include <errno.h>
#include <fcntl.h>
#include <jni.h>
#include <limits.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/stat.h>
#include <sys/mman.h>
#include <sys/time.h>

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
__attribute__((visibility("default"))) unsigned compat_alloc_errno_probe(void) {
    return alloc_errno_probe();
}
__attribute__((visibility("default"))) unsigned compat_calloc_probe(void) {
    return calloc_probe();
}
__attribute__((visibility("default"))) unsigned compat_exit_probe(unsigned op) {
    return exit_callback_probe(op);
}
__attribute__((visibility("default"))) unsigned compat_seek_probe(void) {
    return seek_probe("/data/data/org.synthetic.one/seek-fixture");
}
__attribute__((visibility("default"))) unsigned compat_reorder_probe(void) {
    return reorder_probe();
}
__attribute__((visibility("default"))) unsigned compat_once_probe(unsigned op) {
    return op ? once_exit_probe() : once_probe();
}
__attribute__((visibility("default"))) unsigned compat_guard_probe(unsigned op) {
    return guard_probe(op);
}
__attribute__((visibility("default"))) unsigned compat_mutex_probe(void) {
    return mutex_probe();
}
__attribute__((visibility("default"))) unsigned compat_tls_pair(unsigned finish) {
    return finish ? tls_finish() : tls_begin();
}
__attribute__((visibility("default"))) unsigned compat_tls_probe(void) {
    return tls_probe();
}
__attribute__((visibility("default"))) unsigned compat_jump_probe(unsigned op) {
    if (op==0) return jump_probe();
    if (op==3) return jump_between_sorts();
    if (op==4) return jump_register_probe();
    return jump_out_of_sort(op==2);
}
__attribute__((visibility("default"))) unsigned compat_sort_probe(void) {
    return sort_probe();
}
__attribute__((visibility("default"))) unsigned compat_print_roundtrip_probe(void) {
    return print_roundtrip_probe();
}
__attribute__((visibility("default"))) unsigned compat_print_limits_probe(void) {
    return print_limits_probe();
}
__attribute__((visibility("default"))) unsigned compat_print_probe(void) {
    return print_probe();
}
__attribute__((visibility("default"))) unsigned compat_scan_probe(void) {
    return scan_probe("/data/data/org.synthetic.one/scan");
}
__attribute__((visibility("default"))) unsigned compat_float_probe(void) {
    return float_probe();
}
__attribute__((visibility("default"))) unsigned compat_long_probe(void) {
    return long_probe();
}
__attribute__((visibility("default"))) unsigned compat_aeabi_div_probe(void) {
    return aeabi_div_probe();
}
__attribute__((visibility("default"))) unsigned compat_integer_div_probe(void) {
    return integer_div_probe();
}
__attribute__((visibility("default"))) unsigned compat_scalar_probe(void) {
    return scalar_probe();
}
__attribute__((visibility("default"))) unsigned compat_multiple_probe(void) {
    return multiple_probe();
}
__attribute__((visibility("default"),naked))
unsigned compat_slice_load(unsigned *dst, unsigned value) {
    // A direct branch forces a cycle check. Both modes resume at entry + 8.
    __asm__ volatile("ldrex r3,[r0]\n\t"
#ifdef __thumb__
                     "b.n 1f\n\tnop\n\t"
#else
                     "b 1f\n\t"
#endif
                     "1: strex r3,r1,[r0]\n\tmov r0,r3\n\tbx lr");
}
__attribute__((visibility("default"))) unsigned compat_exclusive_probe(void) {
    return exclusive_probe();
}
// Try a store without a load inside this call. No caller reservation may
// be inherited by a callback or resurrected on return.
__attribute__((visibility("default"),naked,target("thumb")))
unsigned compat_exclusive_attempt(unsigned *dst, unsigned value) {
    __asm__ volatile("strex r2,r1,[r0]\n\tmov r0,r2\n\tbx lr");
}
__attribute__((visibility("default"))) unsigned compat_vfp_probe(void) {
    return vfp_probe();
}
__attribute__((visibility("default"))) unsigned compat_neon_probe(void) {
    return neon_probe();
}
__attribute__((visibility("default"))) unsigned compat_time_case(unsigned which) {
    return time_case(which);
}

// Both names translate to the key "app/slot" in their respective stores.
static const char *asset_path="/sdcard/vendor/title/app/slot";
static const char *slot_path="/data/data/org.synthetic.one/slot";
static FILE *pending;
__attribute__((visibility("default"))) unsigned mount_probe(void) {
    char buf[9];
    struct stat st;
    CHECK(!stat("/sdcard/vendor/title",&st) && S_ISDIR(st.st_mode) && (st.st_mode & 0777)==0555);
    CHECK(!stat("/sdcard/vendor/title/",&st) && S_ISDIR(st.st_mode));
    CHECK(!access("/sdcard/vendor/title",F_OK));
    CHECK(!access("/sdcard/vendor/title//.",R_OK|X_OK));
    CHECK(access("/sdcard/vendor/title/",W_OK)==-1 && errno==EROFS);
    FILE *directory=fopen("/sdcard/vendor/title/","rb");
    CHECK(directory && !fstat(fileno(directory),&st) && S_ISDIR(st.st_mode));
    CHECK(fgetc(directory)==EOF && errno==EISDIR && ferror(directory) && !feof(directory));
    CHECK(!fclose(directory));
    CHECK(stat("/sdcard/vendor/title2",&st)==-1 && errno==ENOENT);
    CHECK(access("/sdcard/vendor/title/missing",F_OK)==-1 && errno==ENOENT);
    CHECK(!stat("/data/data/org.synthetic.one",&st) && S_ISDIR(st.st_mode) && (st.st_mode&0777)==0700);
    CHECK(!stat("/data/data/org.synthetic.one/",&st) && S_ISDIR(st.st_mode));
    CHECK(!access("/data/data/org.synthetic.one/./",R_OK|W_OK|X_OK));
    CHECK(!fopen("/data/data/org.synthetic.one","wb") && errno==EISDIR);
    int app=open("/data/data/org.synthetic.one/",O_RDONLY|O_DIRECTORY);
    int asset=open("/sdcard/vendor/title",O_RDONLY);
    CHECK(app>=3 && asset>=3 && app!=asset);
    CHECK(!fstat(app,&st) && S_ISDIR(st.st_mode) && (st.st_mode&0777)==0700);
    CHECK(!fstat(asset,&st) && S_ISDIR(st.st_mode) && (st.st_mode&0777)==0555);
    char link[48], name[64];
    CHECK(snprintf(link,sizeof(link),"/proc/self/fd/%d",app)>0);
    CHECK(readlink(link,name,sizeof(name))==strlen("/data/data/org.synthetic.one/"));
    buf[0]='!';
    CHECK(read(app,buf,1)==-1 && errno==EISDIR && buf[0]=='!');
    CHECK(write(asset,buf,1)==-1 && errno==EBADF);
    CHECK(!close(app) && !close(asset));
    CHECK(fstat(app,&st)==-1 && errno==EBADF);
    CHECK(read(app,buf,1)==-1 && errno==EBADF);
    CHECK(close(app)==-1 && errno==EBADF);
    CHECK(readlink(link,name,sizeof(name))==-1 && errno==ENOENT);
    CHECK(open(asset_path,O_RDONLY|O_DIRECTORY)==-1 && errno==ENOTDIR);
    CHECK(open("/sdcard/vendor/title/absent",O_RDONLY|O_DIRECTORY)==-1 && errno==ENOENT);
    CHECK(stat("/data/data/org.synthetic.oneX",&st)==-1 && errno==ENOENT);
    FILE *f = fopen(slot_path,"wb");
    CHECK(f && fwrite("save",1,4,f)==4 && !fclose(f));
    CHECK(open(slot_path,O_RDONLY|O_DIRECTORY)==-1 && errno==ENOTDIR);
    int held[509];
    for(int i=0;i<509;i++) {
        held[i]=open("/sdcard/vendor/title",O_RDONLY|O_DIRECTORY);
        CHECK(held[i]>=3 && held[i]<512);
    }
    CHECK(open(asset_path,O_RDONLY)==-1 && errno==EMFILE);
    CHECK(tmpfile()==NULL && errno==EMFILE);
    CHECK(!close(held[20]));
    CHECK((held[20]=open(slot_path,O_RDONLY))>=3 && held[20]<512);
    for(int i=0;i<509;i++)CHECK(!close(held[i]));
    CHECK(!fopen(asset_path,"rb+") && errno==EROFS);
    CHECK(!fopen("/sdcard/vendor/title/app/../app/slot","wb") && errno==EROFS);
    CHECK(!fopen("/sdcard/vendor/title/new","ab") && errno==EROFS);
    CHECK(access(asset_path,W_OK)==-1 && errno==EROFS);
    CHECK(remove(asset_path)==-1 && errno==EROFS);
    CHECK(rename(slot_path,asset_path)==-1 && errno==EROFS);
    CHECK(rename(asset_path,slot_path)==-1 && errno==EROFS);
    CHECK(!rename(slot_path,slot_path));
    f=fopen(asset_path,"rb");
    CHECK(f && !fstat(fileno(f),&st) && !(st.st_mode & 0222));
    CHECK(!stat(asset_path,&st) && !(st.st_mode & 0222));
    CHECK(!fseek(f,131068,SEEK_SET));
    CHECK(fgetc(f)=='a' && ungetc('Z',f)=='Z');
    CHECK(ftell(f)==131068 && fgetc(f)=='Z');
    fpos_t saved_position;
    CHECK(ungetc('Q',f)=='Q' && !fgetpos(f,&saved_position) && fgetc(f)=='Q');
    CHECK(!fsetpos(f,&saved_position) && fgetc(f)=='a');
    CHECK(!fseek(f,131068,SEEK_SET));
    buf[8]='!';
    CHECK(fread(buf,1,8,f)==8 && !memcmp(buf,"abcdefgh",8) && buf[8]=='!');
    CHECK(fread(buf,1,8,f)==4 && feof(f));
    CHECK(ftell(f)==131080 && feof(f));
    CHECK(!fgetpos(f,&saved_position) && feof(f));
    CHECK(!fseek(f,0,SEEK_CUR) && !feof(f));
    CHECK(!fclose(f));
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
// Exercise a replacement while all three handles remain live across a
// rejected checkpoint. The deleted destination must never be republished.
static const char *stage_path="/data/data/org.synthetic.one/stage";
static const char *excess_path="/data/data/org.synthetic.one/excess";
static FILE *replaced, *staged;
static int append_fd;
__attribute__((visibility("default"))) unsigned mount_replace(void) {
    replaced=fopen(slot_path,"rb+");
    staged=fopen(stage_path,"wb+");
    CHECK(replaced && staged && fwrite("A\0C",1,3,staged)==3);
    append_fd=open(stage_path,O_WRONLY|O_APPEND);
    CHECK(append_fd>=3 && !rename(stage_path,slot_path));
    CHECK(!fseek(staged,1,SEEK_SET) && fputc('B',staged)=='B');
    CHECK(write(append_fd,"\0D",2)==2 && fwrite("lost",1,4,replaced)==4);
    FILE *over=fopen(excess_path,"wb");
    CHECK(over && !fseek(over,(1<<20)-1,SEEK_SET) && fputc('!',over)=='!' && !fclose(over));
    return 0;
}
__attribute__((visibility("default"))) unsigned mount_reduce(void) {
    CHECK(!unlink(excess_path));
    CHECK(!fclose(replaced) && !fclose(staged) && !close(append_fd));
    return 0;
}
__attribute__((visibility("default"))) unsigned mount_cold(void) {
    char buf[6];
    FILE *f=fopen(slot_path,"rb");
    CHECK(f && fread(buf,1,sizeof(buf),f)==5 && feof(f) && !memcmp(buf,"ABC\0D",5));
    CHECK(!fclose(f) && access(stage_path,F_OK)==-1 && errno==ENOENT);
    CHECK(access(excess_path,F_OK)==-1 && errno==ENOENT);
    return 0;
}
extern unsigned __gnu_Unwind_Find_exidx(unsigned pc, int *count);
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t gate = PTHREAD_COND_INITIALIZER;
static pthread_cond_t other = PTHREAD_COND_INITIALIZER;
static volatile unsigned waiting, passed, inside;
static pthread_t worker[3];

static void *jni_pending_worker(void *arg) {
    JavaVM *vm = arg;
    JNIEnv *env = NULL;
    if ((*vm)->AttachCurrentThread(vm, &env, NULL) || !env ||
        (*env)->ExceptionCheck(env) || (*env)->ExceptionOccurred(env))
        return (void *)1;
    jclass cls = (*env)->FindClass(env, "java/lang/IllegalStateException");
    if (!cls || (*env)->ThrowNew(env, cls, NULL) || !(*env)->ExceptionCheck(env))
        return (void *)2;
    if ((*vm)->DetachCurrentThread(vm)) return (void *)3;
    env = NULL;
    if ((*vm)->AttachCurrentThreadAsDaemon(vm, &env, NULL) || !env ||
        (*env)->ExceptionCheck(env) || (*env)->ExceptionOccurred(env))
        return (void *)4;
    return (*vm)->DetachCurrentThread(vm) ? (void *)5 : NULL;
}

// Same simple class and method names in different packages. Include one
// name previously handled unconditionally by the game's original bridge.
__attribute__((visibility("default"))) unsigned jni_probe(JNIEnv *env) {
    jclass a = (*env)->FindClass(env, "sample/one/Game");
    jclass b = (*env)->FindClass(env, "sample/two/Game");
    jclass again = (*env)->FindClass(env, "sample/one/Game");
    CHECK(a && b && again);
    CHECK((*env)->IsSameObject(env, a, again));
    CHECK(!(*env)->IsSameObject(env, a, b));
    jobject global = (*env)->NewGlobalRef(env, again);
    CHECK(global);
    (*env)->DeleteLocalRef(env, again);
    CHECK((*env)->IsSameObject(env, global, a));
    CHECK(!(*env)->IsSameObject(env, global, b));
    (*env)->DeleteGlobalRef(env, global);
    jclass meta = (*env)->FindClass(env, "java/lang/Class");
    CHECK(meta && (*env)->IsSameObject(env, meta, (*env)->GetObjectClass(env, a)));
    jstring s1 = (*env)->NewStringUTF(env, "same");
    jstring s2 = (*env)->NewStringUTF(env, "same");
    CHECK(s1 && s2 && !(*env)->IsSameObject(env, s1, s2));
    {
        const jchar units[] = {'A',0,0xd83d,0xde00,'B'};
        const char encoded[] = "A\xc0\x80\xed\xa0\xbd\xed\xb8\x80" "B";
        jstring s = (*env)->NewString(env,units,5);
        CHECK(s && (*env)->GetStringUTFLength(env,s)==10);
        jboolean copied = JNI_FALSE;
        const jchar *raw = (*env)->GetStringChars(env,s,&copied);
        CHECK(copied && raw && !memcmp(raw,units,sizeof units));
        (*env)->ReleaseStringChars(env,s,raw);
        copied = JNI_FALSE;
        const char *copy = (*env)->GetStringUTFChars(env,s,&copied);
        CHECK(copied && copy && !memcmp(copy,encoded,sizeof encoded));
        jstring roundtrip = (*env)->NewStringUTF(env,copy);
        (*env)->ReleaseStringUTFChars(env,s,copy);
        CHECK((*env)->GetStringLength(env,roundtrip)==5);
        jchar wide[5] = {17,18,19,20,21};
        char narrow[8] = "???????";
        jclass bounds = (*env)->FindClass(env,"java/lang/StringIndexOutOfBoundsException");
        for(int k=0;k<4;k++){
            if(k==0)(*env)->GetStringRegion(env,s,4,2,wide);
            if(k==1)(*env)->GetStringUTFRegion(env,s,-1,1,narrow);
            if(k==2)(*env)->GetStringRegion(env,s,0,-1,wide);
            if(k==3)(*env)->GetStringUTFRegion(env,s,0x7fffffff,1,narrow);
            CHECK((*env)->ExceptionCheck(env));
            jthrowable thrown=(*env)->ExceptionOccurred(env);
            (*env)->ExceptionClear(env);
            CHECK(thrown && (*env)->IsSameObject(env,(*env)->GetObjectClass(env,thrown),bounds));
            CHECK(wide[0]==17 && wide[1]==18 && narrow[0]=='?');
        }
        (*env)->GetStringRegion(env,roundtrip,0,5,wide);
        CHECK(!memcmp(wide,units,sizeof units));
        (*env)->GetStringUTFRegion(env,s,2,1,narrow);
        CHECK(!memcmp(narrow,encoded+3,3) && narrow[3]=='?');
        (*env)->GetStringUTFRegion(env,s,4,1,narrow);
        CHECK(narrow[0]=='B');
        (*env)->GetStringUTFRegion(env,s,5,0,narrow);
        CHECK(narrow[0]=='B' && !(*env)->ExceptionCheck(env));
    }
    CHECK((*env)->IsSameObject(env, (*env)->GetObjectClass(env, s1),
                               (*env)->FindClass(env, "java/lang/String")));
    jintArray nums = (*env)->NewIntArray(env, 2);
    CHECK(nums && (*env)->IsSameObject(env, (*env)->GetObjectClass(env, nums),
                                       (*env)->FindClass(env, "[I")));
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
    JavaVM *vm = NULL;
    CHECK((*env)->GetJavaVM(env, &vm) == JNI_OK && vm);
    jclass error = (*env)->FindClass(env, "java/lang/RuntimeException");
    CHECK(error && !(*env)->ExceptionCheck(env) && !(*env)->ExceptionOccurred(env));
    CHECK((*env)->ThrowNew(env, error, "test message") == JNI_OK);
    CHECK((*env)->ExceptionCheck(env));
    jthrowable pending = (*env)->ExceptionOccurred(env);
    pthread_t thread;
    void *status = (void *)1;
    CHECK(!pthread_create(&thread, NULL, jni_pending_worker, vm));
    CHECK(!pthread_join(thread, &status) && !status);
    jthrowable second_ref = (*env)->ExceptionOccurred(env);
    (*env)->ExceptionClear(env);
    CHECK(pending && (*env)->IsSameObject(env, pending, second_ref));
    CHECK((*env)->IsSameObject(env, error, (*env)->GetObjectClass(env, pending)));
    jmethodID get_message = (*env)->GetMethodID(env, error, "getMessage", "()Ljava/lang/String;");
    CHECK(get_message);
    jstring message = (*env)->CallObjectMethod(env, pending, get_message);
    CHECK(message);
    const char *text = (*env)->GetStringUTFChars(env, message, NULL);
    CHECK(text && !strcmp(text, "test message"));
    (*env)->ReleaseStringUTFChars(env, message, text);
    CHECK((*env)->Throw(env, pending) == JNI_OK && (*env)->ExceptionCheck(env));
    jthrowable rethrown = (*env)->ExceptionOccurred(env);
    (*env)->ExceptionClear(env);
    CHECK((*env)->IsSameObject(env, pending, rethrown));
    CHECK((*env)->ThrowNew(env, error, NULL) == JNI_OK);
    (*env)->ExceptionDescribe(env);
    CHECK(!(*env)->ExceptionCheck(env) && !(*env)->ExceptionOccurred(env));
    // Reject an unterminated message at the copy limit without installing it.
    static char oversized[4098];
    memset(oversized, 'x', sizeof oversized - 1);
    CHECK((*env)->ThrowNew(env, error, oversized) < 0);
    CHECK(!(*env)->ExceptionCheck(env));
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

// Each file has an independent host read script.
__attribute__((visibility("default"))) unsigned read_fault_probe(void) {
    char buf[8];
    int fd=open("/sdcard/vendor/title/fault/short",O_RDONLY);
    CHECK(fd>=3);
    CHECK(read(fd,buf,6)==6 && !memcmp(buf,"ABCDEF",6));
    CHECK(lseek(fd,0,SEEK_SET)==0);
    memset(buf,'!',sizeof(buf));
    CHECK(read(fd,buf,sizeof(buf))==6 && !memcmp(buf,"ABCDEF!!",8));
    CHECK(!close(fd));

    fd=open("/sdcard/vendor/title/fault/fd",O_RDONLY);
    CHECK(fd>=3);
    memset(buf,'!',sizeof(buf));
    errno=0;
    CHECK(read(fd,buf,6)==-1 && errno==EIO);
    CHECK(lseek(fd,0,SEEK_CUR)==0 && !memcmp(buf,"!!!!!!!!",8));
    CHECK(read(fd,buf,6)==6 && !memcmp(buf,"ABCDEF",6));
    CHECK(!close(fd));

    FILE *f=fopen("/sdcard/vendor/title/fault/stream","rb");
    CHECK(f);
    memset(buf,'!',sizeof(buf));
    errno=0;
    CHECK(fread(buf,1,6,f)==0 && errno==EIO);
    CHECK(ferror(f) && !feof(f) && ftell(f)==0 && !memcmp(buf,"!!!!!!!!",8));
    clearerr(f);
    CHECK(!ferror(f) && !feof(f));
    CHECK(fread(buf,1,6,f)==6 && !memcmp(buf,"ABCDEF",6));
    CHECK(!ferror(f) && !feof(f) && ftell(f)==6);
    CHECK(fgetc(f)==EOF && feof(f) && !ferror(f));
    CHECK(!fclose(f));

    f=fopen("/sdcard/vendor/title/fault/partial","rb");
    CHECK(f);
    memset(buf,'!',sizeof(buf));
    errno=0;
    CHECK(fread(buf,1,6,f)==2 && errno==EIO);
    CHECK(ferror(f) && !feof(f) && ftell(f)==2 && !memcmp(buf,"AB!!!!!!",8));
    clearerr(f);
    CHECK(fread(buf+2,1,4,f)==4 && !memcmp(buf,"ABCDEF!!",8));
    CHECK(!ferror(f) && !feof(f) && ftell(f)==6);
    CHECK(!fclose(f));

    f=fopen("/sdcard/vendor/title/fault/map","rb");
    CHECK(f && !fseek(f,3,SEEK_SET) && ungetc('!',f)=='!' && ftell(f)==2);
    fd=fileno(f);
    CHECK(fd>=3);
    errno=0;
    CHECK(mmap(NULL,4096,PROT_READ,MAP_PRIVATE,fd,0)==MAP_FAILED && errno==EIO);
    CHECK(ftell(f)==2 && !feof(f) && !ferror(f));
    CHECK(fgetc(f)=='!' && ftell(f)==3);
    CHECK(fread(buf,1,3,f)==3 && !memcmp(buf,"DEF",3));
    CHECK(!ferror(f) && !feof(f) && !fclose(f));

    // A failed read-ahead beyond this request must not poison the file.
    f=fopen("/sdcard/vendor/title/fault/ahead","rb");
    CHECK(f && fread(buf,1,2,f)==2 && !memcmp(buf,"AB",2));
    CHECK(ftell(f)==2 && !feof(f) && !ferror(f));
    CHECK(ungetc('!',f)=='!' && read(fileno(f),buf,0)==0);
    errno=0;
    CHECK(read(fileno(f),(void *)(uintptr_t)UINT32_MAX,2)==-1 && errno==EFAULT);
    CHECK(ftell(f)==1 && fgetc(f)=='!' && fgetc(f)=='C');
    CHECK(!fclose(f));

    f=fopen("/sdcard/vendor/title/fault/cross","rb");
    CHECK(f && !fseek(f,131070,SEEK_SET));
    memset(buf,'!',sizeof(buf));
    errno=0;
    CHECK(fread(buf,1,8,f)==4 && !memcmp(buf,"XXAB!!!!",8) && errno==EIO);
    CHECK(ferror(f) && !feof(f) && ftell(f)==131074);
    clearerr(f);
    CHECK(fread(buf+4,1,4,f)==4 && !memcmp(buf,"XXABCDEF",8));
    CHECK(!fseek(f,131070,SEEK_SET) && fread(buf,1,8,f)==8 && !memcmp(buf,"XXABCDEF",8));
    CHECK(!fclose(f));

    f=fopen("/sdcard/vendor/title/fault/line","rb");
    CHECK(f);
    errno=0;
    CHECK(!fgets(buf,sizeof(buf),f) && errno==EIO);
    CHECK(ferror(f) && !feof(f) && ftell(f)==1);
    clearerr(f);
    CHECK(fgets(buf,sizeof(buf),f)==buf && !strcmp(buf,"BCDEF") && feof(f) && !ferror(f));
    CHECK(!fclose(f));

    // A failed provider fill is distinguishable from EOF. A failed lookahead
    // beyond the width of a completed conversion must not poison the stream.
    unsigned value=0;
    f=fopen("/sdcard/vendor/title/fault/scan","rb");
    CHECK(f);
    errno=0;
    CHECK(fscanf(f,"%x",&value)==EOF && ferror(f) && !feof(f) && errno==EIO);
    CHECK(!value && !ftell(f));
    clearerr(f);
    CHECK(fscanf(f,"%x",&value)==1 && value==0xabcdef && ftell(f)==6);
    CHECK(feof(f) && !ferror(f) && !fclose(f));

    f=fopen("/sdcard/vendor/title/fault/scan-ahead","rb");
    CHECK(f);
    errno=0;
    CHECK(fscanf(f,"%2x",&value)==1 && value==0xab && !errno);
    CHECK(!ferror(f) && !feof(f) && ftell(f)==2);
    CHECK(fscanf(f,"%2s",buf)==1 && !strcmp(buf,"CD") && fgetc(f)=='E');
    CHECK(!fclose(f));

    f=fopen("/sdcard/vendor/title/fault/scan-partial","rb");
    CHECK(f);
    memset(buf,'!',sizeof(buf));
    errno=0;
    CHECK(fscanf(f,"%2c%2c",buf,buf+2)==1 && !memcmp(buf,"AB!!!!!!",8));
    CHECK(ferror(f) && !feof(f) && errno==EIO && ftell(f)==2);
    clearerr(f);
    CHECK(fscanf(f,"%4c",buf+2)==1 && !memcmp(buf,"ABCDEF!!",8));
    CHECK(!feof(f) && !ferror(f) && !fclose(f));

    f=fopen("/sdcard/vendor/title/fault/scan-short","rb");
    CHECK(f && fscanf(f,"%2x",&value)==1 && value==0xab && ungetc('!',f)=='!');
    CHECK(fscanf(f,"%x",&value)==0 && ftell(f)==1 && fgetc(f)=='!');
    CHECK(fscanf(f,"%4[A-Z]",buf)==1 && !strcmp(buf,"CDEF") && !feof(f));
    CHECK(fscanf(f,"%c",buf)==EOF && feof(f) && !ferror(f) && !fclose(f));
    return 0;
}

// Keep counts dynamic. The guest libc, not compiler fortification, handles them.
__attribute__((visibility("default"))) unsigned stdio_bounds_probe(void) {
    char buf[6];
    volatile size_t half=(SIZE_MAX/2)+1;
    FILE *f=fopen("/sdcard/vendor/title/data/file","rb");
    CHECK(f && !ferror(f) && !feof(f));
    memset(buf,'!',sizeof(buf));
    errno=0;
    CHECK(fread(buf,0,SIZE_MAX,f)==0 && fread(buf,SIZE_MAX,0,f)==0 && !errno);
    CHECK(!ftell(f) && !ferror(f) && !feof(f));
    for (unsigned i=0;i<2;++i) {
        // On ARM32 the low word of this product is 0 or 2.
        errno=0;
        CHECK(fread(buf,half+i,2,f)==0 && errno==EOVERFLOW);
        CHECK(ferror(f) && !feof(f) && !ftell(f) && !memcmp(buf,"!!!!!!",6));
        clearerr(f);
        CHECK(!ferror(f) && !feof(f));
    }
    errno=0;
    CHECK(fwrite(buf,1,1,f)==0 && errno==EBADF);
    CHECK(ferror(f) && !feof(f) && !ftell(f));
    clearerr(f);
    CHECK(!ferror(f));
    errno=0;
    CHECK(fputc('!',f)==EOF && errno==EBADF);
    CHECK(ferror(f) && !feof(f) && !ftell(f));
    clearerr(f);
    CHECK(!ferror(f));
    int fd=fileno(f);
    CHECK(fd>=3);
    errno=0;
    CHECK(write(fd,buf,0)==-1 && errno==EBADF);
    CHECK(fread(buf,2,2,f)==1 && !memcmp(buf,"abc!!!",6));
    CHECK(ftell(f)==3 && feof(f) && !ferror(f));
    CHECK(fread(buf,0,4,f)==0 && feof(f) && !ferror(f) && ftell(f)==3);
    CHECK(!fclose(f));
    errno=0;
    CHECK(write(fd,buf,0)==-1 && errno==EBADF);

    f=tmpfile();
    CHECK(f && fwrite("abc",1,3,f)==3 && !fseek(f,0,SEEK_SET));
    errno=0;
    CHECK(fwrite("xy",0,SIZE_MAX,f)==0 && fwrite("xy",SIZE_MAX,0,f)==0 && !errno);
    CHECK(!ftell(f) && !ferror(f) && !feof(f));
    for (unsigned i=0;i<2;++i) {
        errno=0;
        CHECK(fwrite("xy",2,half+i,f)==0 && errno==EOVERFLOW);
        CHECK(ferror(f) && !feof(f) && !ftell(f));
        clearerr(f);
        CHECK(!ferror(f) && !feof(f));
    }
    fd=fileno(f);
    CHECK(fd>=3);
    errno=0;
    CHECK(write(fd,(const void *)(uintptr_t)UINT32_MAX,2)==-1 && errno==EFAULT);
    CHECK(!ftell(f) && !fseek(f,0,SEEK_SET));
    memset(buf,'!',sizeof(buf));
    CHECK(fread(buf,1,sizeof(buf),f)==3 && !memcmp(buf,"abc!!!",6));
    CHECK(feof(f) && !ferror(f) && !fclose(f));

    f=fopen("/data/data/org.synthetic.one/stdio-write","wb");
    CHECK(f && fputc('Z',f)=='Z' && !fseek(f,0,SEEK_SET));
    memset(buf,'!',sizeof(buf));
    errno=0;
    CHECK(fread(buf,1,1,f)==0 && errno==EBADF);
    CHECK(ferror(f) && !feof(f) && !ftell(f) && buf[0]=='!');
    clearerr(f);
    CHECK(!ferror(f));
    errno=0;
    CHECK(fgetc(f)==EOF && errno==EBADF);
    CHECK(ferror(f) && !feof(f) && !ftell(f));
    clearerr(f);
    CHECK(!ferror(f));
    errno=0;
    CHECK(!fgets(buf,sizeof(buf),f) && errno==EBADF);
    CHECK(ferror(f) && !feof(f) && !ftell(f));
    clearerr(f);
    CHECK(!ferror(f) && !fclose(f));
    return 0;
}

// Unbuffered streams and raw descriptors refer to the same virtual file.
// Metadata must not flush the pending save or depend on a spare descriptor.
__attribute__((visibility("default"))) unsigned shared_stream_probe(void) {
    const char *path="/data/data/org.synthetic.one/shared";
    FILE *f=fopen(path,"wb+");
    char buf[8];
    struct stat st;
    CHECK(f && fwrite("ABC",1,3,f)==3);
    CHECK(!access(path,F_OK) && !stat(path,&st) && st.st_size==3);
    int fd=open(path,O_RDWR|O_APPEND);
    CHECK(fd>=3 && lseek(fd,0,SEEK_CUR)==0);
    CHECK(read(fd,buf,3)==3 && !memcmp(buf,"ABC",3));
    CHECK(fputc('D',f)=='D' && !fstat(fd,&st) && st.st_size==4);
    CHECK(lseek(fd,0,SEEK_SET)==0 && write(fd,"E",1)==1);
    CHECK(lseek(fd,0,SEEK_CUR)==5 && ftell(f)==4 && fgetc(f)=='E');
    CHECK(open(path,O_CREAT|O_EXCL|O_WRONLY|O_TRUNC,0600)==-1 && errno==EEXIST);
    CHECK(!fopen(path,"wbx") && errno==EEXIST);
    CHECK(open(path,O_DIRECTORY|O_WRONLY|O_TRUNC)==-1 && errno==ENOTDIR);
    int held[507];
    for(int i=0;i<507;i++) {
        held[i]=open("/sdcard/vendor/title",O_RDONLY|O_DIRECTORY);
        CHECK(held[i]>=3 && held[i]<512);
    }
    CHECK(!fopen(path,"wb") && errno==EMFILE);
    CHECK(!stat(path,&st) && st.st_size==5 && !access(path,F_OK));
    CHECK(!fseek(f,0,SEEK_SET) && fread(buf,1,5,f)==5 && !memcmp(buf,"ABCDE",5));
    for(int i=0;i<507;i++) CHECK(!close(held[i]));
    CHECK(!close(fd) && !fclose(f));
    return 0;
}

// Neither export yields or waits for the guest scheduler to run the worker.
static int worker_ran;

static void *mark_worker_ran(void *unused) {
    (void)unused;
    __atomic_store_n(&worker_ran, 1, __ATOMIC_RELAXED);
    return NULL;
}

__attribute__((visibility("default"))) int compat_worker_start(void) {
    pthread_t thread;
    __atomic_store_n(&worker_ran, 0, __ATOMIC_RELAXED);
    return pthread_create(&thread, NULL, mark_worker_ran, NULL);
}

__attribute__((visibility("default"))) int compat_worker_poll(void) {
    return __atomic_load_n(&worker_ran, __ATOMIC_RELAXED);
}

// Observe only guest time while the main thread waits in pthread_join.
static void *measure_sleep(void *unused) {
    (void)unused;
    struct timeval before, after;
    if (gettimeofday(&before, NULL) || usleep(20000) || gettimeofday(&after, NULL))
        return (void *)(uintptr_t)UINT_MAX;
    long seconds = after.tv_sec - before.tv_sec;
    if (seconds < 0 || seconds > 1) return (void *)(uintptr_t)UINT_MAX;
    long elapsed = seconds * 1000000L + after.tv_usec - before.tv_usec;
    return (void *)(uintptr_t)(elapsed < 0 ? UINT_MAX : (unsigned)elapsed);
}

__attribute__((visibility("default"))) unsigned compat_sleep_probe(void) {
    pthread_t thread;
    void *result = (void *)(uintptr_t)UINT_MAX;
    if (pthread_create(&thread, NULL, measure_sleep, NULL) || pthread_join(thread, &result))
        return UINT_MAX;
    return (unsigned)(uintptr_t)result;
}
