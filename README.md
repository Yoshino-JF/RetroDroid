# RetroDroid

**源码公开，仅限非商业使用。禁止一切商业盈利行为，禁止商业平台转载 APK。允许个人免费分享传播。** 第三方内容遵循各自的授权条款。 详见 [非商业使用与个人分享声明](LICENSE.md)。

RetroDroid 是面向旧版 Android ARM32 游戏的兼容层实验项目。这里维护 CPU 转译桥、动态链接、JNI、存储、音频、图形和 Android 宿主组件。游戏专用启动器和发行版本由各自的项目维护。

## 首个独立开发版

[下载 v0.9.0-dev](https://github.com/Yoshino-JF/RetroDroid/releases/tag/v0.9.0-dev) · [版本记录](CHANGELOG.md) · [共享宿主](docs/shared-host.md) · [新游戏挂载模板](native/compat/templates/game.rs)

本次预发行面向开发者，提供兼容层源码和合成回归测试。源码包不含游戏 APK、数据包、玩家存档、签名材料或预装工具链。测试游戏请使用对应适配工程和自行准备的资源。

## 独立构建

仓库根目录的 [VERSION](VERSION) 标识开发版本。[rd.ps1](rd.ps1) 是统一入口。将依赖放在本仓库的 .tools 下，编译输出和回归日志保存在 out 下，两个目录均不入库。公共层可以独立运行合成回归，无需游戏工程、APK、存档或连接设备。

| 命令 | 用途 |
|---|---|
| `pwsh -NoProfile -File ./rd.ps1 Doctor` | 检查基础工具、Rust 目标和两个参考仓库的提交 |
| `pwsh -NoProfile -File ./rd.ps1 Setup` | 在基础工具已就绪时准备参考源码、Boost、LLVM-MinGW，编译原生库 |
| `pwsh -NoProfile -File ./rd.ps1 Build` | 本地重建 Windows 和 Android ARM64 转译桥 |
| `pwsh -NoProfile -File ./rd.ps1 Test` | 复用已有桥接库，执行核心、资源打包、Android 宿主、Unity 4 和诊断回归 |
| `pwsh -NoProfile -File ./rd.ps1 All` | 重建并执行上述回归 |

## 游戏接入

| 游戏项目 | 适配范围 |
| --- | --- |
| [MC2-remastered](https://github.com/Yoshino-JF/MC2-remastered) | 《现代战争 2 黑色飞马》的启动、界面和关卡适配 |
| [NOVA2-remastered](https://github.com/Yoshino-JF/NOVA2-remastered) | 《N.O.V.A. 2》的启动、资源、字形和游戏参数 |
| MC1 | GLES 1、ARM32 执行、触控、资源及存档 |
| 死亡扳机 1.8.2 | Unity 4、Mono 与 DT1 Lab 1.7.16 旧版宿主 |

各项目使用 `-RetroDroid <仓库绝对路径>` 选择共享源码。MC1 和 DT1 的共享构建默认在同级目录查找 RetroDroid。MC2 的 short 候选构建和 NOVA 2 的 ARM64 JIT 源码构建保留显式接入方式。旧版 DT1 还需自己的已验收 clock-port 和构建依赖。

各游戏项目独立发布。此仓库的源码更新不会自动替换已发行的 APK。MC1、MC2 和 NOVA 2 的 JIT 接入与验证见[共享导入处理](docs/fast-imports.md)。

## 目录

- [native/rd](native/rd/) 包含 Dynarmic 桥、CPU 运行时和预热实验。
- [native/compat](native/compat/README.md) 包含跨游戏加载器、运行时和诊断工具。
- [Android 宿主接入与验证](docs/android-host.md) 介绍 ARM64 JIT 预热、AAudio、GLES、触控和生命周期。
- [tests/native/compat](tests/native/compat/) 包含自建测试库和 Android 验证程序。
- [docs](docs/) 包含跨游戏适配记录。历史文档提到的 MC2 私有回放、游戏专用构建脚本和旧工作目录仅作开发记录。

## Windows 开发环境

从发布页下载带版本号的源码压缩包并解压，或检出同一标签。以下命令在 PowerShell 中执行。

```powershell
git clone --branch v0.9.0-dev --depth 1 https://github.com/Yoshino-JF/RetroDroid.git
Set-Location RetroDroid
```

使用 PowerShell 7.3+、Git、Node.js 24+、Python 3.12+、JDK 17+。版本和路径见 [toolchain.json](toolchain.json) 和 [env.ps1](env.ps1)。

1. 在 .tools/sdk 下准备 Android SDK Platform 37.0、Build Tools 37.0.0、NDK 29.0.14206865、CMake 3.31.6 和 Ninja。使用 .tools/rust/bin/rustc.exe 及同版本的 Windows GNU、ARM64 Android、WASM 标准库。MC1 的可选 x86_64 模拟器构建另需 .tools/rust-std-x86_64-linux-android，或传入 -X64Sysroot。
2. 首次运行 Setup。它会获取固定版本的 [参考解释器](https://github.com/aryanbaburajan/modern-combat-2/tree/096714007fd04f8b0a139bd515f7f99131eba8f9)、[Dynarmic](https://github.com/Vita3K/dynarmic/tree/e6fc9c5d8e6bad0572fd916a734d144d5048258c) 及两个 C++ 依赖。参考解释器保留上游名 mc2-runtime，位于本地 .tools/reference，与游戏适配工程分开。构建脚本会核对固定提交。
3. 运行 Test。首次编译会下载并核验压缩库，缓存于 .tools/compat-crates。各阶段日志见 out/verify-*，原生编译器日志保存在 .tools/tmp。更换目录时重新执行 Setup，避免复制含绝对路径的 CMake 缓存。
4. 可选的桌面图形回归执行 `pwsh -NoProfile -File ./native/compat/build.ps1 -Warp`，需要在 out/rd-preview 下准备 ANGLE 头文件、导入库和对应的桌面运行库。All 不操作设备，也不覆盖这项可选测试。

## 共享 Android 宿主

三款游戏的接入范围、独立构建和回归方法见[宿主接入说明](docs/shared-host.md)。

旧版《死亡扳机》的接入及验证见 [Unity 4 与 Mono 宿主](docs/unity4.md)。

[资源挂载与存档适配](docs/storage.md) 包含新游戏模板、索引生成和合成存档复验方法。
