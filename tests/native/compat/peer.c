#include <jni.h>
#include <stdio.h>

int peer_value;
int peer_read(int x) { return peer_value + x; }
int same_name(void) { return 11; }

__attribute__((constructor)) static void setup(void) {
    peer_value = 40;
    puts("bundle:peer-init");
}
__attribute__((destructor)) static void cleanup(void) {
    puts("bundle:peer-fini");
}

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    JNIEnv *env = NULL;
    if (reserved || (*vm)->GetEnv(vm, (void**)&env, JNI_VERSION_1_6) != JNI_OK ||
        !env || (*env)->GetVersion(env) != JNI_VERSION_1_6) return JNI_ERR;
    puts("bundle:peer-load");
    return JNI_VERSION_1_6;
}
JNIEXPORT void JNI_OnUnload(JavaVM *vm, void *reserved) {
    if (vm && !reserved) puts("bundle:peer-unload");
}
