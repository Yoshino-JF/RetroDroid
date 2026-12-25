# Android 宿主接入与验证

本次从 [NOVA2-remastered 的 RD64 快照](https://github.com/Yoshino-JF/NOVA2-remastered/tree/8f3397fa923e855701020c3f52a66cedbcd8fa19) 提取可复用的宿主组件。示例仅加载本仓库编译的 ARM 和 Thumb 测试库。移植新游戏时，仍需在游戏工程中定义模块加载顺序、Java 回调、文件访问、渲染入口和逻辑尺寸。

## 从自检开始

按[根目录说明](../README.md)准备依赖，在仓库根目录使用独立的 PowerShell 7.3 或更高版本进程。测试使用 JDK 17 级别的源码，实际工具链还需支持 `--enable-native-access`。图形回归需要 ANGLE，宿主测试只需要 NDK 提供的 GLES 头文件和系统库。

```powershell
pwsh -NoProfile -File ./native/compat/build.ps1 -Warp
pwsh -NoProfile -File ./tests/native/compat/host/build.ps1
node tests/native/compat/java-audit-test.mjs
node tests/native/compat/extract-media.mjs
```

每次构建都打印独立输出目录。宿主脚本生成 Windows 测试 DLL、Java 测试类和 `lib/arm64-v8a/libart_smoke.so`。该库包含合成样本和测试专用 JNI 入口，供验证链接和回调使用。发布游戏时请替换测试入口。

## 接入顺序

1. 参照[宿主构建脚本](../tests/native/compat/host/build.ps1)调用 [prepare.ps1](../native/compat/host/prepare.ps1)，传入新建的相对输出目录。脚本只处理生成目录的源码副本。Android 路径同时启用 `art_loader`、`art_jit` 和 `rd_short_compare`，并链接匹配的 Dynarmic、缓存适配代码、GLES 和 AAudio。脚本检查参考源码的版本与替换位置，检查失败时应先核对依赖。
2. 对照 [art_smoke.rs](../tests/native/compat/host/art_smoke.rs) 实现 `Platform`。示例仅演示同步字节数组回调，时钟、文件和存档接口都是测试占位。接入时需提供单调时钟、实际墙钟、独立存档和受限文件映射。JNI 对象和线程环境留在宿主，Java 异常由调用方处理。
3. 在同一个渲染线程上链接模块、创建运行时、打开 [Session](../native/compat/host/art_loader.rs)，然后启动客体。每线程同时只允许一个会话。传给 `Session::open` 的模块字节和顺序应与链接时一致。缓存目录需由调用方创建并按应用隔离，传 `None` 可关闭持久化。
4. 由宿主创建和持有 EGL 上下文。调用 `Session::render` 时传入逻辑尺寸、事件、宽屏开关和分发闭包。事件 11 表示新上下文，13 表示绘制，16 表示暂停。成功返回后由宿主提交画面。失去 EGL 时可直接调用 `Session::pause` 暂停音频并保存预热记录。结束时先关闭客体，再释放会话。
5. Java 侧使用 [GameTouch](../native/compat/host/GameTouch.java) 绑定单个视图。触点上限由宿主指定，事件 21、22、23 分别对应按下、移动和抬起。通过注入的 `Sink` 把事件排入客体线程。暂停或替换视图前调用 `cancel()`。使用 `SurfacePausePairing` 的宿主在事件 17 前检查 `before`，若为真则先补发事件 16，每次成功分发后调用 `after`。

## 默认策略与限制

- **转译缓存**　ARM64 适配器支持两个 96 MiB 的代码区。磁盘文件只记录客体代码块描述符，最多 16,384 条。模块内容、顺序或可执行范围改变时放弃旧记录。缓存键仅用于区分输入，调用方负责验证模块来源。预热使用帧内剩余时间，每帧最多尝试 128 个块，单个块的编译可能超出预算。学习信号依赖识别到的场景绘制，部分游戏可能不会产生预热记录。
- **音频**　按原 PCM 采样率请求 AAudio 低延迟输出。缓冲不足时增大余量，稳定后逐步收回。渲染返回后优先服务已有混音线程，再做预热。设备实际延迟需用真机测量。
- **画面与输入**　宿主决定 EGL 表面尺寸。原生分辨率可保持窗口尺寸，显存受限时可用 `DisplayLayout.wideBuffer` 指定上限。建议先关闭视野扩展，确认游戏使用匹配的投影和离屏渲染方式后再开启。宽屏识别使用启发式规则，应复测字幕、菜单、HUD 命中和场景过渡。帧率控制可跟随提示或限制为 30、60 帧，无法自动修正与帧率绑定的游戏逻辑。
- **测试输入**　默认 DEX 测试只用自建样本。可选回放要求同时给出 `-Replay` 样本目录和 `-ReplayProfile` 可信配置文件，配置引用同目录中的计划。游戏的字形、片头、资源、回放配置和发布参数留在各自项目。

## 2026-12-25 验证范围

| 环境 | 结果 |
| --- | --- |
| Windows 桌面与 ANGLE WARP | 核心脚本退出码 0，日志有 304 条 PASS 记录，含重复运行模式。覆盖 ARM、Thumb、WASM、DEX、存档、ATC、缓冲区与显示测试 |
| 桌面 JVM | 两个独立类加载器各完成 6 次回调，覆盖正常返回、64 字节边界与异常传播 |
| 宿主单元测试 | 4 项预热缓存测试通过。音频缓冲、静态 VBO、投影、画面边缘、六组显示尺寸、触控、帧率和 8 组暂停顺序通过 |
| Android ARM64 交叉构建 | 测试库成功链接，JNI 入口可见，4 个 LOAD 段均按 16 KiB 对齐。合成样例未使用的导入和探针产生 3 条 Rust 警告 |

本轮未在 Android 设备上运行。桌面 JVM 和 WARP 无法验证 ART 实机行为、手机驱动兼容性、实际音画延迟或完整游戏流程。
