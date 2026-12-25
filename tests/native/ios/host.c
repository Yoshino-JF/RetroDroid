#include <jni.h>
#include "draw.h"

JNIEXPORT jint JNICALL Java_local_retrodroid_ioslab_Probe_draw(
        JNIEnv *env, jclass cls, jint w, jint h, jint x, jint y) {
    (void)env;
    (void)cls;
    Frame frame={RD_ABI,w,h,x,y,present};
    width=w;
    height=h;
    submitted=0;
    int result=rd_frame(&frame);
    if (result<0) return result;
    return submitted && result==(int)submitted ? result : -6;
}
