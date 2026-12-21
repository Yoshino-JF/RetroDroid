# RetroDroid

**源码公开，仅限非商业使用。禁止一切商业盈利行为，禁止商业平台转载 APK。允许个人免费分享传播。** 第三方内容遵循各自的授权条款。 详见 [非商业使用与个人分享声明](LICENSE.md)。

RetroDroid 是面向旧版 Android ARM32 游戏的兼容层实验项目。这里维护 CPU 转译桥、动态链接、JNI、存储、音频和图形诊断。游戏专用启动器、触控、关卡适配和直装 APK 在 [MC2-remastered](https://github.com/Yoshino-JF/MC2-remastered)。

## 目录

- [native/rd](native/rd/) 包含 Dynarmic 桥、CPU 运行时和预热实验。
- [native/compat](native/compat/README.md) 包含跨游戏加载器、运行时和诊断工具。
- [tests/native/compat](tests/native/compat/) 包含自建测试库和 Android 验证程序。
- [docs](docs/) 包含跨游戏适配记录。历史文档提到的 MC2 私有回放、游戏专用构建脚本和旧工作目录仅作开发记录。

## Windows 桌面自检

使用 PowerShell 7、Node.js 24、JDK、Git、CMake 和 Ninja。工具路径见 [env.ps1](env.ps1)。将 Android SDK、NDK 29.0.14206865、Rust 工具链及 Windows GNU、ARM64 Android、WASM 目标准备在项目的 `.tools` 下。私钥和游戏输入不参与下述自检。

1. 将 [mc2-runtime 参考引擎](https://github.com/aryanbaburajan/modern-combat-2/tree/096714007fd04f8b0a139bd515f7f99131eba8f9) 检出至 `.tools/reference/mc2-runtime`，保留 Git 元数据并固定到 `096714007fd04f8b0a139bd515f7f99131eba8f9`。
2. 运行 `pwsh -NoProfile -File ./verify-native.ps1 -Setup` 准备 [Dynarmic](https://github.com/Vita3K/dynarmic/tree/e6fc9c5d8e6bad0572fd916a734d144d5048258c)、Boost、LLVM-MinGW，并构建 CPU 桥。已有依赖和 `out/dyn-host` 产物时可复用。
3. 运行 `pwsh -NoProfile -File ./native/compat/build.ps1`。脚本在独立目录测试合成样本并编译 Android ARM64 Rust 库。可选的 `-Warp` 图形自检还需要在 `out/rd-preview` 准备 ANGLE 头文件、导入库及运行库。

拆分版本用 `profile-base.rs` 和 `gles-base.inc` 保存了存档及 GLES 公用部分，`native/preview` 仅保留图形自检用的头文件。游戏专用的预览生成和预热实验仍需对应游戏工程中的文件。当前测试结果不代表任意 ARM32 游戏都可运行。
