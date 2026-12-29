#include <EGL/egl.h>
#include <android/log.h>
#include <GLES2/gl2.h>
#include <cstdint>
#include <stdexcept>

// Validate the complete index byte span against the real EBO. ES2 does not
// require readable buffer mappings. Bound every client attribute for *all*
// representable indices, including the last byte of the highest vertex.
static constexpr bool indexSpan(uint32_t offset,uint32_t count,unsigned width,int size) {
    return (width==1 || width==2) && size>=0 && offset%width==0 &&
           uint64_t(offset)+uint64_t(count)*width<=uint64_t(size);
}
static_assert(indexSpan(2,3,2,8) && indexSpan(1,3,1,4));
static_assert(!indexSpan(1,3,2,8) && !indexSpan(2,3,2,7) && !indexSpan(0,1,4,4));
static_assert(!indexSpan(0xfffffffeu,2,2,8) && !indexSpan(0,0x80000000u,2,8));
static unsigned artIndexLimit(GLuint buffer,uint32_t offset,uint32_t count,unsigned width) {
    GLint binding=0,size=-1;
    glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING,&binding);
    if(!buffer || GLuint(binding)!=buffer) throw std::runtime_error("element binding mismatch");
    glGetBufferParameteriv(GL_ELEMENT_ARRAY_BUFFER,GL_BUFFER_SIZE,&size);
    if(glGetError()!=GL_NO_ERROR || !indexSpan(offset,count,width,size))
        throw std::runtime_error("invalid or unsupported mixed index range");
    return !count ? 0u : (width==1 ? 255u : 65535u);
}
static EGLDisplay displayForTest(){return eglGetCurrentDisplay();}
#include "staged_gl.h"
#include "StaticVertexBuffers.h"
#include "GlesBackend.h"
#include "../art_display.h"
#include "../art_screen_quad.h"
static thread_local art_display::Display layout;
static thread_local StaticVertexBuffers vertices;

