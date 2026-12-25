#include <GLES2/gl2.h>

static const GLfloat vertices[]={-1.,-1.,1.,-1.,-1.,1.,1.,1.};
static const GLushort indices[]={0,1,2,3};

static GLuint compile(GLenum type,const char *source) {
    GLuint shader=glCreateShader(type);
    glShaderSource(shader,1,&source,0);
    glCompileShader(shader);
    GLint ok=0;
    glGetShaderiv(shader,GL_COMPILE_STATUS,&ok);
    return ok?shader:0;
}

static int bindings(GLuint array,GLuint element) {
    GLint a=-1,e=-1;
    glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&a);
    glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING,&e);
    return (GLuint)a==array && (GLuint)e==element && glGetError()==GL_NO_ERROR;
}

static void bind_vertices(GLuint name) {
    glBindBuffer(GL_ARRAY_BUFFER,name);
    glBufferData(GL_ARRAY_BUFFER,sizeof vertices,vertices,GL_STATIC_DRAW);
}

int Java_demo_Buffer_probe(void *env,void *clazz,int op) {
    (void)env;
    (void)clazz;
    GLuint vs=compile(GL_VERTEX_SHADER,"attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}");
    GLuint fs=compile(GL_FRAGMENT_SHADER,"precision mediump float;void main(){gl_FragColor=vec4(0.,1.,0.,1.);}");
    if(!vs || !fs)return 1;
    GLuint program=glCreateProgram();
    glAttachShader(program,vs);
    glAttachShader(program,fs);
    glLinkProgram(program);
    GLint linked=0;
    glGetProgramiv(program,GL_LINK_STATUS,&linked);
    if(!linked)return 2;
    GLint attr=glGetAttribLocation(program,"p");
    if(attr<0)return 3;
    glUseProgram(program);
    glClearColor(0.,0.,1.,1.);
    glClear(GL_COLOR_BUFFER_BIT);
    glViewport(0,0,4,4);
    glEnableVertexAttribArray(attr);

    GLuint b[3]={0,0,0};
    glGenBuffers(3,b);
    if(!b[0] || !b[1] || !b[2] || b[0]==b[1])return 4;
    bind_vertices(b[0]);
    glVertexAttribPointer(attr,2,GL_FLOAT,GL_FALSE,0,0);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,b[1]);
    glBufferData(GL_ELEMENT_ARRAY_BUFFER,sizeof indices,indices,GL_STATIC_DRAW);
    if(!bindings(b[0],b[1]))return 5;
    GLuint a=b[0],e=b[1];
    if(op==1) {
        glBindBuffer(GL_ARRAY_BUFFER,0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,0);
        a=e=0;
    }else if(op==2) {
        glDeleteBuffers(1,&b[0]);
        a=0;
    }else if(op==3) {
        glDeleteBuffers(1,&b[1]);
        e=0;
    }else if(op==4 || op==5) {
        GLuint ids[]={0,b[1],b[0],b[1],0x1ffu};
        glDeleteBuffers(5,ids);
        a=e=0;
    }else if(op==6) {
        GLuint ids[]={0,0x1ffu,0};
        glDeleteBuffers(3,ids);
    }else if(op==7) {
        glDeleteBuffers(-1,b);
        if(glGetError()!=GL_INVALID_VALUE)return 7;
    }else if(op==8) {
        glDeleteBuffers(0,0);
    }else if(op==9) {
        bind_vertices(b[2]);
        glVertexAttribPointer(attr,2,GL_FLOAT,GL_FALSE,0,0);
        glBindBuffer(GL_ARRAY_BUFFER,b[0]);
        glDeleteBuffers(1,&b[0]);
        a=0;
    }else if(op==10) {
        // Invalid guest: reusing a name must not revive the deleted attribute.
        glDeleteBuffers(1,&b[0]);
        bind_vertices(b[0]);
        if(!bindings(b[0],b[1]))return 14;
    }else return 9;
    if(!bindings(a,e))return 10;
    if(op==5) {
        glGenBuffers(2,b);
        a=b[0];
        e=b[1];
        if(!a || !e || a==e)return 11;
        bind_vertices(a);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,e);
        glBufferData(GL_ELEMENT_ARRAY_BUFFER,sizeof indices,indices,GL_STATIC_DRAW);
        if(!bindings(a,e))return 12;
        glVertexAttribPointer(attr,2,GL_FLOAT,GL_FALSE,0,0);
    }else if(!a && op!=9) {
        // A stale array binding would misinterpret this pointer as a VBO offset.
        glVertexAttribPointer(attr,2,GL_FLOAT,GL_FALSE,0,vertices);
    }
    // Use client indices so no ES3 map is required. When deletion unbound
    // the element object we intentionally omit an explicit bind-to-zero.
    if(e)glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,0);
    glDrawElements(GL_TRIANGLE_STRIP,4,GL_UNSIGNED_SHORT,indices);
    glDisableVertexAttribArray(attr);
    glFlush();
    return bindings(a,0)?0:13;
}
