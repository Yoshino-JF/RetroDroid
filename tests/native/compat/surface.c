// A local synthetic Activity adapter, unrelated to any game's JNI contract.
#include <jni.h>
#include <pthread.h>
#include <stdio.h>
#ifdef DRAW
#include <GLES2/gl2.h>
#define GL_GLEXT_PROTOTYPES 1
#include <GLES2/gl2ext.h>
static GLuint program;
static GLint position;
static GLuint mapped_quad;
static int viewport_width,viewport_height;
static int check_copy(void) {
    GLint x=viewport_width*9/10, y=viewport_height/14;
    GLint other_x=viewport_width/10, other_y=viewport_height*13/14;
    GLubyte expected[16],actual[16];
    glReadPixels(x,y,2,2,GL_RGBA,GL_UNSIGNED_BYTE,expected);
    glReadPixels(other_x,other_y,1,1,GL_RGBA,GL_UNSIGNED_BYTE,expected+12);
    if(glGetError() || expected[0]>=60 || expected[1]<=205 || expected[2]<=160 ||
       expected[12]<=225 || expected[13]>=155 || expected[14]>=80)return 0;
    GLuint tex,fb;
    glGenTextures(1,&tex);
    glBindTexture(GL_TEXTURE_2D,tex);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
    glCopyTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,x,y,2,2,0);
    glCopyTexSubImage2D(GL_TEXTURE_2D,0,1,1,other_x,other_y,1,1);
    if(glGetError())return 0;
    // An out-of-bounds destination must leave the texture intact.
    glCopyTexSubImage2D(GL_TEXTURE_2D,0,2,1,x,y,1,1);
    if(glGetError()!=GL_INVALID_VALUE || glGetError())return 0;
    glGenFramebuffers(1,&fb);
    glBindFramebuffer(GL_FRAMEBUFFER,fb);
    glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,tex,0);
    if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE)return 0;
    glReadPixels(0,0,2,2,GL_RGBA,GL_UNSIGNED_BYTE,actual);
    glBindFramebuffer(GL_FRAMEBUFFER,0);
    glDeleteFramebuffers(1,&fb);
    glDeleteTextures(1,&tex);
    if(glGetError())return 0;
    for(int i=0;i<16;i++)if(actual[i]!=expected[i])return 0;
    return 1;
}
static int prepare_buffers(void) {
    // Preserve the upper half of the original store. Overwrite only the
    // lower two vertices, then unmap two independent VBOs in creation order.
    const GLfloat seed[]={0,0,0,0,-1,1,1,1};
    GLuint ids[2];
    glGenBuffers(2,ids);
    for(int i=0;i<2;i++){
        glBindBuffer(GL_ARRAY_BUFFER,ids[i]);
        glBufferData(GL_ARRAY_BUFFER,sizeof seed,seed,GL_DYNAMIC_DRAW);
        GLfloat *p=glMapBufferOES(GL_ARRAY_BUFFER,GL_WRITE_ONLY_OES);
        if(!p || glGetError())return 0;
        if(glMapBufferOES(GL_ARRAY_BUFFER,GL_WRITE_ONLY_OES) ||
           glGetError()!=GL_INVALID_OPERATION)return 0;
        glBufferSubData(GL_ARRAY_BUFFER,0,sizeof seed,seed);
        if(glGetError()!=GL_INVALID_OPERATION)return 0;
        p[0]=i?0:-1; p[1]=i?0:-1; p[2]=i?0:1; p[3]=i?0:-1;
    }
    for(int i=0;i<2;i++){
        glBindBuffer(GL_ARRAY_BUFFER,ids[i]);
        if(!glUnmapBufferOES(GL_ARRAY_BUFFER) || glGetError())return 0;
    }
    if(!glMapBufferOES(GL_ARRAY_BUFFER,GL_WRITE_ONLY_OES))return 0;
    glBufferData(GL_ARRAY_BUFFER,sizeof seed,seed,GL_DYNAMIC_DRAW);
    if(glUnmapBufferOES(GL_ARRAY_BUFFER) || glGetError()!=GL_INVALID_OPERATION)return 0;
    if(!glMapBufferOES(GL_ARRAY_BUFFER,GL_WRITE_ONLY_OES))return 0;
    glDeleteBuffers(1,&ids[1]);
    // Leave exactly one unbound mapping for the real context teardown path.
    GLuint orphan;
    glGenBuffers(1,&orphan);
    glBindBuffer(GL_ARRAY_BUFFER,orphan);
    glBufferData(GL_ARRAY_BUFFER,sizeof seed,seed,GL_DYNAMIC_DRAW);
    if(!glMapBufferOES(GL_ARRAY_BUFFER,GL_WRITE_ONLY_OES))return 0;
    glBindBuffer(GL_ARRAY_BUFFER,0);
    mapped_quad=ids[0];
    return glGetError()==GL_NO_ERROR;
}
static GLuint shader(GLenum type,const char *source) {
    GLuint s=glCreateShader(type);
    glShaderSource(s,1,&source,NULL);
    glCompileShader(s);
    return s;
}
#include "uniform_checks.h"
static int prepare_graphics(int w,int h) {
    char text[4096];
    FILE *f=fopen("/sdcard/synthetic/test.frag","rb");
    if (!f) return 0;
    size_t n=fread(text,1,sizeof(text)-1,f);
    fclose(f);
    if(!n || n==sizeof(text)-1)return 0;
    text[n]=0;
    GLuint vs=shader(GL_VERTEX_SHADER,"attribute vec2 p; varying mediump vec2 uv; uniform vec4 scale; void main(){uv=p*0.5+0.5;gl_Position=vec4(p*scale.xy,0.,1.);}");
    GLuint fs=shader(GL_FRAGMENT_SHADER,text);
    program=glCreateProgram();
    GLint marker=17;
    glGetShaderiv(program,GL_COMPILE_STATUS,&marker);
    GLint compiled=0;
    glGetShaderiv(vs,GL_COMPILE_STATUS,&compiled);
    if(marker!=17 || !compiled || glGetError()!=GL_INVALID_OPERATION || glGetError())return 0;
    if(glGetUniformLocation(program,"unlinked")!=-1 || glGetError()!=GL_INVALID_OPERATION)return 0;
    if(!check_program_retry(program,vs))return 0;
    glAttachShader(program,fs);
    glLinkProgram(program);
    GLsizei used=33;
    GLint size=44;
    GLenum type=55;
    GLchar attr[4]={'?','?','?','?'};
    glGetActiveAttrib(program,1,4,&used,&size,&type,attr);
    if(glGetError()!=GL_INVALID_VALUE || used!=33 || size!=44 || type!=55 || attr[0]!='?')return 0;
    glGetActiveAttrib(program,0,-1,&used,&size,&type,attr);
    if(glGetError()!=GL_INVALID_VALUE || used!=33 || size!=44 || type!=55 || attr[0]!='?')return 0;
    glGetActiveAttrib(program,0,4,&used,&size,&type,attr);
    if(glGetError() || used!=1 || size!=1 || type!=GL_FLOAT_VEC2 ||
       attr[0]!='p' || attr[1] || attr[2]!='?')return 0;
    if(glGetAttribLocation(program,"absent")!=-1 || glGetError())return 0;
    const GLfloat scale[]={1,1,1,1};
    if(!check_uniforms(program,glGetUniformLocation(program,"scale"),scale))return 0;
    glDeleteShader(vs);
    glDeleteShader(fs);
    position=glGetAttribLocation(program,"p");
    glViewport(0,0,w,h);
    viewport_width=w;
    viewport_height=h;
    return program && position>=0 && prepare_buffers();
}
static void draw(void) {
    static const GLfloat xy[]={-1,-1,1,-1,-1,1,1,1};
    glClear(GL_COLOR_BUFFER_BIT);
    glUseProgram(program);
    glEnableVertexAttribArray(position);
    if(mapped_quad)glBindBuffer(GL_ARRAY_BUFFER,mapped_quad);
    glVertexAttribPointer(position,2,GL_FLOAT,GL_FALSE,0,mapped_quad?NULL:xy);
    glDrawArrays(GL_TRIANGLE_STRIP,0,4);
    glDisableVertexAttribArray(position);
    if(mapped_quad){
        glBindBuffer(GL_ARRAY_BUFFER,0);
        glDeleteBuffers(1,&mapped_quad);
        mapped_quad=0;
    }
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
            EXPECT(check_copy());
#endif
            break;
        default: return __LINE__;
    }
    return 0;
}

