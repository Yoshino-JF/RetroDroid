# 资源挂载和存档适配

## 新游戏模板

把 native/compat/templates/game.rs 复制到适配项目，填写独立的包名和游戏实际使用的绝对数据目录。目录以斜杠开头和结尾，不得与应用私有目录重叠。宿主向 mount 传入资源、已存在的私有存档父目录、档位和 Platform 服务。返回的 Roots 和 Mounted 必须配对传入 Direct::load。保存时调用 checkpoint，检查错误后再离开当前会话。模板只覆盖挂载和存档，启动、JNI 和图形仍由游戏适配器实现。

### 只读资源

以 Python 3.12 或更高版本执行以下命令，目标目录必须尚未创建，父目录须存在。工具按相对路径生成 UTF-8 索引并流式写入数据。不要把用户存档或输出目录放入资源目录。

```powershell
python native/compat/templates/pack.py ./assets ./out/my-pack
```

ResourceSource::Indexed 使用 ranges.tsv 和 payload.bin 的宿主路径。索引的五列依次是资源键、文件大小、逻辑起点、长度、数据偏移，以制表符分隔。键必须与游戏查询的相对路径相同。ResourceSource::Amz 由专用解析器验证归档。APK、OBB 和普通 ZIP 继续使用各自的读取器。

### 存档兼容

| 项目 | 共享范围 | 保留的约定 |
|---|---|---|
| MC1 | 公共存档、档位名、HostFiles.exact | 原有 ZIP、诊断和基准构建逻辑 |
| NOVA 2 | 共享构建使用公共 storage.rs、AMZ 和 profile | 原包名、player 档和 ART 加载器 |
| MC2 | 候选构建复用 profile-base.rs 的编码与轮转 | RDMC2105 标识、专用导入检查和私有目录 |
| 旧版死亡扳机 | HostFiles 定长读取、摘要校验和原子替换 | 原文件头、4 MiB 上限、目录、锁、版本号与档位选择 |

MC1 与 NOVA 2 使用 RDCOMPAT 格式，最多 128 个文件，序列化总量不超过 1 MiB。GameMount 按包名与 Player、Diagnostic 或 Benchmark 隔离存档。四槽恢复和写锁属于 Rust 宿主。Unity 自有格式使用独立锁与临时文件替换。共享源码不会合并或转换玩家数据。

## 复验

1. pwsh -NoProfile -File native/compat/build.ps1 运行合成挂载和存档回归，记录首行的构建目录。
2. python -B tests/native/compat/check_pack.py <构建目录>/smoke.exe 生成合成资源，验证非 ASCII 名称、空文件、边界读取和拒绝覆盖。
3. pwsh -NoProfile -File tests/native/compat/host/build.ps1 验证 ZIP 长度、取消、损坏检测和旧格式写回。
4. MC2 和 NOVA 2 构建传入 -RetroDroid。旧版死亡扳机运行 tests/build-unity4-shared.ps1。MC1 依赖包含 HostFiles.java 和 SaveSlot 的共享层。测试时使用独立构建目录。
