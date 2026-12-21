#include <jni.h>
#include <dlfcn.h>
#include <stdio.h>

extern int peer_value;
extern int peer_read(int x);
extern unsigned __gnu_Unwind_Find_exidx(unsigned pc, int *count);

int same_name(void) { return 22; }
__attribute__((constructor)) static void setup(void) {
    if (peer_value == 40 && peer_read(2) == 42) puts("bundle:client-init");
    peer_value++;
}
__attribute__((destructor)) static void cleanup(void) {
    puts("bundle:client-fini");
}

static jint add(JNIEnv *env, jclass cls, jint a) {
    return env && cls ? peer_read(a) : 0;
}
static jint sum(JNIEnv *env, jclass cls, jint a, jint b, jint c) {
    return env && cls ? peer_read(a + b + c) : 0;
}
static void clear(JNIEnv *env, jclass cls) {
    if (env && cls && !(*env)->UnregisterNatives(env, cls)) puts("bundle:cleared");
}
static const JNINativeMethod natives[] = {
    {"value", "(I)I", (void*)add},
    {"value", "(III)I", (void*)sum},
    {"clear", "()V", (void*)clear},
};
static const JNINativeMethod invalid[] = {
    {"unexpected", "(I)I", (void*)add},
    {"bad", "(I)I", NULL},
};

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    JNIEnv *env = (JNIEnv*)1;
    if (reserved || (*vm)->GetEnv(vm, (void**)&env, 0x7777) != JNI_EVERSION || env) return JNI_ERR;
    if ((*vm)->GetEnv(vm, (void**)&env, JNI_VERSION_1_4) != JNI_OK || !env) return JNI_ERR;
    jclass cls=(*env)->FindClass(env, "demo/Client");
    if (!cls || (*env)->RegisterNatives(env, cls, invalid, 2) == JNI_OK) return JNI_ERR;
    if ((*env)->RegisterNatives(env, cls, natives, 3) != JNI_OK) return JNI_ERR;
    puts("bundle:client-load");
#ifdef WRONG_VERSION
    return 0x7777;
#else
    return JNI_VERSION_1_4;
#endif
}
JNIEXPORT void JNI_OnUnload(JavaVM *vm, void *reserved) {
    if (vm && !reserved) puts("bundle:client-unload");
}

#define CHECK(expr) do { if (!(expr)) return __LINE__; } while (0)
int exercise(void) {
    CHECK(peer_value == 41 && peer_read(1) == 42);
    void *peer = dlopen("libpeer.so", RTLD_NOW);
    CHECK(peer && !dlerror());
    int (*fn)(void) = (int(*)(void))dlsym(peer, "same_name");
    CHECK(fn && fn() == 11);
    int count = 0;
    unsigned a = __gnu_Unwind_Find_exidx((unsigned)fn, &count);
    CHECK(a && count > 0);
    unsigned b = __gnu_Unwind_Find_exidx((unsigned)&exercise, &count);
    CHECK(b && b != a && count > 0);
    CHECK(dlsym(peer,"peer_value") == &peer_value);
    CHECK(!dlsym(peer,"exercise") && dlerror() && !dlerror());
    CHECK(!dlclose(peer) && dlclose(peer) != 0 && dlerror());
    CHECK(!dlopen("not-loaded.so", RTLD_NOW) && dlerror());
    return 0;
}