// Verify a full replacement through actual JNI dispatch, without opening
// files or a GLES context. Action 9 models the successful media callback.
static jint recreation_event(JNIEnv *env,jclass cls,jint action,jint w,jint h) {
    static unsigned next;
    static pthread_t render_thread;
    static const jint order[]={10,11,12,1,2,5,6,8,3,2,13,14,8,8,3,7,4,9,10,11,1,2,5,6,13,8,8,3,7,4};
    EXPECT(env && cls && next<sizeof(order)/sizeof(order[0]) && action==order[next]);
    if(action==6) {
        EXPECT(h==8 && w==(next==6 ? 8 : 16));
    }
    if(next==7)render_thread=pthread_self();
    if(action==8 || action==13 || action==14){
        EXPECT(pthread_equal(render_thread,pthread_self()));
    }
    ++next;
    return 0;
}

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    JNIEnv *env=NULL;
    if (reserved || (*vm)->GetEnv(vm,(void**)&env,JNI_VERSION_1_6)!=JNI_OK || !env)return JNI_ERR;
    jclass cls=(*env)->FindClass(env,"demo/Surface");
    static const JNINativeMethod methods[]={
        {"event","(III)I",(void*)event},
        {"recreationEvent","(III)I",(void*)recreation_event},
    };
    return (*env)->RegisterNatives(env,cls,methods,2)==JNI_OK ? JNI_VERSION_1_6 : JNI_ERR;
}
