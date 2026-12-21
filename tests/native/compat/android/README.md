# Android ARMv7 桌面测试

只用来验证自有测试程序。不会安装到手机，不加载游戏。桌面实验的路径和各次失败见 [NOVA 2 记录](../../../../docs/nova2-compatibility.md)。以下说明适用于本机，不是独立安装器。

## 构建与数据

从 RetroDroid 根目录用 PowerShell 7 执行。使用独立的临时测试证书，新建输出目录。

```powershell
pwsh -NoProfile -File tests/native/compat/android/build.ps1 -OutDir ("out/armcheck-"+[guid]::NewGuid().ToString("N"))
```

测试 APK 仅声明 RECEIVE_BOOT_COMPLETED。没有网络权限。Boot.java 收到系统广播后请求启动 Check.java，Activity 在 onCreate 中加载应用自己的 32 位 ARM 库，在 onResume 和 onDraw 处记下事件。库的编译检查要求 ARM 和 32 位指针。应用还会检查自身进程位数和 JNI 返回颜色。绘制回调执行不代表屏幕合成或真实游戏性能。

## 本地环境

- Google Windows Emulator 37.3.10，版本号 16970787，Android 24 default armeabi-v7a r05。按 [官方 SDK 索引](https://dl.google.com/android/repository/repository2-3.xml) 和 [系统镜像索引](https://dl.google.com/android/repository/sys-img/android/sys-img2-3.xml) 校验大小及摘要。归档记录保存在 files.json。标准启动器拒绝 arm，实际直接调用同一官方包内的 qemu-system-armel-headless.exe。该入口不保证在其他版本可用。
- 使用实验专属的 sdk、profile、tmp。SDK 目录没有 adb 程序，PATH 只含模拟器依赖及 Windows 系统目录。Lab 配置保存在 profile/avd/Lab.avd/config.ini。无宿主共享文件夹，用户态网络参数 restrict=on。不曾验证所有虚拟外设或宿主控制端口的隔离性，不能作为运行未知代码的安全保证。
- 第一次测试取 SDK 自带 userdata.img 的副本，使用本地 ext2fs 4.2.5 在 /app/local.rd.armcheck-1/base.apk 写入自有程序。首次扫描后它是新安装且尚未启动的应用，因此不会收到开机广播。后续只在一次性副本里预置了本测试应用已启动过的状态，原有签名、权限及 SELinux 强制模式不变。此项不覆盖从桌面图标首次启动。不得将这种测试预置应用于游戏。
- 测试库未压缩且经 zipalign 对齐。通过 [Android 官方链接器提供的 APK 内路径](https://android.googlesource.com/platform/bionic/%2B/refs/heads/llvm-r399163b/android-changes-for-ndk-developers.md) 从自己已安装的 APK 加载，不依赖预装数据盘缺失的原生库目录。

## 复查

本机目录 `out/android-lab-c1a1002eadae400697fdd0b49f2bc478` 留有测试 SDK、只含实验内容的虚拟数据盘及诊断记录。在该目录下可执行以下只读检查。

```powershell
node ../../tests/native/compat/android/verify.cjs result-13.img
```

校验器要求依次出现 BOOT、CREATE、JNI32、RESUME 和非零宽高的 DRAW，仅一次。它使用本地 package/ 下的 [ext2fs 4.2.5](https://github.com/balena-io/node-ext2fs) 读取离线副本，不挂载物理磁盘。保留的 fixture13.img 是已经预置测试 APK、尚未收到本次广播的基盘，不含 result.txt。fixture13.img.qcow2 为增量，result-13.img 为恢复日志后的合并副本。

原实验目录的 repeat.ps1 是未随仓库分发的本地单次复现实验脚本，使用原来的测试基盘和已编译好的自有应用，输出编号 14。它不会安装新编译的 APK。仅在没有同名虚拟设备运行、输出编号未占用并有约 13 GiB 空间时使用。限时约 110 秒后停止模拟器，离线通过 qemu-img convert -n 合并到等长的新文件，e2fsck -p 只恢复合并副本，再运行校验。模拟器退出码 -1 表示测试工具限时结束了进程，实际通过与否取决于文件中的事件。首次构建到最初的数据盘注册仍为分步实验。
