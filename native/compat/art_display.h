#pragma once
#include <algorithm>
#include "host/GlesBackend.h"
#include <cstdint>
#include <cmath>

// Host-side policy for games drawing a 3D viewport into a padded texture.
// Leave the guest's texture coordinates, assets and GL object names intact.
namespace art_display {
// The launcher rounds the fitted 16:9 surface to the nearest pixel.
constexpr bool expandedFrame(int op,int w,int h,int lw,int lh){
    return op==13 && int64_t(w-1)*lh>int64_t(h)*lw;
}
static_assert(expandedFrame(13,1564,720,854,480));
static_assert(!expandedFrame(13,1281,720,854,480));
static_assert(!expandedFrame(16,1564,720,854,480));
constexpr int scaled(int units,int to,int from){
    const auto value=rd::gles::pixel(units,to,from);
    return int(std::clamp<int64_t>(value,INT32_MIN,INT32_MAX));
}
constexpr bool mainView(int w,int h,int lw,int lh){
    if(w<=0 || h<=0 || w>lw || h>lh || w*2<lw || h*2<lh)return false;
    int error=w*lh-h*lw;
    return error>=-2*lw && error<=2*lw;
}
// A perspective MVP has proportional Z and W axes. Exclude affine matrices,
// transposed model transforms and arrays of skinning matrices.
constexpr bool perspective(const float* m){
    float z2=0,w2=0,zw=0;
    for(int n=0;n<12;n+=4){
        float z=m[n+2],w=m[n+3];
        z2+=z*z;w2+=w*w;zw+=z*w;
    }
    return w2>1e-10f && z2>w2*.5f && z2<w2*2.f && zw*zw>.9999f*z2*w2;
}
constexpr bool correct(float* m,int w,int h,int lw,int lh){
    if(!perspective(m))return false;
    float ratio=(float(lw)*h)/(float(lh)*w);
    if(ratio<1.f)for(int i=0;i<16;i+=4)m[i]*=ratio;
    else for(int i=1;i<16;i+=4)m[i]/=ratio;
    return true;
}
static_assert(mainView(640,360,854,480) && !mainView(256,256,854,480));
static_assert(scaled(1024,1600,640)==2560 && scaled(1024,720,360)==2048);
static_assert([]{
    float m[16]={1,0,0,0,0,2,0,0,0,0,-1.001f,-1,2,3,4,0};
    if(!correct(m,1600,720,1280,720) || m[0]!=.8f || m[12]!=1.6f || m[5]!=2)return false;
    m[11]=0;m[15]=1;
    if(perspective(m))return false;
    m[3]=15;m[7]=120;m[11]=200;
    return !perspective(m);
}());

struct Display {
    struct Color {
        GLenum format,type;int w,h;
        bool text=false,attempted=false,doubled=false;
    };
    struct Depth {GLenum format;int w,h;};
    struct Target {GLuint color=0,depth=0;int baseW=0,baseH=0,realW=0,realH=0;GLuint compositeProgram=0;};
    std::unordered_map<GLuint,Color> colors;
    std::unordered_map<GLuint,Depth> depths;
    std::unordered_map<GLuint,Target> targets;
    std::array<GLuint,32> textures{};
    unsigned unit=0;
    GLuint renderbuffer=0;
    bool scene=false,dirty=true,firstWindowWrite=false;
    bool wide=false,composited=false,direct=false;
    GLuint program=0;
    std::unordered_map<GLuint,GLint> perspectiveUniform;
    unsigned mattes=0;
    int applied=0;
    unsigned projectionCount=0;
    int limit=0;

