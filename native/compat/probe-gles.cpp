// Standalone ANGLE pbuffer. Only typed commands and bounded copies cross
// the pipe, never paths or host / guest pointers. Reject unknown commands.
#include <EGL/egl.h>
#include <GLES2/gl2.h>
#include <cstdlib>
#include <stdexcept>
#include <cstdio>
#include <cstring>
#include <cstdint>
#include <bit>
#include <array>
#include <algorithm>
#include <charconv>
#include <string_view>
#include <vector>
#include <fcntl.h>
#include <io.h>
#include "../../tests/native/angle-display.h"
#include "read_pixels.h"
#include "shader_queries.h"

static void check(bool ok,const char* why) {
    if(!ok)throw std::runtime_error(why);
}
static void reply(const void* data,uint32_t bytes) {
    check(bytes && bytes<=65536,"invalid result size");
    check(fwrite(&bytes,4,1,stdout)==1 && fwrite(data,1,bytes,stdout)==bytes &&
          fflush(stdout)==0,"write reply");
}
static int count(GLenum name){
    switch(name){
        case GL_MAX_VERTEX_ATTRIBS: case GL_MAX_TEXTURE_SIZE:
        case GL_MAX_CUBE_MAP_TEXTURE_SIZE: case GL_MAX_RENDERBUFFER_SIZE:
        case GL_MAX_VERTEX_UNIFORM_VECTORS: case GL_MAX_FRAGMENT_UNIFORM_VECTORS:
        case GL_MAX_VARYING_VECTORS: case GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS:
        case GL_MAX_TEXTURE_IMAGE_UNITS: case GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS:
        case GL_NUM_COMPRESSED_TEXTURE_FORMATS: case GL_NUM_SHADER_BINARY_FORMATS:
        case GL_RED_BITS: case GL_GREEN_BITS: case GL_BLUE_BITS: case GL_ALPHA_BITS:
        case GL_DEPTH_BITS: case GL_STENCIL_BITS: case GL_SAMPLES: case GL_SAMPLE_BUFFERS:
        case GL_FRAMEBUFFER_BINDING: case GL_RENDERBUFFER_BINDING:
        case GL_ACTIVE_TEXTURE: case GL_TEXTURE_BINDING_2D: case GL_CURRENT_PROGRAM:
        case GL_ARRAY_BUFFER_BINDING: case GL_ELEMENT_ARRAY_BUFFER_BINDING:
        case GL_LINE_WIDTH: case GL_DEPTH_CLEAR_VALUE: case GL_POLYGON_OFFSET_FACTOR:
        case GL_POLYGON_OFFSET_UNITS: case GL_SAMPLE_COVERAGE_VALUE:
        case 0x84ff: // GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT
        case 0x84fd: // GL_MAX_TEXTURE_LOD_BIAS, GLES 3
        case GL_IMPLEMENTATION_COLOR_READ_TYPE: case GL_IMPLEMENTATION_COLOR_READ_FORMAT:
        case GL_PACK_ALIGNMENT: case GL_UNPACK_ALIGNMENT: return 1;
        case GL_MAX_VIEWPORT_DIMS: case GL_ALIASED_POINT_SIZE_RANGE:
        case GL_ALIASED_LINE_WIDTH_RANGE: case GL_DEPTH_RANGE: return 2;
        case GL_VIEWPORT: case GL_SCISSOR_BOX: case GL_COLOR_WRITEMASK:
        case GL_COLOR_CLEAR_VALUE: case GL_BLEND_COLOR: return 4;
        case GL_COMPRESSED_TEXTURE_FORMATS: case GL_SHADER_BINARY_FORMATS: {
            GLint n=0;
            glGetIntegerv(name==GL_COMPRESSED_TEXTURE_FORMATS?
                GL_NUM_COMPRESSED_TEXTURE_FORMATS:GL_NUM_SHADER_BINARY_FORMATS,&n);
            check(glGetError()==GL_NO_ERROR && n>0 && n<=4096,"bad list count");
            return n;
        }
        default: throw std::runtime_error("unsupported glGetIntegerv name");
    }
}
// Only functions with scalar arguments cross this boundary. Unsupported
// operations and driver errors stop the test rather than faking success.
static constexpr uint32_t maxBuffer=16u<<20;
static uint32_t remaining=128u<<20;
static void state(uint32_t op,const uint32_t* a){
    auto f=[&](int i){return std::bit_cast<GLfloat>(a[i]);};
    switch(op){
        case 10: glBindFramebuffer(a[0],a[1]);break;
        case 11: glViewport(a[0],a[1],a[2],a[3]);break;
        case 12: glScissor(a[0],a[1],a[2],a[3]);break;
        case 13: glEnable(a[0]);break;
        case 14: glDisable(a[0]);break;
        case 15: glDepthFunc(a[0]);break;
        case 16: glDepthMask(a[0]);break;
        case 17: glCullFace(a[0]);break;
        case 18: glFrontFace(a[0]);break;
        case 19: glBlendFunc(a[0],a[1]);break;
        case 20: glColorMask(a[0],a[1],a[2],a[3]);break;
        case 21: glActiveTexture(a[0]);break;
        case 22:
            check(a[0]==GL_PACK_ALIGNMENT || a[0]==GL_UNPACK_ALIGNMENT,"pixel store mode");
            glPixelStorei(a[0],a[1]);break;
        case 23: glClear(a[0]);break;
        case 24: glClearColor(f(0),f(1),f(2),f(3));break;
        case 25: glClearDepthf(f(0));break;
        case 26: glClearStencil(a[0]);break;
        case 27: glDepthRangef(f(0),f(1));break;
        case 28: glBlendEquation(a[0]);break;
        case 29:
            check(a[0]==GL_ARRAY_BUFFER || a[0]==GL_ELEMENT_ARRAY_BUFFER,"buffer binding");
            glBindBuffer(a[0],a[1]);break;
        case 30: glBindTexture(a[0],a[1]);break;
        case 31: glBindRenderbuffer(a[0],a[1]);break;
        case 32: glUseProgram(a[0]);break;
        case 33: glEnableVertexAttribArray(a[0]);break;
        case 34: glDisableVertexAttribArray(a[0]);break;
        case 35: glStencilMask(a[0]);break;
        case 36: glStencilFunc(a[0],a[1],a[2]);break;
        case 37: glStencilOp(a[0],a[1],a[2]);break;
        case 38: glPolygonOffset(f(0),f(1));break;
        case 39: glLineWidth(f(0));break;
        case 40: glTexParameteri(a[0],a[1],a[2]);break;
        case 41: glTexParameterf(a[0],a[1],f(2));break;
        case 42: glSampleCoverage(f(0),a[1]);break;
        case 43: glHint(a[0],a[1]);break;
        case 44: glBlendColor(f(0),f(1),f(2),f(3));break;
        case 45: glFlush();break;
        case 46: glFramebufferTexture2D(a[0],a[1],a[2],a[3],0);break;
        case 47: glFramebufferRenderbuffer(a[0],a[1],a[2],a[3]);break;
        case 48:
            check(a[2]<=4096 && a[3]<=4096 && a[2]*a[3]*4<=remaining,"renderbuffer size");
            remaining-=a[2]*a[3]*4;
            glRenderbufferStorage(a[0],a[1],a[2],a[3]);break;
        case 49:{
            uint32_t status=glCheckFramebufferStatus(a[0]);
            check(glGetError()==GL_NO_ERROR,"framebuffer status");
            reply(&status,4);return;
        }
        case 58: glGenerateMipmap(a[0]);break;
        default: throw std::runtime_error("unsupported state command");
    }
    const uint32_t error=glGetError();
    reply(&error,4);
}
static GLenum deferredError=GL_NO_ERROR;
static void query(uint32_t op,GLenum name){
    if(op==1){
        check(name==GL_RENDERER || name==GL_VERSION || name==GL_EXTENSIONS ||
              name==GL_VENDOR || name==GL_SHADING_LANGUAGE_VERSION,"unsupported string name");
        auto p=glGetString(name);
        check(p && glGetError()==GL_NO_ERROR,"glGetString");
        reply(p,strlen(reinterpret_cast<const char*>(p))+1);
    } else if(op==2){
        static_assert(sizeof(GLint)==4);
        std::vector<GLint> values(count(name));
        glGetIntegerv(name,values.data());
        check(glGetError()==GL_NO_ERROR,"glGetIntegerv");
        reply(values.data(),values.size()*sizeof(GLint));
    } else if(op==3){
        static_assert(sizeof(GLfloat)==4);
        std::vector<GLfloat> values(count(name));
        glGetFloatv(name,values.data());
        check(glGetError()==GL_NO_ERROR,"glGetFloatv");
        reply(values.data(),values.size()*sizeof(GLfloat));
    } else if(op==4){
        const uint32_t error=deferredError?deferredError:glGetError();
        deferredError=GL_NO_ERROR;
        reply(&error,4);
    } else throw std::runtime_error("unsupported GL operation");
}
static void generate(uint32_t op,uint32_t count){
    static_assert(sizeof(GLuint)==4);
    check(count>0 && count<=4096,"invalid name count");
    std::vector<GLuint> names(count);
    switch(op){
        case 5:glGenBuffers(count,names.data());break;
        case 6:glGenTextures(count,names.data());break;
        case 7:glGenFramebuffers(count,names.data());break;
        case 8:glGenRenderbuffers(count,names.data());break;
        default:throw std::runtime_error("unsupported object type");
    }
    check(glGetError()==GL_NO_ERROR,"GL object creation");
    reply(names.data(),count*4);
}
static uint32_t bufferSize(GLenum target){
    GLint n=-1;
    glGetBufferParameteriv(target,GL_BUFFER_SIZE,&n);
    check(glGetError()==GL_NO_ERROR && n>=0 && unsigned(n)<=maxBuffer,"bound buffer size");
    return uint32_t(n);
}
// Client arrays and indices use private uploads in the same GL namespace.
static std::array<GLuint,32> scratch{};
static GLuint indices=0;
static void deleteObjects(uint32_t kind,uint32_t encodedCount,uint32_t payload){
    check(kind<=3,"unknown deletion object type");
    const auto count=std::bit_cast<int32_t>(encodedCount);
    check(count<=4096 && payload==4u*uint32_t(count>0?count:0),"object name array size");
    if(count<0){
        if(!deferredError)deferredError=GL_INVALID_VALUE;
    }else if(count){
        std::vector<GLuint> names(count);
        check(fread(names.data(),sizeof(GLuint),count,stdin)==size_t(count),"truncated object names");
        switch(kind){
            case 0: glDeleteTextures(count,names.data());break;
            case 1: glDeleteFramebuffers(count,names.data());break;
            case 2: glDeleteRenderbuffers(count,names.data());break;
            case 3:
                for(auto& name:names)
                    if(name==indices || std::find(scratch.begin(),scratch.end(),name)!=scratch.end())
                        name=0;
                glDeleteBuffers(count,names.data());
                break;
        }
    }
    const uint32_t error=glGetError();
    reply(&error,4);
}
static void bufferCommand(uint32_t op,const uint32_t* a){
    const auto target=a[0],n=a[1],param=a[2],payload=a[3];
    check(target==GL_ARRAY_BUFFER || target==GL_ELEMENT_ARRAY_BUFFER,"buffer target");
    if(op==52){
        const auto size=bufferSize(target);
        reply(&size,4);
        return;
    }
    check(n<=maxBuffer && n<=remaining,"transfer limit");
    remaining-=n;
    if(op==53){
        // GLES 3 entry points are resolved only on a readback request.
        using Map=void* (GL_APIENTRY *)(GLenum,GLintptr,GLsizeiptr,GLbitfield);
        using Unmap=GLboolean (GL_APIENTRY *)(GLenum);
        auto map=reinterpret_cast<Map>(eglGetProcAddress("glMapBufferRange"));
        auto unmap=reinterpret_cast<Unmap>(eglGetProcAddress("glUnmapBuffer"));
        const auto size=bufferSize(target);
        check(map && unmap && n>0 && n<=65536 && param<=size && n<=size-param,"readback range");
        auto src=map(target,param,n,0x0001); // GL_MAP_READ_BIT
        check(src && glGetError()==GL_NO_ERROR,"read mapping");
        std::vector<unsigned char> data(n);
        memcpy(data.data(),src,n);
        check(unmap(target)==GL_TRUE && glGetError()==GL_NO_ERROR,"read unmap");
        reply(data.data(),n);
        return;
    }
    check((op==50 || op==51) && (payload==n || (op==50 && !payload)),"payload length");
    if(op==50)check(param==GL_STATIC_DRAW || param==GL_DYNAMIC_DRAW || param==GL_STREAM_DRAW,"buffer usage");
    else {
        const auto size=bufferSize(target);
        check(param<=size && n<=size-param,"subdata range");
    }
    std::vector<unsigned char> bytes(payload);
    if(payload)check(fread(bytes.data(),1,payload,stdin)==payload,"truncated transfer");
    if(op==50)glBufferData(target,n,payload?bytes.data():nullptr,param);
    else glBufferSubData(target,param,n,bytes.data());
    check(glGetError()==GL_NO_ERROR,"buffer transfer");
    const auto size=bufferSize(target);
    check(op!=50 || size==n,"buffer allocation mismatch");
    reply(&size,4);
}
static uint32_t pixelBytes(GLenum fmt,GLenum type){
    if(type==GL_UNSIGNED_BYTE){
        switch(fmt){
            case GL_ALPHA:case GL_LUMINANCE:return 1;
            case GL_LUMINANCE_ALPHA:return 2;
            case GL_RGB:return 3;
            case GL_RGBA:return 4;
        }
    }
    if((fmt==GL_RGB && type==GL_UNSIGNED_SHORT_5_6_5) ||
       (fmt==GL_RGBA && (type==GL_UNSIGNED_SHORT_4_4_4_4 || type==GL_UNSIGNED_SHORT_5_5_5_1)))return 2;
    throw std::runtime_error("unsupported pixel format");
}
static void copyTexture(bool sub,uint32_t payload){
    uint32_t a[8];
    check(!payload && fread(a,1,sizeof a,stdin)==sizeof a,"copy texture header");
    const auto target=a[0], level=a[1];
    const int i=sub?4:3;
    const GLint x=std::bit_cast<int32_t>(a[i]), y=std::bit_cast<int32_t>(a[i+1]);
    const auto w=a[i+2], h=a[i+3];
    check(target==GL_TEXTURE_2D || (target>=GL_TEXTURE_CUBE_MAP_POSITIVE_X &&
          target<=GL_TEXTURE_CUBE_MAP_NEGATIVE_Z),"copy texture target");
    check(level<=12 && w<=4096 && h<=4096 && int64_t(x)+w<=INT32_MAX &&
          int64_t(y)+h<=INT32_MAX && (sub ? a[2]<=4096-w && a[3]<=4096-h :
          a[2]>=GL_ALPHA && a[2]<=GL_LUMINANCE_ALPHA && !a[7]),"copy texture bounds");
    const auto charge=w*h*4;
    check(charge<=maxBuffer && charge<=remaining,"copy texture limit");
    remaining-=charge;
    if(sub)glCopyTexSubImage2D(target,level,a[2],a[3],x,y,w,h);
    else glCopyTexImage2D(target,level,a[2],x,y,w,h,0);
    const uint32_t error=glGetError();
    reply(&error,4);
}
static void texture(bool sub,uint32_t payload){
    uint32_t a[8];
    check(fread(a,1,sizeof a,stdin)==sizeof a,"texture header");
    const auto target=a[0],level=a[1],width=a[sub?4:3],height=a[sub?5:4];
    check(target==GL_TEXTURE_2D || (target>=GL_TEXTURE_CUBE_MAP_POSITIVE_X &&
          target<=GL_TEXTURE_CUBE_MAP_NEGATIVE_Z),"texture target");
    check(level<=12 && width<=4096 && height<=4096 &&
        (sub?(a[2]<=4096-width && a[3]<=4096-height):(a[2]==a[6] && !a[5])),"texture bounds");
    GLint align=0;
    glGetIntegerv(GL_UNPACK_ALIGNMENT,&align);
    check(glGetError()==GL_NO_ERROR && (align==1 || align==2 || align==4 || align==8),"pixel alignment");
    const auto row=width*pixelBytes(a[6],a[7]);
    const auto stride=(row+align-1)&~(align-1u);
    const auto expected=height?stride*(height-1)+row:0;
    const auto charge=width*height*4;
    check((payload==expected || (!payload && !sub)) && expected<=maxBuffer && charge<=remaining,"texture length");
    remaining-=charge;
    std::vector<unsigned char> pixels(payload);
    if(payload)check(fread(pixels.data(),1,payload,stdin)==payload,"texture pixels");
    if(sub)glTexSubImage2D(target,level,a[2],a[3],width,height,a[6],a[7],pixels.data());
    else glTexImage2D(target,level,a[2],width,height,0,a[6],a[7],payload?pixels.data():nullptr);
    const uint32_t error=glGetError();
    reply(&error,4);
}
// Resolve all client arrays to temporary VBOs. No guest value may become
// a client pointer in the host GL process.
static void drawCommand(uint32_t op,const uint32_t* a){
    const uint32_t id=a[0],param=a[1],n=a[2];
    check(n<=maxBuffer+24 && n<=remaining,"vertex transfer limit");
    remaining-=n;
    std::vector<unsigned char> bytes(n);
    if(n)check(fread(bytes.data(),1,n,stdin)==n,"vertex transfer");
    if(op==86){
        check(n>=24 && id<32 && param<=1048575,"attribute record");
        uint32_t v[6]; memcpy(v,bytes.data(),24);
        const auto size=v[0],type=v[1],norm=v[2],stride=v[3],offset=v[4],buffer=v[5];
        const uint32_t unit=type==GL_FLOAT||type==GL_FIXED?4:
            type==GL_SHORT||type==GL_UNSIGNED_SHORT?2:type==GL_UNSIGNED_BYTE||type==GL_BYTE?1:0;
        check(size>=1 && size<=4 && unit && norm<=1 && stride<=2048 &&
            offset<=maxBuffer && offset%unit==0 && stride%unit==0,"attribute type or alignment");
        const uint64_t need=uint64_t(offset)+uint64_t(param)*(stride?stride:size*unit)+size*unit;
        check(need<=maxBuffer,"attribute extent");
        GLint old=0;
        glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&old);
        if(!buffer){
            check(!offset && n==need+24,"client extent");
            if(!scratch[id])glGenBuffers(1,&scratch[id]);
            glBindBuffer(GL_ARRAY_BUFFER,scratch[id]);
            glBufferData(GL_ARRAY_BUFFER,n-24,bytes.data()+24,GL_STREAM_DRAW);
        }else{
            check(n==24 && glIsBuffer(buffer),"attribute buffer");
            glBindBuffer(GL_ARRAY_BUFFER,buffer);
        }
        GLint bound=0;
        glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&bound);
        check(bound!=0 && need<=bufferSize(GL_ARRAY_BUFFER),"short vertex buffer");
        glVertexAttribPointer(id,size,type,norm,stride,reinterpret_cast<const void*>(uintptr_t(offset)));
        glBindBuffer(GL_ARRAY_BUFFER,old);
    }else if(op==87){
        check(n==4 && id<=GL_TRIANGLE_FAN && param<1048576,"array arguments");
        uint32_t count;memcpy(&count,bytes.data(),4);
        check(count<=1048576-param,"array count");
        glDrawArrays(id,param,count);
    }else if(op==88){
        unsigned width=param==GL_UNSIGNED_BYTE?1:param==GL_UNSIGNED_SHORT?2:param==GL_UNSIGNED_INT?4:0;
        check(id<=GL_TRIANGLE_FAN && width && n && n%width==0 && n/width<=1048576,"element type/count");
        GLint old=0;
        glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING,&old);
        if(!indices)glGenBuffers(1,&indices);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,indices);
        glBufferData(GL_ELEMENT_ARRAY_BUFFER,n,bytes.data(),GL_STREAM_DRAW);
        check(bufferSize(GL_ELEMENT_ARRAY_BUFFER)==n,"element allocation");
        glDrawElements(id,n/width,param,nullptr);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,old);
    }else throw std::runtime_error("invalid draw command");
    const uint32_t error=glGetError();
    reply(&error,4);
}
static void shaderCommand(uint32_t op,const uint32_t* a){
    const GLuint id=a[0],param=a[1];
    const uint32_t n=a[2];
    static uint32_t sources=0,objects=0;
    check(n<=1u<<20 && sources+n<=8u<<20,"shader data limit");
    if(op==60 || op==61)check(++objects<=512,"shader object budget");
    sources+=n;
    std::vector<char> data(n+1,0);
    if(n)check(fread(data.data(),1,n,stdin)==n,"shader data");
    const char* p=data.data();
    GLint value=0,len=n;
    if(op>=76 && op<=85){
        const uint32_t width=op==84?16:(op==85?4:(op-76)%4+1);
        check(param<=4096 && n==param*width*4,"uniform size");
        const GLint location=std::bit_cast<GLint>(id);
        if(op>=80 && op<=83){
            std::vector<GLint> v(n/4);
            if(n)memcpy(v.data(),p,n);
            switch(op){
                case 80:glUniform1iv(location,param,v.data());break;
                case 81:glUniform2iv(location,param,v.data());break;
                case 82:glUniform3iv(location,param,v.data());break;
                case 83:glUniform4iv(location,param,v.data());break;
            }
        }else{
            std::vector<GLfloat> v(n/4);
            if(n)memcpy(v.data(),p,n);
            switch(op){
                case 76:glUniform1fv(location,param,v.data());break;
                case 77:glUniform2fv(location,param,v.data());break;
                case 78:glUniform3fv(location,param,v.data());break;
                case 79:glUniform4fv(location,param,v.data());break;
                case 84:glUniformMatrix4fv(location,param,GL_FALSE,v.data());break;
                case 85:check(param==1,"attribute size");glVertexAttrib4fv(id,v.data());break;
            }
        }
        const uint32_t error=glGetError();
        reply(&error,4);
        return;
    }
    switch(op){
        case 60:case 61:case 70:case 71:{
            GLuint result=0;
            const auto err=shaderObject(op,id,result);
            if(err && !deferredError)deferredError=err;
            reply(&result,4);return;
        }
        case 62:glShaderSource(id,1,&p,&len);break;
        case 63:glCompileShader(id);break;
        case 64:glAttachShader(id,param);break;
        case 65:glLinkProgram(id);break;
        case 66:case 67:case 68:case 69:case 74:case 75:{
            unsigned char packet[4104]{};
            uint32_t bytes=0;
            const auto err=shaderQuery(op,id,param,p,packet,bytes);
            if(err){
                if(!deferredError)deferredError=err;
                // Location queries return -1. All other query output must
                // stay untouched, signalled by the same marker as info logs.
                const uint32_t invalid=0xffffffff;
                reply(&invalid,(op==68 || op==69)?4:1);
            }else reply(packet,bytes);
            return;
        }
        case 72:case 73: {
            std::vector<char> log(65536);
            uint32_t bytes=0;
            const auto err=shaderInfoLog(op,id,log.data(),log.size(),bytes);
            if(err==GL_INVALID_OPERATION || err==GL_INVALID_VALUE){
                // On error the application must see its untouched output
                // buffers and receive the original code on glGetError.
                if(!deferredError)deferredError=err;
                const unsigned char invalid=0xff;
                reply(&invalid,1);
                return;
            }
            check(err==GL_NO_ERROR,"info log");
            reply(log.data(),bytes);return;
        }
        default:throw std::runtime_error("unknown shader command");
    }
    const auto error=glGetError();
    if(op>=62 && op<=65)value=error; // Source/compile/attach/link report errors to the guest.
    else check(error==GL_NO_ERROR,"shader command");
    reply(&value,4);
}
using ConfigBits=std::array<EGLint,6>;

