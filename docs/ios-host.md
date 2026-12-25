# RetroDroid · iOS ARM64 兼容性实验

第二阶段见[二代 IPA 结构与 GLES 直连验证](ib2-arm64.md)。下文记录第一阶段的边界与复测方法。当前构建已增加单独的 iOS 绘制目标文件，并复用原有桌面绘制器作为对照。

2026-12-25　第一阶段用我们自己的小程序验证跨平台帧调用。项目已能检查 IPA 结构和执行自建的封闭帧函数。没有启动《无尽之剑》，也没有在手机上测量性能。

## 社区版从导入到首帧的路径

研究对象是 [jelqedagain/ib-2-3-android 的固定提交](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/README.md)，范围为二、三代的安卓路径。初代独立下载版的内部实现未核实。以下是源码阅读结果，不能替代动态跟踪。

| 环节 | 社区实现及源码 | 对我们设计的影响 |
| --- | --- | --- |
| 首次导入 | [LauncherActivity.java](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/android/java/com/ib3port/game/LauncherActivity.java#L654-L742) 使用 ZIP 随机读取，必要时临时复制。按指定游戏目录把文件放到暂存区，检查后切换到游戏目录 | 自建测试将已知输入固定在构建期。分析普通 IPA 时按 Info.plist 找主程序。实际游戏若需大量小文件随机读，还要测解压与索引的取舍 |
| 窗口和线程 | [app.cpp](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/port/android/app.cpp#L273-L310) 在窗口就绪后只启动一次游戏线程，后续窗口变化和暂停恢复分别处理。触摸事件投递到主循环 | 窗口重建时避免重复启动客体。渲染资源寿命与应用状态分开 |
| 加载和绑定 | [main.cpp](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/main.cpp#L181-L231) 解析 Mach-O、建立客体主线程，注册 C 库、线程、Objective-C、Foundation、UIKit、GLES 和音频。[hle.cpp](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/hle.cpp#L105-L134) 汇总缺失导入 | ARM64 同架构可以省去常规指令翻译。Mach-O、调用约定、线程局部状态和系统 API 仍需适配。现有 ARM32 Android ELF 转译桥继续独立维护 |
| 对象和启动 | [runtime.cpp](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/objc/runtime.cpp#L301-L329) 按类、父类与选择子查找消息实现。[main.cpp](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/main.cpp#L275-L295) 调用加载方法、初始化函数及客体入口 | 只统计未定义符号会漏掉动态消息。选择子槽位只反映静态规模，无法推导实际调用顺序或覆盖率 |
| 主循环 | [UIKit](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/uikit/uikit.cpp#L859-L897) 的 UIApplicationMain 负责代理与启动回调，再进入[主循环](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/foundation/thread.cpp#L47-L139)处理投递和定时器 | 实机验证应记录首次窗口、首次回调、首次提交、首个响应触摸的帧。显示启动图只算窗口就绪 |
| 画面 | [EAGL 桥](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/gles/eagl.cpp#L361-L464) 把呈现对接 EGL，处理窗口切换、交换与上下文。其特定路径让游戏节拍主导提交，避免再次等待 | 独立测逻辑时间和显示时间。原型没有连续动画，只在首次显示、触摸、恢复时请求重绘 |
| 纹理与音频 | [gl.cpp](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/gles/gl.cpp#L930-L953) 对 PVRTC 做 ETC2 转码并查询[独立磁盘缓存](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/gles/texcache.cpp)。[mixer.cpp](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/audio/mixer.cpp#L230-L270) 使用独立线程向 AAudio 提交 48 kHz 双声道浮点音频 | 先测资源格式分布、首次转码、命中率和欠载。当前原型没有音频和纹理模块 |
| 游戏差异 | [宽屏代码](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/game/widescreen.cpp#L1-L8) 说明二代 HUD 按画幅选择布局。[初始化清单](https://github.com/jelqedagain/ib-2-3-android/blob/307725e707b1170422ef2e4b20eb958e61507072/src/main.cpp#L213-L232) 包含单独的输入、字幕和游戏设置处理 | 不在通用层写入游戏类名或资源地址。优先共享显示、生命周期与性能统计 |

## 本地实现

- [inspect_image.py](../native/ios/inspect_image.py) 只读分析 IPA 或 Mach-O。支持单个应用、XML 或二进制 Info.plist、薄 ARM64 和两种大端通用容器。上限为 128 MiB 主程序和 1 MiB Info.plist。识别依赖库、动态修正标志和选择子槽位。导入分组是按符号前缀的粗分类，只覆盖普通动态符号表。加密标记存在时不做导入分类。未评估受保护内容或实际游戏兼容率。
- [fixture.c](../tests/native/ios/fixture.c) 是我们自己的 iOS 目标 C 函数。编译器和链接器生成无外部依赖的独立 Mach-O，测试脚本生成最小 IPA 结构。入口由我们定义，和 UIKit 的应用入口不同。
- [pack_fixture.py](../tests/native/ios/pack_fixture.py) 仅处理本轮从源码构建的测试样本。检查段、节、入口和依赖约束。该检查只对已知的自建程序有意义，不能证明任意机器码可搬迁或安全。用于只读分析的外部文件不进入打包流程。
- [frame.h](../native/ios/frame.h) 约定固定宽度的帧数据。帧函数在栈上生成绘制列表，每帧一次同步回调。安卓链接阶段将测试指令放入原生库的只读可执行段。APK 内没有 IPA、运行时装载器、JIT、Unicorn 或社区源码。
- [Probe.java](../tests/native/ios/Probe.java) 和 [host.c](../tests/native/ios/host.c) 负责 GL 线程、输入和提交。一次 JNI 调用进入一帧，接收一份绘制列表。[绘制器](../tests/native/ios/draw.h) 使用最简单的矩形清屏操作做像素核对。36 个矩形仍有各自的 GL 操作，不能将一次回调解读为一次 GPU 绘制。
- [dependencies.m](../tests/native/ios/dependencies.m) 刻意引入 UIKit、Objective-C、GLES、Core Foundation 和动态链接器依赖。只读探针能分类，封闭测试入口会拒绝它。真实 UE3 游戏需要动态链接、类与消息分发、主循环、存储、图形和音频服务，不能走此封闭测试入口。

## 复测

使用 PowerShell 7.3+、Python 3.14、Unicorn 2.1.4、JDK 25、Android NDK 29、SDK Build Tools 37。工具路径沿用根目录 env.ps1。可用 -ToolRoot 指向备有相同工具链的工程根目录。-Warp 复用桌面 ANGLE、自检导入库与 LLVM-MinGW。无 WARP 依赖时可去掉开关，像素验证也随之跳过。

```powershell
pwsh -NoProfile -File tests/native/ios/build.ps1 -Warp
python -B native/ios/inspect_image.py <替换为自有样本路径>
```

构建脚本在 out 下创建独立目录并使用本地测试签名。不要用此签名发布。安卓测试应用包名为 local.retrodroid.ioslab，预期显示深色网格与绿色定位框，触摸后位置改变。来回旋转、切后台并恢复后应仍可操作。此为待真机验证的行为。

| 验证项 | Windows 上的结果 |
| --- | --- |
| 输入 | 14 个结构、截断、未支持依赖及重复应用目录案例通过。Objective-C 测试识别 5 组导入、1 个选择子槽位，通用容器与截断检查通过 |
| 指令 | 在安卓库中逐字节核对 1,144 字节自建指令。桌面 Unicorn 在 2 个地址、6 种尺寸下检查 48 帧及 8 次无效调用 |
| 显示 | 取其中 20 帧的回调数据交给同一份绘制代码，Windows ANGLE WARP 在 20 次表面创建与销毁中核对 36,869,376 个 RGBA 像素 |
| APK | 检查 JNI 导出、ELF 16 KiB 段对齐、APK 签名、压缩包对齐和签名前后载荷一致性。桌面模拟器没有执行 Android Activity、驱动或完整 JNI 调用链 |

## 下一阶段的判断依据

1. 用自有 IPA 记录所需框架和导入规模。针对启动必需的少数接口，用自建程序分别验证行为与所有权，再决定是否扩展支持。未实现的方法应明确报告，避免静默返回成功。
2. 优先验证最小启动回调、定时器、首帧呈现、触摸和前后台切换的顺序。平台层只处理观测到的需求。把逐游戏处理和设置编辑器留在独立模块。
3. 在同一台设备、同一内容、同分辨率和同帧率上限下做对照。分别记录冷启动、热启动、可交互时间、帧时间 P50/P95/P99、内存峰值、纹理缓存占用和音频欠载。小程序包体和桌面仿真结果不能说明完整游戏会更快。

本分支未复制社区工程实现，未引入游戏内容。参考仓库中的特定游戏修改并不自动适用于其他 UE3 游戏。
