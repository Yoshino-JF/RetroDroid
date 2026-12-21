#pragma once
#include <EGL/eglext.h>
#include <EGL/eglext_angle.h>

inline EGLDisplay displayForTest(){
    if(!std::getenv("RD_WARP"))return eglGetDisplay(EGL_DEFAULT_DISPLAY);
    auto platform=reinterpret_cast<PFNEGLGETPLATFORMDISPLAYEXTPROC>(
        eglGetProcAddress("eglGetPlatformDisplayEXT"));
    if(!platform)throw std::runtime_error("ANGLE platform selection unavailable");
    const EGLint opts[]={EGL_PLATFORM_ANGLE_TYPE_ANGLE,EGL_PLATFORM_ANGLE_TYPE_D3D11_ANGLE,
        EGL_PLATFORM_ANGLE_DEVICE_TYPE_ANGLE,EGL_PLATFORM_ANGLE_DEVICE_TYPE_D3D_WARP_ANGLE,EGL_NONE};
    return platform(EGL_PLATFORM_ANGLE_ANGLE,EGL_DEFAULT_DISPLAY,opts);
}
