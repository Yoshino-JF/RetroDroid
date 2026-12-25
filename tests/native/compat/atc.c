#include <jni.h>
#include <GLES2/gl2.h>
#include <stdlib.h>
#include <string.h>

#define GL_ATC_RGB 0x8c92
#define GL_ATC_RGBA_EXPLICIT_ALPHA 0x8c93
#define GL_ATC_RGBA_INTERPOLATED_ALPHA 0x87ee

// Color endpoint 0 is red in RGB555 and all indices select it.
static const unsigned char rgb[8]={0x00,0x7c,0x00,0xf8,0,0,0,0};
static const unsigned char green[8]={0xe0,0x03,0xe0,0x07,0,0,0,0};
static const unsigned char explicit_alpha[16]={
    0x88,0x88,0x88,0x88,0x88,0x88,0x88,0x88,
    0x00,0x7c,0x00,0xf8,0,0,0,0
};
// Alpha endpoints 224 and 0. A repeated index 2 selects (6*224+0)/7 == 192.
static const unsigned char interpolated_alpha[16]={
    224,0,0x92,0x24,0x49,0x92,0x24,0x49,
    0x00,0x7c,0x00,0xf8,0,0,0,0
};
#define RED 255,0,0,255
static const unsigned char raw[64]={RED,RED,RED,RED,RED,RED,RED,RED,RED,RED,RED,RED,RED,RED,RED,RED};
static const GLfloat verts[]={-1,-1,1,-1,-1,1,1,1};
static int discover_atc(void){
    const char name[]="GL_AMD_compressed_ATC_texture";
    const char *extensions=(const char *)glGetString(GL_EXTENSIONS);
    if(!extensions)return 108;
    const char *token=extensions;
    // Model readers that recognize an extension only after a space.
    while((token=strstr(token,name))){
        if((token==extensions || token[-1]==' ') && token[sizeof(name)-1]==' ')break;
        token++;
    }
    if(!token)return 109;

    GLint count=0;
    GLfloat float_count=0;
    glGetIntegerv(GL_NUM_COMPRESSED_TEXTURE_FORMATS,&count);
    glGetFloatv(GL_NUM_COMPRESSED_TEXTURE_FORMATS,&float_count);
    if(count<3 || count>4099 || float_count!=count)return 110;
    GLint *formats=malloc((size_t)count*sizeof(*formats));
    if(!formats)return 111;
    glGetIntegerv(GL_COMPRESSED_TEXTURE_FORMATS,formats);
    int rgb_count=0,explicit_count=0,interpolated_count=0;
    for(int i=0;i<count;i++){
        rgb_count+=formats[i]==GL_ATC_RGB;
        explicit_count+=formats[i]==GL_ATC_RGBA_EXPLICIT_ALPHA;
        interpolated_count+=formats[i]==GL_ATC_RGBA_INTERPOLATED_ALPHA;
    }
    free(formats);
    if(rgb_count!=1 || explicit_count!=1 || interpolated_count!=1)return 112;
    return glGetError();
}
static GLuint compile_shader(GLenum type,const char *src){
    GLuint shader=glCreateShader(type);
    GLint compiled=GL_FALSE;
    glShaderSource(shader,1,&src,0);
    glCompileShader(shader);
    glGetShaderiv(shader,GL_COMPILE_STATUS,&compiled);
    return compiled?shader:0;
}
static int draw(void){
    GLuint vs=compile_shader(GL_VERTEX_SHADER,"attribute vec2 p; varying mediump vec2 uv; void main(){uv=p*0.5+0.5;gl_Position=vec4(p,0.,1.);}");
    GLuint fs=compile_shader(GL_FRAGMENT_SHADER,"varying mediump vec2 uv; uniform sampler2D tex; void main(){gl_FragColor=texture2D(tex,uv);}");
    if(!vs || !fs)return 101;
    GLuint program=glCreateProgram();
    GLint linked=GL_FALSE;
    glAttachShader(program,vs);
    glAttachShader(program,fs);
    glLinkProgram(program);
    glGetProgramiv(program,GL_LINK_STATUS,&linked);
    if(!linked)return 102;
    GLint attr=glGetAttribLocation(program,"p");
    if(attr<0)return 103;
    // Clear to blue, before drawing the red texture in only the left half.
    glClearColor(0,0,1,1);
    glClear(GL_COLOR_BUFFER_BIT);
    glViewport(0,0,4,4);
    glUseProgram(program);
    glEnableVertexAttribArray(attr);
    glVertexAttribPointer(attr,2,GL_FLOAT,GL_FALSE,0,verts);
    glDrawArrays(GL_TRIANGLE_STRIP,0,4);
    glDisableVertexAttribArray(attr);
    glFlush();
    return glGetError();
}

JNIEXPORT jint JNICALL Java_demo_Atc_probe(JNIEnv *env,jclass cls,jint op) {
    if(op>=8 && op<=10){
        int result=discover_atc();
        if(result)return result;
        op-=7;
    }
    GLuint tex=0;
    glGenTextures(1,&tex);
    glBindTexture(GL_TEXTURE_2D,tex);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
    GLenum expected=GL_NO_ERROR;
    switch(op){
        case 1: glCompressedTexImage2D(GL_TEXTURE_2D,0,GL_ATC_RGB,4,4,0,8,rgb);break;
        case 2: glCompressedTexImage2D(GL_TEXTURE_2D,0,GL_ATC_RGBA_EXPLICIT_ALPHA,4,4,0,16,explicit_alpha);break;
        case 3: glCompressedTexImage2D(GL_TEXTURE_2D,0,GL_ATC_RGBA_INTERPOLATED_ALPHA,4,4,0,16,interpolated_alpha);break;
        case 4:
            glCompressedTexImage2D(GL_TEXTURE_2D,0,GL_ATC_RGB,4,4,0,8,rgb);
            if(glGetError()!=GL_NO_ERROR)return 104;
            glCompressedTexSubImage2D(GL_TEXTURE_2D,0,0,0,4,4,GL_ATC_RGB,8,green);
            expected=GL_INVALID_OPERATION;
            break;
        case 5:
            glCompressedTexImage2D(GL_TEXTURE_2D,0,GL_ATC_RGB,4,4,0,7,rgb);
            expected=GL_INVALID_VALUE;
            break;
        case 6:
            glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,4,4,0,GL_RGBA,GL_UNSIGNED_BYTE,raw);
            break;
        case 7:
            glPixelStorei(GL_UNPACK_ALIGNMENT,8);
            glCompressedTexImage2D(GL_TEXTURE_2D,0,GL_ATC_RGB,3,3,0,8,rgb);
            break;
        default: return 105;
    }
    GLenum got=glGetError();
    if(got!=expected)return 10000+got;
    if(glGetError()!=GL_NO_ERROR)return 106;
    if(op==7){
        GLint alignment=0;
        glGetIntegerv(GL_UNPACK_ALIGNMENT,&alignment);
        if(alignment!=8)return 107;
    }
    if(op==5)return 0;
    return draw();
}