static ConfigBits parseConfigBits(std::string_view text){
    ConfigBits bits{};
    for(size_t i=0;i<bits.size();++i){
        const auto comma=text.find(',');
        const auto component=text.substr(0,comma);
        check(!component.empty() && component.front()>='0' && component.front()<='9' &&
              (i+1<bits.size())==(comma!=std::string_view::npos),"invalid EGL profile");
        const auto* end=component.data()+component.size();
        const auto parsed=std::from_chars(component.data(),end,bits[i]);
        check(parsed.ec==std::errc{} && parsed.ptr==end,"invalid EGL profile");
        if(comma!=std::string_view::npos)text.remove_prefix(comma+1);
    }
    return bits;
}

static EGLConfig choosePreferredConfig(EGLDisplay display,const ConfigBits& preferred){
    // EGL treats RGBA sizes as minima. Leave them unconstrained here so
    // the Android-style color preference can also select a lower bit depth.
    const EGLint attrs[]={EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,
        EGL_DEPTH_SIZE,preferred[4],EGL_STENCIL_SIZE,preferred[5],EGL_NONE};
    EGLint count=0;
    check(eglChooseConfig(display,attrs,nullptr,0,&count) && count>0 && count<=4096,
          "no usable EGL profile config");
    std::vector<EGLConfig> candidates(count);
    EGLint found=0;
    check(eglChooseConfig(display,attrs,candidates.data(),count,&found) && found>0 && found<=count,
          "could not enumerate EGL profile configs");
    constexpr ConfigBits attributes={EGL_RED_SIZE,EGL_GREEN_SIZE,EGL_BLUE_SIZE,EGL_ALPHA_SIZE,
                                     EGL_DEPTH_SIZE,EGL_STENCIL_SIZE};
    EGLConfig chosen{};
    ConfigBits selected{};
    int64_t closest=INT64_MAX;
    for(EGLint i=0;i<found;++i){
        ConfigBits actual{};
        for(size_t j=0;j<actual.size();++j){
            check(eglGetConfigAttrib(display,candidates[i],attributes[j],&actual[j]) && actual[j]>=0,
                  "could not read EGL profile config attributes");
        }
        if(actual[4]<preferred[4] || actual[5]<preferred[5])continue;
        int64_t distance=0;
        for(size_t j=0;j<4;++j)distance+=std::abs(int64_t(actual[j])-preferred[j]);
        if(distance<closest){
            closest=distance;
            chosen=candidates[i];
            selected=actual;
        }
    }
    check(chosen!=EGLConfig{},"no usable EGL profile config");
    fprintf(stderr,"EGL config red=%d green=%d blue=%d alpha=%d depth=%d stencil=%d\n",
            selected[0],selected[1],selected[2],selected[3],selected[4],selected[5]);
    return chosen;
}

