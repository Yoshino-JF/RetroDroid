#include <GLES2/gl2.h>

enum { SETUP=1, ERR=2, DATA=4, PADDING=8, GUARD=16, PACK=32, FBO=64, WRITTEN=128 };
enum { W=129, H=129, X=3, Y=2, GUARD_BYTES=16, MAX_STRIDE=520 };
static GLubyte buf[GUARD_BYTES+MAX_STRIDE*H+GUARD_BYTES] __attribute__((aligned(8)));

static void rect(int x,int y,int w,int h,int r,int g,int b) {
    glScissor(x,y,w,h);
    glClearColor(r,g,b,1);
    glClear(GL_COLOR_BUFFER_BIT);
}
int Java_demo_Read_probe(void *env,void *cls,int op) {
    (void)env;(void)cls;
    // Each case runs in a separate restricted process and must stop before a copy.
    if(op>=11){
        GLubyte *p=(GLubyte *)(op==11?0x10000u:op==12?0x1fffffffu:0x100000u);
        int side=op==13?4096:1;
        glReadPixels(0,0,side,side,GL_RGBA,GL_UNSIGNED_BYTE,p);
        return 255;
    }
    glEnable(GL_SCISSOR_TEST);
    rect(0,0,8,4,1,0,0);
    rect(0,0,4,4,0,1,0);
    glDisable(GL_SCISSOR_TEST);
    GLuint fb=0,rb=0;
    glGenFramebuffers(1,&fb);
    glBindFramebuffer(GL_FRAMEBUFFER,fb);
    int mask=0;
    GLint count=-1;
    glGetIntegerv(GL_NUM_SHADER_BINARY_FORMATS,&count);
    if(count==0){
        GLint a=123;
        GLfloat b=123.f;
        glGetIntegerv(GL_SHADER_BINARY_FORMATS,&a);
        glGetFloatv(GL_SHADER_BINARY_FORMATS,&b);
        if(a!=123 || b!=123.f)mask|=GUARD;
    }
    if(op!=8) {
        glGenRenderbuffers(1,&rb);
        glBindRenderbuffer(GL_RENDERBUFFER,rb);
        glRenderbufferStorage(GL_RENDERBUFFER,GL_RGBA4,137,135);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_RENDERBUFFER,rb);
        if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE)mask|=SETUP;
        GLint type=0,format=0;
        glGetIntegerv(GL_IMPLEMENTATION_COLOR_READ_TYPE,&type);
        glGetIntegerv(GL_IMPLEMENTATION_COLOR_READ_FORMAT,&format);
        if(type!=GL_UNSIGNED_BYTE || format!=GL_RGBA)mask|=SETUP;
        // Distinct corners and a sharp change near the 64 KiB boundary.
        glEnable(GL_SCISSOR_TEST);
        rect(0,0,137,135,0,0,0);
        rect(X,Y,W,H,0,0,1);
        rect(X,Y,31,67,1,0,0);
        rect(X+31,Y+67,W-31,H-67,0,1,0);
        rect(X,Y+126,W,1,1,1,1);
        glDisable(GL_SCISSOR_TEST);
    } else if(glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE)mask|=SETUP;
    int align=(op>=2 && op<=5)?(1<<(op-2)):8;
    int stride=(W*4+align-1)&-align;
    glPixelStorei(GL_PACK_ALIGNMENT,align);
    if(glGetError())mask|=SETUP;
    for(unsigned i=0;i<sizeof(buf);i++)buf[i]=0xab;
    GLubyte *out=buf+GUARD_BYTES;
    if(op!=1) {
        int w=op==6?-1:op==7?0:W;
        int h=op==10?-1:op==9?0:H;
        glReadPixels(X,Y,w,h,GL_RGBA,GL_UNSIGNED_BYTE,out);
        GLenum expected=(op==6 || op==10)?GL_INVALID_VALUE:
            op==8?GL_INVALID_FRAMEBUFFER_OPERATION:GL_NO_ERROR;
        if(glGetError()!=expected || glGetError()!=GL_NO_ERROR)mask|=ERR;
    }
    GLint actual=0;
    glGetIntegerv(GL_PACK_ALIGNMENT,&actual);
    if(actual!=align)mask|=PACK;
    glGetIntegerv(GL_FRAMEBUFFER_BINDING,&actual);
    if((GLuint)actual!=fb)mask|=FBO;
    if(op>=2 && op<=5){
        for(int y=0;y<H;y++){
            const GLubyte *row=out+y*stride;
            for(int x=0;x<W;x++) {
                int white=y==126,red=x<31 && y<67,green=x>=31 && y>=67;
                if(row[x*4]!=255*(white||red) || row[x*4+1]!=255*(white||green) ||
                   row[x*4+2]!=255*((!red&&!green) || white) || row[x*4+3]!=255)mask|=DATA;
            }
            for(int x=W*4;x<stride;x++)if(row[x]!=0xab)mask|=PADDING;
        }
        for(int i=0;i<GUARD_BYTES;i++)if(buf[i]!=0xab)mask|=GUARD;
        for(unsigned i=GUARD_BYTES+H*stride;i<sizeof(buf);i++)if(buf[i]!=0xab)mask|=GUARD;
    }else{
        for(unsigned i=0;i<sizeof(buf);i++)if(buf[i]!=0xab)mask|=WRITTEN;
    }
    glBindFramebuffer(GL_FRAMEBUFFER,0);
    if(rb)glDeleteRenderbuffers(1,&rb);
    glDeleteFramebuffers(1,&fb);
    if(glGetError())mask|=SETUP;
    return mask;
}
