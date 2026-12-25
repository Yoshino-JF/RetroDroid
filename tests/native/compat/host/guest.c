#include <jni.h>
#include <stdint.h>

static jint probe(JNIEnv *env, jclass cls, jint seed) {
#ifdef CALLBACK_CLASS
    cls = (*env)->FindClass(env, CALLBACK_CLASS);
    if (!cls) return -4;
    jmethodID id = (*env)->GetStaticMethodID(env, cls, CALLBACK_METHOD, "()[B");
#else
    jmethodID id = (*env)->GetStaticMethodID(env, cls, "bytes", "()[B");
#endif
    if (!id) return -1;
    jbyteArray result = (*env)->CallStaticObjectMethod(env, cls, id);
    if (!result) return -2;
    jsize length = (*env)->GetArrayLength(env, result);
    jbyte buf[64];
    if (length < 1 || length > 64) return -3;
    (*env)->GetByteArrayRegion(env, result, 0, length, buf);
    uint32_t hash = (uint32_t)seed;
    for (jsize i = 0; i < length; ++i) hash = hash * 31 + (uint8_t)buf[i];
    return (jint)hash;
}

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    JNIEnv *env;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    jclass cls = (*env)->FindClass(env, "lab/fixture/Payload");
    JNINativeMethod entry = {"probe", "(I)I", (void *)probe};
    if (!cls || (*env)->RegisterNatives(env, cls, &entry, 1)) return JNI_ERR;
    return JNI_VERSION_1_6;
}
