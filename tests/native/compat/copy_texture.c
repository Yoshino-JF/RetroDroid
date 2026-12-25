#include <GLES2/gl2.h>

enum { SETUP=1, ERROR=2, FRAME=4, TEXTURE=8, CONTENT=16, EDGE=32, CLEANUP=64 };
enum { X=9, Y=5, W=5, H=4, DX=2, DY=3, SIDE=8 };
static void paint(GLint x,GLint y,GLsizei w,GLsizei h,int r,int g,int b){
    glScissor(x,y,w,h);
    glClearColor(r,g,b,1);
    glClear(GL_COLOR_BUFFER_BIT);
}
static void image(GLuint name,int w,int h,const void *data){
    glBindTexture(GL_TEXTURE_2D,name);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,w,h,0,GL_RGBA,GL_UNSIGNED_BYTE,data);
}
static void attach(GLuint name){
    glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,name,0);
}

int Java_demo_Copy_probe(void *env,void *cls,int op){
    (void)env;(void)cls;
    // The preceding readback cases leave PACK_ALIGNMENT=8. These local
    // five-pixel RGBA rows are tightly packed, including the CPU control.
    glPixelStorei(GL_PACK_ALIGNMENT,4);
    glEnable(GL_SCISSOR_TEST);
    paint(0,0,8,4,1,0,0);paint(0,0,4,4,0,1,0);
    glDisable(GL_SCISSOR_TEST);
    GLuint fb,tex[2];
    glGenTextures(2,tex);
    glGenFramebuffers(1,&fb);
    image(tex[0],17,13,0);
    glBindFramebuffer(GL_FRAMEBUFFER,fb);
    attach(tex[0]);
    if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE)return SETUP;
    // The entire source rectangle is outside the 8x4 default framebuffer.
    glEnable(GL_SCISSOR_TEST);
    paint(0,0,17,13,0,0,1);
    paint(X,Y,W,H,1,0,0);
    paint(X,Y,2,H,0,1,0);
    paint(X,Y+H-1,W,1,1,1,1);
    glDisable(GL_SCISSOR_TEST);
    GLubyte empty[SIDE*SIDE*4],out[SIDE*SIDE*4];
    for(unsigned i=0;i<sizeof empty;i++){empty[i]=0x55;out[i]=0xab;}
    image(tex[1],SIDE,SIDE,empty);
    if(op==8)attach(0);
    if(glGetError())return SETUP;
    GLenum expected=GL_NO_ERROR;
    if(op==1){
        GLubyte tmp[W*H*4];
        glReadPixels(X,Y,W,H,GL_RGBA,GL_UNSIGNED_BYTE,tmp);
        if(glGetError())return SETUP;
        glTexSubImage2D(GL_TEXTURE_2D,0,DX,DY,W,H,GL_RGBA,GL_UNSIGNED_BYTE,tmp);
    }else if(op==9 || op==10){
        expected=op==9?GL_OUT_OF_MEMORY:GL_INVALID_VALUE;
        glCopyTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,0,0,op==9?4096:4097,1025,0);
    }else if(op==2 || op==4 || op==5){
        if(op!=2)expected=GL_INVALID_VALUE;
        glCopyTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,X,Y,op==5?-1:W,H,op==4?1:0);
    }else{
        if(op==6 || op==7)expected=GL_INVALID_VALUE;
        if(op==8)expected=GL_INVALID_FRAMEBUFFER_OPERATION;
        glCopyTexSubImage2D(GL_TEXTURE_2D,0,op==7?SIDE-W+1:DX,DY,X,Y,W,op==6?-1:H);
    }
    int mask=0;
    GLenum first=glGetError(),second=glGetError();
    if(first!=expected || second!=GL_NO_ERROR)mask|=ERROR;
    GLint binding=0;
    glGetIntegerv(GL_FRAMEBUFFER_BINDING,&binding);
    if((GLuint)binding!=fb)mask|=FRAME;
    glGetIntegerv(GL_TEXTURE_BINDING_2D,&binding);
    if((GLuint)binding!=tex[1])mask|=TEXTURE;
    attach(tex[1]);
    if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE)return mask|FRAME;
    int w=op==2?W:SIDE,h=op==2?H:SIDE;
    glReadPixels(0,0,w,h,GL_RGBA,GL_UNSIGNED_BYTE,out);
    for(int y=0;y<h;y++)for(int x=0;x<w;x++){
        int sx=op==2?x:x-DX,sy=op==2?y:y-DY;
        GLubyte *p=out+4*(y*w+x);
        if(op<=3 && sx>=0 && sx<W && sy>=0 && sy<H){
            int top=sy==H-1;
            if(p[0]!=(top||sx>=2?255:0) || p[1]!=(top||sx<2?255:0) ||
               p[2]!=(top?255:0) || p[3]!=255)mask|=CONTENT;
        }else if(p[0]!=0x55 || p[1]!=0x55 || p[2]!=0x55 || p[3]!=0x55)mask|=EDGE;
    }
    glBindFramebuffer(GL_FRAMEBUFFER,0);
    glDeleteFramebuffers(1,&fb);
    glDeleteTextures(2,tex);
    if(glGetError())mask|=CLEANUP;
    return mask;
}
