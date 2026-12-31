# Chaos

Chaos-Module-Core 是 Chaos 2.0.0 的重构版，为 Xiaomi Vela / NuttX 穿戴设备重建原生框架和模块体系。设备端以 Rust `no_std` 为主，表盘安装器使用 Lua，主机构建使用 Python。

Core 内置业务为 ChaosConnect。文件管理、资源监测等业务使用 [Cube](https://github.com/Chaos-Module/Cube) 工具，以原生 `.cube` 包独立发行。Cube 宿主已接入 Chaos 联调版，模块界面使用「无源流沙」共享组件。[现行计划](ROADMAP.md#现行计划2026-12-05)

Chaos-UI-Components 是 Core 的强制编译依赖，不是需要启用的业务包。
主页资源卡片由资源监测模块激活时注册；未启用时没有预留统计卡片，停用成功后自动移除。

### 分发构建

```sh
python3 build.py --target p67-3.101.043 release
# 等价写法
python3 build.py --target p67-3.101.043 --release
# 所有已开放原生构建的目标
python3 build.py --all --release
```

每个目标单独输出到 `dist/release/<target>/`。以文件管理为例：

```text
core/chaos-little-10pro.bin
core/chaos-full-10pro.bin
cube/Chaos-Module-FileManagement/Chaos-Module-FileManagement.cube
manifest.json
```

安装器文件名包含设备别名：10 Pro 为 `10pro`，9 Pro 为 `9pro`，Redmi Watch 6 为 `rw6`；其他设备回退使用其 `device_id`。

两个安装表盘使用同一表盘 ID，任选其一。私有扩展包单独发行。普通开发构建仍默认内置键盘。

- **Little 精简包** 只带 Core 和运行资源，包含 ChaosConnect 及同批模块的审批摘要。所有 Cube（包括键盘）均由手机按需传送。适合节省手环存储。
- **Full 全量包** 内含当前目标全部公开业务 Cube。优先从安装器恢复，仍需通过完整校验。表盘原件占用的空间随表盘保留。

手机端移除会删除已部署的 Cube 归档、运行映像及模块资源，保留设置与业务数据。手环上的关闭开关只停止运行。换用 Little 不会主动清空已有部署。

清单记录安装包和独立包的 SHA-256、模块提交及跳过项。每次成功构建会替换该目标的分发目录，`--clean` 也会清理它。构建后运行 `python3 tests/verify_release.py p67-3.101.043` 可逐字节核对安装表盘和独立包。

### 常规构建

编译已开放原生构建的目标及其兼容的官方业务 Cube 包：

```sh
python3 build.py --all --approve-cube all
```

单目标可用 `python3 build.py --target p67-3.101.043 --approve-cube all`；
`python3 build.py --approve-cube --all` 是全目标的简写。
输出为 `dist/<target>/cube-intake/chaos-installer.bin` 与同目录业务 `.cube` 包。
这些包同时装入安装器，安装后随 Core 加载默认启用。手动关闭的模块会记住选择，重启后保持关闭。
在 Core 首页右上角「更多 → 插件管理」查看全部已登记模块并开关；从详情可进入已启用的插件页面。
组件库作为Core强制依赖编译，不生成独立Cube包。

| 机型 | Target | 验证状态 |
|---|---|---|
| Xiaomi Smart Band 10 Pro / P67 | `p67-3.101.043` | 主机、静态检查通过；此前入口修复有实机反馈 |
| Xiaomi Smart Band 9 Pro / N67 | `n67-3.1.190` | 主机、静态检查通过；分阶段加载器为内部实验，真机未测 |
| Redmi Watch 6 / P65 | `p65-3.100.031` | Full / Little 已通过发布校验和 Connect ARM 模拟，整机待测 |

### 使用 AstroBox V5 连接

上表三个精确目标的 Full 和 Little 均内置 [ChaosConnect 插件支持](plugin-docs/astrobox-v5.md)。在设备端更新 Core 并启用 ChaosConnect，在 AstroBox 中连接设备后打开 Chaos Connect 插件（1.1.0 或更新版本）。单设备自动握手，首次在设备「插件权限」中核对八位标识并按需授权。重启后需重新开启 Connect。实际蓝牙连接待真机验证。

### Redmi Watch 6 手动注入（早期单页版）

使用完整 OTA 构建，复核时传入同一 OTA 解出的 AP。主机需要 Rust 的
`thumbv8m.main-none-eabi` 目标、ld.lld、Python 的 pyelftools、Capstone、Unicorn 和 Lua。

```sh
python3 build.py --target p65-3.100.031 --manual-core /path/to/miwear.watch.p65_v3.100.031_full_29136140.bin
python3 tests/verify_p65_manual.py /path/to/vela_ap.bin --lua lua
```

安装包在 `dist/p65-3.100.031/manual/chaos-installer.bin`，同目录有 `chaos_core.ko`
和 `build-report.json`。手动版 1.0.1 与下方预览版共用表盘 ID `990000000065`，
按升级安装会替换预览。打开安装器点「注入 Chaos」，等待注册回执，再从应用列表打开
Chaos 核对 Core 版本、机型和固件。失败时查看「注入日志」。模块已驻留时须重启后再试。

本版主页已经接入共享 `rw6_core_home` 组件，按 P65 设计显示头部、CPU、内存、存储和工具行。
本版只注册启动器和一个主页。重启后需要重新手动注入。尚未接入设置入口、自动启动、
Cube 和 ChaosConnect，暂不参加 `--all` 或常规 `--core` 构建。

### Redmi Watch 6 界面预览

使用对应版本的完整 OTA 生成预览。构建器会核对 OTA 和 AP 的 SHA-256、机型、版本及构建标识。

```sh
python3 build.py --target p65-3.100.031 --ui-baseline /path/to/miwear.watch.p65_v3.100.031_full_29136140.bin
python3 tests/verify_p65_preview.py --lua lua
```

输出为 `dist/p65-3.100.031/chaos-ui.bin` 和 `ui-report.json`。预览与 10 Pro 共用 Lua 页面和控件，
可查看主页、设置、日志和重置页。开关和重置仅影响预览内存，不写入设备设置。包内没有 Core 或 Cube。
验证脚本使用本机 Lua 和模拟 LVGL 操作包内脚本。原生进度与复核命令见 [RW6 ABI 记录](firmwares/p65-3.100.031/abi/runtime.md)。

## 当前实现

P0 文档与功能基线已建立；P1 已有 Core、精确目标配置、构建链及安装测试包。当前包含原生应用注册、主页与页面生命周期、资源指标采样，以及设置入口注入代码。注入卡死已定位并修正为 ARM 内存辅助函数递归问题；ARM 指令测试通过，用户已真机确认开启设置注入后正常、设置入口可打开。

Core 全量编译（已开放原生构建的目标）：

```sh
python3 build.py --all
```

Core 使用共享组件库。资源监测和文件管理均作为独立 Cube 功能包构建。

- `modules/Chaos-UI-Components`：由宿主提供 Backend 的原生 UI 组件。
- `modules/Chaos-Module-ResourceMonitor`：启用后提供首页的 CPU、内存与存储读数。构建方法见 [模块说明](modules/Chaos-Module-ResourceMonitor/README.md)。

业务子仓 `Chaos-Module-FileManagement` 通过 ABI 2 独立构建。文件管理在插件管理中提供 `/data` 的八项分页与刷新，旧宿主仍可显示诊断预览。组件开发示例使用独立 Chaos-Example-Module 仓库，HelloWorld 已从本项目删除。P2 探针已在 P67 模拟环境里用原厂加载器验证两个模块。N67 已用现有分阶段后端支持独立模块，并与 P67 共用 SDK、投递和启停流程；两目标均通过编译产物的 ARM 模拟检查。动态模块的手环验收和完整恢复进度见 [ROADMAP.md](ROADMAP.md)。

### 小米手环 10 Pro 3.101.043 与 Android 配对

使用同一批发布产物中的完整安装器和 [Android 同步器](https://github.com/Chaos-Module/Chaos-Android-Sync) 2.0.0+21。若旧 Core 仍在运行，按安装器的更新提示重启后再测。

1. 打开手环上的 Chaos，点首页右上角「⋯」，进入「更多 → ChaosConnect → 启用」。等待显示「等待手机连接」。
2. 在同步器「设备」页选择已配对的手环。首次使用经典蓝牙配对时，先在手环点「允许发现 60 秒」，再用同步器搜索并按系统提示配对。可提前停止发现。
3. 保持手环连接页可见，在手环上选择「仅查看模块状态」「允许投递模块」「下载截图与录屏」或「拒绝连接」。每次授权只对当前连接有效。要更换权限，在手机上点「重新连接并更改权限」。
4. 连接后可在手机上测速。投递权限可用于管理已获 Core 批准的 Cube。媒体权限仅允许浏览和下载限定范围内的截图与录屏。

注入成功表示 Core 已注册。每个 Cube 在生效前仍须通过原生校验。请分别记录注入耗时、模块就绪时间和实际蓝牙测速结果。

## 获取与构建

```sh
git clone --recurse-submodules https://github.com/Chaos-Module/Chaos-Module-Core.git
cd Chaos-Module-Core
```

依赖 Python 3.11+、Rust 1.99.0、`thumbv8m.main-none-eabi` 标准库和 PATH 中的 `ld.lld`。P67 3.101.043 的 Core 预链接和 Release 需要 `pyelftools`。使用仓库固定版本创建主机构建环境：

```sh
python3 -m venv .venv
.venv/bin/python -m pip install -r requirements-build.txt
.venv/bin/python build.py --target p67-3.101.043 release
```

缺少依赖时，Release 会在编译 Cube 之前给出安装提示。找到 `llvm-objcopy` 时，构建器会移除冗余符号并复核加载段。Rust 版本及目标见 `rust-toolchain.toml`。

```sh
python3 build.py --list-targets
python3 build.py --all
python3 build.py --target p67-3.101.043
python3 build.py --target p67-3.101.043 --core
python3 build.py --target n67-3.1.190
```

完整构建输出 `dist/p67-3.101.043/chaos_core.{elf,ko}`、`chaos-installer.bin`、资源和 `build-report.json`。`--all` 自动发现 `firmwares/*/profile.toml`，跳过原生 ABI 待核验的目标，依次构建已开放的目标，安装包分别位于 `dist/<target>/chaos-installer.bin`；某个目标失败即停止并返回失败。`--all`、`--target`、`--list-targets` 互斥。`--core` 只生成 Core 及构建报告；`--clean` 只清理已开放原生构建的目标，`--all --clean` 清理全部已开放原生构建的目标但不构建，附加 `--core` 则清理后构建 Core。普通构建使用仓库内已提交的资源，不依赖 `Research/` 或本地设计稿。`--regen-assets` 才需要 `design/Chaos/` 与 Pillow。

N67 对应输出在 `dist/n67-3.1.190/`，默认安装包同名 `chaos-installer.bin`。还需要带 ARM 后端的 Clang/LLD（本轮为 Homebrew LLVM 23.1.0）。N67 原厂 NSH 没有 insmod/rmmod，因此参考 MC 的加载行为独立实现 Lua 持有缓冲与两级原生加载，不执行 p67 KO 安装命令；`chaos_core.ko` 仅为中间检查产物，实际加载 `chaos_core.n67b`。构建报告记录源码 Commit、工具链、AP 身份与各载荷摘要。

两目标共用组件、主页、更多、关于和业务源码；N67 适配 LVGL8 结构、样式、字体及事件，现有图片逐像素无损转换为 v8 格式。固件地址不进入业务子仓，绑定与 Cargo 缓存按目标隔离。未知后端、错误 UI ABI 或 AP 身份拒绝构建。

组织成员可递归获取开发中的私有模块。默认 `--all` 或 `--target` 生成内置 Cube 宿主的 Core 安装包。默认批准目录为空，业务功能由各仓库单独构建成 `.cube`，经对应构建批准后安装及运行。

## Cube 功能开发

在独立仓库中开发原生功能包，使用 [Cube 开发指南](https://github.com/Chaos-Module/Cube/blob/main/docs/DEVELOPMENT.md) 了解 `.cube` 格式和模块 ABI。当前 Core 联调目标为 P67 `3.101.043` 和 N67 `3.1.190`，包须针对对应固件构建。

可在电脑上检查现有模块包的目标、ABI、内容摘要及 ARM ELF 结构。检查输出用于确认后续投递的文件身份，设备导入和运行按路线图单独验收。

```sh
python3 build.py --target p67-3.101.043 --check-cube file_management.cube
```

使用 `--approve-cube file_management.cube` 将已审查的业务包加入对应固件的批准目录。产物位于
`dist/<target>/cube-intake/`。请使用产物目录里的 `.cube`。N67 的联调构建会在归档中加入
由目标 ELF 生成的 `module.n67b`，因此发布包的摘要会更新。包先上传到临时文件，传完后重命名到构建报告
`cube_intake.packages[].inbox` 指定的路径。后台核对整包长度及 SHA-256，写入并回读暂存文件，
然后发布已验证包。状态文件路径见同一报告，`verified` 表示接收成功。

接收成功后，可在 `cube_intake.packages[].load_request` 指定的路径创建空文件，显式请求
Core 重新校验并激活模块。P67 使用原厂 `insmod`，N67 使用本目标的重定位器。在 `disable_request` 创建空文件可停用。
`waiting_ui` 表示请求已排队，界面线程恢复后会接着处理。发送端可保留请求并继续读取状态。
`load_result` 中的 `active` 表示激活完成。`disabled` 表示停用完成且部署文件已清除，设置和
用户数据会保留。外部包缺少有效部署时启用返回 `delivery_required`。
手环「更多 → 模块管理」只列出有部署的模块，详情页用共享开关启停，关闭只停用回调并保留
已校验部署，同一开关可再次开启而不需要手机重投；「删除部署文件，释放空间」在共享的
Figma 删除页确认，删除后模块从列表消失，被删除或未部署的模块不会留下占位行。
`--approve-cube all` 的包随安装器部署为 `cube-<id>.cube` 资产，首次加载默认启用；
删除后再装需要重新投递 `.cube`。启用后可从
手环 Chaos 首页的「更多 → 工具」打开文件管理，浏览目录并查看文本、HEX、PNG/JPEG/BMP图片，或确认删除普通文件。0.5.0两目标ARM验证和功能边界见 [文件查看与删除](plugin-docs/file-tools.md)。此前P67目录与预览已在Mirage验证，
N67 已通过 ARM 模拟。整机 N67、手机投递和实机继续按 [路线图](ROADMAP.md) 验收。

支持原生 Cube 的 Android 同步器通过「设备 → 管理模块」连接该目录，可批量查询、导入 `.cube`、启用与停用。同步器只在收到本次请求的设备确认后更新结果。带编号的文件通道约定见 [架构文档](ARCHITECTURE.md#p4-原生-cube-投递约定)，P67 模拟器验证和蓝牙进度见 [路线图](ROADMAP.md)。

迁移验证可用 `--p2-probe` 复现旧 Core 插件行为，相关命令留在 [旧版插件实验文档](plugin-docs/README.md)。
现行界面、默认启用、配置及恢复规则见 [Cube 插件管理](plugin-docs/cube-management.md)。

## 主机检查

```sh
python3 tests/run_native_checks.py
luac -p loader/watchface/loader.lua
lua tests/run_loader.lua dist/p67-3.101.043/assets dist/p67-3.101.043/loader.lua 2.0.0
lua tests/loader_updates.lua dist/p67-3.101.043
```

Rust/文件系统/固件调用及 Lua LVGL 部分由主机桩替代；通过这些检查不代表设备验收通过。`tests/verify_artifacts.py` 的整页像素比对还需要本地设计稿。

ARM 构建会检查内存辅助函数的调用图，拒绝递归陷阱。可选的指令级检查需要主机依赖 `pyelftools==0.32`、`unicorn==2.1.4`，构建后运行：

```sh
python3 tests/run_arm_memory_checks.py dist/p67-3.101.043/chaos_core.elf
python3 tests/run_n67_memory_checks.py /path/to/exact/n67/vela_ap.bin
```

N67 另有 `lua tests/loader_updates.lua dist/n67-3.1.190`、`lua tests/n67_backend.lua dist/n67-3.1.190/assets/n67_backend.bin` 和 `lua tests/n67_workspace.lua`。`tests/run_n67_core_checks.py <精确AP路径>` 执行实际 ARM stage/Core 指令，固件服务、MPU、缓存和显示均为模型边界；不代表真机执行通过。

当前设置诊断包会在 `/data/chaos/settings.trace` 保存最后一个首次经过的阶段；Rust panic 会写 `/data/chaos/panic.state`。阶段写入有次数上限，避免重试时反复写闪存。卡死时 NSH 仍能响应，可读取这两个文件定位，见 ROADMAP 的诊断记录。

## 设计与来源

P67 的「更多」页通过 [Chaos-UI-Components](https://github.com/Chaos-Module/Chaos-UI-Components) 组合导航卡。组件库位于 `modules/Chaos-UI-Components`，通过 Git 子模块固定版本，编译时由宿主提供后端。ChaosConnect 和模块管理由 Core 提供，业务功能由各自的 Cube 提供。

新页面与公共组件已完成主机/ARM静态检查，实机显示、滚动及返回仍待验收。已有“注入正常、设置入口可打开”的设备反馈只适用于先前入口修复，不自动覆盖本次新增页面。

依赖方向和 ABI/加载门禁见 [ARCHITECTURE.md](ARCHITECTURE.md)，完整开发约束见 [AGENTS.md](AGENTS.md)。旧功能基线、来源及许可边界分别维护在 [FEATURE-PARITY.md](FEATURE-PARITY.md)、[REFERENCES.md](REFERENCES.md)、[PROVENANCE.md](PROVENANCE.md)。

主仓库与官方模块使用 [Apache-2.0](LICENSE)。研究资料中的 AGPL 实现、专有固件和来源未确认的资源不因此获得再分发授权；`Research/` 与本地设计资料保持只读、忽略，不参与正式构建。

## 更新与自启动

P67 的 Chaos 2.0.0 安装器沿用 1.2.7 Alpha 的表盘 ID，容器版本保持在固件已验证的 `0x0001xxxx` 家族内，当前为 `0x0001020B`（1.2.11），可覆盖 1.2.7 Alpha 和 1.2.8 至 1.2.10 的过渡安装器。设备接受的都是这一家族（旧 Chaos 发布包 `0x00010207`、p67 第三方图标包安装器全部为 `0x00010100`）；`0x00020000`（2.0.0）曾被设备拒绝，只能强制加载，故不再使用。容器版本与 Core「关于」页的 2.0.0 独立，后续表盘安装包继续在该家族内递增。

从 1.2.7 Alpha 更新并曾开启自启动时，覆盖表盘后打开「注入设置 → 自启动 → 取消注册自启动」。安装器会识别多个旧版片段，并把原文件移到 `/data/chaos/.autorun-chaos.sh.bak`。已有备份时另存编号文件。片段若无法识别，需留在同一页面，按提示在 15 秒内再点一次「取消注册」才能备份。到自启动管理器应用或重建，再返回新版安装器。需要系统设置入口时开启「注入到设置」，然后点「更新模块」。若显示「已更新，请重启」，重启后回到新版安装器手动注入。升级保留旧版用户文件、配置和资源。


安装新版表盘后，Core 已驻留时主按钮显示“更新模块”。点击后校验完整载荷、部署独立资源目录，再以临时文件回读和重命名提交 KO，显示“已更新，请重启”。配置默认保留，设备重启后切换到新 Core。更新失败保留原 KO 与原资源。

自启动设置第一张卡“注册自启动”，第二张卡“取消注册自启动”；重复注册保持幂等。先安装用户指定的MIBAND10PRO-AUTORUN管理器，并先成功注入或更新本包，即可注册自己的启动片段。注册只写片段，不在按钮回调中执行开机命令；`persistent_autoload=false`记录开机尚未完成真机验证，不再禁用注册功能。只注册`/data/rc.d/chaos.sh`；不创建`rc.d`、不改`/data/rc`、管理器总闸或flash。已有同名片段时，先取消旧版注册。识别失败时先提示确认，换页、超时或片段变化会取消确认。注册或撤销后到管理器点击“应用／重建自启动”。片段存在只表示已注册，开机执行及防砖恢复须另做实机验收。

上段注册协议适用于 P67。N67 已移除 rc.d 自启动入口和页面，设置页仍只保留注入开关、清除重置与日志；构建报告仍为 `autostart_registration=unsupported`（指 rc.d 片段），安装包不包含 `loader_autostart.bin`。N67 改用 loader 级开机注入：loader 作为常驻表盘启动后，在“注册到启动器”开启且 `/data/chaos/boot-inject.cfg` 为 1 时，等 UI 就绪后自动执行一次已部署 Core 的注入；该配置由部署步骤随 `launcher.cfg` 写入。它不经过 rc.d 或 insmod，不提供注册/撤销页面，且若重启后前台不是 loader 表盘则不会触发。当前仅在 MiBand Studio QEMU 验证，真机重启和表盘切换后的行为、缓存一致性、MPU 并发、解释器销毁与显示仍未验证，详见 [目标证据](firmwares/n67-3.1.190/abi/runtime.md)。本轮未冻结动态模块后端，也未通过持久化发布门禁。

Core入口在所有固件API之前只校验目标版本：P67要求`3.101.043`，N67要求`3.1.190`，均不比较Build。Lua每次打开安装器只检测一次版本。资源目录逐层创建，已存在不算失败，以实际资源写入结果报告错误。版本不匹配时不初始化。表盘读不到驻留状态时不重复加载。点击“清除重置”后，左上返回取消，右上红色垃圾桶确认。确认后，P67 先撤销自己的启动片段，遇到未知片段会停止并提示处理。安装器随后递归删除整个 `/data/chaos`，包括目录本身、Core、全部资源、配置及备份。取消不会写盘，失败后须重新确认。已驻留的 Core 不会热卸载，清除后请重启设备。再次打开安装器会重新创建目录。


2026-12-05主页统计区下方的“工具”分组只显示“更多”卡片，打开独立工具更多页，顶部标题为“更多”，内容区新增“工具”分组标题；“文件管理”卡片位于分组标题下方，按本次约定只显示入口、暂不跳转。主页右上角入口继续打开Core更多页。新增元素全部调用共享UI组件库，缺组件先补库的规则已写入主仓和组件子仓AGENTS。两目标构建和主机检查通过，真机显示/滚动待复测。
