# 来源、许可与独立实现记录

更新：2026-12-04；范围仅 P0。Apache-2.0 适用于本项目新写的内容，不重新授权研究副本、固件、图稿或上游第三方材料。参考身份固定在 [REFERENCES.md](REFERENCES.md)。

## 当前纳入仓库的内容

| 组件 | 来源 / 证据 | 许可与使用方式 | 授权与状态 |
|---|---|---|---|
| 开发规范 `AGENTS.md` | 用户提供的根文件，原内容保留，仅规范文件名大小写 | 项目开发约束；与根 LICENSE 一起管理 | 已按用户要求入库，不引入参考项目实现 |
| `LICENSE` | Apache 官方 `https://www.apache.org/licenses/LICENSE-2.0.txt` | Apache-2.0 官方文本原样保存 | 用于新项目；不更改第三方原声明 |
| `.gitignore`、README、架构与路线文档 | 本次依据用户需求独立编写 | Apache-2.0 | 已纳入；无运行时代码 |
| 研究与功能台账 | 固定 R-CHAOS 等输入的接口事实、菜单索引、边界及证据定位；本次重新组织撰写 | Apache-2.0（本项目新增文字）；上游名称/协议值/路径仅用于识别事实 | 不是旧源码或文档的逐段翻译；没有复制脚本、函数、UI、资源及链接器实现 |

当前无业务模块、依赖源码或二进制发布产物；无需建立第三方 NOTICE。引入组件时重新审查其逐文件许可、NOTICE 与再分发义务，保留原声明；不能只改根 LICENSE。

