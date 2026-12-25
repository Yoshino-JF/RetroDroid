# 《无尽之剑 II》ARM64 结构与图形直连实验

2026-12-25 · 版本 0.2 · [第一阶段](ios-host.md)

**结论**　二代 1.3.5 的主程序已有通用 ARM64 代码。我们的初步路线是保留同架构运算，按调用约定处理系统接口。当前只对公开样本做了结构统计。图形执行实验用自己的代码，没有执行或重新发布原游戏，也没有实机帧率数据。

## 样本依据

[社区安装说明](https://www.reddit.com/r/infinityblade/comments/1x1bn4b/infinity_blade_ii_iii_are_now_playable_on_android/)列出二代 1.3.5。[运行时作者](https://github.com/jelqedagain/ib-2-3-android/tree/307725e707b1170422ef2e4b20eb958e61507072)说明安卓 ARM64 设备直接执行同架构代码。本次按[公开归档元数据](https://archive.org/metadata/com_chairentertainment_ib2_1.3.5)选择 1,118,403,173 字节的 IPA，以 HTTP 分段请求读取 ZIP 目录、Info.plist 和主程序。未验证整个归档来源或完整文件摘要。单轮读取约 11.2 MB，未保存游戏程序或资源。

| 结构 | 实测 |
| --- | --- |
| 应用 | com.chairentertainment.IB2，1.3.5，构建 9714.140 |
| 主程序 | SwordGame，30,422,096 字节，包含 ARMv7 与通用 ARM64 |
| ARMv7 / ARM64 切片 | 13,784,336 / 16,610,384 字节 |
| ARM64 加载信息 | LC_MAIN、动态修正信息、25 个库依赖、653 个未定义符号 |
| 运行时相关节 | 140 个类指针槽位，11 个分类、51 个协议、2,451 个选择子引用槽位，106 个初始化函数槽位 |
| 图形 | [77 个公开 GLES 接口名称](../tests/native/ios/ib2-gles.txt)，按导入表统计 |

槽位数不代表唯一方法数或实际调用次数。静态依赖也不能推导哪些是启动必需项。ARM64 是指令架构，IPA 是归档容器，Mach-O 与 Android ELF 在加载、链接和平台接口上仍有差异。若客体依赖 Objective-C 派发、UIKit、线程、可变参数、异常处理或平台数据布局，必须逐项验证语义和 ABI。

## 实验一　读取开销

[检查器](../native/ios/inspect_image.py)读取 CFBundleExecutable 指定的成员。按容器目录选择 ARM64，按名称偏移排序读取导入，用有界窗口跳过与统计无关的数据。对于整个主程序采用 DEFLATE 的样本，仍需顺序解压前段和读至末尾以校验 ZIP 成员 CRC。此优化主要减少常驻的完整副本。分析遇到加密标记时不读取导入名称。

[对照脚本](../tests/native/ios/bench_scan.py)使用同一批已缓存的压缩字节，排除网络。完整读取和六种窗口轮换顺序，各 9 次计时。另用 tracemalloc 测一次 Python 峰值分配，所有报告逐项相等。下表为本机一次运行，不是安卓设备内存、加载速度或游戏帧率。

| 读取方案 | 中位毫秒 | Python 峰值字节 |
| --- | ---: | ---: |
| 完整主程序 | 54.48 | 61,843,149 |
| 64 KiB | 54.18 | 1,026,693 |
| **128 KiB，默认** | **52.48** | **1,346,337** |
| 256 KiB | 54.86 | 1,986,248 |
| 512 KiB | 57.96 | 3,258,716 |
| 1 MiB | 60.47 | 5,827,885 |
| 2 MiB | 59.18 | 10,766,131 |

默认值比完整读取少约 97.8% 峰值分配。差约 2 毫秒的耗时优势不宜外推。另一次 7 轮初测中，256 KiB 比完整读取慢约 8.65 毫秒。以目标设备的复测结果决定是否调整。

## 实验二　静态链接六个图形接口

用 NDK 29 自带的 Android API 29 AArch64 库导出表对照。70 个同名匹配包含 glDiscardFramebufferEXT，仍需检查目标设备能力。5 个 EXT 查询函数可在 GLES3 找到同名词干，需要核对查询目标、上下文版本和结果语义。glRenderbufferStorageMultisampleAPPLE 与 glResolveMultisampleFramebufferAPPLE 需要单独处理多重采样和解析。以上是候选集，不能当作实际兼容率。

[自建 iOS 绘制单元](../tests/native/ios/apple_draw.c)只使用上述接口中的 glClear、glClearColor、glDisable、glEnable、glGetError 和 glScissor。[构建步骤](../tests/native/ios/link_draw.py)只接受该自建目标文件的单函数、单代码节和已知调用序列。Android 链接器在构建时绑定调用点，绘制循环无需逐次按名称查表。受限测试目标是可重定位 .o，发行游戏的已链接主程序没有相同的输入契约，这条构建路径不能直接拿来处理它。

- iOS 绘制单元共 200 字节。最终 ELF 中 43 条非调用指令逐字节相同，7 个调用点均指向预期的图形入口。
- 对照组将同一个 C 文件直接编译为 Android ARM64，双方都使用 Clang -O2 和相同的向量化设置。在 Unicorn 中分别记录两份已链接代码，每帧同样的 36 个矩形。两边每帧均执行 820 条函数体内的 ARM64 指令，48 帧各 39,360 条，调用顺序、参数和输出一致。只计函数体，排除动态链接跳板、驱动、GPU、JNI 与程序其他部分。该测试证明这个样本没有增加函数体指令数，不能证明执行时间相等或整款游戏达到原生速度。对照库没有打包进 APK。
- [桌面 Unicorn 检查](../tests/native/ios/verify_draw.py)执行 APK 中的自建绘制单元，48 帧共 5,376 次调用。检查整数、浮点、裁剪坐标、颜色、调用次序和单独的 GL 错误传播。模拟器在系统库边界记录调用，未运行 Android 驱动。
- 取其中 20 组观测结果交给 Windows ANGLE WARP 绘制，36,869,376 个像素与软件参考一致。测试 APK 共 33,234 字节，签名及载荷一致性通过。尚未验证真机生命周期和实际性能。

## 资源取舍与下一步

ZIP 目录中 608 个 .xxx 成员从 480,040,271 字节压缩至 285,797,788 字节。3 个 .tfc 成员从 713,915,559 字节压缩至 712,587,905 字节，只节省约 0.19%。120 个 .mp3 和 4 个 .m4v 原本就按原样存储。资源统计仅使用目录，未解包媒体。

后续先用自建纹理包测量随机读，比较 .tfc 按原样存储与重复解压的差异。运行时的下一关是用自建 Objective-C 样本验证消息派发、启动回调和首帧主循环，优先覆盖被观测到的行为。现阶段没有证据支持比社区完整运行时更快的结论。

## 复测

在仓库根目录使用已配置的工具链。若分支工作树没有工具链，在 build.ps1 后追加 -ToolRoot 指向已有工具工程。下面的 $ipa 代表本机自有样本路径。默认构建不需要游戏文件。

```powershell
pwsh -NoProfile -File tests/native/ios/build.ps1 -Warp
python -B native/ios/inspect_image.py $ipa
python -B tests/native/ios/bench_scan.py $ipa
```

构建输出目录内的 gles2.txt 与 gles3.txt 可以按顺序传给检查器的 --gles-exports 参数。APK 包名 local.retrodroid.ioslab，只显示自建触摸定位样本，不含 IPA 导入功能。
