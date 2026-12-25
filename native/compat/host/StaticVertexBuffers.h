#pragma once
#include <cstdint>
#include <map>
#include <vector>

// One owner thread, one guest. Keep at most 1 MiB of small, initialized
// static vertex data. Carry it across only one unshared EGL transition.
class StaticVertexBuffers {
    enum class Stage { live, paused, previous };
    struct Entry { std::vector<uint8_t> data; Stage stage=Stage::live; };
    std::map<uint32_t,Entry> entries;
public:
    void newContext() {
        for(auto i=entries.begin();i!=entries.end();) {
            if(i->second.stage==Stage::previous)i=entries.erase(i);
            else {i->second.stage=Stage::previous;++i;}
        }
    }
    void forget(uint32_t name) { entries.erase(name); }
    // A focus pause can discard the GL allocation while leaving the same
    // EGL context and guest-side name alive. Keep the last known upload
    // until the game defines its vertex attributes. Explicitly generated
    // names and fresh uploads still invalidate this entry.
    void pauseDelete(uint32_t name) {
        auto it=entries.find(name);
        if(it!=entries.end() && it->second.stage==Stage::live)
            it->second.stage=Stage::paused;
    }
    void uploaded(uint32_t name,const uint8_t* src,uint32_t bytes) {
        forget(name);
        if(!name || !src || !bytes || bytes>16384 || entries.size()>=64)return;
        entries[name].data.assign(src,src+bytes);
    }
    const std::vector<uint8_t>* pending(uint32_t name) const {
        auto it=entries.find(name);
        return it==entries.end() || it->second.stage==Stage::live ? nullptr : &it->second.data;
    }
    const std::vector<uint8_t>* atBind(uint32_t name) const {
        auto it=entries.find(name);
        return it!=entries.end() && it->second.stage==Stage::previous ? &it->second.data : nullptr;
    }
    void restored(uint32_t name) { entries.at(name).stage=Stage::live; }
};
