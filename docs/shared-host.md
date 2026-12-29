# 共享 Android 宿主

公共代码在 native/compat/host。游戏项目保留各自的渲染循环、资源、存档及 UI。共享源码在编译期接入，无需额外安装运行时。

| 项目 | 接入方式 | 共享内容 | 游戏保留的策略 |
| --- | --- | --- | --- |
| MC1 | Engine 构建默认接入 | DisplayLayout.scale、FramePacer.nextDeadline、HostState | Choreographer、触点释放顺序、SoundPool 和 MediaPlayer |
| NOVA 2 | 加载器源码构建传入 -RetroDroid 绝对路径 | DisplayLayout、FramePacer、TouchSlots、SurfacePausePairing、StaticVertexBuffers、PCM 输出 | 1600 × 720 缓冲上限、游戏时钟和日志 |
| MC2 | 候选构建传入 -RetroDroid 绝对路径 | DisplayLayout.fitAxis、FramePacer.nextDeadline、HostState.ready、GameAudio | 90 Hz 最小间隔、触摸队列、浮点混音和断线重连 |

NOVA 2 和 MC2 省略参数时仍可独立构建。MC2 的 native/preview/shared-host.ps1 在临时目录替换对应表达式。若原代码不再唯一匹配，更新适配脚本并重跑 MenuTest。NOVA 2 在临时目录转换 Java 包名并保留原有双参数 wideBuffer 调用。

## 回归

在本仓库执行 pwsh -NoProfile -File ./tests/native/compat/host/build.ps1。HostStateTest 覆盖暂停原因交叠、重复回调、Surface 状态、截止时间回绕和窗口取整。

MC1 执行 python -m unittest discover -s tests 和独立目录的 Phone60 构建。MC2 使用共享源码编译 MenuTest 时需带上 Warmup.java。NOVA 2 编译共享版加载器后运行 PhoneLabTest、FramePacerTest、SurfacePausePairingTest。Java 测试使用 java -ea，尤其 MenuTest 的断言包含队列读取。

桌面测试和 ARM64 交叉链接不能验证设备上的声卡恢复、触摸延迟和帧率。真机回归需覆盖游戏内暂停后切后台、横屏 Surface 重建、双指操作中断及音频恢复。

## GLES 后端与诊断

GlesBackend.h 共享像素取整、相邻矩形边界投影、交换缓冲封装和分线程统计。MC1 保留浮点缩放与饱和边界，MC2 仅缩放窗口坐标。NOVA 2 的共享构建使用公共 art_display.h 和 art_screen_quad.h，保留原有的离屏贴图、字形和画质策略。GLES 1 与 GLES 2 的指令解码仍由各项目负责。

在独立构建目录设置 PowerShell 环境变量 $env:RD_GLES_STATS='1' 后重新编译。MC2 和 NOVA 2 需传入 -RetroDroid。普通构建不设置该变量。调试版本逐次读取时钟，会引入开销。

从已安装诊断版本的指定测试设备抓取一段连续场景，按 Ctrl+C 停止。每次测试请单独保存文件。

```powershell
adb -s <设备序列号> logcat -v threadtime -T 1 RDGLES:I '*:S' > gles.log
python native/compat/host/gles_report.py gles.log
python -B tests/native/compat/host/test_gles_report.py
```

每个线程每累计 120 个同类单位记录一次，末尾不足 120 的部分不会上报。脚本按 PID、TID 和单位分别汇总。

- guestFrame 为 MC1 和 MC2 的游戏帧提交边界，batch 为 NOVA 2 原生绘制批次。meanMs 表示每单位调用桥接层所用的平均墙钟时间，包含可能的驱动等待。draws 和 uploads 统计进入桥接层的绘制和纹理上传指令，不计宿主内部补画。
- present 为 MC1 和 MC2 实际尝试交换缓冲的次数。meanMs 包括交换中的阻塞，maxSwapMs 为峰值，failed 为失败次数。NOVA 2 的交换由外层管理，缺少这组数据。
- 各窗口独立累计，跨线程耗时可能重叠。不能直接相加或换算成 FPS，也不能据此推断 GPU 执行耗时。