    void resetWindow(){
        perspectiveUniform.clear();
        for(auto& [id,t]:targets)t.compositeProgram=0;
    }
    void begin(bool expanded){
        // Uniform values and scene textures survive a swap, even if the game
        // submits no replacement matrix or offscreen draw on the next frame.
        if(wide!=expanded)resetWindow();
        firstWindowWrite=expanded;
        wide=expanded;composited=false;direct=false;mattes=0;
        scene=false;projectionCount=0;dirty=true;
        if(!limit){
            GLint a=0,b=0;
            glGetIntegerv(GL_MAX_TEXTURE_SIZE,&a);
            glGetIntegerv(GL_MAX_RENDERBUFFER_SIZE,&b);
            limit=std::min(a,b);
        }
    }
    // Only enlarge a matching color + depth pair created without pixels.
    // Derive the allocation from the active viewport so UV ratios stay stable.
    void promote(GL& gl,Target& t){
        const auto& v=gl.viewport;
        if(t.baseW || !t.color || !t.depth || unit>=textures.size() || v[0] || v[1] ||
           !mainView(v[2],v[3],gl.logicalW,gl.logicalH))return;
        auto c=colors.find(t.color);
        auto d=depths.find(t.depth);
        if(c==colors.end() || d==depths.end())return;
        auto color=c->second;
        auto depth=d->second;
        if(color.w!=depth.w || color.h!=depth.h || v[2]>color.w || v[3]>color.h)return;
        int w=scaled(color.w,gl.width,v[2]),h=scaled(color.h,gl.height,v[3]);
        // Keep dimensions inside both device limits and a 24 megapixel budget.
        if(w>limit || h>limit || int64_t(w)*h>24*1024*1024){
            __android_log_print(ANDROID_LOG_WARN,"ArtSize","target too large %dx%d",w,h);
            t.baseW=-1;return;
        }
        glBindTexture(GL_TEXTURE_2D,t.color);
        glBindRenderbuffer(GL_RENDERBUFFER,t.depth);
        auto allocate=[&](int x,int y){
            glTexImage2D(GL_TEXTURE_2D,0,color.format,x,y,0,color.format,color.type,nullptr);
            glRenderbufferStorage(GL_RENDERBUFFER,depth.format,x,y);
            auto status=glCheckFramebufferStatus(GL_FRAMEBUFFER);
            return glGetError()==GL_NO_ERROR && status==GL_FRAMEBUFFER_COMPLETE;
        };
        bool ok=allocate(w,h);
        if(!ok && !allocate(color.w,color.h))gl.error="cannot restore original render target";
        glBindRenderbuffer(GL_RENDERBUFFER,renderbuffer);
        glBindTexture(GL_TEXTURE_2D,textures[unit]);
        t.baseW=ok?v[2]:-1;t.baseH=v[3];t.realW=gl.width;t.realH=gl.height;
        __android_log_print(ANDROID_LOG_INFO,"ArtSize","scene fb=%u texture=%u %dx%d -> %dx%d allocation=%dx%d complete=%d",
                gl.framebuffer,t.color,v[2],v[3],gl.width,gl.height,w,h,ok);
    }
    static void rect(const GL::Rect& r,int w,int h,int lw,int lh,bool view){
        int x=scaled(r[0],w,lw),y=scaled(r[1],h,lh);
        int a=scaled(r[2],w,lw),b=scaled(r[3],h,lh);
        if(view)glViewport(x,y,a,b);
        else glScissor(x,y,a,b);
    }
    // A color-only target can contain a whole menu projected onto the
    // scene. Keep its aspect and UVs independent of scene expansion.
    void noteText(const GL& gl){
        auto t=targets.find(gl.framebuffer);
        if(t==targets.end() || t->second.depth || t->second.baseW)return;
        auto c=colors.find(t->second.color);
        if(c!=colors.end())c->second.text=true;
    }
    bool textTarget(GL& gl,const Target& t,bool clear){
        if(!t.color || t.depth || t.baseW)return false;
        auto it=colors.find(t.color);
        if(it==colors.end() || !it->second.text)return false;
        auto& c=it->second;
        // Discover the menu from glyphs drawn last frame. Reallocating at
        // the first glyph would erase the buttons already drawn underneath.
        if(clear && !c.attempted && unit<textures.size() &&
           gl.viewport==GL::Rect{0,0,gl.logicalW,gl.logicalH} &&
           c.w>=gl.logicalW && c.h>=gl.logicalH && c.w<=limit/2 && c.h<=limit/2 &&
           int64_t(c.w)*c.h<=1024*1024 && !glIsEnabled(GL_SCISSOR_TEST)){
            GLboolean write[4];
            glGetBooleanv(GL_COLOR_WRITEMASK,write);
            if(!write[0] || !write[1] || !write[2] || !write[3])return false;
            c.attempted=true;
            glBindTexture(GL_TEXTURE_2D,t.color);
            auto allocate=[&](int factor){
                glTexImage2D(GL_TEXTURE_2D,0,c.format,c.w*factor,c.h*factor,0,c.format,c.type,nullptr);
                auto status=glCheckFramebufferStatus(GL_FRAMEBUFFER);
                return glGetError()==GL_NO_ERROR && status==GL_FRAMEBUFFER_COMPLETE;
            };
            c.doubled=allocate(2);
            if(!c.doubled && !allocate(1))gl.error="cannot restore menu target";
            glBindTexture(GL_TEXTURE_2D,textures[unit]);
            dirty=true;
            __android_log_print(ANDROID_LOG_INFO,"ArtFont","menu target %dx%d scale=%d",c.w,c.h,c.doubled?2:1);
        }
        if(!c.doubled)return false;
        if(dirty || applied!=0){
            rect(gl.viewport,2,2,1,1,true);
            rect(gl.scissor,2,2,1,1,false);
            dirty=false;applied=0;
        }
        return true;
    }
    // After a swap the window may contain arbitrary pixels. The first scene
    // clear is depth-only, and a centered pass cannot initialize the margins.
    // Never clear a guest FBO or clear over an earlier draw in the same frame.
    static void initializeWindow(bool clearsColor){
        const bool scissor=glIsEnabled(GL_SCISSOR_TEST);
        GLboolean write[4];
        glGetBooleanv(GL_COLOR_WRITEMASK,write);
        const bool masked=!(write[0]&&write[1]&&write[2]&&write[3]);
        if(clearsColor && !scissor && !masked)return;
        GLfloat saved[4];
        glGetFloatv(GL_COLOR_CLEAR_VALUE,saved);
        if(scissor)glDisable(GL_SCISSOR_TEST);
        if(masked)glColorMask(GL_TRUE,GL_TRUE,GL_TRUE,GL_TRUE);
        glClearColor(0,0,0,1);
        glClear(GL_COLOR_BUFFER_BIT);
        glClearColor(saved[0],saved[1],saved[2],saved[3]);
        if(masked)glColorMask(write[0],write[1],write[2],write[3]);
        if(scissor)glEnable(GL_SCISSOR_TEST);
    }
    void before(GL& gl,std::string_view fn,const uint32_t* args){
        bool draw=fn=="glDrawElements" || fn=="glDrawArrays";
        if(!draw && fn!="glClear")return;
        if(firstWindowWrite && !gl.framebuffer){
            firstWindowWrite=false;
            initializeWindow(!draw && (args[0]&GL_COLOR_BUFFER_BIT));
        }
        if(gl.framebuffer){
            auto it=targets.find(gl.framebuffer);
            if(it!=targets.end() && textTarget(gl,it->second,!draw && (args[0]&GL_COLOR_BUFFER_BIT)))return;
            if(it==targets.end() || it->second.baseW<=0){
                if(it!=targets.end())promote(gl,it->second);
                if(it==targets.end() || it->second.baseW<=0){
                    if(dirty){
                        gl.applyRect(gl.viewport,true);
                        gl.applyRect(gl.scissor,false);
                        dirty=false;applied=0;
                    }
                    return;
                }
            }
            auto& t=it->second;
            if(draw)scene=true;
            if(!dirty && applied==1)return;
            rect(gl.viewport,t.realW,t.realH,t.baseW,t.baseH,true);
            rect(gl.scissor,t.realW,t.realH,t.baseW,t.baseH,false);
            dirty=false;applied=1;
        }else if(draw && gl.viewport==GL::Rect{0,0,gl.logicalW,gl.logicalH}){
            bool composite=false;
            if(textures[0] && (scene || (wide && !direct)))for(auto& [id,t]:targets){
                if(!t.baseW || t.color!=textures[0])continue;
                // Learn only the first scene blit. HUD draws can retain the
                // same texture binding while switching shaders.
                bool quad=fn=="glDrawElements" && args[0]==GL_TRIANGLES &&
                          args[1]==6 && args[2]==GL_UNSIGNED_SHORT;
                if(scene && !composited && quad)t.compositeProgram=program;
                composite=scene || (quad && program && program==t.compositeProgram);
                break;
            }
            // Some shots bypass the scene texture and render the world into
            // framebuffer zero. Only expand programs using a perspective MVP.
            bool world=wide && !scene && perspectiveUniform.count(program);
            if(world)direct=true;
            const int pass=(composite || world)?2:3;
            if(composite)composited=true;
            if(!dirty && applied==pass)return;
            int w=gl.width,h=gl.height;
            if(pass==3){
                w=std::min(w,scaled(gl.logicalW,gl.height,gl.logicalH));
                h=std::min(h,scaled(gl.logicalH,gl.width,gl.logicalW));
                if(gl.width-w<=1)w=gl.width;
                if(gl.height-h<=1)h=gl.height;
            }
            int left=(gl.width-w)/2,bottom=(gl.height-h)/2;
            glViewport(left,bottom,w,h);
            auto& r=gl.scissor;
            glScissor(left+scaled(r[0],w,gl.logicalW),bottom+scaled(r[1],h,gl.logicalH),
                      scaled(r[2],w,gl.logicalW),scaled(r[3],h,gl.logicalH));
            dirty=false;applied=pass;
        }else if(!draw && applied==3){
            gl.applyRect(gl.scissor,false);
            dirty=true;
        }
    }
    void finish(GL& gl){
        if(!wide || applied!=3 || gl.framebuffer ||
           gl.viewport!=GL::Rect{0,0,gl.logicalW,gl.logicalH})return;
        glViewport(0,0,gl.width,gl.height);
        rect(gl.scissor,gl.width,gl.height,gl.logicalW,gl.logicalH,false);
        dirty=true;applied=0;
    }
    void invalidateMatrix(GLint location,unsigned count){
        auto it=perspectiveUniform.find(program);
        if(location>=0 && it!=perspectiveUniform.end() && it->second>=location &&
           unsigned(it->second-location)<count)perspectiveUniform.erase(it);
    }
    bool matrix(GL& gl,float* m,GLint location){
        invalidateMatrix(location,1);
        if(!gl.framebuffer){
            if(!wide || scene || !program || location<0 ||
               gl.viewport!=GL::Rect{0,0,gl.logicalW,gl.logicalH})return false;
            if(!correct(m,gl.width,gl.height,gl.logicalW,gl.logicalH))return false;
            perspectiveUniform[program]=location;
            ++projectionCount;
            return true;
        }
        auto it=targets.find(gl.framebuffer);
        if(it==targets.end())return false;
        auto& t=it->second;
        promote(gl,t);
        if(!t.color || !t.depth || !mainView(gl.viewport[2],gl.viewport[3],gl.logicalW,gl.logicalH))return false;
        if(!correct(m,gl.width,gl.height,gl.logicalW,gl.logicalH))return false;
        ++projectionCount;return true;
    }
    void track(GL& gl,std::string_view fn,const uint32_t* a,const uint8_t* mem){
        if(fn=="glUseProgram")program=a[0];
        if(fn=="glUniformMatrix4fv" && a[1]>1)invalidateMatrix(GLint(a[0]),a[1]);
        if(fn=="glDeleteProgram" || fn=="glLinkProgram"){
            perspectiveUniform.erase(a[0]);
            for(auto& [id,t]:targets)if(t.compositeProgram==a[0])t.compositeProgram=0;
        }
        if(fn=="glViewport" || fn=="glScissor" || fn=="glBindFramebuffer" ||
           fn=="glFramebufferTexture2D" || fn=="glFramebufferRenderbuffer")dirty=true;
        if(fn=="glDeleteTextures" || fn=="glDeleteFramebuffers" || fn=="glDeleteRenderbuffers"){
            // The dispatcher already validated the input. Preserve its guest bounds here too.
            if(!a[0] || a[1]<0x100000 || a[1]>=capacity || a[0]>(capacity-a[1])/4)return;
            for(unsigned i=0;i<a[0];++i){
                GLuint name;std::memcpy(&name,mem+a[1]+4*i,4);
                if(!name)continue;
                if(fn=="glDeleteTextures"){
                    colors.erase(name);
                    for(auto& [id,t]:targets)if(t.color==name)t={};
                    for(auto& bound:textures)if(bound==name)bound=0;
                }else if(fn=="glDeleteRenderbuffers"){
                    depths.erase(name);
                    if(renderbuffer==name)renderbuffer=0;
                    for(auto& [id,t]:targets)if(t.depth==name)t={};
                }else targets.erase(name);
            }
            dirty=true;
        }
        if(fn=="glActiveTexture")unit=a[0]-GL_TEXTURE0;
        if(fn=="glBindTexture" && a[0]==GL_TEXTURE_2D && unit<textures.size())textures[unit]=a[1];
        if(fn=="glTexImage2D" && a[0]==GL_TEXTURE_2D && !a[1] && unit<textures.size()){
            GLuint id=textures[unit];
            if(id && colors.count(id))for(auto& [fb,t]:targets)if(t.color==id){
                t.baseW=0;t.compositeProgram=0;
            }
            if(id && !a[8] && a[2]==a[6])colors[id]={a[6],a[7],int(a[3]),int(a[4])};
            else colors.erase(id);
        }
        if(fn=="glBindRenderbuffer")renderbuffer=a[1];
        if(fn=="glRenderbufferStorage" && renderbuffer)depths[renderbuffer]={a[1],int(a[2]),int(a[3])};
        if(fn=="glFramebufferTexture2D" && a[1]==GL_COLOR_ATTACHMENT0 && gl.framebuffer){
            auto& t=targets[gl.framebuffer];
            if(t.color!=a[3]){t.baseW=0;t.compositeProgram=0;}
            t.color=a[3];
        }
        if(fn=="glFramebufferRenderbuffer" && a[1]==GL_DEPTH_ATTACHMENT && gl.framebuffer){
            auto& t=targets[gl.framebuffer];
            if(t.depth!=a[3]){t.baseW=0;t.compositeProgram=0;}
            t.depth=a[3];
        }
    }
};
}
