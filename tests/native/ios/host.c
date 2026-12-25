#include <jni.h>
#include <stdint.h>
#include "application.h"
#include "draw.h"

static Delegate *session(JNIEnv *env, jobject state) {
    if (!state || (*env)->GetDirectBufferCapacity(env,state)<(jlong)sizeof(Delegate)) return NULL;
    void *p=(*env)->GetDirectBufferAddress(env,state);
    return (uintptr_t)p % _Alignof(Delegate) ? NULL : p;
}

JNIEXPORT jint JNICALL Java_local_retrodroid_ioslab_Probe_transition(
        JNIEnv *env, jclass cls, jobject state, jint event) {
    (void)cls;
    return rd_transition(session(env,state),event);
}

JNIEXPORT jint JNICALL Java_local_retrodroid_ioslab_Probe_draw(
        JNIEnv *env, jclass cls, jobject state, jint w, jint h, jint x, jint y) {
    (void)cls;
    Delegate *app=session(env,state);
    if (!app || app->isa!=rd_slots_Delegate) return -18;
    Frame frame={RD_ABI,w,h,x,y,present};
    width=w;
    height=h;
    submitted=0;
    int result=rd_display(app,&frame);
    if (result<0) return result;
    return submitted && result==(int)submitted ? result : -6;
}
