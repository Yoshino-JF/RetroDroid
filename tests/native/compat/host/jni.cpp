#include <jni.h>
#include <cstdint>
#include <cstddef>

struct Context {
    JNIEnv *env;
    jclass payload;
    bool called;
};
extern "C" int32_t art_run(void *, int32_t, uint8_t, uint8_t, char *, size_t);

extern "C" int32_t art_bytes(void *opaque, uint8_t *dst, uint32_t cap) {
    auto &ctx = *static_cast<Context *>(opaque);
    JNIEnv *env = ctx.env;
    if (ctx.called || env->ExceptionCheck()) return -1;
    ctx.called = true;
    auto mid = env->GetStaticMethodID(ctx.payload, "bytes", "()[B");
    if (!mid || env->ExceptionCheck()) return -1;
    auto array = static_cast<jbyteArray>(env->CallStaticObjectMethod(ctx.payload, mid));
    if (env->ExceptionCheck() || !array) return -1;
    jsize n = env->GetArrayLength(array);
    if (env->ExceptionCheck() || n < 0 || static_cast<uint32_t>(n) > cap) return -1;
    env->GetByteArrayRegion(array, 0, n, reinterpret_cast<jbyte *>(dst));
    return env->ExceptionCheck() ? -1 : n;
}

template<bool Frame>
static jint JNICALL invoke(JNIEnv *env, jclass payload, jint seed, jboolean thumb) {
    Context ctx{env, payload, false};
    char err[512]{};
    jint value = art_run(&ctx, seed, thumb, Frame, err, sizeof(err));
    if (!env->ExceptionCheck() && (*err || !ctx.called)) {
        auto cls = env->FindClass("java/lang/AssertionError");
        if (cls) env->ThrowNew(cls, *err ? err : "No Java callback");
    }
    return value;
}

extern "C" JNIEXPORT void JNICALL
Java_local_retrodroid_artprobe_Bridge_bind(JNIEnv *env, jclass, jclass payload, jboolean frame) {
    char name[] = "invoke", signature[] = "(IZ)I";
    JNINativeMethod entry{name, signature, reinterpret_cast<void *>(frame ? &invoke<true> : &invoke<false>)};
    if (env->RegisterNatives(payload, &entry, 1) != JNI_OK && !env->ExceptionCheck()) {
        auto error = env->FindClass("java/lang/UnsatisfiedLinkError");
        if (error) env->ThrowNew(error, "Payload registration failed");
    }
}
