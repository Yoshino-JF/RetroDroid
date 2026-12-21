#pragma once
#include <GLES2/gl2.h>
#include <array>
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <cstdint>
#include <memory>
#include <string>
#include <unordered_map>
#include <vector>

inline uint64_t texelFingerprint(const uint8_t* pixels,unsigned widthBytes,unsigned height,unsigned stride){
    uint64_t key=14695981039346656037ull;
    for(unsigned y=0;y<height;y++)for(unsigned x=0;x<widthBytes;x++)
        key=(key^pixels[size_t(y)*stride+x])*1099511628211ull;
    return key;
}

// Only the two measured static RGBA8 atlases are eligible. Never match by GL id alone.
class TexturePack {
#ifdef _WIN32
    friend struct TexturePackProbe;
#endif
    struct Slot {unsigned side=0,offset=0,crc=0,draws=0; GLuint proxy=0;};
    Slot slots[2];
    std::unique_ptr<FILE,decltype(&std::fclose)> file{nullptr,std::fclose};
    std::unordered_map<GLuint,unsigned> sources;
    GLenum active=GL_TEXTURE0;
    GLuint unit0=0;
    unsigned errors=0,kept=0;
    uint64_t uploadUs=0;
    bool selected=false;
    static uint32_t read32(const uint8_t* p){
        return uint32_t(p[0])<<24|uint32_t(p[1])<<16|uint32_t(p[2])<<8|p[3];
    }
    static uint32_t checksum(const std::vector<uint8_t>& bytes){
        static const auto table=[](){
            std::array<uint32_t,256> v{};
            for(unsigned i=0;i<256;++i){
                uint32_t n=i;
                for(int j=0;j<8;++j)n=(n>>1)^((n&1)?0xedb88320u:0u);
                v[i]=n;
            }
            return v;
        }();
        uint32_t c=~0u;
        for(auto b:bytes)c=table[(c^b)&255]^(c>>8);
        return ~c;
    }
    bool upload(const Slot& slot){
        GLint maxSide=0;glGetIntegerv(GL_MAX_TEXTURE_SIZE,&maxSide);
        if(maxSide<int(slot.side))return false;
        std::vector<uint8_t> pixels(size_t(slot.side)*slot.side*4);
        if(std::fseek(file.get(),slot.offset,SEEK_SET)!=0 ||
           std::fread(pixels.data(),1,pixels.size(),file.get())!=pixels.size() ||
           checksum(pixels)!=slot.crc)return false;
        glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,slot.side,slot.side,0,GL_RGBA,GL_UNSIGNED_BYTE,pixels.data());
        if(glGetError()!=GL_NO_ERROR)return false;
        glGenerateMipmap(GL_TEXTURE_2D);
        return glGetError()==GL_NO_ERROR;
    }
