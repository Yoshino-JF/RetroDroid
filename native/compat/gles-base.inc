// One EGL context per session, owned by the calling thread.
#include "live.h"
#include "glyph_atlas.h"
#include "texture_pack.h"
#if defined(_WIN32) && defined(RD_HUD_STUDY)
#define RD_HUD_CONTROLS
#endif
#ifdef RD_HUD_CONTROLS
#include "hud_controls.h"
#endif
#include <unordered_map>
#include <EGL/egl.h>
#include <GLES2/gl2.h>
#include <array>
#include <algorithm>
#include <bit>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>
#include <cstdint>
#include <chrono>
#include <condition_variable>
#include <exception>
#include <functional>
#include <mutex>
#include <thread>
#include <memory>
#if defined(_WIN32) && (defined(RD_FIXED_DRAW) || defined(RD_LIVE_DRAW))
#include "../../tests/native/angle-display.h"
#endif
// The direct Android build never records or replays interpolated commands.
#if defined(RD_LIVE_DRAW)
#define RD_WINDOW_DRAW
#include "draw_stream.h"
#include "mesh_cache.h"
#elif defined(_WIN32) && defined(RD_FIXED_DRAW)
#include "../../tests/native/fixed-draw.h"
#endif

extern "C" int rd_preview(const uint8_t*,size_t,const uint8_t*,size_t,void*,uint32_t,char*,size_t);
namespace {
constexpr int W=800,H=480;
constexpr uint64_t capacity=512ull<<20;
#if defined(_WIN32) && defined(RD_DRAW_STUDY)
#include "../../tests/native/draw-study.h"
#endif
void ensure(bool value,const char* why){if(!value)throw std::runtime_error(why);}
struct RenderPipe;
struct GL {
    RenderPipe* pipe=nullptr;
    bool snapshotOnly=false;
#ifdef RD_WINDOW_DRAW
    DrawStream fixed;
    MeshCache meshes;
#elif defined(_WIN32) && defined(RD_FIXED_DRAW)
    FixedDraw fixed;
#endif
#if defined(_WIN32) && defined(RD_DRAW_STUDY)
    DrawStudy study;
#elif defined(RD_HUD_CONTROLS)
    HudControls study;
#endif
    Live* live=nullptr;
    TexturePack textures;
    int width=W,height=H,logicalW=W,logicalH=H;
    GLuint framebuffer=0;
    std::unordered_map<GLuint,GlyphAtlas> glyphs;
    using Rect=std::array<GLint,4>;
    Rect viewport{0,0,W,H},scissor{0,0,W,H};
    // GL does not reset either rectangle on an FBO switch. Keep guest coordinates
    // across switches and apply the scale only to the window or test pbuffer.
    void applyRect(const Rect& rect,bool view){
        Rect r=rect;
        if(!framebuffer)for(int axis=0;axis<2;axis++){
            int extent=axis?height:width,units=axis?logicalH:logicalW;
            auto edge=[&](int64_t v){
                return (v*extent+(v<0?-units/2:units/2))/units;
            };
            auto start=edge(rect[axis]),span=edge(int64_t(rect[axis])+rect[axis+2])-start;
            ensure(start>=INT32_MIN && start<=INT32_MAX && span>=0 && span<=INT32_MAX,"scaled rectangle");
            r[axis]=GLint(start);r[axis+2]=GLint(span);
        }
        if(view)glViewport(r[0],r[1],r[2],r[3]);
        else glScissor(r[0],r[1],r[2],r[3]);
    }
    void target(GLuint id){
        bool changeScale=(width!=logicalW || height!=logicalH) && ((id==0)!=(framebuffer==0));
        framebuffer=id;
        if(changeScale){applyRect(viewport,true);applyRect(scissor,false);}
    }
    EGLDisplay display=EGL_NO_DISPLAY;
    EGLSurface surface=EGL_NO_SURFACE;
    EGLContext context=EGL_NO_CONTEXT;
    std::string error;
    uint32_t array=0,element=0,draws=0,unpack=4,programs=0;
    struct Attribute {bool enabled=false,client=false; uint32_t offset=0,step=0,width=0;};
    std::array<Attribute,32> attribs{};
    uint8_t* memory=nullptr;
    void init(){
#if defined(_WIN32) && (defined(RD_FIXED_DRAW) || defined(RD_LIVE_DRAW))
        display=displayForTest();
#else
        display=eglGetDisplay(EGL_DEFAULT_DISPLAY);
#endif
        ensure(display!=EGL_NO_DISPLAY && eglInitialize(display,nullptr,nullptr),"EGL initialize");
        ensure(eglBindAPI(EGL_OPENGL_ES_API),"EGL bind");
        const bool window=live && live->window;
        const EGLint attrs[]={EGL_SURFACE_TYPE,window?EGL_WINDOW_BIT:EGL_PBUFFER_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,EGL_DEPTH_SIZE,16,EGL_STENCIL_SIZE,8,EGL_NONE};
        EGLConfig cfg{};EGLint found=0;
        ensure(eglChooseConfig(display,attrs,&cfg,1,&found) && found,"EGL config");
        const EGLint dim[]={EGL_WIDTH,width,EGL_HEIGHT,height,EGL_NONE};
        surface=window?eglCreateWindowSurface(display,cfg,reinterpret_cast<EGLNativeWindowType>(live->window),nullptr)
                      :eglCreatePbufferSurface(display,cfg,dim);
        const EGLint version[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
        context=eglCreateContext(display,cfg,EGL_NO_CONTEXT,version);
        ensure(surface!=EGL_NO_SURFACE && context!=EGL_NO_CONTEXT &&
            eglMakeCurrent(display,surface,surface,context),"EGL context");
        {
            EGLint w=0,h=0;
            eglQuerySurface(display,surface,EGL_WIDTH,&w);eglQuerySurface(display,surface,EGL_HEIGHT,&h);
            ensure(w==width && h==height,"surface size");
            GLint limits[2]{};
            glGetIntegerv(GL_MAX_VIEWPORT_DIMS,limits);
            ensure(width<=limits[0] && height<=limits[1],"GPU viewport limit");
            if(window)ensure(eglSwapInterval(display,1),"swap interval");
        }
#if defined(_WIN32) && (defined(RD_FIXED_DRAW) || defined(RD_LIVE_DRAW) || defined(RD_DIRECT_TEST))
        std::fprintf(stderr,"BACKEND %s\n",glGetString(GL_RENDERER));
#endif
        glClearColor(0,0,0,1);glClear(GL_COLOR_BUFFER_BIT);
    }
    ~GL(){
        if(display!=EGL_NO_DISPLAY){
#ifdef RD_WINDOW_DRAW
            meshes.release();
#endif
#if defined(_WIN32) && defined(RD_FIXED_DRAW)
            fixed.bench.release();
#endif
            textures.release();
            eglMakeCurrent(display,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT);
            if(context!=EGL_NO_CONTEXT)eglDestroyContext(display,context);
            if(surface!=EGL_NO_SURFACE)eglDestroySurface(display,surface);
            eglTerminate(display);
        }
    }
    template<class T=uint8_t>T* ptr(uint32_t p,uint64_t count=1){
        ensure(p && p<capacity && count<=(capacity-p)/sizeof(T) && !(p%alignof(T)),"guest range");
        return reinterpret_cast<T*>(memory+p);
    }
    const char* str(uint32_t p){
        char* s=ptr<char>(p);
        ensure(std::memchr(s,0,std::min<uint64_t>(capacity-p,1024*1024))!=nullptr,"GL string");
        return s;
    }
    static unsigned typeWidth(uint32_t type){
        switch(type){
            case GL_BYTE:case GL_UNSIGNED_BYTE:return 1;
            case GL_UNSIGNED_SHORT:case GL_SHORT:case 0x8d61:return 2;
            case GL_FLOAT:case GL_FIXED:case GL_UNSIGNED_INT:return 4;
            default:throw std::runtime_error("attribute type");
        }
    }
    void checkArrays(uint32_t highest){
        for(auto& v:attribs)if(v.enabled && v.client)ptr(v.offset,uint64_t(highest)*v.step+v.width);
    }
    void validateArrays(const uint32_t* a){
        ensure(a[1]<4000000 && a[2]<4000000,"draw count");checkArrays(a[1]+a[2]);
    }
    void attribute(const uint32_t* a){
        auto& v=attribs.at(a[0]);ensure(a[1]>=1 && a[1]<=4 && a[4]<=65536,"vertex format");
        v.width=typeWidth(a[2])*a[1];v.step=a[4]?a[4]:v.width;v.client=!array;v.offset=a[5];
        if(!array && !snapshotOnly)ptr(a[5],v.width);
    }
    void elements(const uint32_t* a,bool validateOnly=false){
        const auto n=a[1];ensure(n<=4000000,"index count");
        ensure(a[2]==GL_UNSIGNED_BYTE||a[2]==GL_UNSIGNED_SHORT||a[2]==GL_UNSIGNED_INT,"index type");
        const void* indices=reinterpret_cast<void*>(uintptr_t(a[3]));
        if(!element){
            unsigned bytes=typeWidth(a[2]);
            auto* src=ptr(a[3],uint64_t(n)*bytes);
            indices=src;
            unsigned highest=0;
            for(unsigned i=0;i<n;i++){unsigned v=0;std::memcpy(&v,src+i*bytes,bytes);highest=std::max(highest,v);}
            checkArrays(highest);
#if defined(RD_WINDOW_DRAW) || (defined(_WIN32) && defined(RD_FIXED_DRAW))
            // record() follows this validated call synchronously. Reuse its index bound.
            fixed.validatedTop=highest;
#endif
        }else{
            for(auto& v:attribs)ensure(!v.enabled || !v.client,"mixed index buffers");
        }
        if(validateOnly)return;
#ifdef RD_HUD_CONTROLS
        // Reset and Accept are two joined quads in the menu's own coordinate system.
        // Only arm editing if the same frame also contains the recognized combat icons.
        if(study.layout.enabled && study.layout.preset==5 && !framebuffer && !element &&
           a[0]==GL_TRIANGLE_STRIP && n==11 && attribs[0].enabled && attribs[0].client &&
           attribs[0].step==24 && study.streams[0].type==GL_FLOAT && study.streams[0].n==3){
            auto match=[&](int i,float x,float y){
                unsigned index=0,bytes=typeWidth(a[2]);
                std::memcpy(&index,static_cast<const uint8_t*>(indices)+i*bytes,bytes);
                float xy[2];
                auto data=ptr(attribs[0].offset,uint64_t(index)*24+8);
                std::memcpy(xy,data+uint64_t(index)*24,8);
                return std::abs(xy[0]-x)<6 && std::abs(xy[1]-y)<6;
            };
            if(match(0,3643,2136) && match(3,6557,3136) && match(5,3642,3156) && match(9,6556,4156))
                study.layout.editor.menu=true;
        }
#endif
        bool changed=textures.beginDraw(a[0],n,a[2],element?nullptr:indices);
#if defined(_WIN32) && (defined(RD_FIXED_DRAW) || defined(RD_LIVE_DRAW))
        fixed.elements(a,indices,!element,typeWidth(a[2]));
#else
        glDrawElements(a[0],n,a[2],indices);
#endif
        draws++;
        if(changed)textures.endDraw();
    }
    uint32_t call(std::string_view name,const uint32_t* a){
        const auto f=[&](int i){return std::bit_cast<float>(a[i]);};
        const auto i32=[&](int i){return a[i]?ptr<GLint>(a[i]):nullptr;};
        const auto offset=[](uint32_t p){return reinterpret_cast<const void*>(uintptr_t(p));};
#define GL_DO(fn,...) if(name==#fn){fn(__VA_ARGS__);return 0;}
        if(name=="glViewport" || name=="glScissor"){
            bool view=name=="glViewport";
            auto& rect=view?viewport:scissor;
            std::memcpy(rect.data(),a,4*sizeof(GLint));
            applyRect(rect,view);return 0;
        }
        GL_DO(glClearColor,f(0),f(1),f(2),f(3))
        GL_DO(glColorMask,a[0],a[1],a[2],a[3])
        GL_DO(glClear,a[0])
        GL_DO(glClearDepthf,f(0))
        GL_DO(glClearStencil,a[0])
        GL_DO(glCullFace,a[0])
        GL_DO(glFrontFace,a[0])
        GL_DO(glEnable,a[0])
        GL_DO(glDisable,a[0])
        GL_DO(glDepthFunc,a[0])
        GL_DO(glDepthRangef,f(0),f(1))
        GL_DO(glDepthMask,a[0])
        GL_DO(glBlendColor,f(0),f(1),f(2),f(3))
        GL_DO(glBlendEquation,a[0])
        GL_DO(glBlendFunc,a[0],a[1])
        GL_DO(glPolygonOffset,f(0),f(1))
        GL_DO(glLineWidth,f(0))
        GL_DO(glSampleCoverage,f(0),a[1])
        if(name=="glBindFramebuffer"){
            glBindFramebuffer(a[0],a[1]);target(a[1]);return 0;
        }
        GL_DO(glGenFramebuffers,a[0],ptr<GLuint>(a[1],a[0]))
        if(name=="glDeleteFramebuffers"){
            auto ids=ptr<GLuint>(a[1],a[0]);
            glDeleteFramebuffers(a[0],ids);
            if(framebuffer && std::find(ids,ids+a[0],framebuffer)!=ids+a[0])target(0);
            return 0;
        }
        GL_DO(glFramebufferTexture2D,a[0],a[1],a[2],a[3],a[4])
        GL_DO(glBindRenderbuffer,a[0],a[1])
        GL_DO(glGenRenderbuffers,a[0],ptr<GLuint>(a[1],a[0]))
        GL_DO(glDeleteRenderbuffers,a[0],ptr<GLuint>(a[1],a[0]))
        GL_DO(glRenderbufferStorage,a[0],a[1],a[2],a[3])
        GL_DO(glFramebufferRenderbuffer,a[0],a[1],a[2],a[3])
        if(name=="glCopyTexImage2D" || name=="glCopyTexSubImage2D"){
            textures.invalidate(a[0],a[1]);
#ifdef RD_HUD_CONTROLS
            if(study.layout.enabled && a[0]==GL_TEXTURE_2D && !a[1]){
                study.replace(textures,false);
#ifdef RD_HUD_STUDY
                if(study.enabled())study.upload(0,0,0,false);
#endif
            }
#endif
        }
        GL_DO(glCopyTexImage2D,a[0],a[1],a[2],a[3],a[4],a[5],a[6],a[7])
        GL_DO(glCopyTexSubImage2D,a[0],a[1],a[2],a[3],a[4],a[5],a[6],a[7])
        if(name=="glActiveTexture"){glActiveTexture(a[0]);textures.setActive(a[0]);return 0;}
        if(name=="glBindTexture"){
            glBindTexture(a[0],a[1]);textures.bind(a[0],a[1]);
#ifdef RD_HUD_CONTROLS
            if(study.layout.enabled && a[0]==GL_TEXTURE_2D)
                study.bindings.bind(textures.activeUnit()-GL_TEXTURE0,a[1]);
#endif
            return 0;
        }
        GL_DO(glTexParameteri,a[0],a[1],a[2])
        GL_DO(glTexParameterf,a[0],a[1],f(2))
        GL_DO(glGenerateMipmap,a[0])
        GL_DO(glGenTextures,a[0],ptr<GLuint>(a[1],a[0]))
        if(name=="glDeleteTextures"){
            auto ids=ptr<GLuint>(a[1],a[0]);
            for(unsigned j=0;j<a[0];j++)textures.erase(ids[j]);
#if defined(_WIN32) && defined(RD_DRAW_STUDY)
            for(unsigned j=0;j<a[0];j++)study.images.erase(ids[j]);
#endif
#ifdef RD_HUD_CONTROLS
            if(study.layout.enabled)for(unsigned j=0;j<a[0];j++)study.bindings.erase(ids[j]);
#endif
            if(!glyphs.empty())for(unsigned j=0;j<a[0];++j)glyphs.erase(ids[j]);
            glDeleteTextures(a[0],ids);return 0;
        }
        GL_DO(glGenBuffers,a[0],ptr<GLuint>(a[1],a[0]))
        GL_DO(glAttachShader,a[0],a[1])
        GL_DO(glDeleteShader,a[0])
#ifdef RD_HUD_CONTROLS
        if(study.layout.enabled){
            if(name=="glUseProgram")study.bindings.current=a[0];
            if(name=="glDeleteProgram" || name=="glLinkProgram")study.bindings.invalidate(a[0]);
        }
#endif
        GL_DO(glDeleteProgram,a[0])
        GL_DO(glUseProgram,a[0])
        GL_DO(glVertexAttrib4f,a[0],f(1),f(2),f(3),f(4))
        GL_DO(glStencilFunc,a[0],a[1],a[2])
        GL_DO(glStencilMask,a[0])
        GL_DO(glStencilOp,a[0],a[1],a[2])
        GL_DO(glUniform1iv,a[0],a[1],ptr<GLint>(a[2],a[1]))
        GL_DO(glUniform2iv,a[0],a[1],ptr<GLint>(a[2],2ull*a[1]))
        GL_DO(glUniform3iv,a[0],a[1],ptr<GLint>(a[2],3ull*a[1]))
        GL_DO(glUniform4iv,a[0],a[1],ptr<GLint>(a[2],4ull*a[1]))
        GL_DO(glUniform1i,a[0],a[1])
        GL_DO(glUniform1f,a[0],f(1))
        GL_DO(glUniform1fv,a[0],a[1],ptr<float>(a[2],a[1]))
        GL_DO(glUniform2fv,a[0],a[1],ptr<float>(a[2],2ull*a[1]))
        GL_DO(glUniform3fv,a[0],a[1],ptr<float>(a[2],3ull*a[1]))
        GL_DO(glUniform4fv,a[0],a[1],ptr<float>(a[2],4ull*a[1]))
        GL_DO(glUniformMatrix4fv,a[0],a[1],a[2],ptr<float>(a[3],16ull*a[1]))
        GL_DO(glGetShaderiv,a[0],a[1],ptr<GLint>(a[2]))
        GL_DO(glGetProgramiv,a[0],a[1],ptr<GLint>(a[2]))
        GL_DO(glGetActiveAttrib,a[0],a[1],a[2],i32(3),i32(4),ptr<GLenum>(a[5]),ptr<char>(a[6],a[2]))
        GL_DO(glGetActiveUniform,a[0],a[1],a[2],i32(3),i32(4),ptr<GLenum>(a[5]),ptr<char>(a[6],a[2]))
#undef GL_DO
        if(name=="glGetError")return glGetError();
        if(name=="glCheckFramebufferStatus")return glCheckFramebufferStatus(a[0]);
        if(name=="glDeleteBuffers"){
            auto ids=ptr<GLuint>(a[1],a[0]);
            for(unsigned j=0;j<a[0];j++){
                if(ids[j]==array)array=0;
                if(ids[j]==element)element=0;
#if defined(_WIN32) && defined(RD_DRAW_STUDY)
                study.buffers.erase(ids[j]);
#endif
            }
            glDeleteBuffers(a[0],ids);
            return 0;
        }
        if(name=="glGetIntegerv"){
            if(a[0]==GL_VIEWPORT || a[0]==GL_SCISSOR_BOX){
                const auto& r=a[0]==GL_VIEWPORT?viewport:scissor;
                std::copy(r.begin(),r.end(),ptr<GLint>(a[1],4));return 0;
            }
            GLint tmp[16]{};
            ensure(a[0]!=GL_COMPRESSED_TEXTURE_FORMATS && a[0]!=GL_SHADER_BINARY_FORMATS,"GL list");
            glGetIntegerv(a[0],tmp);
            *ptr<GLint>(a[1])=tmp[0];return 0;
        }
        if(name=="glPixelStorei"){
            ensure(a[1]==1 || a[1]==2 || a[1]==4 || a[1]==8,"alignment");
            if(a[0]==GL_UNPACK_ALIGNMENT)unpack=a[1];
            glPixelStorei(a[0],a[1]);return 0;
        }
        if(name=="glTexImage2D" || name=="glTexSubImage2D"){
            bool sub=name=="glTexSubImage2D";
            unsigned w=a[sub?4:3],h=a[sub?5:4];
            ensure(w<=8192 && h<=8192,"texture extent");
            unsigned bpp=a[6]==GL_RGBA?4:a[6]==GL_RGB?3:a[6]==GL_LUMINANCE_ALPHA?2:1;
            ensure(a[6]==GL_RGBA || a[6]==GL_RGB || a[6]==GL_ALPHA || a[6]==GL_LUMINANCE || a[6]==GL_LUMINANCE_ALPHA,"texture format");
            if(a[7]!=GL_UNSIGNED_BYTE){
                ensure(a[7]==GL_UNSIGNED_SHORT_4_4_4_4 || a[7]==GL_UNSIGNED_SHORT_5_5_5_1 || a[7]==GL_UNSIGNED_SHORT_5_6_5,"pixel type");
                bpp=2;
            }
            unsigned row=(w*bpp+unpack-1)&~(unpack-1);
            auto data=a[8]?ptr(a[8],h?uint64_t(h-1)*row+w*bpp:0):nullptr;
#if defined(_WIN32) || defined(RD_HUD_CONTROLS)
#ifdef _WIN32
            bool stats=std::getenv("RD_TEXTURE_STATS")!=nullptr;
#else
            constexpr bool stats=false;
#endif
#ifdef RD_DRAW_STUDY
            bool sample=study.enabled() && a[0]==GL_TEXTURE_2D && !a[1];
#else
            bool sample=false;
#endif
            bool identify=false;
#ifdef RD_HUD_CONTROLS
            const bool update=study.layout.enabled && a[0]==GL_TEXTURE_2D && !a[1];
            identify=update && !sub && data && w==2048 && h==2048 && bpp==4 &&
                study.possibleAtlas(data,row);
            if(update && !identify)study.replace(textures,false);
#endif
            if(stats || sample || identify){
                // Hash actual texels only. Padding may differ across identical uploads.
                uint64_t key=data?texelFingerprint(data,w*bpp,h,row):0;
#ifdef RD_DRAW_STUDY
                if(sample)study.upload(w,h,key,!sub && data);
#endif
#ifdef RD_HUD_CONTROLS
                if(identify)study.identify(textures,key,uint64_t(w)*bpp*h);
#endif
#ifdef RD_HUD_STUDY
                if(study.audit && update && !sub && w==2048 && h==2048 &&
                   !identify && key==HudBindings::atlas)throw std::runtime_error("HUD hint rejected valid atlas");
#endif
#ifdef _WIN32
                if(stats)std::fprintf(stderr,"TEX %d %u %u %u %u %u %u %d %016llx\n",
                    int(sub),a[1],w,h,a[6],a[7],bpp,int(data!=nullptr),(unsigned long long)key);
#endif
            }
#endif
            textures.observe(a,data,row,sub);
            if(live && live->enhanceText && a[0]==GL_TEXTURE_2D && a[1]==0 &&
               ((!sub && !glyphs.empty()) || a[6]==GL_ALPHA)){
                GLint tex=0;glGetIntegerv(GL_TEXTURE_BINDING_2D,&tex);
                if(!sub)glyphs.erase(tex);
                if(tex && a[6]==GL_ALPHA && a[7]==GL_UNSIGNED_BYTE){
                    constexpr unsigned tw=GlyphAtlas::W,th=GlyphAtlas::H;
                    if(!sub && w==tw && h==th && a[2]==GL_ALPHA){
                        auto& atlas=glyphs[tex];
                        if(data)atlas.update(data,0,0,w,h,row);
                        glTexImage2D(GL_TEXTURE_2D,0,GL_ALPHA,2*tw,2*th,0,GL_ALPHA,GL_UNSIGNED_BYTE,
                            data?atlas.alpha.data():nullptr);
                        return 0;
                    }
                    if(auto it=glyphs.find(tex);sub && it!=glyphs.end()){
                        ensure(data && w<=tw && h<=th && a[2]<=tw-w && a[3]<=th-h,"glyph extent");
                        auto& atlas=it->second;
                        auto region=atlas.update(data,a[2],a[3],w,h,row);
                        if(region.end>region.start)glTexSubImage2D(GL_TEXTURE_2D,0,0,region.start,2*tw,
                            region.end-region.start,GL_ALPHA,GL_UNSIGNED_BYTE,atlas.alpha.data()+2*tw*region.start);
                        return 0;
                    }
                }
            }
            if(sub){ensure(data,"texture subimage");glTexSubImage2D(a[0],a[1],a[2],a[3],w,h,a[6],a[7],data);}
            else glTexImage2D(a[0],a[1],a[2],w,h,a[5],a[6],a[7],data);
            return 0;
        }
        if(name=="glBindBuffer"){
            if(a[0]==GL_ARRAY_BUFFER)array=a[1];else if(a[0]==GL_ELEMENT_ARRAY_BUFFER)element=a[1];
            glBindBuffer(a[0],a[1]);return 0;
        }
        if(name=="glBufferData"){
            ensure(a[1]<=capacity,"buffer extent");
#if defined(_WIN32) && defined(RD_DRAW_STUDY)
            if(study.enabled())study.data(a[0]==GL_ARRAY_BUFFER?array:element,a[1],a[2]?ptr(a[2],a[1]):nullptr);
#endif
            glBufferData(a[0],a[1],a[2]?ptr(a[2],a[1]):nullptr,a[3]);return 0;
        }
        if(name=="glBufferSubData"){
            auto src=ptr(a[3],a[2]);
#if defined(_WIN32) && defined(RD_DRAW_STUDY)
            if(study.enabled())study.sub(a[0]==GL_ARRAY_BUFFER?array:element,a[1],a[2],src);
#endif
            glBufferSubData(a[0],a[1],a[2],src);return 0;
        }
        if(name=="glEnableVertexAttribArray" || name=="glDisableVertexAttribArray"){
            bool on=name=="glEnableVertexAttribArray";attribs.at(a[0]).enabled=on;
            if(on)glEnableVertexAttribArray(a[0]);else glDisableVertexAttribArray(a[0]);return 0;
        }
        if(name=="glVertexAttribPointer"){
            attribute(a);
            if(snapshotOnly && !array)return 0;
#if (defined(_WIN32) && defined(RD_DRAW_STUDY)) || defined(RD_HUD_CONTROLS)
            study.streams[a[0]]={array,a[2],a[1],a[3]};
#endif
            glVertexAttribPointer(a[0],a[1],a[2],a[3],a[4],array?offset(a[5]):ptr(a[5],attribs[a[0]].width));
            return 0;
        }
        if(name=="glDrawElements"){elements(a);return 0;}
        if(name=="glDrawArrays"){
            validateArrays(a);
#ifdef RD_HUD_CONTROLS
            if(study.drawGroup(*this,a)){draws++;return 0;}
#endif
            glDrawArrays(a[0],a[1],a[2]);draws++;return 0;
        }
        if(name=="glCreateShader")return glCreateShader(a[0]);
        if(name=="glCreateProgram")return glCreateProgram();
        if(name=="glGetUniformLocation")return glGetUniformLocation(a[0],str(a[1]));
        if(name=="glGetAttribLocation"){
            auto attr=str(a[1]);
            auto loc=glGetAttribLocation(a[0],attr);
#ifdef RD_HUD_CONTROLS
            if(study.layout.enabled)study.bindings.note(a[0],attr,loc);
#endif
            return loc;
        }
        if(name=="glShaderSource"){
            ensure(a[1]>0 && a[1]<=128,"shader count");
            auto addresses=ptr<uint32_t>(a[2],a[1]);
            auto sizes=a[3]?ptr<int32_t>(a[3],a[1]):nullptr;
            std::string source;
            for(unsigned i=0;i<a[1];i++){
                bool counted=sizes && sizes[i]>=0;
                const char* part=counted?ptr<char>(addresses[i],sizes[i]):str(addresses[i]);
                size_t len=counted?size_t(sizes[i]):std::strlen(part);
                ensure(len<=1024*1024-source.size(),"shader length");
                source.append(part,len);
            }
            // Old mobile shaders contain stray ']' after #endif. Keep line numbers intact.
            for(size_t start=0;start<source.size();){
                auto line=std::string_view(source).substr(start);
                line=line.substr(0,line.find('\n'));
                auto first=line.find_first_not_of(" \t");
                if(first!=line.npos && line[first]=='#'){
                    auto word=line.find_first_not_of(" \t",first+1);
                    if(word!=line.npos){
                        auto directive=line.substr(word);
                        if(directive.starts_with("endif]"))source[start+word+5]=' ';
                        if(directive.starts_with("else]"))source[start+word+4]=' ';
                    }
                }
                start+=line.size()+1;
            }
            const char* code=source.data();
            GLint size=static_cast<GLint>(source.size());
            glShaderSource(a[0],1,&code,&size);return 0;
        }
        if(name=="glCompileShader" || name=="glLinkProgram"){
            const bool compile=name=="glCompileShader";GLint ok=0;char text[256]{};
            if(compile){glCompileShader(a[0]);glGetShaderiv(a[0],GL_COMPILE_STATUS,&ok);}
            else {
#ifdef RD_LIVE_DRAW
                if(std::getenv("RD_PHONE_SLOTS")){
                    glBindAttribLocation(a[0],0,"Position");
                    glBindAttribLocation(a[0],1,"Normal");
                    glBindAttribLocation(a[0],2,"TexCoord0");
                }else if(std::getenv("RD_REORDER")){
                    glBindAttribLocation(a[0],1,"Position");
                    glBindAttribLocation(a[0],0,"Normal");
                    glBindAttribLocation(a[0],2,"TexCoord0");
                }
#endif
                glLinkProgram(a[0]);glGetProgramiv(a[0],GL_LINK_STATUS,&ok);programs++;
            }
            if(!ok){
                if(compile)glGetShaderInfoLog(a[0],sizeof text,nullptr,text);
                else glGetProgramInfoLog(a[0],sizeof text,nullptr,text);
                throw std::runtime_error(std::string("shader: ")+text);
            }
            return 0;
        }
        throw std::runtime_error("unsupported GLES call");
    }
};
#ifdef RD_WINDOW_DRAW
#include "render_pipe.h"
#endif
}
extern "C" uint32_t preview_gl(void* ctx,const uint8_t* name,size_t n,uint8_t* mem,const uint32_t* args){
    auto& gl=*static_cast<GL*>(ctx);
    if(!gl.error.empty())return 0;
    gl.memory=mem;
    std::string_view fn(reinterpret_cast<const char*>(name),n);
    try{
#if defined(_WIN32) && defined(RD_DRAW_STUDY)
        bool sample=!gl.framebuffer && (fn=="glDrawElements" || fn=="glDrawArrays") && gl.study.selected();
        if(sample)gl.study.read(gl.study.before,gl.width,gl.height);
#endif
#ifdef RD_WINDOW_DRAW
        if(gl.pipe)return gl.pipe->dispatch(fn,args);
        if(gl.fixed.deferDraw(gl,fn,args))return 0;
#endif
        const auto r=gl.call(fn,args);
#if defined(RD_WINDOW_DRAW) || (defined(_WIN32) && defined(RD_FIXED_DRAW))
        gl.fixed.record(gl,fn,args,r);
#endif
#if defined(_WIN32) && defined(RD_DRAW_STUDY)
        if(sample)gl.study.inspect(gl,args,fn=="glDrawElements");
#endif
        auto err=glGetError();
        if(err)throw std::runtime_error("GL error "+std::to_string(err));
        return r;
    }catch(const std::exception& e){gl.error=std::string(fn)+": "+e.what();return 0;}
}
