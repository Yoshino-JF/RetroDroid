# 版本记录

## [v0.9.0-dev](https://github.com/Yoshino-JF/RetroDroid/releases/tag/v0.9.0-dev) · 首个独立开发版

RetroDroid 可以在独立仓库中构建和运行合成测试。Windows 开发环境需要 PowerShell 7.3+、Node.js 24+、Python 3.12+、JDK 17+、Git 和指定的 Android、Rust 工具链。详见 [构建说明](README.md#Windows-开发环境)。

### 主要变化

- 用 `rd.ps1` 统一检查环境、准备依赖、构建和回归。工具链版本见 [toolchain.json](toolchain.json)。
- 提取 ARM32 JIT 导入处理、GLES 显示与裁剪、AAudio 输出、触控、帧调度和前后台恢复组件。
- 增加分线程渲染诊断与日志汇总，分别统计游戏帧、绘制批次和交换缓冲。
- 接入旧版 Unity 4 与 Mono 宿主，提供长帧、音频等待和存档耗时采样。
- 增加只读资源挂载、档位隔离、损坏检测、新游戏模板及资源打包工具。

### 适配与限制

MC1、MC2、NOVA 2 和《死亡扳机》1.8.2 使用各自的启动器和游戏配置。旧版《死亡扳机》还依赖原工程的 clock-port。公共层未提供通用游戏启动器。

桌面合成测试和 ARM64 交叉编译覆盖核心执行、挂载、宿主及 Unity 适配。真机帧率、音频恢复和完整通关仍需分别验证。可选的桌面 ANGLE 测试另行运行。
