#pragma once
#include <GLES2/gl2.h>
#include <cstdint>
#include <cstring>

// Keep the return value separate from the GL error. In particular, a failed
// creation returns name zero, and ANGLE owns the lifetime of attached objects.
static GLenum shaderObject(uint32_t op,GLuint id,GLuint& result){
    result=0;
    switch(op){
        case 60:
            if(id!=GL_VERTEX_SHADER && id!=GL_FRAGMENT_SHADER)return GL_INVALID_ENUM;
            result=glCreateShader(id);
            break;
        case 61:result=glCreateProgram();break;
        case 70:glDeleteShader(id);break;
        case 71:glDeleteProgram(id);break;
        default:return GL_INVALID_ENUM;
    }
    return glGetError();
}

// Info logs can exceed the 4104-byte reflection packet. Keep the destination
// size explicit and report the terminating zero even for an empty log.
static GLenum shaderInfoLog(uint32_t op,GLuint id,char* out,uint32_t capacity,uint32_t& bytes){
    bytes=0;
    if(!capacity || capacity>65536)return GL_INVALID_VALUE;
    GLsizei used=0;
    if(op==72)glGetShaderInfoLog(id,capacity,&used,out);
    else if(op==73)glGetProgramInfoLog(id,capacity,&used,out);
    else return GL_INVALID_ENUM;
    const auto err=glGetError();
    if(err!=GL_NO_ERROR)return err;
    if(used<0 || uint32_t(used)>=capacity)return GL_INVALID_OPERATION;
    out[used]=0;
    bytes=uint32_t(used)+1;
    return GL_NO_ERROR;
}

// Both desktop diagnostics use the same bounded reply. Never pass guest
// addresses to the driver or forward arbitrary pnames into a single GLint.
static GLenum shaderQuery(uint32_t op,GLuint id,GLuint param,const char* key,
                          unsigned char* out,uint32_t& bytes){
    GLint value=-1;
    bytes=0;
    switch(op){
        case 66:
            if(param!=GL_COMPILE_STATUS && param!=GL_INFO_LOG_LENGTH &&
               param!=GL_SHADER_TYPE && param!=GL_DELETE_STATUS &&
               param!=GL_SHADER_SOURCE_LENGTH)return GL_INVALID_ENUM;
            glGetShaderiv(id,param,&value);
            break;
        case 67:
            if(param!=GL_LINK_STATUS && param!=GL_INFO_LOG_LENGTH && param!=GL_DELETE_STATUS &&
               param!=GL_ACTIVE_ATTRIBUTES && param!=GL_ACTIVE_ATTRIBUTE_MAX_LENGTH &&
               param!=GL_ACTIVE_UNIFORMS && param!=GL_ACTIVE_UNIFORM_MAX_LENGTH &&
               param!=GL_VALIDATE_STATUS && param!=GL_ATTACHED_SHADERS)return GL_INVALID_ENUM;
            glGetProgramiv(id,param,&value);
            break;
        case 68:value=glGetAttribLocation(id,key);break;
        case 69:value=glGetUniformLocation(id,key);break;
        case 74:case 75:{
            GLsizei used=0;
            GLenum type=0;
            auto text=reinterpret_cast<GLchar*>(out+8);
            if(op==74)glGetActiveAttrib(id,param,4096,&used,&value,&type,text);
            else glGetActiveUniform(id,param,4096,&used,&value,&type,text);
            const auto err=glGetError();
            if(err!=GL_NO_ERROR)return err;
            if(used<0 || used>=4096 || text[used]!=0)return GL_INVALID_OPERATION;
            std::memcpy(out,&value,4);
            std::memcpy(out+4,&type,4);
            bytes=9+used;
            return GL_NO_ERROR;
        }
        default:return GL_INVALID_ENUM;
    }
    const auto err=glGetError();
    if(err!=GL_NO_ERROR)return err;
    std::memcpy(out,&value,4);
    bytes=4;
    return GL_NO_ERROR;
}
