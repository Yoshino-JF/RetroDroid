# N.O.V.A. 2 安卓版兼容性初查

2026-12-21 · Windows x64 · [复现与工具说明](../native/compat/README.md)

**两个 GAND 1.0.5 社区版在同一桌面构建中均到达 GLGame.dc()[B。EVO 使用受限的跨版本资源对照后读回 50 至 51 帧纯黑，另一版使用自身缓存读回 52 帧纯黑。尚无可辨识游戏画面或菜单。** 用户优先使用现有社区包定位通用兼容性问题，无需等待其他 APK。

## 第十七轮复查（2026-12-21）

**Android 7.0 ARM32 桌面来宾已运行自有 Activity 和 JNI 测试。** [构建与核验](../tests/native/compat/android/README.md) 以及本机目录 `out/android-lab-c1a1002eadae400697fdd0b49f2bc478`。本轮没有在来宾安装游戏，也没有更改原有 WebAssembly 探测器。两版游戏的最新实测仍见第十六轮。

- Windows Emulator 37.3.10 的默认启动器拒绝纯 ARM，boot1.log 退出 1。API 24 ARM64 r09 的 build.prop 中 32 位 ABI 列表为空。直接使用同一个官方包提供的 qemu-system-armel-headless.exe 和 API 24 armeabi-v7a r05 启动成功。boot13.log 有 zygote32、用户网络 restrict=on、找到 0 个 adb 程序以及开机动画结束记录。未使用手机。串口控制台受 SELinux 限制，改从离线磁盘副本读测试结果。
- 首次扫描的自有应用尚未启动，未收到开机广播。仅在临时副本为自有应用预置已打开状态。第一次实际调用进入 BOOT、CREATE，System.loadLibrary 没有找到库，校验器退出 1。直接添加目录又遇到缺少 SELinux 标签的拒绝，见 boot12.log。保持强制模式，改为在自有程序中用系统链接器直接加载本 APK 里未压缩、已对齐的 armeabi-v7a 库。
- `fixture13.img` 启动前确认没有 result.txt。停机后合并独立副本，`result-13.img` 通过文件系统恢复，验证器读回 BOOT → CREATE → JNI32 → RESUME → DRAW 480x800，退出 0。未启动 Activity 之前的数据和不完整日志均不能作为通过依据。限时约 112 秒后工具结束模拟器，进程退出 -1。这段时间包含等待，不是启动耗时。测试机使用 SwiftShader，boot13.err 有 GLES 同步错误，尚未验证最终像素、输入、声音、帧率或实际 GPU。仅运行了一次成功的自有测试，未验证游戏冷启动。

**下一步**。先用自有程序检查显示输出与交互，验证来宾网络、控制端口和宿主数据隔离的边界，再决定能否接入已经审查的 ARM32 依赖。不要在这个测试环境直接运行附带额外注入组件的 N2HP，也不要把启动预置或库路径修改套在游戏上。现有测试可作为兼容性对照，不能代替最终 ARM64 直接转译路径的性能测试。

## 第十六轮复查（2026-12-21）

两个社区 APK 在相同的 [桌面探测器](../native/compat/README.md#社区版初始化测试) 中，均通过原始 DEX 执行 `GLGame.da()Landroid/app/Activity;`，日志均出现 `borrowed=live identity=exact`。N2HP 直接读取，N23H 还执行了非空分支。两者都取回了桌面调度器借出的同一个 JNI 对象。此前直接返回该对象与本轮执行查询的结果一致。尚未验证其他对象字段或 Android 系统服务，仍没有授权结果、可见菜单或原生性能数据。

构建 `pwsh -NoProfile -File native/compat/build.ps1 -Graphics` 退出 0，产物 `out/compat-055d027c82104ac89f91e29cc1c68d00`。先添加 D8 用例，旧实现因缺少 instance 和 borrowed 接口编译失败，退出 1。实现后独立测试和构建自检均通过。自有回调验证类初始化、实例字段和静态字段隔离、错误接收者、空引用、字段不匹配和失败回滚。桌面 GLES 自检与 ARM64 编译通过。未连接手机。

沿用第十五轮用户路径和第十四轮 EVO 对照，均开启 `-TraceGraphics -Lifecycle`。各目录保留 plan.txt、probe.log、exit.txt。

| 输入与设置 | 结果 | 本地目录 |
| --- | --- | --- |
| N2HP 配套缓存，40 帧，旧查询 | 40 帧全黑，退出 0 | `out/probe-5e6c0476779c4d03ac5c66ff7ead11f9` |
| 同上，加 `-DexCallbacks` | 40 帧全黑，正常销毁，退出 0 | `out/probe-e10b6d9dc209429290b07a7c902d5d2d` |
| N2HP 配套缓存，100 帧上限，`-DexCallbacks` | 52 帧全黑，47 次绘制，da 返回后缺 dc，退出 1 | `out/probe-2965f3dec75947669451c038ecbd0f1b` |
| EVO，100 帧上限，`-DexCallbacks -MovieCache <N2HP缓存> -CompareResources` | 跨版视频和 15 个资源档案，51 帧全黑，94 次绘制，da 返回后缺 dc，退出 1 | `out/probe-4dc5e3d9346c4bc79eda80679ea3f5e4` |

逐帧核实 `rgb=000000` 和 `differingRGB=0`。短测在 da 之前结束，去掉时间后，调用、绘制、帧、生命周期和宿主统计共 173 行一致。长测均在第 50 帧后验证桌面暂停期间抑制绘制。未把成功的短测当作启动通过。

**下一步**。两份 dex.txt 中 GLGame.onCreate 分别有 126 和 114 条反汇编指令，包含 51 和 44 个调用点。N2HP 第一条会调用额外的存档辅助组件，不能在当前隔离约束下直接执行。EVO 从 Android Activity.onCreate 开始，值得先评估一个具备真实 Android 框架、可封闭网络与宿主路径的运行时能否承接 ARM32 和已审核依赖。先用自有最小 Activity 做可行性验证，核对可用镜像、架构和隔离边界。避免继续逐个模拟与当前阻点无关的 getter。EVO 仍是跨版对照，主测继续用 N2HP。未改包、未运行注入组件，也未替换任何授权结果。

## 第十五轮复查（2026-12-21）

### 用户资源目录复测（同日）

用户提供的 `D:/DeepSeek/资源` 下两套 APK 和 ZIP 分别与现有 N2HP 1.0.5 和 MC2 1.0.5 样本 SHA-256 一致。NOVA 2 缓存为 GloftN2HP，未用于替换 EVO 的配套缓存。两套静态检查分别在 `out/inspect-9f0dde01fe97432aae089b0212af47e3` 和 `out/inspect-a7eded9b31344b2ea816047d2296f3ee`，MC2 只做静态检查。

第一次直接运行在 aapt 打开中文路径时失败，独立验证绝对路径退出 1，切入该目录后传 ASCII 文件名退出 0。通用检查和探测脚本现通过 [sdk-apk.ps1](../native/compat/sdk-apk.ps1) 在私有输出目录为 aapt 创建临时 ASCII 路径副本，调用结束后清理。中文文件名、故意抛错清理、ASCII 路径直读和四份源文件哈希复核通过。只读 ZIP 继续使用原路径。

用下文同一构建和开关，从用户目录直接读取 N2HP APK、缓存。40 帧测试退出 0，40 帧全黑，499 次读取、49 次缺失、1613 次 GL 调用，见 `out/probe-dbec2eb735c448d1bb35f9575e069670`。短测统计有波动。100 帧上限测试同样在 52 帧全黑、47 次绘制后停于 GLGame.dc，退出 1，见 `out/probe-67584d7d96ee42c8b6049ec9aaf090bf`。

### DEX 回调验证

首次在隔离 WebAssembly 来宾中按真实 JNI 请求执行两个社区 APK 内的 DEX 035 字节码。只选取无状态的 `GLGame.getVersion()[B`。两版返回的 5 字节均与原路径逐字节一致。该结果证明可以在现有来宾内执行简单的 Java 回调。完整 Activity 和依赖对象状态的 `GLGame.dc()[B` 仍未接通，未获得授权结果，游戏依然没有可见菜单。

使用 [社区版初始化测试](../native/compat/README.md#社区版初始化测试) 的 `-Graphics` 构建 `out/compat-d7b854f3aac54dde8b77980b4929547e`，退出 0。D8 合成回调在两个独立实例中均通过创建、恢复、暂停、再次恢复和状态检查。越界 DEX、错误签名、非许可调用、深递归、失败后字段回滚均通过自检。桌面 GLES 自检及 Android ARM64 编译通过。对照结果写入构建目录的 `dex-check/comparison.json`。

| 现有测试参数和附加开关 | 结果 | 本地目录 |
| --- | --- | --- |
| N2HP 配套缓存，`-Lifecycle -Frames 40 -TraceGraphics` | 旧路径，40 帧纯黑，退出 0 | `out/probe-970aed34d2414b3d9875ed4d08eda1bd` |
| 同上，增加 `-DexCallbacks` | 实际执行两次版本回调，40 帧纯黑，退出 0 | `out/probe-ad40c8f21b2a4758858b38e59a66a078` |
| EVO 无缓存，`-DexCallbacks -Surface` | 实际执行一次版本回调，完成初始化，未绘帧，退出 0 | `out/probe-900a8fae3fd04523983ccf2da2532886` |
| N2HP 配套缓存，`-DexCallbacks -Lifecycle -Frames 100 -TraceGraphics` | 52 帧全黑，47 次绘制，第 53 次进入未实现的 dc，退出 1 | `out/probe-c06a5a8292df441ca7891f4c8d8d56d9` |

两次 40 帧测试在调用、逐帧 RGB 差异、绘制和宿主统计中共 124 行按顺序一致，均为 462 次读取、16 次缺失、1607 次 GL 调用。各次测试的 `probe.log` 保留失败和诊断信息。所有游戏执行均为限时离线测试，未用 ADB、未运行附加组件、未修改原包或主线。

下一步优先把受限 DEX 执行与真实生命周期依赖连接起来。先在自有 D8 测试类上验证接收者、静态字段和初始化顺序，明确哪些调用必须由完整 Android 运行时提供。不要用固定回调替代验证，也不把合成状态测试或纯色帧视为可玩性进展。

## 第十四轮复查（2026-12-20）

对两个社区版做相同的原生调用与生命周期测试。EVO 的视频请求、音频线程数值转换、读取资源时的 ARM 寻址、立体显示请求和带空值日志的 Activity getter 已分别处理。两版接下来都需要由 Java 执行的原授权回调。没有收到授权结果，不能判定拒绝，也没有证据说明旧社区版的附加组件引起了这次停点。未执行附加组件、修改 APK 或游戏库、伪造授权、访问 ADB 或改动主线。

| 测试条件 | 实测结果 | 输出目录，下含 probe.log 和 exit.txt |
| --- | --- | --- |
| N2HP，自身缓存，硬件 100 帧上限 | 52 帧全黑，47 次绘制，缺少 dc，退出 1 | `out/probe-c745fa67c49b4a9099b3a6eeff5afa76` |
| EVO，无缓存，不提供片头 | 首次绘帧请求 PlayGLVideo，退出 1 | `out/probe-09982e6f7c0b4c4891691bf105e156df` |
| EVO，仅片头 | 回调一次，2 帧返回，22 次资源查找未命中，游戏调用 exit(1) | `out/probe-e9d56821391e447d93ec93679741021d` |
| EVO，片头及 15 个资源档案，40 帧短测 | 40 帧纯色，498 次读取、77 次未命中、1905 次 GL 调用，退出 0 | `out/probe-51cc7d5e527847e1b51374dcac3fe35c` |
| 同上，RX 9070 XT，100 帧上限 | 50 帧全黑，93 次绘制，缺少 dc，退出 1 | `out/probe-8a5c7f9c532949ae8542716777068684` |
| 同上，WARP，100 帧上限 | 51 帧全黑，94 次绘制，缺少 dc，退出 1 | `out/probe-5c918df4e1f14a9dbbdcbdd7b7af7aa4` |

两次 EVO 长测分别记录一次视频解码、一次完成回调，绘制时均使用程序 3。未确定一帧差异的原因。EVO 版没有匹配缓存，本轮单独允许只读对照 N2HP 的同名片头和 15 个 gla、glza 档案。对照没有提供 oconf.bar、存档、其他配置或附加代码。曾查找未命中的字体和 soundsInfo.dat 可能有其他来源，尚不能判断资源全部兼容。没有以此替代对应机型的正式数据。后续应优先验证通用 Java 生命周期和回调执行环境，保留当前两个社区版的对照基线。

**故障和验证**

- 读取 DEX 核对 PlayGLVideo 调用 MyVideoView、VideoView 监听器调用 GLVideoCompletion，后者进入 nativeSetOnVideoCompletion。探测时只实现该段事件顺序。使用独立 WebAssembly 解码器离线完整读取 640×360 的 5544 帧视频，数据来自 GloftN2HP/GLVideo.mp4。没有播放声音或展示视频，不能计入游戏绘帧。首次负测发现 FFmpeg 可容忍被截短的尾部索引，已增加 MP4 框长度检查。缺失、超限、截断和完整解码四种自检都通过。
- `out/probe-fc8909c3ced047ca86be341b09f46142` 记录音频线程将 1700000007698.03 转为整数引起的 d2iz range。按项目 NDK r29 的 ARM __fixdfsi 实现处理。新构建将 18 个边界输入送入同一合成来宾的 NDK 例程和兼容层函数进行比对，ARM、Thumb 在解释器与 JIT 上均通过。只改通用兼容工程。
- 资源实验 `out/probe-ec91d371975e471e9bd83b1f851dd629` 在 scanLocalHeader 处停止。NDK 反汇编 e7c31a42 为 STRB r1,[r3,r2,ASR #20]。兼容层先前只接受 LSL，现复用地址移位器，新增 ASR、LSR、ROR、RRX 及进位不变的测试。修复后到达 enableS3D，见 `out/probe-17b650660e184564af4ab18d3acedee9`。探测器记录请求并保持原始离屏输出，不模拟立体屏。随后遇到带空值日志的 Activity getter，见 `out/probe-e55a2df095384eb49be73e693a648f74`，按 DEX 校验同一实例字段后接入。

**复现**。见[离线视频和资源对照说明](../native/compat/README.md#社区版初始化测试)。先按第十三轮初始化 `$evo` 参数，将 Core 改为本轮构建。首次使用需运行一次 install-video.ps1。默认不加载对照缓存。保持原来的 30 秒进程超时。

```powershell
$evo.Core = 'out/compat-5214c1e30e1f49a4af7173df001a9dde'
$movie = 'out/boot-e1011c0de31b48019a3f2f1e1ae15e2c/gand-cache.zip'
node tests/native/compat/movie.mjs $movie
& ./native/compat/probe.ps1 @evo -Lifecycle -Frames 40 -MovieCache $movie -CompareResources
& ./native/compat/probe.ps1 @evo -Lifecycle -Frames 100 -MovieCache $movie -CompareResources -TraceGraphics
```

## 第十三轮复查（2026-12-20）

在 [Gameloft 3D Games 社区归档](https://archive.org/download/gameloft-3d-games/Gameloft%203D%20Games.zip/) 中找到 HTC EVO 3D 版，单独检查与试跑。此版本的包名和数据根目录均为 GloftN23H 分支。没有用 GloftN2HP 的缓存、JNI 声明或附加库。游戏原生库只在禁网的 WebAssembly 来宾内执行，无 ADB、无真实手机、无主线或存档修改。

- 本地 `out/nova2-candidate-dafa21eadc1040288902084fb516f025/evo.apk` 大小 5,427,054 字节，SHA-256 为 `0D96968EE6F7C55F21CAD99CE2DDF5161BCDE58A723243513ACD71B5C1F69188`。签名可校验，未确认是发行方原包。静态报告在 `out/inspect-ba2908551ddf47ddb480a1b822ff5a8d`。仅有 libnova2.so，330 个导入全部命中，30 个 JNI 声明中 27 个匹配。入口使用默认 Application，启动类 GLGame 的 onCreate 首次调用父类 onCreate，未见额外 DEX。
- [通用入口检查](../native/compat/entry.mjs) 已接入 inspect.ps1，报告见 entry.json。以旧社区版与 MC2 对照，分别在 `out/inspect-495aaee4702e4f688a0069dda748eddc`、`out/inspect-3c9de74fc2364de3bd769756d5cbd9b7`。前者识别到 HookApplication 引用 mthook/hook.dex，后者为默认 Application。两个对照样本启动 Activity 首个调用均为 SavesRestoringPortable.DoSmth。只做静态识别，不能据此认定行为和来源。
- 根据 EVO 版 DEX 的加载、初始化、数据目录与资源调用，建立单独的 [gand-n23h-105.json](../native/compat/gand-n23h-105.json)。首次未绑定 db 时停在 `out/probe-aa86ef607431485e8395b1f07e5fa944`。核对该方法读取 0x7f040002 且资源存在，aapt 确认对应 res/raw/igli.bin。经原有只读资源通道返回 262144 字节。800×480 和语言索引 0 为测试参数。
- `-Graphics` 构建退出 0。入口样例、GLES 像素、合成生命周期和 ARM64 编译通过。最新 `-Surface` 日志 `out/probe-2e217f5229ae4790a404b3456be441dd/probe.log` 退出 0，54 次 GL 调用，外部缓存 0 次读取、6 次未命中。GPU 和 WARP 的 `-Lifecycle -TraceGraphics -Frames 40` 均退出 1，日志目录分别是 `out/probe-b0b525c1d75f4870a572d61fdd86ad5f`、`out/probe-c552375197b942a6ad4499498c733298`。两边 nativeResize 返回，首次 nativeRender 因未实现 GLGame.PlayGLVideo()V 停止，均为 0 帧读回。没有模拟视频完成或授权结果。
- EVO 版 PlayGLVideo 引用 `/sdcard/gameloft/games/GloftN23H/GLVideo.mp4` 和 MyVideoView。APK 自带 res/raw/data.txt 说明该 1.0.5 APK 使用 HTC_Shooter_3D 的 1.0.4 缓存。ATC、DXT、PVRT 三个地址均重定向至 droid06.gameloft.com，HTTP HEAD 返回 403，HTTPS 主机名校验失败。未获取缓存，未关闭证书校验。仍需对应资源及视频和 Java 生命周期支持。
- [GooglyBlox 归档](https://archive.notaspider.dev/details/nova-2-cdn) 另列 HTC Holiday GAND 106 更新包，属于另一机型线索，未取得或验证。另一个 [NOVA 2 HD 归档](https://archive.org/details/nova-2-hd) 的 APK SHA-1 与旧 GloftN2HP 一致。没有重复下载。
- 本机 [WHP 只读检查](../tests/native/compat/whp-check.c) 执行结果为 `HypervisorPresent=1 bytes=4`，见 EVO 候选目录 whp.txt。仅确认 [Windows 虚拟化接口](https://learn.microsoft.com/en-us/virtualization/api/hypervisor-platform/funcs/whvgetcapability) 可查询。没有创建虚拟机，也不能因此推断 [Android 模拟器可加速跨架构 ARM 镜像](https://developer.android.com/studio/run/emulator-acceleration)。

在工程根目录复现 EVO 版初始化和首次绘制。第二个命令预期在 PlayGLVideo 停止。

```powershell
$evo = @{
  Core = 'out/compat-997d3aebf5df476bb2fab4177fd7c2eb'
  Plan = 'native/compat/gand-n23h-105.json'
  Report = 'out/inspect-ba2908551ddf47ddb480a1b822ff5a8d'
  Apk = 'out/nova2-candidate-dafa21eadc1040288902084fb516f025/evo.apk'
}
& ./native/compat/probe.ps1 @evo -Surface
& ./native/compat/probe.ps1 @evo -Lifecycle -TraceGraphics -Frames 40
```

## 第十二轮复查（2026-12-20）

**结论是暂停当前样本的自动启动测试。** 本地确认已有的通用 Activity 调度器可以控制受限来宾的原生绘帧，但不能执行 APK 的 Java 生命周期。这个社区包在 Android 启动入口指定了禁止运行的附加组件。缺口同时涉及可用样本和隔离运行环境，重复原生绘帧无法解决。

- 按 [社区版初始化测试](../native/compat/README.md#社区版初始化测试) 使用 `-Graphics`，构建 `out/compat-bb9ccf0becea461f8392eccb24f9135c` 退出 0，GLES 和合成 Activity 自检、ARM64 编译通过。新增的 `-Lifecycle` 复用现有 Activity 调度器和原有 JNI 声明核验。零帧请求按预期退出 1。未改动主线、原档或 APK，未连接 ADB。
- RX 9070 XT 上 `-Frames 40 -Lifecycle` 输出 `out/probe-a5db736d40a9461dbc6eb80fa6890f12`。第 20 帧暂停期间成功抑制一次绘制，恢复后共返回 40 帧并正常销毁。对照 `-Frames 40` 输出 `out/probe-27a9e5e251204827bcae76409757af63`。均退出 0，两份日志的调用顺序、逐帧 RGB 差异计数与宿主统计相同。所有帧仍为纯色。
- `-Frames 100 -Lifecycle` 输出 `out/probe-c961d8229dc143a98928dda786b05a09`，第 50 帧暂停并恢复，第 53 次调用仍因缺少 `GLGame.dc()[B` 停止，退出 1。无授权结果，未看到菜单，未测试输入。调度器仅控制原生调用时序，不运行 Java Activity。
- 在上述构建目录的 `java-inventory.txt` 保留静态核验结果。对照 APK 哈希后用 aapt 检查清单与文件列表，并核对已有 DEX 反汇编。清单的 Application 是 `bin.mt.apksignaturekillerplus.HookApplication`，其 attachBaseContext 引用了 `mthook/hook.dex`。包内另含 `libmthook.so`。启动 Activity 的 onCreate 第一条指令还调用了 `com.savegame.SavesRestoringPortable`。未运行这些组件。不能按原样启动这个包的完整 Java 入口并同时禁用附加组件。本轮未改包或绕过验证。
- 项目 SDK 仅有编译平台。javap 确认 android.jar 的 Activity.onCreate、onResume 会抛出 Stub 异常。项目 SDK 没有 emulator 和 system-images，默认用户 SDK 和 AVD 目录未找到。已有 WebAssembly 来宾仅有有限 JNI 模拟。启动完整 Java 流程仍需原有授权逻辑完好、入口无上述注入的兼容 APK（社区版亦可）和符合无网络、只读资源、独立存档限制的 Android 运行环境。恢复前应先静态检查新样本入口，重新核对版本、库和缓存。

## 第十一轮复查（2026-12-20）

硬件和软件驱动都确认，前 52 帧内的 47 次绘制全部使用具有黑色顶点输入的同一个程序。第十轮看到的 5 次来自普通日志的打印上限。两份编译报错的着色器后来都由游戏重新提交并编译成功，所链接的程序在这段绘制中没有使用。现有证据不支持为此修改游戏着色器。

- 用 [社区版初始化测试](../native/compat/README.md#社区版初始化测试) 中的 `-Graphics` 构建 `out/compat-1a26dc8286134d2eb6bfaa38259de2dd`，退出 0。GLES 编译、反射、索引三角形像素自检和 ARM64 编译通过。新增 `-TraceGraphics` 只影响隔离测试，默认关闭。
- `-Frames 40` 普通与跟踪模式分别为 `out/probe-71712cd23afc454b81bb8193f5b6ed37`、`out/probe-bae5d821cc7e4a18bfd1b2be5378b85f`，均退出 0。两次的宿主统计一致，462 次读取、16 次缺失、1607 次游戏 GL 调用，无未处理 Java 回调。
- `-Frames 100 -TraceGraphics` 的 RX 9070 XT 日志在 `out/probe-7433ed2a56524ad9a7b115e27280202b/probe.log`，WARP 日志在 `out/probe-effdd4856c8045838a8e7c9122459fd2/probe.log`。均因第 53 次调用进入未实现的 `GLGame.dc()[B` 退出 1。未得到授权结果，未模拟授权或运行附加组件。无 ADB 或真机测试。
- 两次长测各提交 60 份源码。各段实际长度的总和与传输字节数全部相等，驱动返回长度均多 1 字节，未发现内嵌空字符。着色器 11 和 14 各有 3 个编译失败的版本，原始错误保留在日志中。随后分别以 313 和 274 字节的版本编译成功，对应程序 12、15 链接成功。24 次链接全部成功。
- 第 1 至 5 帧没有绘制调用，第 6 至 52 帧各绘制一次。实际绑定始终为程序 3（着色器 1 和 2），视口 800×480，帧缓冲 0。离屏目标 1、2、3 曾绑定并设置纹理，未在这些目标上绘制。全部 52 帧末均为纯黑，前 8 次绘制后立即回读也都是纯色。两次追踪至第 52 帧所用宿主时间分别约 2.23 和 2.10 秒，包含初始化和跟踪，不能推算游戏帧率。
- 每次绘制的属性 1 都是 4 个归一化 RGBA 字节向量，RGB 全为 0、alpha 均为 255。程序 3 仅有一个活跃的 mat4 uniform，没有采样器。虽然上传的 128×128 RGBA5551 纹理有 2446 个非黑像素，绘制程序没有采样它。只凭这些统计无法证明黑屏是游戏预期行为，也未看到可辨识画面。
- 后续优先评估隔离环境能否复用完整的 Java 生命周期和原有验证。不要改写着色器或人为更改顶点颜色去制造首帧。若现有环境无法保留验证且没有可独立推进的通用工作，汇总并暂停。

## 第十轮复查（2026-12-20）

Windows 桌面隔离探测首次通过 `GameRenderer.nativeInit`，继续调用原生 resize 和 render。用 [社区版初始化测试](../native/compat/README.md#社区版初始化测试) 的参数，800×480、语言索引 0。这条路径未运行完整 Java Activity 和视频生命周期。游戏库仍只在受限 WebAssembly 来宾内运行，资源只读，无联网、宿主路径或持久化存档。未使用 ADB，未改主线或原档。

| 测试和本地输出目录 | 结果 |
| --- | --- |
| `-Graphics` 构建 `out/compat-833051654d3a4d0ab466e208b299c821` | 退出 0。离线 PCM 队列、A32 SWP/SWPB、GLES 编译链接与反射、索引三角形像素回读自检通过，Android ARM64 编译通过。合成画面仅验证通路。 |
| RX 9070 XT `-Frames 40`，`out/probe-d9ddcb38cd9e44fa9c1e6009ff68b3eb` | 退出 0。40 次绘帧返回，1607 次 GL 调用，462 次读取，16 次查找缺失，未遇到未实现的 Java 回调。缺失项是否有资源回退待查。 |
| RX 9070 XT `-Frames 100`，`out/probe-188d127ccd914d46a63a22deeb3525de` | 退出 1。完成 52 次，第 53 次进入未实现的 Java 回调。 |
| WARP（进程环境 `RD_WARP=1`）`-Frames 100`，`out/probe-a73755aeea384d8fbbc13d5f590b159b` | 退出 1。驱动报告 Microsoft Basic Render Driver，读回计数和停点与硬件一致。 |

- 各次运行见对应目录的 `probe.log` 和 `exit.txt`。游戏实际读取 `sounds_hi.glza`，创建并启动 44.1 kHz 双声道 16 位 PCM 音轨。静音队列按两段各 10 ms 计算最低缓冲 3528 字节。三次均收下 3528 字节，播放头记录为 0、882、1764 帧。这里只验证虚拟播放时钟和队列，未向声卡输出，不能推断真机延迟。
- 两次长测各记录 5 次 `glDrawElements`，着色器 11、14 的编译状态为 0，报 `ERROR: 0:15: ']' : unexpected token after conditional expression`。后续有成功的程序链接状态查询。每次绘帧返回后默认帧缓冲均为 `differingRGB=0`，表示同一帧内所有像素 RGB 相同。尚不能确定着色器报错是否影响可见内容。
- 新停点为 `GLGame.dc()[B`。已按 DEX 核对 Activity 来源，虚拟离线设备的电话服务无设备 ID。此回调依赖原 APK 的 Java 授权逻辑，当前仅有有限 JNI 实现，无法执行此回调。没有收到授权结果，未构造身份、伪造返回值或跳过检查。
- 下一轮先检查通用着色器源码分段和长度、失败对象与实际绘制程序的对应关系、离屏目标和帧时序。保留编译失败证据。Java 侧仅考虑能原样执行原有验证的隔离运行方案。仍须验证可辨识画面、稳定菜单和输入。

## 第九轮复查（2026-12-20）

真实游戏已通过 glBufferData、glTexImage2D，首次在初始化期间从同渠道外部缓存读取资源。RX 9070 XT 和 WARP 都在 AudioTrack.getMinBufferSize(44100, 12, 2) 处明确停止，未返回虚构的缓冲大小。未播放声音，未见游戏画面。没有访问 ADB、运行附加组件或改动主线。

- 真实游戏提交 12 字节 GL_ARRAY_BUFFER，随后提交一张 128×128 的 RGBA 5-5-5-1 纹理。两次都传了数据，驱动调用均成功。只有提交的尺寸和类型得到验证，未确认纹理内容和画面。
- 在受限 DEX 识别中，Build 身份使用 RDCompat 和 wasm-armv7。此版 onSurfaceCreated 查询扩展后直接写入字符串 atc。仅当实际 DEX 符合该直线指令序列时才取其字面值，不代表驱动支持 ATC，也未证明后续关卡所有纹理可解码。
- 两次运行均读取 oconf.bar 的 320 字节，随后依次读取 sprites.gla、strings.gla、effects.gla 各 131072 字节。合计 393536 字节。这里统计游戏触发的读请求，不含 ZIP 校验读取量。
- 使用[社区版初始化测试](../native/compat/README.md#社区版初始化测试)的 `-Graphics` 和 `-Surface` 命令。构建 `out/compat-9f27aa02b09b4f7d8b08dbec4cfed9fd` 退出 0，独立 GPU 进程缓冲跨边界上传和局部更新逐字节回读、行对齐纹理及空分配测试通过，原合成 GLES 自检和 ARM64 编译通过。另行执行的 DEX 识别自检已通过并加入构建脚本。
- 硬件探测 `out/probe-a89e68f2c2cc43dfb943be42bd4c294b`、软件探测 `out/probe-184abbf6a90e472aa199a811ccdddaf3` 的 probe.log 记录了相同的资源请求和音频阻塞，均退出 1。
- 下轮按实际参数补通用 AudioTrack 接口。先检查已有音频服务和 JNI 分发，根据真实音频后端或可验证的离线 PCM 缓冲模型实现队列与返回值。保持默认静音，不改系统声音，区分缓冲验证与实际播放。继续以游戏首帧、菜单交互为目标。

## 第八轮复查（2026-12-20）

真实游戏库已在 GameRenderer.nativeInit 中通过隔离接口访问 ANGLE 离屏上下文。已解决第七轮的 glGetIntegerv 阻塞。当前停止在 glBufferData（槽 13），尚未完成缓冲区上传，无游戏画面，尚未观察到外部缓存读取。没有安装 APK、使用 ADB 或改动主线。

- [运行方法](../native/compat/README.md#社区版初始化测试)中使用 `-Graphics` 构建和 `-Surface` 探测。最终构建目录 `out/compat-b8b5c89f33d04ba191a9abae16ec0663`。独立 GLES 进程自检、合成图形与兼容测试、Android ARM64 Rust 编译均通过，构建退出 0。进程自检实际改变视口、回读 4 个整数、创建 2 个缓冲区名称并核对绑定结果。
- 最终游戏探测目录 `out/probe-f7dad5ec81bd44c1ac5f77f3aaf33332`，probe.log 记录 GPU 为 AMD Radeon RX 9070 XT，ANGLE D3D11，版本字符串 OpenGL ES 3.0。原先预设的 PowerVR 字符串在此探测路径已替换为驱动实际结果。最大各向异性过滤倍数、纹理单元数、顶点属性上限均为 16，模板位数 8。实际驱动执行了帧缓冲绑定、视口设置、像素对齐等操作，并返回首个缓冲区名 1。探测因未实现 glBufferData 退出 1。
- 中间测试 `out/probe-1bcef9370fef4e159ec60f4366645178` 在 ARM 指令 0xe7e71452 处停止。通用 A32 解码补上 SBFX/UBFX，加入有符号、无符号及非法字段宽度测试。后续探测已越过该处。
- 下一步先在 glBufferData 边界记录 target、size、是否空指针和 usage。按 GLES 语义区分仅分配空间和上传数据，检查有符号长度、来宾地址与总量限制，再走受限的二进制传输。保留独立进程、禁网、原授权逻辑和只读挂载。不要把 GPU 查询成功或合成自测误记为游戏首帧。

## 第七轮复查（2026-12-20）

使用[社区归档](https://archive.org/details/nova-2-hd-v-1-0-5)的同版 APK 和缓存。缓存大小 839,030,837 字节，SHA-1 与归档清单一致，SHA-256 记录在 [gand-105.json](../native/compat/gand-105.json)。20 个文件均在 GloftN2HP 下，逐项检查本地头、目录、范围和 CRC 后就地只读挂载。仅验证样本一致性，发行者仍未确认。未使用 ANMP 文件、ADB、用户存档或主线构建。

按 DEX 中 System.loadLibrary 顺序运行 libnova2.so 和 libStormGLOFT.so。未在宿主安装 APK、运行附加 DEX 或加载 libmthook.so。StormGLOFT 自身在来宾内记录过 hook 初始化、读取符号表及打开自身绝对路径失败。它的 JNI_OnLoad 返回成功不能证明全部功能可用。首次尝试 Windows AppContainer 返回访问被拒绝，改用无 WASI 的 WebAssembly 解释器，已移除失败的启动方式。只开放输入槽、日志、只读资源三类接口，禁用来宾网络和持久化写入。

通用 ARM 解释器补上 A32 VFP、整型乘法、批量访存地址模式、符号扩展加载和扩展加法。在临时生成目录改写解码器，未编辑固定的引擎检出。修正了早期未知 Java 回调默认返回的问题。当前只根据同包 DEX 处理已识别的完整常量方法和已核实的原始资源绑定，未知回调停止运行。保留原授权逻辑。打印来宾自由文本的调试版本已停用。

| 实测阶段 | 退出码 | 证据 |
|---|---:|---|
| 桌面构建、合成离屏 GLES、Android ARM64 编译 | 0 | `out/compat-3515e34bb4dd44fd86f82e09072307c7` |
| 542 + 5 个初始化入口与两次 JNI_OnLoad | 0 | `out/probe-42400346d50042c69b304ed5011475e9/probe.log` |
| Device、资源加载器、媒体、GLGame.nativeInit | 0 | `out/probe-9fc4e6a712ed4367a3724807eabe3369/probe.log` |
| GameRenderer.nativeInit(800,480,0) | 1 | `out/probe-31e6ea29b2d04ccfa21f839549462bd7/probe.log` |

音频查询返回 635 和 2，未播放音频。实际读取了 APK 的 262144 字节原始资源，渲染器另读取 5 字节版本信息。未观察到游戏读取外部缓存。渲染器在通用 GL 转发的第一个请求 glGetIntegerv（槽 77）明确停止。原引擎 glGetString 仍有预设的 PowerVR 字符串，需要与实际后端一起核对。合成 GLES 帧不代表游戏画面，未验证完整 Java 生命周期、视频、首帧、输入或实机。

下一轮使用[社区版初始化测试](../native/compat/README.md#社区版初始化测试)复现。优先接入隔离的真实图形后端，保留 WASM 的指针边界与只读访问，继续验证真实资源读取、首帧和菜单。自动任务每 30 分钟推进，已停止原版搜索。

## 第六轮复查（2026-12-20）

通用只读资源层已接入 [AMZ 按需读取](../native/compat/README.md#按需挂载-amz)。仅在首次请求时完整校验相应成员，后续顺序读取复用游标，跳读从最近的前置检查点开始。无整包解压落盘，未安装 APK、运行游戏、访问 ADB 或改动 MC2 主线。

- Windows 桌面用现有 PVRT 包抽查 5 个条目，只有这 5 个进入已验证状态。全包复测依次读取最大条目、其余 19 个条目、再访问最大条目。共 21 组、147 次请求，涵盖开头、连续读、跨 128 KiB 边界、尾部、中间、回读和 EOF。独立 JDK ZIP 流与 Rust 每组采样摘要一致。全包 984,034,285 字节为解压总长。
- 最早按先入先出淘汰检查点，最大条目回读一组耗时 728.4 ms，重复解码 345,026,864 字节。改为按整个档案的总长度分配间距，实占 56/64 个检查点，同一组回读 43.8 ms，解码 22,275,772 字节。代价是只访问一个大文件时检查点较稀。230,012,448 字节的最大条目首次请求仍需 909–933 ms，受首次完整 CRC 检查影响。均为本机单轮计时，文件系统缓存未清空。
- CPU 与 RX 9070 XT 离屏构建退出 0。合成测试覆盖两种压缩方式、顺序及跨文件读取、损坏内容、错误目录和索引、路径穿越及截断。合成 Activity 解释执行使用 Pack，JIT 从 AMZ 读取相同着色器，12 张 320×180 图一致，另生成 4 张 160×90 图。MC2 现有 1263 个文件的 2526 次边界读取通过。原有三组游戏库静态链接检查通过，游戏代码执行数为零。Android ARM64 仅编译 Rust 库。
- 最终输出为 `out/compat-e95a92bbd0164808a1ba9c0977c3542c` 的 amz-all.txt、amz-all-jdk.txt、amz-ranges.txt、amz-jdk.txt、smoke.txt 等，CPU 目录为 `out/compat-cc115bb2d4124120b456d72f6235ec32`。旧淘汰策略对照在 `out/compat-3a14fc356fb949fead9f3c82d4d98ea5/amz-all.txt`。

### ANMP 社区检索进度

本轮无新可核验 APK。[DonanımHaber 玩家帖](https://forum.donanimhaber.com/samsung-galaxy-tab-10-1-ana-konu--51393656-97) 仍指向 ANMP 1.0.2，直接读帖返回 403。[Reddit 玩家合集](https://www.reddit.com/r/AndroidGaming/comments/1jgguc2/) 的可见摘要没有签名信息。[Apkplaygame](https://apkplaygame.com/action/n-o-v-a-2-near-orbit-vanguard-alliance/) 的 1.0.2 普通版和 Mod 文件请求均返回 404。[Gameloft 安卓保存项目](https://archive.org/details/gameloft-android-preservacion) 列出的四款游戏没有 NOVA 2。另一个 1.0.5 归档仍是先前排除的 GAND 样本。

自动任务下一轮优先找有包名、签名或可静态核验文件的新来源，无需重复全包回归。仍缺 ANMP 的原始 APK、可信发行证书比对及与数据的配对证据。尚未验证真实 JNI、游戏首帧、游戏性能或手机运行。恢复自动任务后本次为人工基线，后续自动检索从第 1 轮记录，连续 3 轮无可核验新线索且独立工作已完成时暂停。

## 第五轮复查（2026-12-20）

**本轮完成桌面合成首帧和资源隔离验证。NOVA 2 尚未运行。** 复测步骤见[通用兼容层说明](../native/compat/README.md)。未改动 MC2 启动器、稳定版、游戏原档或打包流程，没有使用 ADB。

### 资源与存档

原有虚拟文件层优先查存档，并会把以写模式打开的资源复制到存档区。同名存档可以遮住资源。独立实验层已把资源和可写路径分离，拒绝资源写入、删除、改名及跨区覆盖。测试覆盖分片跨 128 KiB 缓存边界、同名资源和存档、改名或删除后仍打开的文件、跨包及跨玩家隔离、同档写入锁和未关闭文件的检查点。

仅在本轮新建的合成档案中注入故障。索引越界、空洞和重叠被拒绝。截短载荷后检查点拒绝提交，旧快照仍可读。快照过大时拒绝写入。损坏最新快照后恢复上一份，全部损坏则拒绝打开。

本地既有 MC2 预览资源 out/rd-preview/sample.bin 的 SHA-256 与预览计划一致。只读挂载 328,343,510 字节、1,263 个文件，首尾字节读取 2,526 次并检查每个 EOF。没有重新打包。现阶段挂载输入是完整区间索引及其载荷，未实现直接从 NOVA 2 压缩 AMZ 按需解压读取。

### 桌面生命周期和图形

ARM 和 Thumb 各用解释器与 JIT 测试。来宾通过 JNI 动态注册接收事件，用虚拟文件读取原创校准图着色器，经过现有预览分发器在 EGL 离屏表面绘制。测试包含先创建表面后恢复、暂停时保留表面、改尺寸、销毁重建、迟到的旧事件、重复事件和无有效表面时拒绝绘制。每组收到两次有效暂停和一次销毁，重开后读到三代提交记录。另测先恢复后创建表面和检查点失败后停用。

| 桌面后端 | 320×180 全画面比较 | 160×90 色块及透明度 | EGL 上下文创建 |
| --- | --- | --- | ---: |
| ANGLE D3D11 · Radeon RX 9070 XT | 12 帧 RGBA 完全相同 | 4 帧通过 | 12 |
| ANGLE D3D11 · Microsoft Basic Render Driver（WARP） | 12 帧 RGBA 完全相同 | 4 帧通过 | 12 |

两后端首帧之间有 2,170 / 57,600 个像素存在差异，最大单通道差值为 1（8 位）。WARP 为显式选择的软件路径，未验证真机驱动或自动切换。没有据此推断帧率或游戏实际画质。

三个 PowerShell 构建均退出 0，Android ARM64 均只编译 Rust 库。图形构建最初在普通终端运行 --mount 时缺少 DLL，改为绘图时延迟加载后已在不含 ANGLE 的 PATH 下重新核验 --mount、--group。第四轮同包联合重定位结果保持一致，所有游戏入口执行数为零。

- 默认 CPU 验证目录为 `out/compat-1930ae69d79d4b6a88e27f18a7ef362b`。
- 硬件图形验证目录为 `out/compat-4a368e7c9e9244169575e3cdd5e12d07`，包含 first.png、smoke.txt、mc2-mount.txt 和三个游戏样本的联合装载报告。
- 软件图形验证目录为 `out/compat-376f153be1424bb6b0f8f87d9fc43f9d`，包含 first.png、smoke.txt。各自的 activity-* 子目录保留原始 first.rgba。

下次推进实际 NOVA 2 启动，仍需获得可确认来源、与 ANMP 数据配套的 APK，核对真实加载顺序、JNI 声明和数据目录。不得把 GAND 声明或本地测试事件编号作为 ANMP 调用依据。

## 第四轮复查（2026-12-20）

每一行都是独立的地址空间。MC2 和 GAND 分别使用第三轮同一 APK 的两个库。GAND 为公开测试签名样本，未加入额外的 libmthook.so。ANMP 没有借用 GAND 的辅助库。

| 输入 | 主库范围 | 辅助库范围 | 兼容层解析数 | 直接跨库导入 | 执行入口数 |
| --- | --- | --- | --- | ---: | ---: |
| MC2 | [0x100000, 0x6743c0) | [0x675000, 0x7544dc) | 328 + 129 | 0 | 0 |
| NOVA 2 GAND | [0x100000, 0x837698) | [0x838000, 0x91785c) | 306 + 126 | 0 | 0 |
| NOVA 2 ANMP | [0x100000, 0x889898) | 无 | 330 | 0 | 0 |

两组真实样本的 DT_NEEDED 都没有直接引用同组另一份库。MC2 仅辅助库导出 JNI_OnLoad，GAND 的两份库均导出该入口。表格中的排布不能证明实际 Java 加载顺序或运行期查找路径。尚未验证两库的实际协作、声音、首帧、暂停和恢复。

自编的 ARM 依赖库与 Thumb 调用库确实发生了两项跨库导入。Windows x64 解释器和 JIT 均通过调用、共享数据、同名导出区分、动态句柄、跨库 EXIDX、JNI 注册与注销、同名重载、重复初始化拒绝、逆序清理和错误版本回退测试。缺依赖、SONAME 冲突、循环依赖、库区合计超限均在执行前拒绝。Android ARM64 只验证 Rust 编译。第三轮独立装载的四份结果未变。

本机构建 `out/compat-6b38c9477346478893fe600ac7f175e1`。联合装载摘要见 mc2-group.txt、gand-group.txt、anmp-group.txt 和 bundle-link.txt，自检见 smoke.txt。[复现命令及边界](../native/compat/README.md#多库联合装载和-jni-生命周期)。下一步仍需从匹配的 ANMP APK 核实 Java 加载顺序和 JNI 调用。现有 GAND 声明只用于对照。

## 第三轮复查（独立装载基线）

通用层补齐上轮两份辅助库缺失的 6 个接口，另加入 pthread_cond_signal，目前注册 487 项。独立加载结果如下。每项使用全新来宾内存，不验证多库共存、符号覆盖、初始化先后或运行期动态注册。

| 库与来源 | 已解析导入 | JNI 导出含 JNI_OnLoad（若有） | 初始化入口 | 已执行 |
| --- | ---: | ---: | ---: | ---: |
| NOVA 2 ANMP 数据 libnova2.so | 330/330 | 38 | 542 | 0 |
| NOVA 2 GAND 测试签名包 libStormGLOFT.so | 126/126 | 1 | 5 | 0 |
| MC2 libsandstorm2.so | 328/328 | 19 | 340 | 0 |
| MC2 libStormGLOFT.so | 129/129 | 1 | 6 | 0 |

**GAND 的辅助库不能证明 ANMP 依赖相同的库。** GAND 的 libnova2.so 仍只检查静态符号，306/306。测试签名包额外的 libmthook.so 缺 8 项，不作为原版需求。玩家社区复查仍未找到能确认发行方的 ANMP APK。

### Java 方法与导出名

检查器读取 APK 自带 DEX 中的 native 声明并按完整类名和方法名匹配同包 ARM32 导出。MC2 命中 19/21，另有 Device.nativeInit 和 GLiveMain.nativeInit。GAND 样本命中 23/26，另有 GLGame.nativeEnd、GLiveMain.nativeInit 和 IGPActivity.nativeInit。这些未命中项可能通过 RegisterNatives 绑定或未使用。按名称命中也不能验证 C 端调用约定一致。

| 方法 | MC2 DEX | NOVA 2 GAND DEX |
| --- | --- | --- |
| GameRenderer.nativeInit | `(IIILjava/lang/String;)V` | `(III)V` |
| GameRenderer.nativeResize | `(II)V` | `(II)V` |
| GameRenderer.nativeRender | `()V` | `()V` |

GAND 的 GLGame.nativeTouchPressed、Moved、Released 三个静态声明均为 `(III)V`。GAND 和 ANMP 两份主库仅在去掉各自包名前缀后才有 36 个同名 Java 导出，ANMP 另有 GLGame_nativeSetOnVideoCompletion。GAND 声明按完整导出名与 ANMP 匹配为 0，不能据此填入 ANMP 签名。候选 APK 到位后先核对来源、DEX 与数据包主库，再排初始化顺序。

### 验证记录

构建 `out/compat-ec0d11530c354a3198c626a04676703d` 在 Windows x64 通过 ARM/Thumb 各自解释器与 JIT 的合成测试和四组拒绝测试。每组通过三线程等待、单唤醒、广播、重获互斥锁、返回值检查，覆盖 EXIDX 查表、64 位溢出、虚拟链接、不同包同名 JNI 回调及有符号字节。Android ARM64 仅编译 Rust 库。早期测试抓到 Game.GetCurrentTime 短类名误匹配及 A32 STRH 解码缺失。已修正并为不支持的 A32 无条件指令加入拒绝测试。未实现完整 NEON 解释器。

本地复查目录如下，原件留在忽略目录，禁止将输出目录直接打包。

- MC2 `out/inspect-b3342b6455db48ecb0407726c18dca84` 的 jni.json、lib0-link.txt 和 lib1-link.txt。
- GAND `out/inspect-782d5566ac8240359a74fcf1f49c6d95` 的 jni.json、lib1-link.txt 和 lib2.json。
- ANMP `out/inspect-data-c67d8d98403048f6b1eb4f0264005443` 的 guest.json、guest-link.txt、entries.txt。

## 第二轮复查（补齐辅助库接口之前）

补齐上轮的 31 项通用导入。下表来自独立实验层的实际 ELF 装载器，在虚拟内存中映射段、应用重定位、解析符号，并检查初始化入口位于库地址范围内。检查过程没有创建 CPU 实例，没有调用初始化入口。入口数包含 DT_INIT 和有效的 DT_INIT_ARRAY 项。

| 主库 | 解析导入 | JNI 导出 | 初始化入口 | 已执行 |
| --- | ---: | ---: | ---: | ---: |
| NOVA 2 ANMP | 330/330 | 38 | 542 | 0 |
| MC2 | 328/328 | 19 | 340 | 0 |

注册表共 480 项。另对 GAND 测试签名样本做了静态核对，主库为 306/306，未用作启动输入。两款 APK 的 libStormGLOFT.so 辅助库仍各缺 6 个导入（__gnu_Unwind_Find_exidx、pthread_cond_broadcast、pthread_cond_wait、readlink、strtoll、strtoull）。尚不清楚 ANMP 原 APK 实际需要哪些辅助库。没有验证 JNI 调用参数、动态加载、素材挂载、真实画面、声音、帧率和存档。

两种指令集的自编库均引用了上述 31 个符号。Windows x64 上的 ARM、Thumb 各通过解释器和 JIT 验证中文及非 BMP 字符复制、格式化、重叠区域、越界拒绝、负时间戳、闰日、临时文件重开、日志及命令拒绝。Android ARM64 仅编译通过。字符分类使用 C locale，时间按 UTC，命令执行禁用。[通用层说明](../native/compat/README.md)列出实现范围与复测命令。

本轮构建为 `out/compat-b252bc174ddd4f60b41e0d37c062baa2`。本机证据为 `out/inspect-data-74cecf843ad44998a060c3a44abfadac/guest-link.txt`、`out/inspect-ac5a607361da4faf91d3e71b86b6cc94/lib0-link.txt` 和 `out/inspect-b53cd493bbd342199a4e7738e60801ab/lib2.json`。每次重建目录名不同。下一项需要匹配 APK 的 Java 方法声明、加载顺序和资源目录，优先核对这些信息，再做游戏调用实验。

## 版本与来源

- [AppBrain 留存记录](https://www.appbrain.com/app/n-o-v-a-2-near-orbit%E2%80%A6/com.gameloft.android.ANMP.GloftN2HM) 将 Android Market 包 `com.gameloft.android.ANMP.GloftN2HM` 的最后版本列为 1.0.2。[HTCMania 老帖](https://www.htcmania.com/archive/index.php/t-361513.html) 记录 2.52 MB。[4PDA 的 Prestigio 帖](https://4pda.to/forum/index.php?showtopic=285726&st=2280) 有同体积附件，下载返回 HTTP 403，未核验。其他渠道的版本号不能用来判断这个分支的最新版本。
- 按 [4PDA 机型讨论](https://4pda.to/forum/index.php?showtopic=304599&st=360) 的 GT-I9100、product 1197、version 1.0.2 参数，从 dl.gameloft.com 取得重定向并下载 media07.gameloft.com 的 PVRT 数据。最终传输为 HTTP，无可信发布摘要。下列哈希用于识别手头样本，CRC 说明内容与包内索引一致。文件名 Ver1026 是资源标记，不能推断 APK 版本。
- [社区归档的 1.0.5](https://archive.org/details/nova-2-hd-v-1-0-5) 对应 `com.gameloft.android.GAND.GloftN2HP`，有额外的 libmthook.so。apksigner 检出的证书 SHA-256 与 [AOSP 公开测试证书](https://android.googlesource.com/platform/build/+/refs/heads/main/target/product/security/testkey.x509.pem) 相同，拒绝作为发行原包。仅作静态对照，不能与 ANMP 数据混用。

本地保留 `input/nova2/market/N.O.V.A2HD_Samsung_i9100_Ver1026_PVRT.amz`，469,943,025 字节。20/20 个资源通过大小和 CRC 核对，合计 984,034,285 字节。含 5 个编号场景、sandbox、菜单、文字、声音和主库。未将资源打包进工程。

| 样本 | SHA-256 |
| --- | --- |
| GT-I9100 AMZ | `6C72C5185D43F544C9507FDE61453644A22FAD36E054C92697F05CB5890BAAE6` |
| 内含 libnova2.so，7,870,176 字节 | `B5D34467D4C9F4921AB184640E43B0B6E12D55D067F44770B79C431860CE21C5` |

## 第一轮基线（补齐 31 项之前）

只比较各自主库。注册数包括已有的 HLE 转发和占位实现，不能换算成游戏可玩百分比。JNI 列包括 JNI_OnLoad。

| 样本 | 已注册 / 被引用导入 | 缺失 | GL | JNI | 超出旧库区字节 |
| --- | ---: | ---: | ---: | ---: | ---: |
| MC2 1.0.5 libsandstorm2.so | 328 / 328 | 0 | 152 | 19 | 0 |
| NOVA 2 ANMP 数据内主库 | 299 / 330 | 31 | 95 | 38 | 563,352 |
| NOVA 2 GAND 测试签名包内主库 | 275 / 306 | 31 | 95 | 37 | 226,968 |

- ANMP 主库 PT_LOAD 含 BSS 的结束地址为 0x889898，原 HLE 从 0x800000 开始，会重叠。通用实验把边界后移至 0x1000000，余 7,825,256 字节。MC2 发布版本的内存布局未改。
- MC2 与 ANMP 共享 255 个导入名，图形部分重合 94/95，差异为 glFlush。现在能转发给 Platform，实际渲染后端仍待接通。MC2 辅助库 libStormGLOFT.so 也有 8 个未注册导入。
- 已有首批 5 项数值辅助与 glFlush 的构建对 ANMP 报缺 55 项。补充 24 个 ARM EABI 数值辅助后剩 31 项，两个 NOVA 2 样本缺项名称一致。检查并未证明这些函数都会在启动时调用。
- 余下有 18 项宽字符处理（isw 系列、towlower、towupper、wcscmp、wcsncpy、wmem 系列和 wprintf），以及 __srget、basename、difftime、freopen、frexpf、localtime_r、strcoll、strftime、syslog、system、tmpfile、tmpnam、uname。优先复用通用字符、时间与虚拟文件实现。禁止将来宾 system 直接转发给主机命令行。
- ANMP 使用 GLGame_nativeTouchPressed、Moved、Released，另有 GameRenderer、GLResLoader 等类。需由匹配 APK 核实 JNI 方法签名和调用顺序。不能根据导出名猜调用参数，或沿用 MC2 固定库尺寸、触控入口和关卡逻辑。先验证资源挂载、启动与原画首帧，再评估通用画质。

## 第一轮复查证据

- `out/compat-e00947b4edeb4e289ba5fa834b7de52a` 中 smoke.txt、archive-smoke.txt 和四份合成 ELF 报告。ARM/Thumb × 解释器/JIT 共四组执行通过，另四组拒绝符合预期。AMZ 正常、截断、末项 CRC 错误和静态判定回归通过。Android ARM64 仅编译 Rust 库。
- `out/inspect-data-5ff31ba556cd4da5a2d6c60ca9885489` 中 inputs.json、entries.txt、guest.json。对照为 `out/inspect-5918d346168b43a68e335740141ec82e/lib0.json` 和 `out/inspect-e9b1dd13773746b993f4b2c1275d6ebc/lib2.json`。检测所用 `out/compat-9589a554f62040018ce39f4c41c64444` 的 registry.txt、mem.rs 和 direct.rs 与最终自检一致。
- `out/nova2-sources-ea0a06cbbcbd4051b9ee9a00c19e686e` 留有本机重定向头、证书对照和未采信候选。所有游戏输入和原始产物留在本地忽略目录。
