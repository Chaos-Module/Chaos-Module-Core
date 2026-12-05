# 研究清单

登记日期：2026-12-04。所有本地位置相对项目根目录，外部私人路径仅保存在被忽略的 `.local/REFERENCES.original.md`（原清单逐字备份）。原清单中的 `/Research/...` 记法已核实为本项目 `Research/...`，不是操作系统根目录。

本清单记录研究输入，不构成代码、资源再分发授权或真机验证。`Research/` 默认只读、不参与正式构建、不入 Git。研究读取固定提交使用 `git -C Research/<repo> show <commit>:<path>`；不 checkout、不清理、不修改原仓库。功能证据见 [FEATURE-PARITY.md](FEATURE-PARITY.md)，许可与接触范围见 [PROVENANCE.md](PROVENANCE.md)。

## 项目与规范来源

| ID | 项目 / URL | 固定版本 / Commit | 类型 | 本地位置 | 许可 / 授权状态 | 本次用途与边界 |
|---|---|---|---|---|---|---|
| R-CHAOS | [旧 Chaos](https://github.com/WenHuaYiYang/Chaos-Module) | `b2dcd6b9315552d5becce52a2181cc322f8f9a51` | Module / Tool / Documentation | `Research/Chaos-Module/` | 根 LICENSE 为 AGPL-3.0；only/or-later 及逐文件例外需逐项审查；未取得 Apache 再利用授权 | 固定功能基线；研究 README、全部页面登记、菜单、配置、安装、IPC、远程路由、测试边界和构建约束；不导入实现 |
| R-CANOPUS | [Canopus](https://github.com/AstralSightStudios/Canopus) | `1c95d3c06b6bee38077a7de908e65da7334a1c9a` | Module / Tool / Documentation | `Research/Canopus/` | README 声明 AGPL-3.0-only 与有限模块豁免；豁免不是框架的 Apache 重授权 | 阅读 README、target-authoring、安全模型、外部模块迁移、IO 安装及进度；比较目标证据/加载/生命周期约束；不复用 SDK、模板、Manager 或 Loader |
| R-MINECRAFT | [Minecraft](https://github.com/ZXXHCJ/Minecraft) | `999109ae9fd0ed3387995310333d84d7880d29ac` | Module / Tool / Documentation | `Research/Minecraft/` | 未发现覆盖全仓的统一根 LICENSE；混合来源，见 THIRD_PARTY.md；含 GPL、AGPL Lua、Apache/LLVM exception 与未获开放许可资源 | 研究 README、THIRD_PARTY.md、migration-source.json 的平台/加载/许可边界；当前 README 是 q66 4.100.188，不作为 p67 可用性证据 |
| R-APACHE | [Apache License 2.0 官方文本](https://www.apache.org/licenses/LICENSE-2.0.txt) | Version 2.0, January 2004；2026-12-04 获取 | Documentation | `LICENSE` | 官方许可文本原样保留 | 新仓库 Apache-2.0 许可证；不替第三方材料变更许可 |

初始研究副本状态：R-CHAOS 有已跟踪本地改动 `supervisor/network/web/web_index.h`，本次功能基线只读提交对象；R-CANOPUS 工作树干净；R-MINECRAFT 有两个未跟踪 Python 缓存文件。均保持原状。以上为研究仓库，不是新项目业务 submodule；新项目没有远端、没有子仓库。

## 固件与本地文档

| ID | 项目 / URL | 版本 / 身份 | 类型 | 本地位置 | 许可 | 本次用途与核验状态 |
|---|---|---|---|---|---|---|
| R-P67-043 | Xiaomi p67 AP；原下载 URL 未登记 | `miwear.watch.p67tc_v3.101.043_full_a4ce8564`；AP SHA-256 见下 | Firmware | `Research/Firmware/10p-p67/3.101.043/miwear.watch.p67tc_v3.101.043_full_a4ce8564/vela_ap.bin` | 专有固件；未取得再分发授权 | 实际读取大小与 SHA-256；原清单外部 AP 与本地副本逐字节摘要一致；硬件/运行时身份、ABI 与设备加载尚未验证 |
| R-P67-043-EXT | p67 外部解包与逆向资料；URL 未登记 | 同名 3.101.043 目录；四份 AP 与 R-P67-043 摘要一致 | Firmware / Documentation | 外部目录，位置见本地原清单第二个 p67 路径 | 专有/来源混合，逐文件待审 | 只核验目录及 AP 身份；不迁移、不提交逆向数据库，不据目录名批准绑定 |
| R-N67-190 | Xiaomi n67 AP；原下载 URL 未登记 | `out190_miwear.watch.n67cn_v3.1.190_full_77174e6a`；AP SHA-256 见下 | Firmware | 外部目录，位置见本地原清单 n67 路径；AP 在 `extracted/data/ota/app/vela_ap.bin` | 专有固件；未取得再分发授权 | 已发现真实文件并计算摘要；仅第二目标候选，未核验硬件/ABI/加载方式，不授予兼容性 |
| R-OTHER | 本地导航与 Hook 文档；原发布 URL、作者及许可未登记 | 三份内容摘要见下；标题声明 p67 3.101.043 | Documentation | `Research/OtherDocs/`；原清单另有外部副本 | 来源与再分发许可待补 | 阅读导航/Hook 事实、候选与 pending 声明；证据 JSON 未随三份文档提供，不把表中地址提升为正式绑定 |
| R-DESIGN | 用户现有 Chaos 设计参考；Figma URL / 修订号未登记 | 未固定版本 | Documentation / Asset | 现存 `Chaos-Module/Chaos-Module.fig`、`Chaos-Module/Chaos/` | 未取得资源再分发授权；用户仅授权浏览研究 | 保留且忽略，不迁移到规划中的 `design/Chaos/`；P0 未读取图稿内容；P1 UI 前通过 Figma+EX 查看最新页面及组件 |

R-P67-043 AP：13,795,728 字节，SHA-256：

```text
519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec
```

该摘要与旧 Chaos 固定提交的 NSH / 截屏 / Android 研究文档所指 AP 相同，仅证明镜像内容相符；`10p` / `10pro` 命名不自动注册为本项目 Target 别名。项目首发 ID 仍为 `p67-3.101.043`，尚无正式 Target 配置。

R-N67-190 AP：7,775,288 字节，SHA-256：

```text
3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f
```

R-OTHER 文档指纹（SHA-256，本次实际计算）：

| 文件 | SHA-256 |
|---|---|
| `navigation-page-candidates-xiaomi-band-10-pro-3.101.043.md` | `ed5975d7641ef12b240041135244e5f070716bceb7051549649628e77622fb52` |
| `hook-points-xiaomi-band-10-pro-3.101.043.md` | `70d64a49747fb7f1d13b0a75b13b863f0e4b618aaf021540e215c9b99035050e` |
| `navigation-page-ids-xiaomi-band-10-pro-3.101.043.md` | `3bc152a2a8eae4b9f05edfa01bb56b8c418697d9f51e494073029b60c042ec52` |

## 研究结论与下一步输入

- 旧 Chaos 页面注册源码为 64 页（0–63），USAGE/ARCHITECTURE 中部分页数、模糊及授权描述已落后；以固定提交源码与专项文档交叉核对，冲突保留到功能台账。
- 旧构建文档记载 ARM ELF32 ET_REL、段合并/布局修正和零未定义符号检查；新项目只将其作为待独立复验的约束，不复用旧脚本、链接器实现或产物。
- Canopus 的外部模块文档指出 p67 原厂加载路径不传 portable 服务上下文。这是研究线索，尚未证明本项目不能使用独立 KO + 注册桥；P1/P2 必须实测。
- Minecraft 当前仓库的设备、混合许可与派生安装器不能证明新项目的 p67 加载器可用，不能用其代码绕过许可或 P2 门禁。
- 需补充：固件原始获取出处与运行时身份映射、可连接的 p67 真机及恢复通道、R-OTHER 原作者/许可/原证据、最新 Figma 文件链接/修订、第二目标条件。
- P1 再按需求登记实际采用的 Rust/LLVM/NuttX 官方资料与精确版本；P0 未引入构建依赖、未固定未经实测的工具链或加载后端。

## 盘点补充来源与核验范围

- R-CHAOS 内 `ports/rw6/` 已纳入完整仓库扫描：README、STATUS、14页主实现及构建/投递入口。该分支为p65独立研究线，仍遵循旧仓库AGPL许可；不注册为新版Target。旧页面、功能未接通状态与容器差异已记录在功能台账G/H4。
- R-CHAOS `chaos-fetch/` 的bt-net/DNS与capatch证书链补丁，属于独立底层组件，除安装器开关外也登记了其行为和风险；不将它们当作已验证的新版服务。
- 旧源码/文档还提到Shell++、SysPatch、Corona/TUNMODULE及来自其他固件的UI资源；本次仅记录接触与来源线索，没有把这些外部项目视为已取得许可/完整资料的新依赖。其独立仓库、版本、逐文件权利尚待补充，不推测URL。
- Android ChaosConnect、AstroBox插件与制作台的独立源码不在本次登记资料内；只从固定旧仓库的设备分发器和文档建立接口清单，客户端源码Commit与实际行为仍待补。
- R-OTHER外部原路径的三份文档与本地三份副本已逐字节比对一致。n67解包中同名`vela_ap.bin`也可能是目录；上述n67摘要只针对登记的真实AP文件，不按同名目录推断身份。
- 静态覆盖：971个受版本管理路径清单，174个相关源码文本扫描，p67 64页、122个固定设置控制ID、36个CCN1操作码及RW6 14页均已映射到台账。扫描只建立输入索引与静态规格，没有运行旧脚本/测试/固件或将其PASS继承到新项目。

## 2026-12-04 入口修复补充

本次发现 Research/Chaos-Module、Research/Canopus 副本均无自身 `.git`，`git -C` 会向上落到主仓库；不可用其 HEAD 证明历史表中的固定 Commit。本次读取的实际文件已在 PROVENANCE 用 SHA-256 另行固定，不声称重新验证了旧版 Commit。历史盘点基线不变。

新增可复核输入为 R-P67-043 的 AP 十字表字节和调用点反汇编；本次重新核实 AP 完整摘要及设置表 offset `0xD0FB8C`。接口事实与审查边界见 `firmwares/p67-3.101.043/abi/runtime.md`。原始资料仍只读、排除构建与提交。

## 2026-12-04：重新取得精确 AP 用于设置注入排查

R-P67-043-PUBLIC：公开来源 [DDlhy/Miband-qemu-simulator](https://github.com/DDlhy/Miband-qemu-simulator/tree/aa2af3d2ce9d3d053c3ed939fc191a41b8a15eb7/firmware/band10pro)，固定 Commit `aa2af3d2ce9d3d053c3ed939fc191a41b8a15eb7`。按该目录 `manifest.json` 核对四个分卷和合并 ZIP 的摘要，仅提取 AP 进行只读分析。实际 AP 为 13,795,728 字节，SHA-256 `519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec`，与原登记身份完全一致。

本轮用 Capstone 5.0.6 独立查看设置页创建/回调派发、40 字节表复制（`0x0CA5B520`）及列表刷新（`0x0CA5BCC8`）路径；没有据此宣称设备 Hook 已通过。AP 的 procfs 表含 `modules`，模块记录格式字符串在 `0x0CB2BB30`，为以模块名开头的 CSV；与 [open-vela mod_procfs.c](https://github.com/open-vela/nuttx/blob/dev/sched/module/mod_procfs.c) 的接口事实交叉核对。原厂镜像及分卷未进入源码、构建输入或上传产物；公开来源不构成再分发许可。

## 2026-12-04：软件设置与关于设计 / 原生ABI

Figma Chaos文件的主页2:3、软件设置2:80、关于2:112为本轮只读设计输入。链接：https://figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=2-80 。逐层核对标题32、副文28、时钟24、品牌40、圆角36、卡片324宽与20/14内边距；原型2:22明确进入2:80，2:104进入2:112。用户明确要求暂不显示两个未实现设置项、移除主页工具占位。精确AP仍为本表519307…5756ec；新绑定事实记录在目标abi/runtime.md及symbols中。

审计参考：[ARM官方AAELF32](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst)，2026-12-04读取MOVW/MOVT REL初始addend规则，未导入实现代码。47/48真实支持另从精确AP原生relocation switch核实，不据上游支持推定固件能力。

## 2026-12-04：Core信息修正参考

R-TIMETABLE-P67：用户指定的本地“vela课程表”固件p67-3.101.043资料，仓库当前Commit2ac11c8851337f8bdd36abfea39ca7d87c2fd586。目标profile的完整AP SHA-256和Build与本仓一致，设备登记采用独立Device描述（device_model为Xiaomi Smart Band 10 Pro）。仅研究目标身份、设备登记方式；未导入其C实现、Sync或Notification头。其根LICENSE为Apache-2.0，但部分头显式标注AGPL来源，不因根许可证而取得代码再利用授权。

实际读取profile.toml SHA-256：0ece7642558bbf672db9812be349d8f09c9b2ba2af3d16a7fe5f2232e936df6d；capabilities.toml：ab8134e156656f7aac78c8ea059a1241b6aef8fda3f9c89993a4fd30adf1c92c。原资料只读，正式构建不依赖该外部目录。

## 2026-12-04：表盘更新与自启动管理器接入研究

用户指定的本地 `MIBAND10PRO-AUTORUN` 固定于 `2a23b2e99774dacfa6f461ab6f83ffaa99a8191e`（研究前后工作树无修改），根管理器/文档为 Apache-2.0；其 Chaos/Canopus 子模块和安装器仍按各自 AGPL 边界处理。只读研究 `docs/MODULE-STANDARD.md`、`docs/REGISTER.md`、`docs/USAGE.md` 与 manager 的片段扫描/应用行为；不作为构建依赖，不复制示例实现，不改写其项目。

| 输入 | SHA-256 |
|---|---|
| autorun `docs/MODULE-STANDARD.md` | `e06960f66a9d4d29bc23aeaad705994cd37a8e5fb2e34cf6b51210f4b83a5551` |
| autorun `docs/REGISTER.md` | `a928c92f7d626c5c1a5ef04c030a88083025f3482aebe117faf09787bed44e7f` |
| 旧 Chaos `installer/chaos_installer.lua`（本地快照无自身 Git 元数据） | `dd8fc02259a660857050e3fb4c085b85a5cf9f8ed484e11952a7ac3495fc79ae` |
| 旧 Chaos `docs/INSTALL.md` | `9f4605f260bb2d7c9da41a671513a5ee23e8bd9fdc6866e591fb5bb6f18b65ac` |

行为规格：驻留更新只替换磁盘，保留用户配置，重启切换代码；自启动只投递 `/data/rc.d/chaos.sh` 纯命令片段，管理器负责系统启动链、总闸、等待及防砖；片段注册/撤销后必须去管理器应用。`os.rename` 和开机身份探针的精确 AP 证据见 `firmwares/p67-3.101.043/abi/runtime.md`。Figma只读复核安装器主页7:487和自启动7:585，前者复用主按钮状态，后者对应“注册/取消注册”与“修复脚本”，未修改设计。


2026-12-04追加：用户更新Figma“Lua清除重置”节点118:875（页面2:2）。只读获取设计上下文、逐层尺寸/文字/交互与336×480 PNG。标题“清除重置”、左上返回(6,6,72,72)、右上红色删除(258,6,72,72)，主体提示“确认清除重置吗？Chaos的数据将被清除”。未修改设计稿。链接：https://figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=118-875 。


2026-12-04在线数据重置：只读交叉核对[open-vela nsh_fscmds.c](https://github.com/open-vela/apps/blob/dev/nshlib/nsh_fscmds.c)的ls文本接口（Apache-2.0），未复制实现。精确043 AP中，目录列举回调0x0C239A20从dirent+1取名称，0x0C239A42通过literal0x0C239D00引用` %s`（LMA0x2CB4C0AC），普通行结束literal0x0C239D04引用LF；目录输出`/`后LF，cmd_ls的literal0x0C23A62C引用`%s:`后LF。仅使用已核实的`ls <目录>`格式，不添加未经核实的-a/-1/glob或依赖Research构建。外部autorun管理器Apache代码仅复核已有ls重定向用法，未导入代码或修改外部项目。


## 2026-12-04：N67 3.1.190 精确目标与 MC 行为参考

R-N67-190 由候选提升为已登记的第二目标 `n67-3.1.190`（Xiaomi Smart Band 9 Pro，机型由用户明确指定）。AP 仍为 7,775,288 字节、SHA-256 `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`；外层 OTA 50,330,500 字节、SHA-256 `77174e6a39987ba6820796c3a20987c02fd3853fda0b85560bd5bddfad22deb4`。从 AP 指令独立复核 XIP0x0C080000、版本/完整 Build、NSH 表、注册/页面布局、VFS、MPU/cache 与 LVGL8 接口。修正二手符号中错误的图片、样式及页面构造候选，不回退 p67 地址；证据见目标 abi/runtime.md、symbols 和 settings.toml。主机检查通过不等于真机加载通过。

R-MC-N67：用户所指 MC 的本地 Minecraft-Minecraft 工程，固定 HEAD `8cd91d814d468da954db3428a5b8f97ee58c1629`，类型 Tool/Module/Documentation。读取目标 JSON/符号事实、N67 README、THIRD_PARTY、安装器及 v8 桥接局部；其中 canopus-loader 为 AGPL 来源，不取得代码再利用许可。该参考与原 R-MINECRAFT 的历史快照分别登记，不混用 Commit。当前本地源路径及只读审查中间输出保存在忽略的 .local/，不作为构建依赖。

研究提取的行为是：Lua 自有缓冲承载临时入口、分阶段原生载入、校验精确身份、NSH 返回后 UI 注册。实现由本仓独立编写，实际接触与 SHA-256 见 PROVENANCE；没有导入 MC/Canopus 脚本、桥接源码或资源。原参考工作树只有原有未跟踪 .vscode/，未修改或推送。

ARM 官方 [CMSIS MPU v8](https://arm-software.github.io/CMSIS_6/main/Core/group__mpu8__functions.html) 与既有 [AAELF32](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst) 仅作寄存器/重定位规范事实参考，不替代精确 AP 取证或设备结果。编译使用仓库 Rust 1.99.0、LLVM 23.1.0；Unicorn2.1.4/pyelftools0.32 仅为主机探针依赖，不进入设备包。


## 2026-12-04：N67 工作区注入失败复核

用户设备截图在任何 native exec 之前报 unexpected closed UpVal/TValue layout。重新从同一精确 AP（3e264bc2…f82f）独立核验 Lua 5.4.0 的 UpVal 创建/关闭、debug.upvalueid、TValue 类型读取和长字符串构造指令；实际字段及调用点追加在目标 abi/runtime.md，不复用错误测试模型作依据。

主机对照来源为 [Lua 官方 5.4.0 源包](https://www.lua.org/ftp/lua-5.4.0.tar.gz)，349,308字节，SHA-256 `eac0836eb7219e421a96b7ee3692b93f0629e4cdb0c788432e3d10ce9ed47e28`；原包版权与MIT许可保留，仅在工作区外临时编译用于测试。官方 [lfunc.c](https://www.lua.org/source/5.4/lfunc.c.html) 解释 open/closed 语义；网站当前展示5.4.9，具体5.4.0字段取下载包并以精确AP独立确认，不用最新版猜测设备ABI。


2026-12-04后续目录创建复核：仍使用同一N67精确AP，独立检查cmd_mkdir0x0C10038D及nsh_fullpath0x0C0FC894。已证-p绝对路径首slash截断为mkdir空串、EEXIST分支保留负返回值；指令点见目标abi/runtime.md。只读对照open-vela nsh_fscmds.c的mkdir接口语义，未复制代码。用户同时明确授权N67仅核对运行时版本3.1.190，历史完整Build要求已由本次配置覆盖。


## 2026-12-04：N67 内存识别

继续只读使用用户提供的R-N67-190精确AP，实际重算7,775,288字节、SHA-256 `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`。独立检查meminfo_read 0x0C3859A0、mallinfo 0x0C0F0900、堆初始化及用户memalign：确认名称前置带冒号、六个数字列、Umem用户堆和bytes单位。指令点、格式字符串、模型边界及可复现探针见目标abi/runtime.md和tests/run_n67_memory_checks.py。固件来源/许可仍沿用R-N67-190，无新增外部源码或构建依赖。


## 2026-12-05：主页工具标题与卡片

只读核对同一[Figma主页](https://figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=2-3)及节点2:230、2:168、7:673的设计上下文、逐层几何和渲染：工具标题x20/y493、32px；列表x6/y543、宽324，单行卡片高106、圆角36、#262626、白字32、左20、垂直居中，卡片间距8、列表尾部20。设计现有其他卡片不属于本次需求；本次按用户指定只放更多和文件管理，文件管理明确只展示入口、暂不跳转。设计未修改，无新增资源下载，未主动读取design/Chaos。


2026-12-05 N67移除自启动入口：尝试Figma官方session/design context接口均返回HTTP503，无法读取最新页面。按仓库允许的访问受限回退，只读查看本地design/Chaos/Lua加载器(注入设置页面).png及已提交loader/watchface/assets/loader_settings.bin，核对336×517布局；自启动行y263..333，清除y347、日志y429。本次按用户指定移除该功能，仅在N67派生图裁去y259..342的84px，原图和P67资源保持；派生图逐像素检查及可视检查通过。


2026-12-05工具更多独立页：Figma访问已恢复，通过官方接口只读核对软件设置节点2:80的标题、时钟、返回区和列表起点（32px/y35、24px/y7、72×72/x6y6、卡片x6y86）；结合既有工具单行卡片2:168规格，按用户明确要求组合“工具”标题与文件管理入口。独立工具页导航结构来自用户本轮澄清，不把旧设计的Core更多原型误作工具路由。无新图像、图标资源下载或设计写入。


2026-12-05工具更多页分组：只读复核Figma2:230的32px白色工具分组标题，沿用此前2:80的顶部更多标题样式；按用户最新要求将两个层级分别放入页头和内容区。未改设计、未读取受限源码或导入新资源。


## 2026-12-05：独立插件与组件测试

只读复核同一Figma软件设置2:80和工具卡片2:168，标题32/y35、时钟24/y7、
返回72×72、卡片圆角36/色262626/内容边距20/14，复用现有组件，不修改设计。
新增PageSurface采用该页336×480黑色父表面；Gallery内容由用户指定为全部组件测试，
不声称存在对应业务设计稿。无新图片、字体或外部代码进入产物。
N67 pthread/VFS候选接口仅取已有MC target symbol JSON，随后独立反汇编精确AP确认，
来源边界和指令点见firmwares/n67-3.1.190/abi/runtime.md。


## 2026-12-05：插件管理归入 Core 更多

按用户最新截图与要求，只读复核Figma软件设置2:80和插件管理126:897。
软件设置新增卡片126:919标题“插件管理”、副文“管理第三方chaos插件”，
位于关于之前。管理页标题126:898为“插件管理”；列表126:900/902/923
从x6/y86开始，324×112、间距8、圆角36，标题32、左20/上14，副文28、上61。
沿用现有NavigationCard/InfoCard，不新增重复组件。设计示例插件名、版本、作者
不是实际包数据；列表显示注册标题及批准包版本，现有包无作者字段，故暂不显示作者。
未修改设计稿或导入新图像资源。


## 2026-12-05：目录刷新与模拟器导入

只读复核Figma插件管理126:897，继续复用已有双行InfoCard/NavigationCard、32px标题、
28px副文、324×112/r36卡片和8px间距。目录读取/错误/校验状态是用户要求的实际数据；
不把设计示例名、版本、作者复制为运行值。无设计修改、无新增固件绑定或外部资源。

## 2026-12-05：文件管理分页

Computer Use 打开 Chaos Figma 文件时，页面要求登录，未能核对文件管理页面。参考本地旧版文件管理规划中当前路径和列表的交互结构，以及本仓已核验的 Core 页头和共享组件规格。使用已发布 Chaos-UI-Components 的标题、按钮、标签和滚动容器，未从设计稿或旧版代码复制素材。

## 2026-12-05：Cube 迁移设计复核

用户开通 Figma 后只读复核 [文件管理](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=25-107) 和 [文件菜单](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=25-165)。两个设计帧宽 336 px，黑色背景、深灰色卡片、左上返回与顶部标题。列表依次显示当前路径、上一页、目录和文件、下一页。文件菜单单列文件信息、路径及可用操作。当前阶段实现导航与只读列表，文件操作按实际能力接入。

同次核对 [ChaosConnect](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=2-201) 的 336 px 布局。Connect 页首为启用开关，其后依次为连接状态、开发者模式和权限控制。未修改设计稿。

## 2026-12-05：Chaos 内宿主化 Cube

按 [Cube 公开开发规范](https://github.com/Chaos-Module/Cube/blob/5c12516/docs/DEVELOPMENT.md#package-format) 核对 ZIP_STORED、CBM1 和 ARM ELF 的交付格式。Core 预检用 Python 标准库独立实现，对照文件管理 0.4.0 原生包及独立编译的测试模块。未引入 Cube 宿主代码。无源流沙界面由 Chaos 共享组件承载，最新对应设计节点待复核。

Core 的 CBR1 接收和 CBA1 边界检查依据 Cube 公开规范独立实现。`register_driver` 地址参考 Cube `b8dfe52` 的目标绑定，在 P67 精确 AP 反汇编中核对实参和 inode 写入。运行中任务指针槽依据同一 AP 的调度查询核对。模拟验收用原厂 `insmod` 运行文件管理映像，驱动登记、任务和文件系统为模拟边界。

P67 双模块联调只读复核了 Figma 的应用列表设置和系统版本单选组。单选卡片 `44:1209` 宽 324、高 106、圆角 36、卡片间距 10。选中指示在 `44:1213` 和 `44:1214`，蓝色外圆 36、白色内圆 24、距右侧 20。未选中行只呈现标题。Cube SDK 的 `ROW_RADIO` 与 `ROW_CHECKED` 由 Chaos 共享组件呈现，保留模块自身的选项事件。[应用列表设置](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=85-320) · [系统版本单选组](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=44-1208)

N67 第二目标用完整固件 `miwear.watch.n67cn_v3.1.190_full_77174e6a.bin`。本地提取的 AP 大小为 7,775,288 字节，SHA-256 为 `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`，与目标配置和 Mirage 导入副本一致。固件仅作本地测试输入。[MiWearFirmwareArchives 的精确固件条目](https://github.com/AstralSightStudios/MiWearFirmwareArchives/releases/tag/firmware-miwear.watch.n67cn-v3.1.190-5a75fc0d)


## 2026-12-05：模块注册主页卡片

只读Figma `7:689`，核对CPU卡112高、内存/存储125高、12px间距、标题20/14、读数20/61、
进度20/103/284/13、圆角36。沿用Apache共享组件和已有宿主只读资源协议独立实现注册接口，
没有导入Figma参考React、修改原设计或新增固件绑定。


2026-12-05 官方Cube编译器输入：C兼容声明核对本仓core/src/cube_abi.rs、cube_runtime.rs、
cube_pages.rs及sdk/src/lib.rs已验证布局，C实际业务源为固定FileManagement子仓；
Rust实际业务源为固定ResourceMonitor子仓。没有新增外部资料或研究目录构建依赖。

ChaosConnect 界面核对了软件设置 `2:80`、连接页 `2:201`、紧凑开关 `2:208` / `4:10` 和 App 权限 `7:357`。Figma 在线访问要求登录，本次读取官方组织已发布的 `.fig` 导出。核对设置卡 `324×112`、连接开关卡 `324×74`、圆角 `36`、开关 `76×46` 和权限按钮 `324×70`。本次将权限操作应用到单次 Cube 连接，并按现有能力组织状态卡和选项。[固定版 Chaos 设计导出](https://github.com/Chaos-Module/Chaos-Design-Figma/tree/6e98758733cebce19ee4fc4acde79ae6c53226bb)
