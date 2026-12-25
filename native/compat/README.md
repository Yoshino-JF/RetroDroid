# 跨游戏 ARM32 兼容层实验

[Android 宿主接入与验证](../../docs/android-host.md) 说明使用真实 JVM 回调、ARM64 转译、图形和音频组件的独立路径。下文的桌面探针与 Android 宿主分别构建。

这套入口复用 [CPU 实验](../rd/README.md) 的引擎和 Dynarmic 桥。构建与检测的所有产物写到独立的 `out/*-<GUID>` 目录。现有 MC2 预览、启动器和手机安装包均不引用这里的代码。

## 桌面自检

在工程根目录使用 PowerShell 7，沿用 `env.ps1`、项目的 NDK、JDK、Node（本机 v24，ZIP 校验使用 zlib.crc32）、Git、Rust（Windows GNU、Android ARM64、wasm32-unknown-unknown）、LLVM-MinGW 和已构建的 `out/dyn-host`（含 rd.o 及静态库）。构建自检不需要 APK、用户存档或手机。

```powershell
pwsh -NoProfile -File native/compat/build.ps1
```

第一行给出本次构建的绝对路径。后续命令用该路径作 `-Core`。以退出码 0 和末行 ARM64 编译成功为准。Windows x64 自检只执行 [本地 C 测试库](../../tests/native/compat/guest.c)。

- ARM 与 Thumb 各经解释器和 JIT 调用，核对大 BSS、读资源、虚拟存档、GL 调用次序、寄存器传参和运算返回值。数值测试还直接覆盖比较、NaN、截断和越界。未知导入、段超限分别在两个后端拒绝。
- 静态报告与上述四个测试库的加载判定交叉核对。合成 AMZ 验证正常提取、截断、库之后的文件 CRC 错误。全部条目通过才写出库。
- `librdcompat.rlib` 仅验证 Android ARM64 Rust 编译。默认自检使用 CPU 和测试回调，桌面真实绘制需选择下方图形测试。没有生成或安装 Android 应用。

### 社区版初始化测试

可在下方带 APK 参数的初始化或绘帧命令后附加 `-DexCallbacks`。它要求计划中有明确的 `dexCallbacks` 方法名。当前两份计划的字节数组方法只选择 `GLGame.getVersion()[B`。脚本校验 APK 摘要，从中取唯一的 classes.dex，与检查目录里的副本比对。通过只读输入将字节交给 [DEX 解释器](dex.rs)，不在宿主 JVM 加载 APK。游戏调用时在 WebAssembly 内解析类和方法表，执行原始指令并逐字节和旧回调结果对照。只有对照一致才返回解释器输出，缺少方法、指令不支持或对照失败时停止。默认不开启，便于对照旧路径。

