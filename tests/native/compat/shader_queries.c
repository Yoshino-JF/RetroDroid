#include <GLES2/gl2.h>
#include "uniform_checks.h"

enum { SETUP=1, ERROR=2, DRAIN=4, MODIFIED=8, RECOVERY=16, MISSING=32, ACTIVE=64, CLEANUP=128 };

static GLuint make(GLenum type, const char *body){
    GLuint id=glCreateShader(type);
    // Only the explicit prefix is consumed, then the second part up to NUL.
    const char *parts[]={"  !",body};
    GLint lengths[]={2,-1};
    glShaderSource(id,2,parts,lengths);
    glCompileShader(id);
    GLint ok=0;
    glGetShaderiv(id,GL_COMPILE_STATUS,&ok);
    return ok?id:0;
}

int Java_demo_Shader_probe(void *env,void *cls,int op) {
    (void)env;(void)cls;
    glClearColor(1.f,0.f,0.f,1.f);
    glClear(GL_COLOR_BUFFER_BIT);
    glEnable(GL_SCISSOR_TEST);
    glScissor(0,0,4,4);
    glClearColor(0.f,1.f,0.f,1.f);
    glClear(GL_COLOR_BUFFER_BIT);
    glDisable(GL_SCISSOR_TEST);
    GLuint vs=make(GL_VERTEX_SHADER,"attribute vec4 p; void main(){gl_Position=p;}");
    GLuint fs=make(GL_FRAGMENT_SHADER,"precision mediump float; uniform vec4 tint; void main(){gl_FragColor=tint;}");
    GLuint program=glCreateProgram();
    if(!vs || !fs || !program)return SETUP;
    if(op==11){
        if(!check_program_retry(program,vs))return RECOVERY;
    }else glAttachShader(program,vs);
    glAttachShader(program,fs);
    glLinkProgram(program);
    GLint ok=0,na=0,nu=0;
    glGetProgramiv(program,GL_LINK_STATUS,&ok);
    glGetProgramiv(program,GL_ACTIVE_ATTRIBUTES,&na);
    glGetProgramiv(program,GL_ACTIVE_UNIFORMS,&nu);
    if(!ok || na!=1 || nu!=1 || glGetError())return SETUP;
    int mask=0;
    GLint value=123456,size=67890;
    GLsizei used=98765;
    GLenum type=0xccccu;
    GLchar name[16];
    for(unsigned i=0;i<sizeof name;i++)name[i]='Q';
    GLenum want=op==1 || op==11?GL_NO_ERROR:(op==2 || op==3 || op==6?GL_INVALID_ENUM:GL_INVALID_VALUE);
    if(op==2 || op==6)glGetShaderiv(vs,0xbeefu,&value);
    if(op==3)glGetProgramiv(program,0xbeefu,&value);
    if(op==4)glGetActiveAttrib(program,na,sizeof name,&used,&size,&type,name);
    if(op==5)glGetActiveUniform(program,nu,sizeof name,&used,&size,&type,name);
    if(op==7)glGetActiveAttrib(program,0,-1,&used,&size,&type,name);
    if(op==8)glGetActiveUniform(program,0,-1,&used,&size,&type,name);
    if(op==9)glGetShaderInfoLog(vs,-1,&used,name);
    if(op==10)glGetProgramInfoLog(program,-1,&used,name);
    if(op==6){
        // Consuming another driver reply must not consume the earlier error.
        GLint status=0;
        glGetShaderiv(vs,GL_COMPILE_STATUS,&status);
        if(!status || glGetUniformLocation(program,"tint")<0)mask|=RECOVERY;
    }
    if(glGetError()!=want)mask|=ERROR;
    if(glGetError()!=GL_NO_ERROR)mask|=DRAIN;
    if(value!=123456 || size!=67890 || used!=98765 || type!=0xccccu)mask|=MODIFIED;
    for(unsigned i=0;i<sizeof name;i++)if(name[i]!='Q')mask|=MODIFIED;
    if(glGetAttribLocation(program,"absent")!=-1 ||
       glGetUniformLocation(program,"absent")!=-1 || glGetError())mask|=MISSING;
    glGetProgramiv(program,GL_LINK_STATUS,&value);
    if(value!=1 || glGetAttribLocation(program,"p")<0 ||
       glGetUniformLocation(program,"tint")<0 || glGetError())mask|=RECOVERY;
    glGetActiveAttrib(program,0,sizeof name,&used,&size,&type,name);
    if(used!=1 || size!=1 || type!=GL_FLOAT_VEC4 || name[0]!='p' || name[1]!=0 ||
       name[2]!='Q' || glGetError())mask|=ACTIVE;
    glGetActiveUniform(program,0,sizeof name,&used,&size,&type,name);
    if(used!=4 || size!=1 || type!=GL_FLOAT_VEC4 || name[0]!='t' || name[1]!='i' ||
       name[2]!='n' || name[3]!='t' || name[4]!=0 || name[5]!='Q' || glGetError())mask|=ACTIVE;
    if(op==11){
        const GLfloat green[]={0,1,0,1};
        const GLfloat quad[]={-1,-1,0,-1,-1,1,0,1};
        GLint pos=glGetAttribLocation(program,"p");
        if(pos<0 || !check_uniforms(program,glGetUniformLocation(program,"tint"),green))return RECOVERY;
        glClearColor(1,0,0,1);
        glClear(GL_COLOR_BUFFER_BIT);
        glViewport(0,0,8,4);
        glEnableVertexAttribArray(pos);
        glVertexAttribPointer(pos,2,GL_FLOAT,GL_FALSE,0,quad);
        glDrawArrays(GL_TRIANGLE_STRIP,0,4);
        glDisableVertexAttribArray(pos);
        glUseProgram(0);
        if(glGetError())mask|=RECOVERY;
    }
    glDeleteShader(vs);
    glDeleteShader(fs);
    glDeleteProgram(program);
    if(glGetError())mask|=CLEANUP;
    return mask;
}
