# 共享 ARM32 JIT 导入调用

2026-12-29。基于 RetroDroid 335bc92 和 NOVA 2 RD64 8f3397f。原有 AAudio、触控、时钟、宽屏和生命周期组件见 [Android 宿主](android-host.md)。

## 代码归属

native/rd/fast_imports.rs 负责符号编号、标量运算、双寄存器返回和有边界检查的内存操作。native/rd/fast-imports.ps1 只修改独立构建目录里的 Rust 注册表和 C++ 分派器。保留原有的 PC、LR、IT 状态和预算检查。地址跨越访客内存末端时，快速调用返回失败，由原宿主接管。不要对需要跟踪每次访客写入的后端直接开启内存快速调用。

| 入口 | 配置 | 行为 |
| --- | --- | --- |
| MC1 build.ps1 -Phone60 | Extended | 保留完整的标量、内存、双精度和整数调用，原版 HUD 观测、性能计数和可选开关留在项目内 |
| NOVA2-remastered tests/native/compat/art/loader/build.ps1 加 -RetroDroid 指定本仓库绝对路径 | Portable | ARM64 JIT 源码构建增加编号 5 至 15 和 18 至 23，排除溢出处理不同的 f2iz、整数除法及额外数学调用 |
| MC2 build-cache-lab.ps1 -Preview -Candidate short 加 -RetroDroid 指定本仓库绝对路径 | Memory | 独立 CPU 和预览库只增加 memcpy、memmove、memset，两个阶段均需传相同配置 |

MC2 和 NOVA 2 不传参数仍使用原构建，预编译包不会被替换。MC1 要求新核心。游戏 UI、存档、语言资源、访客程序地址、设备策略由项目自行管理。死亡扳机的实验性访客内存页跟踪和离线原生发行包没有接入此快捷路径。

## 回归

- tests/native/compat/host/build.ps1 在 ARM64 冒烟库中启用 Portable，也运行音频、显示、触控和生命周期测试。
- 对 fast_imports.rs 运行 rustc --edition=2021 --test。覆盖 NaN、符号零、寄存器顺序、整数边界、重叠复制和保守配置。
- 将 tests/native/compat/host/FastImportsTest.cpp 与构建目录的 compat_cpu.cpp、共享 Rust 静态库和相应 Dynarmic 链接，定义 RD_SHORT_COMPARE，运行时传 Portable 或 Memory。测试逐一核对允许的绑定、合成 Thumb 返回、乘法、未支持调用回退、重叠复制和边界。MC1 的 Extended 在 tests/verify-meters.ps1 验证。
- 本次两个独立项目已链接 ARM64 原生库。取对应构建生成的 CPU 源码在 Android 17 x64 进行合成调用验证。尚未测量两款游戏 ARM64 关卡性能或验证新库整局稳定性。
