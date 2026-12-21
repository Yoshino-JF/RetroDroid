#include <jni.h>
#if !defined(__arm__) || __SIZEOF_POINTER__ != 4
#error This fixture requires a 32-bit ARM target.
#endif
JNIEXPORT jint JNICALL Java_local_rd_armcheck_Check_color(JNIEnv *env, jclass cls) {
    (void)env;
    (void)cls;
    return (jint)0xff19a582u;
}
