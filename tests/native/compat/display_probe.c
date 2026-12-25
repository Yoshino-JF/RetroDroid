// Independent display and surface sizes in an original GLES/JNI fixture.
#include <jni.h>
#include <GLES2/gl2.h>

static GLint display_width, display_height, surface_width, surface_height;
static int initialized;
#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)

JNIEXPORT jint JNICALL Java_demo_Display_processInit(JNIEnv *env,jclass cls) {
    CHECK(env && cls && !initialized);
    initialized=1;
    return 0;
}

JNIEXPORT jint JNICALL Java_demo_Display_init(JNIEnv *env,jclass cls,jint width,jint height) {
    CHECK(env && cls && initialized && width==400 && height==240);
    display_width=width;
    display_height=height;
    return 0;
}

JNIEXPORT jint JNICALL Java_demo_Display_resize(JNIEnv *env,jclass cls,jint width,jint height) {
    CHECK(env && cls && display_width==400 && display_height==240);
    CHECK(width==320 && height==180);
    surface_width=width;
    surface_height=height;
    glViewport(0,0,width,height);
    return glGetError();
}

JNIEXPORT jint JNICALL Java_demo_Display_frame(JNIEnv *env,jclass cls) {
    GLint viewport[4]={0};
    glGetIntegerv(GL_VIEWPORT,viewport);
    CHECK(env && cls && viewport[0]==0 && viewport[1]==0);
    CHECK(viewport[2]==320 && viewport[3]==180 && display_width==400 && display_height==240);
    CHECK(surface_width==320 && surface_height==180);
    glClearColor(0,0,1,1);
    glClear(GL_COLOR_BUFFER_BIT);
    glEnable(GL_SCISSOR_TEST);
    glScissor(0,0,surface_width/2,surface_height);
    glClearColor(1,0,0,1);
    glClear(GL_COLOR_BUFFER_BIT);
    glDisable(GL_SCISSOR_TEST);
    return glGetError();
}
