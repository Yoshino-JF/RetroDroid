#pragma once
#include <aaudio/AAudio.h>

// The mixer owns the PCM format, callback lifetime and stream recovery.
namespace rd {
inline void configureGameAudio(AAudioStreamBuilder* b, int format, int channels, int rate) {
    AAudioStreamBuilder_setDirection(b,AAUDIO_DIRECTION_OUTPUT);
    AAudioStreamBuilder_setUsage(b,AAUDIO_USAGE_GAME);
    AAudioStreamBuilder_setSharingMode(b,AAUDIO_SHARING_MODE_SHARED);
    AAudioStreamBuilder_setFormat(b,format);
    AAudioStreamBuilder_setChannelCount(b,channels);
    AAudioStreamBuilder_setSampleRate(b,rate);
    AAudioStreamBuilder_setPerformanceMode(b,AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
}
}