int main(int argc,char**argv){
    try{
        check(argc==3,"dimensions required");
        int width=atoi(argv[1]),height=atoi(argv[2]);
        check(width>0 && height>0 && width<=4096 && height<=4096,"surface dimensions");
        _setmode(_fileno(stdin),_O_BINARY);
        _setmode(_fileno(stdout),_O_BINARY);
        auto display=displayForTest();
        check(display!=EGL_NO_DISPLAY && eglInitialize(display,nullptr,nullptr) &&
            eglBindAPI(EGL_OPENGL_ES_API),"EGL initialize");
        const EGLint attrs[]={EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,
            EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,
            EGL_DEPTH_SIZE,16,EGL_STENCIL_SIZE,8,EGL_NONE};
        EGLConfig cfg{};
        if(const char* profile=std::getenv("RD_PROBE_EGL_CONFIG")){
            cfg=choosePreferredConfig(display,parseConfigBits(profile));
        }else{
            EGLint found=0;
            check(eglChooseConfig(display,attrs,&cfg,1,&found) && found,"EGL config");
        }
        const EGLint dim[]={EGL_WIDTH,width,EGL_HEIGHT,height,EGL_NONE};
        auto surface=eglCreatePbufferSurface(display,cfg,dim);
        const EGLint version[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
        auto context=eglCreateContext(display,cfg,EGL_NO_CONTEXT,version);
        check(surface!=EGL_NO_SURFACE && context!=EGL_NO_CONTEXT &&
              eglMakeCurrent(display,surface,surface,context),"EGL context");
        uint32_t cmd[5];
        while(fread(cmd,1,sizeof cmd,stdin)==sizeof cmd){
            if(cmd[0]==89 || cmd[0]==90)copyTexture(cmd[0]==90,cmd[1]);
            else if(cmd[0]>=86)drawCommand(cmd[0],cmd+1);
            else if(cmd[0]>=60)shaderCommand(cmd[0],cmd+1);
            else if(cmd[0]==56){
                const uint32_t y=cmd[1],rows=cmd[2];
                check(y<unsigned(height) && rows && rows<=unsigned(height)-y &&
                      4ull*width*rows<=65536,"readback dimensions");
                GLint fbo=0,pack=0;
                glGetIntegerv(GL_FRAMEBUFFER_BINDING,&fbo);
                glGetIntegerv(GL_PACK_ALIGNMENT,&pack);
                check(fbo==0 && glGetError()==GL_NO_ERROR,"expected default framebuffer");
                std::vector<unsigned char> rgba(4*width*rows);
                glPixelStorei(GL_PACK_ALIGNMENT,1);
                glReadPixels(0,y,width,rows,GL_RGBA,GL_UNSIGNED_BYTE,rgba.data());
                glPixelStorei(GL_PACK_ALIGNMENT,pack);
                check(glGetError()==GL_NO_ERROR,"framebuffer readback");
                reply(rgba.data(),rgba.size());
            }
            else if(cmd[0]==57)deleteObjects(cmd[3],cmd[1],cmd[2]);
            else if(cmd[0]==58)state(cmd[0],cmd+1);
            else if(cmd[0]==59){
                const auto w=cmd[3],h=cmd[4];
                check(w && h && w<=4096 && h<=4096 && 4*w*h<=65532 && 4*w*h<=remaining,
                      "pixel readback limit");
                const auto n=4*w*h;
                remaining-=n;
                std::vector<unsigned char> packet(4+n);
                const uint32_t err=readRgba8(std::bit_cast<int32_t>(cmd[1]),
                    std::bit_cast<int32_t>(cmd[2]),w,h,packet.data()+4,n);
                std::memcpy(packet.data(),&err,4);
                reply(packet.data(),err?4:4+n);
            }
            else if(cmd[0]==54 || cmd[0]==55)texture(cmd[0]==55,cmd[1]);
            else if(cmd[0]>=50)bufferCommand(cmd[0],cmd+1);
            else if(cmd[0]>=10)state(cmd[0],cmd+1);
            else if(cmd[0]>=5)generate(cmd[0],cmd[1]);
            else query(cmd[0],cmd[1]);
        }
        eglMakeCurrent(display,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT);
        eglDestroyContext(display,context);
        eglDestroySurface(display,surface);
        eglTerminate(display);
        return 0;
    }catch(const std::exception& err){fprintf(stderr,"probe GLES: %s\n",err.what());return 1;}
}
