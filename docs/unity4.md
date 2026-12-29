# Unity 4 与 Mono 旧版宿主

首个接入项目为死亡扳机 1.8.2，使用 DT1 Lab 1.7.16 原生画质配置。新版 2.3.5 原生 ARM64 IL2CPP 工程独立维护。

## 代码边界

- native/compat/unity4/modules.txt 列出 18 个 Rust 模块，覆盖线程同步、运行时、内存页、解压、反射、偏好、音频和触摸。它们依赖旧版宿主的 Emu、Runtime、JNI 和审计类型。不能直接编译成独立 Unity 播放器。
- stage.py 将 unity-call.rs.in 中的 UnityPlayer 调用与尺寸检查接到对应项目，保留项目的资源路径、启动流程和每帧回调。mono.rs.in 复用 Mono 初始化与托管调用，具体程序集检查仍由项目提供。包名和通知插件类名由接入项目传入。
- WindowStats.java 包含游戏时钟补偿、长帧采样、音频等待、绘制上传、存档计时和退出原因分类。DisplayProfile.java 实现显示档位与刷新率回退。perf-lab.h 约定线程计数器布局。计时区间可能重叠，不能相加推算 GPU 时间。
- 旧版引擎仍使用已通过验证的 Dynarmic 配置与原有 GLES 路径。皮肤变换、混音函数地址、JNI 导出和应用行为不属于通用配置。其他三个项目没有启用 Unity 专用时钟。

## 构建与验证

在 RetroDroid 根目录运行 pwsh -NoProfile -File tests/native/compat/unity4/build.ps1，可在不提供游戏的情况下验证模板、时钟、长帧快照、显示回退和退出分类。

在 dead-trigger-android 根目录运行 pwsh -NoProfile -File tests/build-unity4-shared.ps1。可传 -RetroDroid 指定共享仓库，-Port 指定原有 1.7.16 所依赖的已验收 clock-port 目录。需保留原工程的构建工具、依赖和本地签名环境。脚本在新的 out 子目录链接、打包、校验，无需连接设备。原构建脚本不带 -RetroDroid 时仍使用本地源码。

仅向临时构建目录应用 stage.py。已存在的 Rust 源文件须与共享版本一致，冲突会在写入前报错。修改共享实现时，需要重新评估对应项目的源文件差异、导出接口和库指纹。不要跳过原有验收。新增游戏还须提供匹配的运行时、资源、程序集和设备实测。