当前仅支持单个不超过 16 MiB 的 DEX 035。字节数组回调只允许无参数、无异常处理、不读写字段、不调用其他静态方法的简单方法。支持 ASCII 字符串和 String.getBytes，限制 16 个寄存器、256 条执行指令。不会执行 APK 类初始化器或处理需要对象状态的授权回调。实现参照 Android 的 [DEX 文件格式](https://source.android.com/docs/core/runtime/dex-format) 和 [Dalvik 指令集](https://source.android.com/docs/core/runtime/dalvik-bytecode)。

第十六轮起，`-DexCallbacks -Lifecycle` 且计划声明了 `activityGetter` 时，还执行原 Activity 查询。需重新构建 probe.wasm。脚本静态核对启动类、onCreate 写入接收者的指令及完整查询方法。桌面调度器在 Create 至 Destroy 之间借出既有 JNI 对象，DEX 只能读取指定的同类静态引用。查询方法的返回类型必须是声明的直接父类。仅支持 sget-object、非空引用的向前 if-nez 和 return-object，最多 512 个代码单元。空句柄、无效分支或类型不匹配会停止，不退回旧查询。日志 `borrowed=live identity=exact` 只表示该次查询返回同一对象。没有执行游戏的 onCreate，也未构造完整的 Android 对象图。

构建时 `tests/native/compat/dex.ps1` 用 javac 和 D8 编译自有 CallbackFixture.java。这个合成用例在无导入的独立 WASM 模块中另测打开类时执行一次初始化、单个实例接收者、静态和实例字节数组字段、两种引用查询、错误类型、失败回滚、递归深度和重复冷启动。仅这个受控用例允许字段写入。没有模拟构造函数或执行 Android Activity。

HTC EVO 3D 版单独使用 [gand-n23h-105.json](gand-n23h-105.json)。这是独立的 `GloftN23H` APK，可复用同一份构建和探测命令，替换 Plan、Report、Apk 并移除 Assets。它尚无已确认配套的缓存。下方的跨版本对照仅用于定位接口差异。可复现路径见[第十四轮记录](../../docs/nova2-compatibility.md)。

Windows 构建产出独立的 probe.wasm。只有显式调用 [probe.ps1](probe.ps1) 才会运行配置选中的来宾 ARM 代码。按 [gand-105.json](gand-105.json) 的包名、版本、哈希、库顺序及 DEX 静态声明匹配，输入同一次 inspect.ps1 的报告。新建的测试目录仅供本机使用，含原始库副本、DEX 反汇编和指定原始资源，不要分发。

```powershell
$params = @{
  Core = $core
  Plan = 'native/compat/gand-105.json'
  Report = 'out/inspect-782d5566ac8240359a74fcf1f49c6d95'
  Apk = 'out/nova2-sources-ea0a06cbbcbd4051b9ee9a00c19e686e/archive-105.apk'
  Assets = 'out/boot-e1011c0de31b48019a3f2f1e1ae15e2c/gand-cache.zip'
}
& ./native/compat/probe.ps1 @params -LoadOnly
& ./native/compat/probe.ps1 @params
& ./native/compat/probe.ps1 @params -Surface
& ./native/compat/probe.ps1 @params -Frames 90
& ./native/compat/probe.ps1 @params -Frames 40 -Lifecycle
```

前四步依次测试加载、初始化、进入渲染器、按计划调用 resize 和 render。800×480 和语言索引 0 为测试选择。只支持项目生成的 WebAssembly 解释器，来宾没有 WASI、套接字、宿主路径访问、原生 JIT 或持久化存档。Node 子进程限时 30 秒，WebAssembly 线性内存最多 1 GiB。资源接口只按键查询已校验的只读缓存，限制单根目录、无压缩、无注释、无数据描述符的常规 ZIP。APK 原始资源遵循 DEX 调用和 aapt 资源表。遇到未实现 Java 回调或 GL 请求即停。不能据此认为 APK 或任意输入可信。

最后一条用第十二轮及之后的构建测试 [Activity 调度器](activity.rs)。`-Lifecycle` 要求 `-Frames 1..120`，将计划内通过静态 JNI 核验的 calls、surface、resize、frame 四组调用分别交给创建、表面创建、尺寸变化和绘帧事件。在尺寸确定前检查绘帧被抑制，至少两帧时还在中途暂停、检查一次绘帧被抑制并恢复。只在完成原生绘帧时读回像素。暂停和恢复仅操作宿主调度状态，不替代 Java 回调，也不表示游戏已支持实际切后台。未启用时保持直接调用。

`-Frames` 最多 120 次，直接测试原生绘制入口，未模拟完整 Android 视频或 Activity 生命周期。每次返回后按行分批读取默认帧缓冲。differingRGB 统计与左下角颜色不同的像素数。零表示纯色，非零也需要查看 PNG 确认内容。只保存首张非纯色画面以及部分后续画面，单次最多 4 张。仅限本地验证。

[静音 PCM 队列](pcm.rs) 使用两段 10 毫秒的整数帧作为最低容量，支持流式单声道或双声道 8/16 位 PCM。单轨上限 4 MiB，最多 8 条。按单调时钟消费数据，在阻塞写满时离线消耗所需的整帧，无设备声音输出。该模型可验证调用、队列和播放头，不用于确定实机延迟或音画同步。当前 JNI 写入只支持 byte[]。

着色器交给 ANGLE 编译及链接，检查状态、反射结果和驱动错误。客户端顶点数组与索引按实际绘制范围复制到临时 GPU 缓冲，不向图形进程传递来宾指针。声明式 Activity getter 必须与启动类、onCreate 保存实例的字段以及 DEX getter 同时匹配，支持直接返回和为空时打印日志后重读同一字段两种形式。受核对的立体显示请求会更新探测器的输出状态，日志记录 stereoRequest。离屏读回保持原始像素，不模拟 HTC 屏幕。

**离线视频和资源对照。** 仅在需要时运行 `pwsh -NoProfile -File native/compat/install-video.ps1` 安装到项目私有 .tools。安装脚本校验 [@ffmpeg/core 0.12.10](https://www.npmjs.com/package/@ffmpeg/core/v/0.12.10) 的压缩包摘要，不修改全局环境。已有安装时无需再运行。测试使用 Node 24。命令 `node tests/native/compat/movie.mjs <本地只读缓存.zip>` 验证缺失、超限、截断及完整解码，当前断言对应 GloftN2HP 的片头。

- 通过 `-Lifecycle -Frames N -MovieCache <本地只读缓存.zip>` 显式选择对照源。计划固定来源摘要、根目录、文件名、请求方法及结束回调。先检查 APK、源档摘要、ZIP 条目 CRC、DEX 请求路径和静态 JNI 声明。缓存里的视频不解包到磁盘。只读视频模式不会向游戏提供该缓存的其他文件。
- [视频进程](movie-worker.mjs) 从标准输入读入不超过 64 MiB 的 MP4，在 FFmpeg WebAssembly 内存文件系统中解码首个视频流与可选音轨，输出丢弃。仅支持带完整 32 位长度框和索引的短片。上限为 1920×1080、7200 帧、15 亿像素，子进程超时 19 秒。要求完整解码、结束标记及帧数匹配，原生绘帧返回后才回调一次。只测离线事件顺序，不实时显示、不播放声音、未执行 Java VideoView。
- 同时显式指定 `-CompareResources` 时，仅向虚拟资源表提供对照缓存根目录下名称符合限制的 gla、glza 文件。不能和 `-Assets` 同时使用。不会挂载设置、存档或代码，结果不能代替同版本验证。默认关闭。

构建的数值自检从 NDK 的 ARM compiler-rt 提取 fixdfsi.c.o 的私有副本，只将该副本的 EABI 别名设为局部符号。合成来宾以相同寄存器输入分别调用兼容层的 __aeabi_d2iz 和 NDK 的 __fixdfsi，覆盖解释器和 JIT。原 SDK、游戏库和主线代码保持原状。

需要定位纯色帧时，用本轮或之后的构建运行 `& ./native/compat/probe.ps1 @params -Frames 100 -TraceGraphics`。默认关闭。普通日志只列前 5 次绘制。启用后，`trace end` 中 draws、clears 为累计值，delta 包含解释、查询和像素读回开销，第一帧还包括初始化，不能当作游戏帧率。每次绘制记录驱动查询到的程序、帧缓冲、视口和当前纹理单元绑定。仅在前 8 次绘制中对默认帧缓冲额外立即读回，检查是否在帧末前被清空。非零纹理绑定本身不能证明程序采样了纹理。

`trace segments` 的长度对依次表示来宾长度参数、实际复制字节数。负数按空字符结束处理。非空源码的 driverLength 通常比提交字节数多一个结尾空字符。结合对象 ID、提交顺序和编译状态区分同一着色器的不同版本。仅记录长度和输入统计，不输出着色器源码。4 分量无符号字节客户端属性的 RGB、alpha 计数覆盖从 0 到最大索引的输入范围，不能推断最终片元颜色。跟踪另限 2048 条，原有 30 秒超时与来宾内存限制保持不变。

使用 `-Surface` 前执行 `pwsh -NoProfile -File native/compat/build.ps1 -Graphics`，把输出目录赋给 `$core`。建议在单独的 PowerShell 进程执行。构建时一并运行独立的 [GLES 进程自检](../../tests/native/compat/probe-gles.mjs)，见 probe-gles.txt。测试查询初始视口、改变视口后重新查询、核对整数及浮点结果、生成并绑定缓冲区名称，拒绝不支持的操作及超量分配。可用 `$env:RD_WARP='1'` 显式选择软件驱动。

[probe-gles.cpp](probe-gles.cpp) 在独立进程持有 ANGLE 离屏上下文，接收固定长度的操作号与 4 个 32 位标量。协议不传宿主指针或来宾地址。查询白名单限定返回维数，列表按实际长度分配，回复上限 64 KiB。每次最多申请 4096 个 GL 对象名，每轮累计最多 16384 个。Rust 在写入前检查对齐和来宾内存边界。查询与状态操作使用同一个上下文。当前遇到驱动错误会终止测试，未实现完整的错误队列和渲染接口。

缓冲和纹理命令另带受限的二进制载荷。发送前仅复制经过检查的来宾内存范围。glBufferData 的空指针对应只分配空间，非空时要求实际数据长度匹配。glBufferSubData 还会在驱动进程核对当前缓冲大小。单次上限 16 MiB，每轮 128 MiB，映射回读分成至多 64 KiB 的片段。纹理单边最多 4096，按每像素 4 字节计入总量。两端独立按 GL_UNPACK_ALIGNMENT 计算行跨度，末行不要求尾部填充。仅支持已核对的像素格式、类型和绑定目标。进程自检验证缓冲写入和局部更新后的字节、带行对齐的 RGB 纹理和非法请求。

[build-strings.mjs](build-strings.mjs) 只识别有限的直线 DEX 方法。Build 字段描述测试虚拟设备，不读取电脑或手机身份。仅在表面初始化阶段识别扩展查询后直接写入的字符串常量，不推测含分支的格式选择。可单独运行 `node tests/native/compat/build-strings.mjs` 检查拒绝条件。

### 按需挂载 AMZ

[Amz](amz.rs) 和 Pack 都可直接交给 Mounted::open。前者只在打开时读取大端索引，首次非空请求时流式校验所选条目的 ZIP 结构、大小及 CRC，再按偏移取数据。零长度成员在首次提供非空缓冲时校验。只接受单文件、无归档注释、未加密的普通 ZIP，支持 STORED 和 DEFLATE，名称使用 UTF-8 子集，拒绝 ZIP64。限制索引 16 MiB、65536 个条目、解压总长 4 GiB。挂载期间应保持输入文件不变，读时检查长度和修改时间。CRC 不能证明发行来源。

顺序读沿用上一次的解压状态。每隔 max(4 MiB, ceil(总解压字节数 / 64)) 保存一个状态，忽略文件末尾，整个档案最多 64 个检查点，另有一个当前游标。首次访问大文件的时间随该文件总大小增长。没有持久化缓存或后台预热，不会把资源写入存档。检查点只为已通过校验的条目保留。

构建首次从 crates.io 下载 adler2 2.0.1 和 miniz_oxide 0.8.9，缓存于 .tools/compat-crates。每次都用 [inflate.ps1](inflate.ps1) 中固定的 SHA-256 核对，使用项目 rustc 分目标编译。缓存完整时可以离线构建。

在工程根目录执行以下命令，替换示例文件名和资源名即可。Java 对照器按独立 ZIP 流重新采样，核对每组七次读取按顺序合并的 CRC32。重复同名资源可测跨文件回读，输出仅含统计。decoded 包含首次完整校验及跳过的数据，不代表磁盘读取量。

```powershell
. ./env.ps1
$core = Read-Host '粘贴本次构建目录'
$archive = 'input/nova2/market/N.O.V.A2HD_Samsung_i9100_Ver1026_PVRT.amz'
& "$core/smoke.exe" --amz $archive .nomedia oconf.bar strings.gla libnova2.so location_002_Jungle.gla | Tee-Object "$core/probes.txt"
if ($LASTEXITCODE) { throw 'AMZ reader failed' }
java -cp $core AmzRanges $archive "$core/probes.txt"
```

### 只读资源和独立存档

[storage.rs](storage.rs) 的 Pack::open 读取已有的 ranges.tsv 与配套二进制文件。每行用制表符依次分隔资源相对路径、逻辑总长度、逻辑起点、片段长度、物理起点，均以字节计。相对路径与来宾所用数据根目录一致。按物理位置顺序排列，文件的逻辑片段可以不相邻。索引要覆盖各文件全部内容，拒绝重叠、空洞、路径穿越、长度溢出和不匹配的载荷。默认限制索引为 16 MiB、262144 行。它不直接打开压缩的 ZIP 或 AMZ。

```powershell
$core = Read-Host '粘贴本次构建目录'
& "$core/smoke.exe" --mount out/rd-preview/ranges.tsv out/rd-preview/sample.bin
if ($LASTEXITCODE -ne 0) { throw '只读资源检查失败' }
```

此命令逐文件检查首尾字节和 EOF，不执行库，也不写存档。边界读取不能代替文件摘要校验。调用方传入已核对的索引和载荷。

- 用同一份 Roots 创建 Mounted 并交给 Direct::load 或 Linked::attach。Mounted 负责资源及存档，时间、GL、网络和 Java 回调转给宿主。来宾数据目录禁止写入、删除和改名。即使存档键与资源名相同，两者也独立读取。
- 宿主指定已存在的私有父目录。存档在 rdcompat-v1 下按包名和玩家标识的 UTF-8 十六进制字节分目录，每个标识限 120 字节。采用独占文件锁，一份档案同时只允许一个写入实例。来宾文件名只作为快照键，不拼接进宿主路径。
- 构建阶段复用预览层的四代 CRC 快照逻辑，使用独立文件头，不导入主线 HUD 和原档。单代序列化上限 1 MiB、128 个文件、每个键最长 255 字节。最新一代损坏则退回上一份有效快照。所有现存快照损坏时拒绝打开。
- checkpoint 会刷新仍打开的文件并提交快照。单库调用方应主动调用，联合运行时在正常 shutdown 时提交，Activity 还会在 pause 时提交。文件写入成功不表示快照已落盘，检查点的错误必须上报。遇到资源读取错误会阻止提交本轮存档。

### Activity、Surface 与桌面离屏绘制

[activity.rs](activity.rs) 将 Activity 和 Surface 独立调度，参考 [Android SurfaceView 生命周期](https://source.android.com/docs/core/graphics/arch-sv-glsv)。通过适配方闭包分发 Create、Resume、Pause、Destroy、SurfaceCreated、SurfaceChanged、SurfaceDestroyed 和 Frame。只有已恢复且当前 Surface 具备有效尺寸才下发帧。重建后的新标识会使延迟到达的旧事件失效。重复暂停或恢复不会重复分发。回调或检查点失败停止后续帧。这里模拟桌面事件序列，未接入 Android 系统窗口或真实 Activity 对象。

```powershell
pwsh -NoProfile -File native/compat/build.ps1 -Graphics
pwsh -NoProfile -File native/compat/build.ps1 -Warp
```

两个命令各建一个目录。前者使用默认 ANGLE 设备，后者显式要求 D3D11 WARP，并核对渲染器名称。依赖本机 VS Code 的 ANGLE 运行库和 out/rd-preview 中的 EGL、GLES 导入库与头文件。构建脚本只在当前进程设置 DLL 搜索路径。完成后可在普通终端直接运行 --mount 与 --group。

图形测试在构建目录复用 renderer.cpp 的 GLES 分发代码，补入 glFlush，不带游戏主循环。自编 [surface.c](../../tests/native/compat/surface.c) 在 JNI_OnLoad 注册测试方法，从挂载文件读取[校准图着色器](../../tests/native/compat/test.frag)，提交真实三角形绘制。每次读回都要求新的绘制调用，校验色块、方向和透明度。同一后端用完整 RGBA 比较 320×180 的首帧、恢复帧和重建后帧。160×90 另作像素抽查。首帧保存在 first.png，原始读回与隔离存档在 activity-* 子目录。测试不包含手机、真实游戏首帧或帧率测量。

### Bionic 行为范围

[bionic.rs](bionic.rs) 和 [compat_stdio.rs](compat_stdio.rs) 使用来宾 ARM32 布局。[测试库](../../tests/native/compat/bionic.c) 与 NDK 头文件一起编译，校验 wchar_t、time_t、tm 和 utsname 的尺寸。旧接口声明可查 [AOSP Android 2.3.7 的 wchar.h](https://android.googlesource.com/platform/bionic/+/android-2.3.7_r1/libc/include/wchar.h)。

- 宽字符串及宽内存操作按 32 位单元复制和比较，不截成 Windows 的 16 位字符。isw 系列及大小写映射使用 ASCII 的 C locale，其他码位保留原值。strcoll 按字节比较。wprintf 和 syslog 复用现有格式化器，输出到 Platform 日志。
- localtime_r 与已有 localtime 同用 UTC。strftime 支持常用 C locale 日期时间格式，未知指令或容量不足返回 0。uname 使用固定的 Linux armv7l 虚拟身份。system(NULL) 返回 0，其他命令返回 -1 和 EPERM。
- __srget 复用无缓冲的 fgetc。tmpfile 为匿名内存流，关闭即释放。tmpnam 提供来宾虚拟路径，不保证原子创建。freopen 支持按新路径重开并复用 FILE 指针，不支持空路径指针切换模式。

### 辅助库与 JNI

[线程适配](compat_cond.rs)沿用单主机线程的协作调度，支持静态初始化、进程私有的条件变量。wait 释放持有一次的互斥锁，signal 或 broadcast 将相应线程置于等待重新持锁状态，调度器在恢复来宾之前重新拿锁。递归持锁多层返回 EINVAL，未实现跨进程或限时等待。

strtoll 和 strtoull 复用来宾整数解析，校验进制、末尾指针和范围。readlink 只识别来宾的 /proc/self/exe 与已打开的有路径文件 /proc/self/fd/N，不查询宿主系统。__gnu_Unwind_Find_exidx 按单个已加载库的 PT_ARM_EXIDX 返回表地址和条目数，不验证完整 C++ 异常展开。参考 [Bionic 链接器](https://android.googlesource.com/platform/bionic/+/15b641a/linker/linker.cpp)。

通用入口向 Platform.java_call 传递完整斜线分隔类名、方法名和描述符。移除了按短类名匹配 Game.GetCurrentTime 的固定处理，平台需自行提供时间回调。自编 [ARM 测试](../../tests/native/compat/posix_probe.c)通过 JNIEnv 转发同名异包静态方法和带负数的 jvalue。A32 解释器支持无写回的立即数 LDRH、STRH。无条件编码仅支持 BLX 立即数，其余明确拒绝。

## 只读检查

```powershell
$core = Read-Host '粘贴本次构建目录'
pwsh -NoProfile -File native/compat/inspect.ps1 -Core $core -Apk input/mc2-105.apk -DataZip input/mc2-105.zip
pwsh -NoProfile -File native/compat/inspect-data.ps1 -Core $core -Archive input/nova2/market/N.O.V.A2HD_Samsung_i9100_Ver1026_PVRT.amz -Library libnova2.so
```

APK 使用 aapt 和 apksigner。只有另有可信发行者证书 SHA-256 时才传入 `-PublisherCert`，公用 AOSP 测试证书不能作发行方凭据。默认 `publisherMatched=false` 表示未确认来源。可选 DataZip 只列根目录、条目数和摘要，不能证明与 APK 配对。AMZ 只支持本次验证的大端索引、每个资源独立 ZIP 的变体，逐项检查名称、偏移、大小和 CRC。报告目录可能包含提取的原始库，仅限本地。

`inspect.ps1` 还生成 `entry.json`。它从清单和 badging 确定 Application 和启动 Activity，列出非标准路径的 DEX，在常规 classes*.dex 中静态定位入口方法、首个调用及直接引用的附加 DEX 字符串。额外 DEX 只记录路径，不展开、不运行。解析失败或入口缺失时查看 `incomplete`。空列表不能排除反射、间接调用或动态加载，普通 Application 也不能证明发布者身份。单独自检可运行 `node tests/native/compat/entry.mjs`。

Windows 可选只读检查使用仓库内 LLVM-MinGW 编译 `tests/native/compat/whp-check.c` 并链接 `-lwinhvplatform`。程序只查询 WHvCapabilityCodeHypervisorPresent。退出 0 表示检测到虚拟机监控程序，2 表示未检测到，1 表示查询出错。没有创建虚拟机或验证 Android 镜像、ARM 转译与游戏兼容性。

`PASS static only` 表示检查执行完毕。请分别查看每个 ARM32 库的 JSON，尤其是 `blockers`、`missing`、`dependencies`、`jni`。导入范围为 llvm-readelf 所列动态重定位引用的未定义符号，按本次构建的 `registry.txt` 核对。运行时动态查找、函数语义、依赖库加载顺序、Java 签名和 GPU 行为还要单独验证。详情见 [NOVA 2 实测](../../docs/nova2-compatibility.md)。

### 查看 jni.json

inspect.ps1 额外检查 APK 根目录的 classes.dex 和后续编号 DEX。先将文件放在本次私有输出目录，再逐个交给 SDK dexdump，避开 Windows 工具直接读取压缩 APK 时的匿名映射错误。输出包含完整类名、静态标记、描述符、匹配符号及所属库。按 [JNI 名称查找规则](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/design.html)先短名后长名，保留包名并处理特殊字符。重载共用短名或多个库同时导出时标记为 ambiguous。未匹配只能说明静态导出名不足以确认，不能排除动态注册。不要将其他渠道的声明直接套到数据内的库。

## 仅装载复查

查看静态报告和来源后，可对已核对的本地 ARM32 库再做重定位检查。以下示例接上文的 `$core` 和 AMZ 检查输出目录。

```powershell
$report = Read-Host '粘贴本次 inspect-data 输出目录'
$elf = Get-Content "$report/guest.json" -Raw | ConvertFrom-Json
if ($elf.blockers.Count) { throw ($elf.blockers -join ', ') }
& "$core/smoke.exe" "$report/guest.so"
if ($LASTEXITCODE -ne 0) { throw '重定位检查失败' }
```

带库路径只调用 [link_report](../../tests/native/compat/smoke.rs)，将文件作为数据交给 Rust 的 load_elf，不调用系统加载器、来宾构造器或 JNI。预期导入数、JNI 数和结束地址与静态报告一致，末尾为 `executed=0`。不带参数时仅运行构建目录里的自编测试库。此检查沿用实验加载器，不能证明任意文件安全或游戏可运行。

## 多库联合装载和 JNI 生命周期

[bundle.rs](bundle.rs) 与单库入口共用 ELF 重定位、虚拟内存和处理器后端。桌面构建会编译 [ARM 依赖库](../../tests/native/compat/peer.c)、[Thumb 调用库](../../tests/native/compat/client.c)和返回错误 JNI 版本的变体。下例故意把调用库放在前面，检查能否按依赖调整装载顺序。

```powershell
& "$core/smoke.exe" --group "$core/libclient.so" "$core/libpeer.so"
if ($LASTEXITCODE -ne 0) { throw '多库重定位失败' }
Get-Content "$core/smoke.txt"
```

`--group` 只调用 `Linked::link` 并打印报告，不能通过该命令执行输入库。地址使用左闭右开区间，host 是兼容层解析的导入名数量，peer 是通过声明的依赖解析的导入名数量。自编调用库应显示 `peer=2`，分别为函数和全局变量。对同一 APK 中经过核对的库也可运行此检查。工具只接收 ELF 字节，无法识别外部提供的库是否来自同一渠道，需先查 APK、证书和文件摘要。

### 接入顺序

1. `Linked::link` 接收 1 至 32 个带 DT_SONAME 的 ARM32 ELF。解析 DT_NEEDED 后先放置依赖，同级按输入顺序。按段对齐和含 BSS 的跨度分配，共享 15 MiB 的库区。不接受重复库名、循环依赖、未知依赖、未解析导入或越界段。系统库名只代表由兼容层提供所需符号，未装入真实 Android 系统库。
2. 仅对审核过的测试代码调用 `Linked::attach`，传入 Roots、Platform 和 JIT 开关。此时仍未调用构造器。适配方用 `Runtime::start` 明确给出由 Java 加载的库名顺序。当前实现分两阶段运行，先完成整组 ELF 构造器，再按列表逐库调用 JNI_OnLoad。重复名称合并，只有 DT_NEEDED 关系的库不会自动收到 JNI_OnLoad。
3. 来宾可经 GetEnv、FindClass、RegisterNatives 注册方法。注册按完整类名、方法名、描述符区分，同一批存在无效地址时整批拒绝。UnregisterNatives 清除指定类的绑定。`call_static_ints` 仅适用于已核实的静态方法，接受 jint 参数及 jint 或 void 返回值。注册表本身不能判断方法是否为静态方法。`call` 用库名限定普通导出，调用方自行核对 ABI，不自动猜测游戏入口。
4. `Runtime::shutdown` 逆序调用已接受库的 JNI_OnUnload，随后逆序执行各库的析构器。JNI_OnLoad 返回不支持的版本时清理已成功加载的库并停用实例。来宾发生 CPU 故障时不再执行清理代码，需丢弃实例。释放 Rust 对象不会隐式运行来宾代码。

动态链接支持预先装入的来宾库，以 SONAME 获取句柄并按所属库及依赖范围查找导出，dlerror 按来宾线程保存。dlclose 释放句柄引用，实际映射保留到整组释放。暂不支持按路径临时加载、全局符号插入、不同类加载器隔离、完整系统库查找或在运行中卸载单个库。JNI 功能参考 [Invocation API](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/invocation.html) 和 [原生方法注册](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/functions.html#registernatives)。这套测试不包含 Android Activity、Surface 和游戏侧暂停恢复。

## 接入边界

`prepare.mjs` 在临时副本中复用原生成器，检查上游提交和源码替换位置。移除 MC2 游戏探针及专用启动流程，补齐 A32 MOVW、MOVT、CLZ 解码。库可用区从 7 MiB 扩到 15 MiB，HLE 静态区与堆起点后移 8 MiB，总内存不变，堆少 8 MiB。检查 PT_LOAD 时包含 BSS。glFlush 追加在原 GL 表末尾，后端仍需处理。

适配方用 `Roots::new(package, data_root)` 提供每个实例的包名及以斜杠结尾的绝对虚拟资源目录，传入自己的 Platform 和 JIT 选项给 `Direct::load`。调用方负责构造器、JNI 生命周期和每帧调度。缺失导入直接报错。只对审核过的测试库开放执行入口，继承的加载器和主机回调没有为任意不可信二进制建立安全沙箱。