public:
    GLenum activeUnit()const{return active;}
    GLuint bound2DZero()const{return unit0;}
    void open(const char* path){
        if(!path || !*path)return;
        selected=true;
        file.reset(std::fopen(path,"rb"));
        uint8_t header[24];
        bool ok=file && std::fread(header,1,sizeof header,file.get())==sizeof header &&
            !std::memcmp(header,"RDTEX01\0",8);
        unsigned pos=sizeof header;
        for(int i=0;i<2 && ok;i++){
            auto& slot=slots[i];
            unsigned base=1024u>>i;
            slot.side=read32(header+8+i*8);
            slot.crc=read32(header+12+i*8);
            if(!slot.side)continue;
            if(slot.side!=base*2 && slot.side!=base*4){ok=false;break;}
            slot.offset=pos;
            pos+=4*slot.side*slot.side;
        }
        if(!ok || pos==sizeof header || std::fseek(file.get(),0,SEEK_END)!=0 || std::ftell(file.get())!=long(pos)){
            file.reset();++errors;
        }
    }
    void release(){
        for(auto& slot:slots)if(slot.proxy){
            glDeleteTextures(1,&slot.proxy);
            slot.proxy=0;
        }
    }
    void setActive(GLenum unit){active=unit;}
    void bind(GLenum target,GLuint id){
        if(active==GL_TEXTURE0 && target==GL_TEXTURE_2D)unit0=id;
    }
    void erase(GLuint id){
        sources.erase(id);
        if(unit0==id)unit0=0;
    }
    void invalidate(GLenum target,unsigned level){
        if(target!=GL_TEXTURE_2D || level || sources.empty())return;
        GLint id=0;glGetIntegerv(GL_TEXTURE_BINDING_2D,&id);
        sources.erase(id);
    }
    // Keep every original level intact. One atlas is sampled by multiple weapons.
    void observe(const uint32_t* a,const uint8_t* data,unsigned row,bool sub){
        if(!file || a[0]!=GL_TEXTURE_2D || a[1])return;
        invalidate(a[0],a[1]);
        if(sub || !data || a[2]!=GL_RGBA || a[6]!=GL_RGBA || a[7]!=GL_UNSIGNED_BYTE ||
           a[3]!=a[4] || (a[3]!=1024 && a[3]!=512) || a[5])return;
        unsigned i=a[3]==1024?0:1;
        constexpr uint64_t keys[]={0x8f7bc4e3c3923cfdull,0xfe7a2df53ed219a1ull};
        if(!slots[i].side || texelFingerprint(data,a[3]*4,a[4],row)!=keys[i])return;
        GLint id=0;glGetIntegerv(GL_TEXTURE_BINDING_2D,&id);
        if(id)try{sources.emplace(id,i);}catch(const std::bad_alloc&){++errors;}
    }
    bool beginDraw(GLenum mode,unsigned count,GLenum type,const void* clientIndices){
        if(sources.empty())return false;
        auto it=sources.find(unit0);
        if(it==sources.end())return false;
        unsigned i=it->second;
        Slot& slot=slots[i];
        // Measured first-person client index streams. Never dereference a buffer offset.
        constexpr unsigned counts[]={1155,828};
        constexpr uint64_t meshes[]={0x8d4fb76ce34f73b8ull,0xb04367b367308e01ull};
        if(!slot.side || mode!=GL_TRIANGLES || type!=GL_UNSIGNED_SHORT || !clientIndices ||
           count!=counts[i] || texelFingerprint(static_cast<const uint8_t*>(clientIndices),
               count*2,1,count*2)!=meshes[i]){
            if(!i)++kept;
            return false;
        }
        if(active!=GL_TEXTURE0)glActiveTexture(GL_TEXTURE0);
        if(!slot.proxy){
            auto start=std::chrono::steady_clock::now();
            constexpr GLenum params[]={GL_TEXTURE_MIN_FILTER,GL_TEXTURE_MAG_FILTER,
                GL_TEXTURE_WRAP_S,GL_TEXTURE_WRAP_T};
            GLint values[4]{};
            for(int j=0;j<4;j++)glGetTexParameteriv(GL_TEXTURE_2D,params[j],&values[j]);
            glGenTextures(1,&slot.proxy);
            bool ok=false;
            if(slot.proxy){
                glBindTexture(GL_TEXTURE_2D,slot.proxy);
                if(glGetError()==GL_NO_ERROR){
                    for(int j=0;j<4;j++)glTexParameteri(GL_TEXTURE_2D,params[j],values[j]);
                    try{ok=upload(slot);}catch(const std::bad_alloc&){}
                }
            }
            uploadUs+=std::chrono::duration_cast<std::chrono::microseconds>(
                std::chrono::steady_clock::now()-start).count();
            if(!ok){
                endDraw();
                if(slot.proxy)glDeleteTextures(1,&slot.proxy);
                slot.proxy=slot.side=0;++errors;
                return false;
            }
        }else glBindTexture(GL_TEXTURE_2D,slot.proxy);
        if(active!=GL_TEXTURE0)glActiveTexture(active);
        ++slot.draws;
        return true;
    }
    void endDraw(){
        if(active!=GL_TEXTURE0)glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D,unit0);
        if(active!=GL_TEXTURE0)glActiveTexture(active);
    }
    std::string report()const{
        if(!selected)return {};
        char line[240];
        std::snprintf(line,sizeof line,"\ntex m16=%ux arms=%ux hits=%u fallback=%u uploadUs=%llu m16Draws=%u armsDraws=%u weaponKept=%u",
            slots[0].draws?slots[0].side/1024:0,slots[1].draws?slots[1].side/512:0,
            unsigned(!!slots[0].draws)+unsigned(!!slots[1].draws),errors,(unsigned long long)uploadUs,
            slots[0].draws,slots[1].draws,kept);
        return line;
    }
};