2026-12-05 Cube 迁移采用 [Cube 宿主及 C SDK](https://github.com/Chaos-Module/Cube/tree/59501b3) 的公开 ABI，Cube 保留其 AGPL-3.0-only 和来源声明。Apache-2.0 文件管理子仓只提交独立业务源码，Cube 入口和构建脚本从 Cube 仓构建时引用。Core 两个默认包均单独构建。P67 联调产物含 Cube 入口，公开发布须连同对应源码和构建说明履行 Cube 的分发义务。

资源监测 0.2.0 沿用 Apache-2.0 子仓中的解析器。Core 资源采样扩展、P67 注册适配器和 Rust 包构建工具按公开 CBA1、CBR1、CBM1 的字段约定独立实现。P67 系统调用取自 Core 已登记的精确目标绑定，N67 使用既有宿主重定位。模块图标由子仓脚本生成。开发时核对过 Cube SDK 头与入口行为，未采用其构建脚本、入口源码或图标。

ChaosConnect Core 会话依据 Android 同步器 `315dcad` 中的 CCN1 客户端、帧字段和兼容测试向量独立编写。旧仓 Android 协议说明 `ba1998e24c27f7bc0d8aa987b804bcca470347a2` 用于核对设备载波和授权行为。蓝牙接口研究参考 Android 文档与 openvela 公开 SPP 声明，当前提交仅接入 Cube 侧文件映射与 Rust 协议测试。

## 只读研究输入与禁止导入项

| 组件 / 输入 | 许可证据 | 当前使用方式 | 再利用决定 / 待办 |
|---|---|---|---|
| R-CHAOS supervisor、module、installer、tools、bridge、network、UI | 根 `LICENSE` 为 AGPL-3.0 文本；具体文件与依赖有额外来源 | 阅读行为、接口、配置、安装恢复和构建约束；不编译、不导入 | 无兼容许可及必要权利人授权时禁止复制、翻译、机械改写；逐文件例外尚未批准 |
| 旧 Chaos `supervisor/corona_vendor` | 目录 LICENSE 为 AGPL-3.0；旧关于页也列有 Corona / TUNMODULE / SysPatch 来源 | 仅确认功能与来源风险 | 模糊、资源 Hook、原生注册、Loader、Lua 容器和构建后处理均需独立实现与专门审查 |
| 旧 Chaos `settings_entry` / Shell++兼容帧 | `supervisor/src/settings_entry.rs:1` 自述移植自Shell++；`ipc.rs`接收相关兼容请求；独立来源与许可未登记 | 读取入口与兼容行为，未采用实现 | 必须补Shell++原仓库、版本与权利；不能因外层旧Chaos有LICENSE就转为Apache |
| 旧 Chaos s541/RW6/RW7图形与拼音数据 | `docs/S541-LAUNCHER.md`列其他项目及固件资源来源；`keyboard.rs`使用离线生成表 | 记录功能与来源风险，未导入素材/数据 | 视觉可独立绘制；旧资源、字体、拼音表分别审查，不能把图片/生成表视作无许可约束 |
| 旧 Chaos lwIP | `supervisor/network/third_party/lwip/COPYING` 中的宽松条件及各文件头待逐项审查 | 只读许可；未引入 | 不从混合 fork 直接搬运；如有实际需要，登记独立上游、版本、修改史及声明后再审 |
| 旧 Chaos TinyPAN | `supervisor/network/third_party/tinypan/LICENSE` 为 MIT | 只读许可；未引入 | MIT 不覆盖旧项目的网络 glue/固件绑定；以后按独立组件审查 |
| R-CANOPUS 框架与接口 | 根 LICENSE 与 README：AGPL-3.0-only，有限模块豁免 | 阅读架构/目标/加载/生命周期文档及许可 | 豁免不视为将框架、SDK、模板或 Lua 实现变更为 Apache-2.0 的授权；无代码导入 |
| R-MINECRAFT | `THIRD_PARTY.md`、`LICENSE-Canopus-Lua.txt`、`migration-source.json`；未找到统一根 LICENSE | 阅读文档和来源记录；未导入实现与资源 | Bareiron 为 GPL-3.0；compiler-rt 带 LLVM exception；纹理、皮肤及 UI 资源另有许可。自有 C helper 来源仍需逐文件查明；禁止整仓复用 |
| R-P67-043 / R-P67-043-EXT / R-N67-190 | 专有固件，获取来源与再分发权未登记 | 读取目录及 AP 摘要，作为后续 ABI 研究身份 | 不入库、不发布，不将地址清单当作已批准 ABI |
| R-OTHER 文档 | 作者、URL、许可未登记；引用证据 JSON 未随附 | 读取事实与候选/pending 状态；登记内容哈希 | 不复制文档全文或地址表，不作为可调用绑定；待补原证据与许可 |
| R-DESIGN | 用户已有本地图稿；仅浏览研究授权 | P0 仅确认存在，未读取图稿内容 | 保留忽略；未来先查看最新 Figma+EX，未经授权不修改原稿、不分发资源 |

## 本次接触范围与隔离限制

本次研究和编写 P0 文档的是同一 Agent，已接触受限制实现，**不声称严格净室隔离**。

- R-CHAOS：README、docs 专项说明与许可证；读取页面注册表、主页/设置/应用/表盘/美化/关于/连接/截图等菜单及处理分支；检查配置、生命周期、IPC、桥接协议、远程控制目录、HTTP 路由和安装器的相关实现；扫描全部受版本管理文件路径与源码关键字。读取固定提交对象，排除工作树 `web_index.h` 的本地修改。后续扩展接触：p65/RW6的README、STATUS及主实现的渲染/事件/日志/震动/文件残留；`chaos-fetch`与capatch文档；桥接的安装/终端include和HTTP服务/前端路由；原生API封装的部分结构/调用注释；Shell++设置请求兼容路径。已扫描174个相关源码文本，不把这些实现作为未来代码模板。
- R-CANOPUS：README、LICENSE、目标编写、安全模型、外部模块迁移、IO 安装和进度文档。未采用其 SDK、模板、Manager、Loader 或其他实现。
- R-MINECRAFT：README、THIRD_PARTY.md、migration-source.json 和许可路径清单；未采用游戏源码、Lua 安装器、资源或发行包。
- 固件：P0 仅算 AP 摘要、比对副本，不恢复地址、不执行机器码、不产生绑定。R-OTHER 为二手接口线索，尚未独立复现。

后续实现先从功能台账与独立验证事实建立输入输出规格、错误与资源释放用例。高风险 Loader、原生注册/Hook、段与重定位处理、Lua 安装、模糊引擎安排未读原实现的独立实现者及许可审查，明确记录人员/Agent 接触边界与审查结果；未具备隔离条件时如实标注并保留再利用门禁，不把 AI 改写当作许可转换。

## 新组件登记要求

每个实际引入的组件追加：组件与仓库、精确 Commit/版本、原始 URL、逐文件许可证及版权、修改内容、使用方式（研究/链接/复制/资源）、可复核证据、授权状态与审查者。未知来源或冲突项保持不进入构建/发布。证据可公开索引与摘要，私人路径/凭据留在忽略的 `.local/`，原始资料继续保留只读。

## 阶段一新增组件（2026-12-04）

| 组件 | 来源 | 使用方式 | 授权 / 边界 |
|---|---|---|---|
| `loader/watchface/assets/*.bin`、`preview.png` | 由用户现有设计稿 `design/Chaos/*.png` 在主机侧编码生成（`toolchain/imagegen.py`、`toolchain/assets.py`） | 作为构建输入随仓库提交 | 设计稿为用户资产，再分发授权未单独登记；本仓库仅内部使用，不随发行包对外分发前需用户确认 |
| `loader/watchface/assets/chaos_icon.bin` | 由 `toolchain/assets.py::generate_app_icon` 程序化绘制 | 构建输入 | 自行生成，无第三方来源 |
| `firmwares/p67-3.101.043/symbols/*.toml` | 目标固件符号证据（经 Canopus p67-3.101.043 证据库交叉核对，地址为该固件可调用地址） | 生成绑定常量 | 地址是事实性接口数据，非实现代码；每条标注 proven/static，未验证项不得宣称已通真机 |
| `toolchain/module.ld`、`toolchain/imagegen.py`、`installer/package.py` | 独立编写 | 构建链 | 格式事实（ELF 段、LVGL v9 bin、`0x1234A55A` 容器）来自固件与现有产物的结构分析，实现为本仓库自写，未复制参考项目代码 |
| `loader/watchface/loader.lua` | 独立编写 UI 与页面；部署原语（分块复制、回读校验、协程分拍、日志上限、语言探测）沿用旧 Chaos 安装器的既有逻辑 | 运行时脚本 | 旧 Chaos 为 AGPL-3.0；当前为各阶段持续改写中的中间状态，**发布前须将沿用部分改写为本仓库独立实现或取得授权**，此项为明确未完成义务 |

## 子仓库登记

| 仓库 | 位置 | 许可 | 远端 | 状态 |
|---|---|---|---|---|
| Chaos-Module-ResourceMonitor | `modules/Chaos-Module-ResourceMonitor`（submodule，gitlink `f128583` 起点） | Apache-2.0 | **本地路径** `~/Projects/Chaos-Module-ResourceMonitor` | 需真实远端才能对外递归克隆；未获授权前不推送 |
| Chaos-Module-HelloWorld | `modules/Chaos-Module-HelloWorld`，`32452ff` | Apache-2.0 | [Chaos-Module/Chaos-Module-HelloWorld](https://github.com/Chaos-Module/Chaos-Module-HelloWorld) | Cube 开发参考和 ABI 样例，开发期间私有 |
| Chaos-Module-FileManagement | `modules/Chaos-Module-FileManagement`，`6e28a14` | Apache-2.0 | [Chaos-Module/Chaos-Module-FileManagement](https://github.com/Chaos-Module/Chaos-Module-FileManagement) | 独立实现，依据功能台账和新版 SDK，开发期间私有 |

## P2 原生加载与目录读取

本地精确 AP 用于核验任务属性布局、原厂加载器返回的模块记录、目录流布局和关闭契约。测试在模拟 VFS 和调度环境运行原厂加载指令，原始 AP 不随源码或产物分发。目录类型取值和结束条件以 [OpenVela NuttX `dirent.h`](https://github.com/open-vela/nuttx/blob/9eb6537886a576edf35402e72a410de4ec570b8c/include/dirent.h) 与 [VFS 目录读取](https://github.com/open-vela/nuttx/blob/9eb6537886a576edf35402e72a410de4ec570b8c/fs/vfs/fs_dir.c) 交叉核对。只登记协议事实，目录 SDK、实现和测试由本项目独立编写。

实验构建链接 [RustCrypto `sha2` 0.10.9](https://crates.io/crates/sha2)，原许可为 MIT 或 Apache-2.0，依赖及校验和锁定在 `Cargo.lock`。用于实验模块文件的 SHA-256 比对。正式发行前应随包核验附带许可声明。

## 2026-12-04 设置入口 / 空白主页修复

新增修改为本项目错误契约的纠正和预检/重试实现，未复制、翻译或机械改写旧项目函数、脚本、UI、资源或链接器。研究 Agent 接触旧 Chaos `settings_entry.rs`、`ipc.rs`、`ui.rs`、`fw_api/glass.rs` 的局部实现并搜索 gfx/sys 等接口索引；因此不声称严格净室。Canopus 仅读取下列两份图片符号记录的接口事实。本次独立审查 Agent 未读取上述旧实现，直接从精确 AP 核实注册、生命周期、图片调用规范和设置表，再复核修改及主机测试。

Research 副本无自身 Git 元数据，本次以实际文件 SHA-256 标识接触输入，不能据向上查找到的主仓 HEAD 冒称旧版 Commit：

| 研究输入（相对其 Research 仓库副本） | SHA-256 |
|---|---|
| Chaos-Module `supervisor/src/settings_entry.rs` | `231c39ef608490286fd2cf82fc9759e4919128388ae197212ddf17ed29470dd8` |
| Chaos-Module `supervisor/src/ipc.rs` | `f5bfa336dffd265f98d77bc90812fa2798a668efede16af7876a3e466409ebdb` |
| Chaos-Module `supervisor/src/ui.rs` | `a53eedb36215e6111df0f3fc57e1d32115eb317522b6efd0cd890214695aa971` |
| Chaos-Module `supervisor/src/fw_api/glass.rs` | `507b0ec4b17e3241d9c67bc1024c736aaedded604c0ffd28abae738e6dd922d4` |
| Canopus `targets/xiaomi-band-10-pro-3.101.043/symbols/xiaomi-band-10-pro-3.101.043.ui.lv_image_create.json` | `14a5bff72b3ba72ed7127929a9525fc38e5871a096946fa1611152939fe23a3f` |
| 同目录 `xiaomi-band-10-pro-3.101.043.ui.lv_image_set_src.json` | `b541b92e59ff5e3be46ced321119f27b5e994d7e19b362949c7490be99266270` |

原始 AP 未再分发；只记录事实性接口、指纹与证据位置。已存在的 Loader 部署逻辑及 logo/设计资源许可待办不因本次修复而获得授权，仍不是正式对外发行包。

## 2026-12-04：设置卡死诊断及相关代码检查

本轮对 R-P67-043-PUBLIC 的分卷、完整 ZIP 及 AP 逐层核对 SHA-256，仅从 AP 读取指令、原始十字表和 procfs 字符串，用于独立核验调用约定与状态读取事实。来源 Commit 及完整 AP 摘要见 REFERENCES。本轮未读入旧 Chaos 或 Canopus 的设置 Hook 实现；仅浏览其公开目录/符号索引。没有复制、翻译或机械改写其代码，没有把原厂固件打进新安装包。

设置阶段记录、清理目标校验、Core-only 构建修正、内存函数签名修正、procfs 驻留检测及构建缓存改动均为本仓库独立编写。Capstone 5.0.6 与 pyelftools 0.32 仅安装于工作区外置审计环境，不是产品依赖。既有设计资源、Lua 部署逻辑及发布许可待办保持原有边界；本轮主机检查不代替真机验收。

ARM 内存辅助函数递归根因直接来自本项目原版 ELF 的符号与重定位数据，不依赖参考项目实现。逐字节 helper、调用图检查、ELF 回归夹具和 ARM 检查脚本均独立编写。Unicorn 2.1.4 与 pyelftools 0.32 仅用于主机执行本项目编译产物，不进入设备包；没有执行或分发原厂 AP。

## 2026-12-04：原生软件设置与关于

本轮通过Figma只读读取主页2:3、软件设置2:80、关于2:112、逐层卡片/文字属性及原型连接；未修改Figma。用户随后明确要求不做ChaosConnect/应用图标且删除其卡片，并移除主页工具占位。本轮未读取旧Chaos/Canopus实现；独立审查者只读取新源码与精确AP，核实容器/样式/32与40字体/属性读取/字符串复制/47与48重定位事实，再审查页面静态描述符与生命周期。实现为本项目独立编写，仍不扩大整个项目的净室声明。

Figma导出原文件保存为assets/nav_back.png（节点2:119，SHA-256 045276fe285e6dad863cdf46a7fd55a0d79fe7919aea5ee50ea6b78559f405dd）和assets/about_logo.png（节点2:180，SHA-256 3c716b6a7dc0caefa5df940c46f5e7037df57d9bc7c93a253d6a8f1f7157919f）。返回图I8转换逐像素无损；96×96 logo为适配现有I8解码器，在#262626背景合成后转256色，最大单通道差8；未重画图标。参与者名单来自用户指定设计内容。设计资产的内部使用及既有对外再分发门禁不变，不擅自把资源重新授予Apache许可证。

主机ARM审计对Thumb MOVW/MOVT的补充依据ARM官方AAELF32的REL规则独立编写，只用于测试，不替换设备loader。原始AP不参与构建或再分发。pyelftools0.32/Unicorn2.1.4/Pillow只安装在临时主机验证环境，不进入设备产物。

## 2026-12-04：Core版本、设备机型与分钟时间

本轮读取用户指定本地课程表项目的p67目标profile/capabilities及ABI头，并检索其Device描述。Sync/Notification头包含旧Chaos/Canopus、AGPL来源声明；仅观察其存在，不复制头、地址或通信实现。型号修复使用本项目已有Device/Firmware profile独立生成元数据：只有运行时版本和完整Build均相符才回退登记机型，属性存在则优先保留实际值。研究输入身份见REFERENCES，不声称严格净室。版本模板渲染和UTC+8分钟时间格式为本项目独立实现；未改许可证、固件ABI或外部参考文件。

## 2026-12-04：更新与自启动适配

研究侧读取旧 Chaos 的 `docs/INSTALL.md`、安装器的更新/驻留判断与按钮逻辑，并接触 autorun 项目的 Chaos 安装器局部 rc/注册逻辑；其根/子目录许可未被重新授权。因此不声称严格净室。实际接触输入摘要和固定 autorun Commit 见 REFERENCES。manager 的 Apache-2.0 文档用于提取 rc.d 单片段、探针、幂等、纯命令、总闸及系统启动链所有权事实。

本仓库独立编写更新状态机、分块载荷校验、原子暂存提交、资源内容命名空间、片段所有权识别及模拟故障用例；未复制旧 AGPL 管线、设备命令帧、DQ IPC 或资源。当前 Core 没有旧 IPC 设备，启动片段只加载本项目 KO。资源目录通过构建元数据由 Core/Loader 共用，已有设计资源许可边界保持不变。研究资料未修改、复制入构建或提交。高风险 native 启动路径安排未读取上述受限实现的独立审查，实际结果见 ROADMAP。

精确 AP 的 Lua os 表、只读身份字符串及调用约定作为事实记录；没有把原始 AP 或原厂代码纳入发布包。Adler-32 仅用于检测载荷损坏，不能当作签名或可信来源验证；正式发行的可信包与恢复门禁仍未通过。


本轮后续只读检索Canopus的uv_mutex、font_reload_vg_dispatch、feature_manager_post_task/feature_runtime_post/feature_runtime_enqueue等符号元数据，用于定位候选接口；未读取对应实现、未采用候选绑定。独立审查直接从精确AP排除UIKit刷新、私有页面表、媒体/data_proxy状态队列作为通用UI投递。没有把上游UIKit头文件检索结果当作本固件ABI证据。

用户随后更新自启动Figma7:585：上卡“注册自启动”，下卡“取消注册自启动”。只读重新获取设计上下文，完整336×480 PNG导出到`loader/watchface/assets/loader_autostart.png`，SHA-256 `fc64b987803f6779909dac7fc0d83ef85b9aec5dc170689872584015612e71c6`，由现有遮罩/I8管线生成底图。只清时钟/状态动态区域，其余像素核对通过；未修改Figma或本地Research/设计原件。对应操作改为明确注册/撤销。注册的设备门禁仍关闭，不因图稿完成宣称自动启动可用。


用户随后要求采用旧Chaos的注册逻辑。此次依据已提取的“只投递rc.d启动片段、由管理器应用”行为恢复按钮，不复制或翻译旧AGPL实现，不改变项目许可证。实际修改为删除本项目上一轮附加的注册拒绝开关与测试脚本替换，沿用本项目已有原子文件写入、包校验和所有权检查。只读复核指定autorun的MODULE-STANDARD/REGISTER文档；未改外部参考、Figma或native绑定。开机验证状态与片段注册功能分别记录。


## 2026-12-04：Lua清除重置确认页

按用户最新设计只读读取Figma118:875及子节点118:882..894，导出原始336×480 PNG为`loader/watchface/assets/loader_reset.png`，SHA-256 `84571f687e14421b1f5ee0ce368c7379df1e270c05e7d7957b5310eae90d2121`。沿用本项目整页图片与动态时钟方案，I8资源仅清除时钟矩形，232色无损，非动态区域逐像素一致；未手绘替代图标、未修改Figma或Research。资源再分发许可边界保持既有记录。本轮未读取旧Chaos/Canopus实现；本项目独立编写确认状态与点击流程，未改native ABI或业务子仓。


2026-12-04后续在线重置修正为本项目独立实现。没有读取旧Chaos/Canopus实现；仅从精确AP与Apache-2.0 open-vela NSH文件命令源码核实ls输出事实，并只读观察autorun管理器原有ls捕获入口。本次保留现有Figma资源原样，未修改或重新导出设计。目录解析/固定临时目录清除/在线协程流程与主机故障用例均独立编写，没有导入外部源文件；不扩大此前资源许可或真机验证声明。


## 2026-12-04：N67 目标、共享组件与实验安装器

| 组件 | 来源与使用方式 | 许可 / 边界 |
|---|---|---|
| devices/n67、firmwares/n67-3.1.190 | 用户提供精确 AP 中的接口事实，MC/本地课程表 N67 元数据用于交叉核对，独立反汇编排除错误候选 | 原厂固件未修改、提交或打包；只登记地址/ABI/指纹，不导入原厂实现 |
| core/src/platform_lvgl8.rs、control_n67.rs、描述符 cfg | 本仓独立编写适配与线程边界，复用本仓页面/组件 | Apache-2.0；不复制 MC 的 style/event 桥接源码 |
| toolchain/n67_loader.py、loader/n67/* | 基于 ARM 规范、独立核实的 AP 事实和行为规格编写 ELF 计划/校验器、ROPI stages、Lua workspace/backend | Apache-2.0；只限内部实验，未冻结后端/包 ABI |
| v8 图片 | 从本仓已追踪的规范资源解码后无损转换 BGRA8888 | 沿用既有设计资源许可/内部使用边界；未采用 MC 资源或重画组件 |
| N67 tests/构建隔离 | 本仓独立编写，执行本项目产物；固件服务由明确模型替代 | 主机工具不随设备包发布，不能当作实机证据 |

研究侧主 Agent 接触 MC 的 prepare_n67_installer、installer_storage、style_map/style_bridge/event_bridge 和 AGPL canopus-loader main.lua 的局部内容，因此不声称严格净室。独立加载器实现者收到行为规格而未读取受限实现；独立 ABI/安全审查者只读精确 AP、元数据与本项目新源码/产物。审查发现并修正错误符号、MPU 对齐分配范围、原生清理临界区及 Lua 失败路径 holder 生命期，再复核通过。该分工不消除本仓此前 Lua/资源许可待办，未授予正式对外发行许可。

固定 MC HEAD `8cd91d814d468da954db3428a5b8f97ee58c1629`，下列为实际接触文件（相对参考仓库）的 SHA-256；原始实现未纳入构建或提交：

| 输入 | SHA-256 |
|---|---|
| targets/n67-3.1.190.json | a62dc02360c4e3cec9a9a7cb97e587f2318dd56187bfe5e2839266ff9c1baaf4 |
| targets/symbols/n67-3.1.190.json | be75444648a6f02f52e7912290e380b17a681ead249606be1d38837d3b40e6dc |
| ELF/platforms/n67/README.md | 1172cc1f15600b10a01fcbf092b08f5c90857c268e262d28d92defb999498b75 |
| ELF/scripts/prepare_n67_installer.py | 2aa09b3794b98248b3d3117b59b85df15c2483c727f8daebf6ef42add361e747 |
| ELF/platforms/n67/installer_storage.lua | 16df5cd0c25b097af8c8aa4c544237b2ab5f51a2814ddde066eda2004a4aec1c |
| ELF/platforms/n67/style_map.h | ee534cf6f174dc30154df954dbbe26e8231a1cc1e97bcefe7871632964fba9f8 |
| ELF/platforms/n67/style_bridge.c | a105f0169c9fd35fafd4b9cd558f3245ea2b5ba9d1067c15723ace6cb905c1b9 |
| ELF/platforms/n67/event_bridge.c | 4c9f240643f0cda3a59a60249ca6be15d4b1a3ff5295d0a6ef610b6b8adb3e88 |
| ELF/platforms/n67/canopus-loader/source-lock.json | 9134812dc3ceb0ee0ab2ce8d92928abf36917291728fdec5424394b5b4d09d4f |
| 同目录 watchfaces/canopus-installer-prod/xiaomi-band-9-pro/main.lua | 73e60840fd18255b04d631451723e2af52598641949cf8fbfe965b03ceb38451 |

缓存/MPU 接口采用精确 AP 事实；对其他固件加载器的 bitmap 并发尚不原子，解释器销毁及实际缓存一致性无设备结果。这是未完成设备门禁，不能据主机结果宣称可发布或多机型二进制复用。


## 2026-12-04：N67 UpVal 工作区修正

本轮没有读取 MC/Canopus/旧 Chaos 实现。根因依据本仓 acquire 的活动帧、用户真实报错与精确 AP 指令独立确认；工厂关闭与 tag+24 修正由本仓独立编写，未放宽布局/范围门禁。独立审查者复核了 AP 偏移与752892e实现，未发现新增正确性问题；此前固定 closed/tag+20 的模型不能证明设备兼容，此处明确纠正。

官方 Lua5.4.0 为 MIT，下载指纹见 REFERENCES；完整原包仅放在工作区外临时目录，用自身构建系统编译主机 liblua.a。新增 tests/n67_workspace_runtime.c 是本仓 Apache-2.0 的只读测试桥，使用官方头/API读取真实闭合状态/类型/长度，再显式规范化为目标地址；未把上游实现、头文件或库复制到仓库/设备包。旧实现与只修闭合的对照版本均在该VM复现拒绝；修复后强制GC与生命期检查通过。主机地址规范化不是设备执行证明，真机注入仍待用户复测。


2026-12-04目录失败修正与版本策略：未读取MC/Canopus/旧Chaos实现；依据用户截图与精确AP的cmd_mkdir/nsh_fullpath/strchr指令独立确认-p缺陷，公共Lua按目标使用固定路径普通mkdir，依实际文件暂存报告失败。运行时Build比较的删除由用户本轮直接授权，Lua/原生stage/Core一起修改，P67不变。独立审查eca4e41/66d8fb2通过；没有导入或修改外部实现、设计资源或原始固件。


2026-12-04 P67版本策略与目录部署修正：用户明确授权P67与N67一样只检测固件版本，本次以现有Profile策略生成Core、删除Lua Build比较及重复查询。目录部署依据本项目N67既有实现和P67用户错误反馈，改为固定路径逐层mkdir并以真实暂存判断结果。没有读取或复用旧Chaos/Canopus/MC实现，没有读取新固件资料、导入资源或修改Research；本轮未对P67的mkdir -p指令重新取证，不把N67固件缺陷直接断言为P67相同内部缺陷。原始三个N67未提交修复保持原样且未纳入本次提交。


## 2026-12-04：资源模块 N67 内存解析修复

本轮只读用户指定的精确N67 AP，重新核对摘要并独立反汇编meminfo输出、堆初始化和用户分配路径；未读取旧Chaos/Canopus/MC实现。依据这些接口事实，在Apache-2.0 ResourceMonitor子仓独立扩展NuttX文本解析，支持名称前置六数字列并保持原名称后置七数字列。没有复制固件机器码、原始输出/资源或受限实现到产品；测试中的容量、堆链及格式化结果均为合成输入，地址只用于主仓测试/目标证据，不进入业务模块。

固件探针执行实际procfs读/偏移指令；mallinfo统计源、snprintf及AP外ROM memcpy显式建模。编译模块与Core/UI服务模型一起验证采样发布、失效和恢复，不能据此宣称真机内存准确性已通过。原有三个N67未提交文件保留，不纳入本次提交；新测试复用已有ARM服务模型。没有修改Research或外部固件目录，没有远端推送。


## 2026-12-05：共享组件与主页工具入口

通过Figma官方只读接口查看主页及工具标题/卡片的结构、几何、样式和截图，以这些设计事实独立编写ActionCard、SectionHeading、ListSpacer原生组件。实现归Apache-2.0 UI组件子仓，Core只组合并传入内容和路由；未导入参考React代码、第三方实现或新图片资源，未写入Figma或修改原始设计。用户明确选择文件管理仅显示入口，并要求持续执行“缺组件先补组件库”的规则，已写入主仓和UI子仓AGENTS。没有远端推送。


2026-12-05 N67 Lua自启动入口移除：用户明确授权仅P67保留。Figma接口503后只读检查本地现有设计和已登记资源，沿现有Apache-2.0构建流水线对N67派生图做确定性裁行，未修改原设计、规范资源或引入新图形/字体/第三方代码。Lua只调整目标显示、路由坐标和N67重置的自启动片段访问，不新增另一套卡片实现。Core及两个子仓没有改动，没有远端推送。


2026-12-05工具页导航澄清：依据用户明确指定的主页工具更多→独立工具页→文件管理结构，独立增加页面描述符/路由和生命周期，沿用现有共享标题/卡片/留白组件。只读核对Figma2:80布局事实；PageContent按既有容器语义收口到Apache-2.0 UI库。未读取受限实现或新固件、未复制React输出或引入新资源，原设计未改，没有推送。


2026-12-05 N67 plugin support: reused this repository's Apache-2.0 bundle
materializer. Only MC targets/symbols/n67-3.1.190.json was read for candidate
interface facts; exact AP independently checked pthread, VFS, errno and lookup
flags before new bindings. No external implementation, firmware bytes or assets
were copied. Device execution remains unverified; see target runtime.md.

## 2026-12-05：P67 旧自启动片段迁移

从用户提供的 1.2.7 Alpha 表盘安装包验证旧安装器生成的标准启动片段，记录其长度和 SHA-256。
产品只使用这些指纹识别旧片段，旧版脚本文本、加载代码与资源均留在原安装包。主机测试可提供该片段作为本地输入，常规回归使用合成数据。

## 2026-12-05：补充旧插件测试包的自启动片段识别

读取用户工作区中 75 个 P67 安装包，按同一表盘 ID 与容器头筛选。主机从包中独立运行生成脚本文本的函数，采得六种实际输出，包括多个表盘版本同为 1.2.7 Alpha 的插件阶段包。产品仅记录去除文本传输格式差异后的长度与 SHA-256，未引入旧版脚本文本、旧代码或原始固件。公开回归使用合成输入，本地主机可附加原始样本。


2026-12-05 模块主页注册：基于本项目Apache-2.0 SDK/宿主独立追加有界C ABI卡片注册，
ResourceMonitor使用同仓业务解析器并自行提供标题/顺序/格式化。只读Figma7:689几何，
由Apache UI子仓实现通用HomeReadoutCard，无原图/图标导入。未读取、复制或改写Cube/
Canopus/旧Chaos实现，没有声称净室开发或改变许可证。原固件与Research保持原样。


2026-12-05 官方Cube全量构建：sdk/include/cube_plugin.h为本仓Core已实现CBA1宿主表、
目录/预览表及描述符的独立C声明，只包含接口事实、类型和常量；未读取、复制外部Cube SDK头或
工具实现。C模块链接本仓Apache-2.0 CBR1入口，Rust链接本仓SDK。默认共享图标由现有Chaos
图标做确定性90px格式转换，未引入新素材。子模块配方/源码固定gitlink，构建输出隔离在生成目录。