// Borrow only the current context. Do not call GL::init or adopt any
// display/surface handles: GLSurfaceView owns context creation and teardown.
static thread_local std::unique_ptr<GL> state;
static thread_local EGLContext current=EGL_NO_CONTEXT;
static thread_local unsigned calls;
static thread_local unsigned frames;
static thread_local bool firstDraw;
static thread_local EGLSurface window=EGL_NO_SURFACE;
static thread_local bool sampleSize;
static thread_local unsigned mainDraws,offDraws;
#ifdef ART_LIFECYCLE_TRACE
static thread_local std::string firstCalls;
static thread_local unsigned atlasEvents;
static void traceAtlas(GL &gl,std::string_view fn,const uint32_t* a) {
    if(layout.unit>=layout.textures.size() || atlasEvents>4600)return;
    const auto id=layout.textures[layout.unit];
    const bool sub=fn=="glTexSubImage2D";
    if((sub || fn=="glTexImage2D") && !a[1]){
        ++atlasEvents;
        __android_log_print(ANDROID_LOG_INFO,"ArtAtlas","tex=%u sub=%d wh=%ux%u fmt=%x type=%x data=%d f=%u",
            id,sub,a[sub?4:3],a[sub?5:4],a[6],a[7],!!a[8],frames);
    }
    if((fn=="glDrawArrays" || fn=="glDrawElements") && !gl.framebuffer && frames%60==0){
        ++atlasEvents;
        __android_log_print(ANDROID_LOG_INFO,"ArtAtlas","draw=%u tex=%u pass=%d prog=%u f=%u",
            a[fn=="glDrawArrays"?2:1],layout.textures[0],layout.applied,layout.program,frames);
    }
}
#endif
// Each onSurfaceCreated (op 11) starts a new, unshared
// GLSurfaceView context. A driver may reuse the previous EGL handle.
static thread_local bool pauseBatch, replacement, textureNames, bufferNames;
extern "C" void art_gl_reset(){
    state.reset();
    current=EGL_NO_CONTEXT;
    window=EGL_NO_SURFACE;
    layout={};
    vertices={};
}
extern "C" const char* art_gl_error() {
    return !state || state->error.empty() ? "context changed" : state->error.c_str();
}
extern "C" bool art_gl_begin(int width,int height,int op,bool wide) {
    pauseBatch=op==16;
    auto ctx=eglGetCurrentContext();
    if(ctx==EGL_NO_CONTEXT || width<1 || height<1 || width>16384 || height>16384) return false;
    bool changed=!state || ctx!=current || op==11;
    if(changed) {
        vertices.newContext();
        replacement=bool(state);
        textureNames=bufferNames=false;
        state=std::make_unique<GL>();
        layout={};
        current=ctx;
        frames=0;
        firstDraw=false;
    }
    auto surface=eglGetCurrentSurface(EGL_DRAW);
    auto display=eglGetCurrentDisplay();
    EGLint w=0,h=0;
    if(!eglQuerySurface(display,surface,EGL_WIDTH,&w) ||
       !eglQuerySurface(display,surface,EGL_HEIGHT,&h) || w<1 || h<1 || w>16384 || h>16384)return false;
    if(changed || window!=surface || state->width!=w || state->height!=h ||
       state->logicalW!=width || state->logicalH!=height){
        layout.resetWindow();
        window=surface;
        state->width=w;state->height=h;
        state->logicalW=width;state->logicalH=height;
        state->viewport=state->scissor={0,0,width,height};
        if(!state->framebuffer){
            state->applyRect(state->viewport,true);
            state->applyRect(state->scissor,false);
        }
        GLint vp[4]={};glGetIntegerv(GL_VIEWPORT,vp);
        __android_log_print(ANDROID_LOG_INFO,"ArtSize","logical=%dx%d EGL=%dx%d viewport=%dx%d",width,height,w,h,vp[2],vp[3]);
    }
    layout.begin(wide && art_display::expandedFrame(op,w,h,width,height));
    sampleSize=frames%60==0 || !firstDraw;
    mainDraws=offDraws=0;
    calls=0;
    return state->error.empty();
}
extern "C" const char* art_gl_string(uint32_t tag) {
    if(!state || eglGetCurrentContext()!=current) return nullptr;
    return reinterpret_cast<const char*>(glGetString(tag));
}
extern "C" uint32_t art_gl_call(const uint8_t *name,size_t n,uint8_t *mem,const uint32_t *args) {
    if(!state || eglGetCurrentContext()!=current || !state->error.empty()) return 0;
    ++calls;
    std::string_view fn(reinterpret_cast<const char*>(name),n);
#ifdef RD_GLES_STATS
    rd::gles::Call measurement{fn};
#endif
    if(fn=="glGenTextures" || fn=="glBindTexture")textureNames=true;
    if(fn=="glGenBuffers" || fn=="glBindBuffer")bufferNames=true;
    // A delayed pause may clean up the previous context before the new
    // one owns any names. Never forward those deletes to the new driver.
    if(pauseBatch && replacement &&
       ((fn=="glDeleteTextures" && !textureNames) || (fn=="glDeleteBuffers" && !bufferNames))){
        const uint64_t p=args[1], count=args[0];
        if(count && (p<0x100000 || p%4 || p+4*count>capacity)){
            state->error=std::string(fn)+": guest range";
            return 0;
        }
        __android_log_print(ANDROID_LOG_INFO,"ArtGLES","retired context %.*s count=%u",int(n),name,args[0]);
        return 0;
    }
#ifdef ART_LIFECYCLE_TRACE
    if(calls==1) firstCalls.clear();
    if(calls<=3 && frames<16) firstCalls.append(" ").append(fn);
#endif
    if(fn=="glGetFloatv") {
        // GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT is a scalar.
        if(args[0]!=0x84ff || args[1]<0x100000 || args[1]>capacity-4 || args[1]%4){
            state->error="unsupported glGetFloatv"; return 0;
        }
        GLfloat value=0;
        glGetFloatv(args[0],&value);
        if(glGetError()!=GL_NO_ERROR) state->error="anisotropy query failed";
        else std::memcpy(mem+args[1],&value,4);
        return 0;
    }
    bool native=state->width!=state->logicalW || state->height!=state->logicalH;
    if(native){
        if(layout.wide && (layout.composited || layout.direct) && !state->framebuffer && !state->element &&
           fn=="glDrawElements" && args[0]==GL_TRIANGLES && args[1]==6 && args[2]==GL_UNSIGNED_SHORT &&
           state->viewport==GL::Rect{0,0,state->logicalW,state->logicalH}){
            const auto& c=state->attribs[0];
            const auto& p=state->attribs[1];
            if(c.enabled && p.enabled && c.client && p.client && c.step==16 && p.step==16 &&
               c.width==4 && p.width==12 &&
               art_display::ScreenQuad::readMatte(mem,capacity,args[3],p.offset,c.offset,
                                                  state->logicalW,state->logicalH)){
                ++layout.mattes;
                return 0;
            }
        }
        layout.before(*state,fn,args);
        if(fn=="glUniformMatrix4fv" && args[1]==1 && !args[2] && args[3]>=0x100000 &&
           args[3]<=capacity-64 && args[3]%4==0){
            GLfloat m[16];std::memcpy(m,mem+args[3],64);
            if(layout.matrix(*state,m,GLint(args[0]))){
                glUniformMatrix4fv(args[0],1,GL_FALSE,m);
                return glGetError();
            }
        }
    }
    auto result=preview_gl(state.get(),name,n,mem,args);
    if(fn=="glDrawArrays" && state->error=="glDrawArrays: GL error 1285"){
        // No further driver queries after OOM. Include only numeric metadata.
        state->error+=" win="+std::to_string(state->width)+"x"+std::to_string(state->height)+
            " mode="+std::to_string(args[0])+" n="+std::to_string(args[2])+
            " fb="+std::to_string(state->framebuffer?1:0);
    }
    // Only observe calls already accepted by the checked dispatcher. A newly
    // generated name belongs to this context even if its number was recycled.
    if(state->error.empty()){
        if(fn=="glGenBuffers" || fn=="glDeleteBuffers"){
            for(uint32_t i=0;i<args[0];++i){
                uint32_t id;
                std::memcpy(&id,mem+args[1]+4ull*i,sizeof id);
                if(pauseBatch && fn=="glDeleteBuffers")vertices.pauseDelete(id);
                else vertices.forget(id);
            }
        }else if(fn=="glBufferData" || fn=="glBufferSubData"){
            GLuint id=args[0]==GL_ARRAY_BUFFER?state->array:state->element;
            if(fn=="glBufferData" && args[0]==GL_ARRAY_BUFFER && args[2] && args[3]==GL_STATIC_DRAW)
                vertices.uploaded(id,mem+args[2],args[1]);
            else vertices.forget(id);
        }else if(fn=="glBindBuffer" && args[0]!=GL_ARRAY_BUFFER && args[1]){
            vertices.forget(args[1]);
        }else if((fn=="glBindBuffer" || fn=="glVertexAttribPointer") && state->array){
            // On same-context resume the game usually re-uploads between
            // bind and attribute setup. Only repair allocations still empty.
            const GLuint id=state->array;
            if(const auto* saved=fn=="glBindBuffer"?vertices.atBind(id):vertices.pending(id)){
                GLint bound=0,size=-1;
                glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&bound);
                glGetBufferParameteriv(GL_ARRAY_BUFFER,GL_BUFFER_SIZE,&size);
                if(glGetError()!=GL_NO_ERROR || GLuint(bound)!=id || size<0){
                    state->error="glBindBuffer: restore query failed";
                }else if(size!=0){
                    vertices.forget(id);
                }else{
                    glBufferData(GL_ARRAY_BUFFER,saved->size(),saved->data(),GL_STATIC_DRAW);
                    GLenum error=glGetError();
                    if(error)state->error="glBufferData: GL error "+std::to_string(error);
                    else{
                        glGetBufferParameteriv(GL_ARRAY_BUFFER,GL_BUFFER_SIZE,&size);
                        if(glGetError()!=GL_NO_ERROR || size!=GLint(saved->size()))
                            state->error="glBufferData: restore size mismatch";
                        else{
                            vertices.restored(id);
                            __android_log_print(ANDROID_LOG_INFO,"ArtGLES","static VBO %u restored 0 -> %d bytes",id,size);
                        }
                    }
                }
            }
        }
    }
    if(native && state->error.empty())layout.track(*state,fn,args,mem);
