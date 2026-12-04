# Chaos

面向 Xiaomi Vela / NuttX 穿戴设备的原生框架与模块体系重写。当前目标为 Xiaomi Smart Band 10 Pro，固件 **3.101.043**，Target ID **`p67-3.101.043`**。设备端以 Rust `no_std` 为主，表盘安装器使用 Lua，主机构建使用 Python。

## 当前实现

P0 文档与功能基线已建立；P1 已有 Core、精确目标配置、构建链及安装测试包。当前包含原生应用注册、主页与页面生命周期、资源指标采样，以及设置入口注入代码。注入卡死已定位并修正为 ARM 内存辅助函数递归问题；ARM 指令测试通过，用户已真机确认开启设置注入后正常、设置入口可打开。

Core 依赖两个静态子仓库：

- `modules/Chaos-Module-ResourceMonitor`：通过宿主文件 API 读取 procfs，解析 CPU、内存和存储指标。
- `modules/Chaos-UI-Components`：由宿主提供 Backend 的原生 UI 组件。

通过 ABI 2 独立构建的子仓库包括 `Chaos-Module-FileManagement` 和 `Chaos-Module-HelloWorld`。文件管理已能通过 SDK 生成 `/data` 的目录预览。Hello World 是 Cube 开发参考。P2 探针已在模拟环境里用原厂加载器验证两个模块，待手环验收。结果见 [ROADMAP.md](ROADMAP.md)。

## 获取与构建

```sh
git clone --recurse-submodules https://github.com/Chaos-Module/Chaos-Module-Core.git
cd Chaos-Module-Core
```

依赖 Python 3.11+、Rust 1.99.0、`thumbv8m.main-none-eabi` 标准库和 PATH 中的 `ld.lld`。Rust 版本及目标见 `rust-toolchain.toml`。

```sh
python3 build.py --list-targets
python3 build.py --target p67-3.101.043
python3 build.py --target p67-3.101.043 --core
```

完整构建输出 `dist/p67-3.101.043/chaos_core.{elf,ko}`、`chaos-installer.bin`、资源和 `build-report.json`。`--core` 只生成 Core 及构建报告；`--clean` 只接受已登记目标。普通构建使用仓库内已提交的资源，不依赖 `Research/` 或本地设计稿。`--regen-assets` 才需要 `design/Chaos/` 与 Pillow。

组织成员可递归获取开发中的私有模块。用 `python3 build.py --target p67-3.101.043 --module file_management` 构建文件管理映像。`--p2-probe` 单独生成实验用 Core 和两份匹配的模块映像，操作与验收见 [路线记录](ROADMAP.md#当前进度)。

## 主机检查

```sh
python3 tests/run_native_checks.py
luac -p loader/watchface/loader.lua
lua tests/run_loader.lua dist/p67-3.101.043/assets dist/p67-3.101.043/loader.lua 0.1.0
lua tests/loader_updates.lua dist/p67-3.101.043
```

Rust/文件系统/固件调用及 Lua LVGL 部分由主机桩替代；通过这些检查不代表设备验收通过。`tests/verify_artifacts.py` 的整页像素比对还需要本地设计稿。

ARM 构建会检查内存辅助函数的调用图，拒绝递归陷阱。可选的指令级检查需要主机依赖 `pyelftools==0.32`、`unicorn==2.1.4`，构建后运行：

```sh
python3 tests/run_arm_memory_checks.py dist/p67-3.101.043/chaos_core.elf
```

当前设置诊断包会在 `/data/chaos/settings.trace` 保存最后一个首次经过的阶段；Rust panic 会写 `/data/chaos/panic.state`。阶段写入有次数上限，避免重试时反复写闪存。卡死时 NSH 仍能响应，可读取这两个文件定位，见 ROADMAP 的诊断记录。

## 设计与来源

当前Core提供主页右上角“⋯”→“更多／软件设置”→“关于”的三页原生导航。按用户本次要求，“更多”只保留关于；ChaosConnect、自定义图标入口和主页未实现的工具区均不显示。“关于”由Core持有，版本来自Cargo包版本、时间来自实际构建北京时间，精确到分钟（支持SOURCE_DATE_EPOCH），型号/固件通过目标property_get读取；失败显示“读取失败”，不使用设计样例替代。原生卡片/长文本由共享组件库构建，长型号完整换行并扩展卡片高度。

新页面与公共组件已完成主机/ARM静态检查，实机显示、滚动及返回仍待验收。已有“注入正常、设置入口可打开”的设备反馈只适用于先前入口修复，不自动覆盖本次新增页面。

依赖方向和 ABI/加载门禁见 [ARCHITECTURE.md](ARCHITECTURE.md)，完整开发约束见 [AGENTS.md](AGENTS.md)。旧功能基线、来源及许可边界分别维护在 [FEATURE-PARITY.md](FEATURE-PARITY.md)、[REFERENCES.md](REFERENCES.md)、[PROVENANCE.md](PROVENANCE.md)。

主仓库与官方模块使用 [Apache-2.0](LICENSE)。研究资料中的 AGPL 实现、专有固件和来源未确认的资源不因此获得再分发授权；`Research/` 与本地设计资料保持只读、忽略，不参与正式构建。

## 更新与自启动

安装新版表盘后，Core已驻留时主按钮显示“更新模块”。点击后校验完整载荷、部署独立资源目录，再以临时文件回读和rename提交KO，显示“已更新，请重启”。现有配置默认保留，当前驻留代码继续运行；不会执行rmmod或重复insmod。更新失败保留原KO与原资源，不回收旧资源目录，避免影响仍在运行的Core。当前业务模块仍静态链接进Core，更新的是整份KO，不代表P2独立业务模块更新已经实现。包内Core版本是待部署版本，不冒充驻留版本。

自启动设置第一张卡“注册自启动”，第二张卡“取消注册自启动”；重复注册保持幂等。先安装用户指定的MIBAND10PRO-AUTORUN管理器，并先成功注入或更新本包，即可注册自己的启动片段。注册只写片段，不在按钮回调中执行开机命令；`persistent_autoload=false`记录开机尚未完成真机验证，不再禁用注册功能。只注册`/data/rc.d/chaos.sh`；不创建`rc.d`、不改`/data/rc`、管理器总闸或flash。同名片段若属于旧安装器则拒绝覆盖，请先用旧安装器撤销注册。注册或撤销后到管理器点击“应用／重建自启动”。片段存在只表示已注册，开机执行及防砖恢复须另做实机验收。

Core入口在所有固件API之前校验目标版本和完整Build；OTA不匹配时不初始化。表盘读不到驻留状态时，只允许磁盘部署，不重复加载或清除可能正在使用的资源。点击“清除重置”先打开设计稿确认页；左上返回取消，右上红色垃圾桶确认。打开/取消不会写盘，确认后回主页分拍清理配置、日志、用户文件/子目录及自己的启动片段，无需重启；保留KO和整个assets资源树，避免影响当前Core。成功显示“清除完成”，失败留在主页提示，日志可主动查看。重复或过期确认不会重复删除，开关恢复默认值；这项操作重置数据，不热卸载Core。
