// A local synthetic Activity adapter, unrelated to any game's JNI contract.
#include <jni.h>
#include <stdio.h>
#ifdef DRAW
#include <GLES2/gl2.h>
static GLuint program;
static GLint position;
static GLuint shader(GLenum type,const char *source) {
    GLuint s=glCreateShader(type);
    glShaderSource(s,1,&source,NULL);
    glCompileShader(s);
    return s;
}
static int prepare_graphics(int w,int h) {
    char text[4096];
    FILE *f=fopen("/sdcard/synthetic/test.frag","rb");
    if (!f) return 0;
    size_t n=fread(text,1,sizeof(text)-1,f);
    fclose(f);
    if(!n || n==sizeof(text)-1)return 0;
    text[n]=0;
    GLuint vs=shader(GL_VERTEX_SHADER,"attribute vec2 p; varying mediump vec2 uv; void main(){uv=p*0.5+0.5;gl_Position=vec4(p,0.,1.);}");
    GLuint fs=shader(GL_FRAGMENT_SHADER,text);
    program=glCreateProgram();
    glAttachShader(program,vs);
    glAttachShader(program,fs);
    glLinkProgram(program);
    glDeleteShader(vs);
    glDeleteShader(fs);
    position=glGetAttribLocation(program,"p");
    glViewport(0,0,w,h);
    return program && position>=0;
}
static void draw(void) {
    static const GLfloat xy[]={-1,-1,1,-1,-1,1,1,1};
    glClear(GL_COLOR_BUFFER_BIT);
    glUseProgram(program);
    glEnableVertexAttribArray(position);
    glVertexAttribPointer(position,2,GL_FLOAT,GL_FALSE,0,xy);
    glDrawArrays(GL_TRIANGLE_STRIP,0,4);
    glDisableVertexAttribArray(position);
    glFlush();
}
#endif

static FILE *save;
static int running, surface, sized;
#define EXPECT(x) do { if(!(x))return __LINE__; } while(0)
static jint event(JNIEnv *env,jclass cls,jint action,jint w,jint h) {
    EXPECT(env && cls);
    switch(action) {
        case 1:
            save=fopen("/data/data/org.synthetic.surface/events","wb");
            EXPECT(save);
            break;
        case 2: EXPECT(!running);running=1;break;
        case 3: EXPECT(running && fwrite("p",1,1,save)==1);running=0;break;
        case 4:
            EXPECT(!running && !surface && fwrite("d",1,1,save)==1);
            EXPECT(!fclose(save));save=NULL;
            break;
        case 5: EXPECT(!surface);surface=1;break;
        case 6:
            EXPECT(surface && w>0 && h>0);
#ifdef DRAW
            EXPECT(prepare_graphics(w,h));
#endif
            sized=1;break;
        case 7:
            EXPECT(surface);
#ifdef DRAW
            if(sized)glDeleteProgram(program);
            program=0;
#endif
            sized=surface=0;break;
        case 8:
            EXPECT(running && surface && sized);
#ifdef DRAW
            draw();
#endif
            break;
        default: return __LINE__;
    }
    return 0;
}

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    JNIEnv *env=NULL;
    if (reserved || (*vm)->GetEnv(vm,(void**)&env,JNI_VERSION_1_6)!=JNI_OK || !env)return JNI_ERR;
    jclass cls=(*env)->FindClass(env,"demo/Surface");
    static const JNINativeMethod methods[]={{"event","(III)I",(void*)event}};
    return (*env)->RegisterNatives(env,cls,methods,1)==JNI_OK ? JNI_VERSION_1_6 : JNI_ERR;
}