#ifdef ART_LIFECYCLE_TRACE
    if(native && state->error.empty())traceAtlas(*state,fn,args);
#endif
    if(sampleSize && state->error.empty()){
        if(fn=="glDrawElements" || fn=="glDrawArrays"){
            if(state->framebuffer)++offDraws;
            else ++mainDraws;
        }
    }
    return result;
}
// A full-resolution color/depth render pass is a better learning signal
// than the flood of new blocks during bootstrap and asset import.
extern "C" bool art_scene_pass() { return layout.scene; }
extern "C" bool art_gl_end() {
    if(!state) return false;
    state->memory=nullptr;
    bool ok=state->error.empty() && current==eglGetCurrentContext();
    if(ok)layout.finish(*state);
    ++frames;
    if(sampleSize && (mainDraws || offDraws))__android_log_print(ANDROID_LOG_INFO,"ArtSize",
        "draws window=%u offscreen=%u projections=%u mattes=%u direct=%d",mainDraws,offDraws,layout.projectionCount,layout.mattes,layout.direct);
#ifdef ART_LIFECYCLE_TRACE
    if(frames<=16 && calls==3)
        __android_log_print(ANDROID_LOG_INFO,"ArtFrame","batch=%u%s",frames,firstCalls.c_str());
#endif
    if(!ok || frames<=10 || frames%30==0 || (state->draws && !firstDraw)) __android_log_print(ANDROID_LOG_INFO,"ArtGLES",
        "batch=%u calls=%u draws=%u ok=%d %s",frames,calls,state->draws,ok,state->error.c_str());
    if (state->draws) firstDraw=true;
#ifdef RD_GLES_STATS
    rd::gles::end("batch");
#endif
    return ok;
}
