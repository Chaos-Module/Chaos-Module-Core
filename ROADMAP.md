# 开发路线与验收记录

## 现行计划（2026-12-05）

Cube 功能包宿主融合到 Core。用户在 Chaos 内管理和打开原生 `.cube` 包，界面采用 Chaos「无源流沙」设计。ChaosConnect 保持内置，负责与 Android 同步器接收包。其余业务按功能分仓，Core 一并提供启动、安装与恢复。

| 阶段 | 现行验收目标 |
| --- | --- |
| P0 | 保留已完成的旧版功能台账和目标、来源、许可基线。 |
| P1 | 验证两目标的 Core 安装、启动、旧版升级和回退。已有主机构建及 P67 手动入口反馈，完整真机验收待补。 |
| P2 | 在 P67 走通 Chaos 内原生 `.cube` 的校验、导入、运行、页面、停用和错误拒绝。文件管理作为首个端到端模块。 |
| P3 | N67 已通过精确 AP 的 ARM 宿主、文件管理模块和生命周期模拟。整机模拟与真机验收待补。 |
| P4 | 验证手环和手机的模块管理。随包模块随安装器部署并默认启用，关闭与再开启复用同一已校验部署；列表只显示有部署的模块，确认删除（Figma 删除页）后模块消失并释放空间、保留设置与业务数据，重新投递才再次出现。手机编号 `stop` 保持清理语义。 |
| P5 | 逐项迁移资源监测、文件管理、应用管理和表盘。字体、图标与系统美化按同一业务分仓、构建和验证。 |
| P6 | 逐项迁移亮度、显示与防误触、震动、时间日期、缓存清理和其他系统设置。 |
| P7 | 逐项迁移截图、录屏、美化、桌面扩展、悬浮球、灵动点、终端、诊断和网络功能。 |
| P8 | 完成 Core 内置 ChaosConnect 与 Android 同步器、Cube 的端到端包投递。验证授权、包来源及完整性、进度反馈和异常恢复。 |
| P9 | 逐项核对旧版等效行为、配置迁移、多目标、可信发布和回退。完成旧 Core 插件入口与产物退场。 |

P67 已在 Mirage 跑通 Cube 包部署、共享页面、带编号的批量状态和启停。N67 已通过第二目标 ARM 宿主验证。当前推进 P5。P4 的设备端文件通道及安卓回环各自通过，ChaosConnect 蓝牙联调和实机验收继续进行。

### P67 系统美化与交互模块（2026-12-13）

- 功能基线 `a09110e`。CH-LAUNCH-001..003、CH-BEAUTY-001..006、CH-FLOAT-001..003、CH-CAP-001..004 和 CH-POINTER-001 已接入四份独立 Cube，详见[版本、来源和实机清单](plugin-docs/p67-ports.md)。
- 主机与 ARM 模拟通过。下一步是 3.101.043 真机验证显示层、手势接管、录制时序、功耗与恢复。CH-BEAUTY-007 的字体和图标跨模块重启策略仍待开发。

### P3 补充目标 · Redmi Watch 6

2026-12-13 `p65-3.100.031` 已生成手动版安装器，CH-RW6-001、CH-RW6-004 部分实现，整机待验。

- 核对完整 OTA 和解包 AP，登记设备及固件身份。版本与构建记录以 LF 结束，系统属性仍按 C 字符串比较。
  按 .031 的启动复制映射和调用点记录 24 个绑定。ARM 模拟执行原厂注册、查询、双页面初始化和两个
  LVGL 定时器的调度与释放。分配器等外围服务使用模型。[证据和复核方法](firmwares/p65-3.100.031/abi/runtime.md)
- 共享组件增加 432×514 布局和原生设备信息组件。两种尺寸各通过 28 项组件测试，宽屏组件
  通过 ARM 交叉编译。复用同一套 Lua 页面，按目标重排底图。最终预览包的头、摘要、四张图和内嵌
  脚本通过检查与交互模拟，错误 OTA 会被拒绝。P67 和 N67 安装器均已用已有载荷重新渲染并通过 Lua 回归。
- `--manual-core` 生成带独立 ET_REL 入口的 KO 和手动安装器。原厂 AP 的 ARM 模型通过 NSH insmod、
  重定位、重复拒绝、定时器回调、注册冲突、启动器行和页面创建检查。包内 Lua 通过 14 个场景。
  `--ui-baseline` 继续独立生成纯界面预览。[构建与验收步骤](README.md#redmi-watch-6-手动注入)
- 下一步在 Mirage 和真机核对启动器显示、字体、页面退出重进、UI 线程、状态文件及重启后手动恢复。
  暂未接入完整导航、设置入口、自动启动、Cube 和 ChaosConnect。常规全量构建保持关闭。

### P4 原生 Cube 管理进度

- 2026-12-10：新增独立ScreenTimeout Cube，按用户再次确认的Figma44:892实现当前值和
  「修改秒数」自定义无响应占位，不增加预设、键盘或设置写入。共享UI子仓b5364c1补充
  标题偏移；宿主56字节只读尾表和UI52字节通用布局尾表保持旧前缀。两目标AP原始刷新函数
  探针证明配置时间与临时常亮分离；模块/组件单测、两目标Cube ARM布局/无副作用/重入/停用
  检查及完整native、64项Python单测通过。P67安装器版本递增1.2.13；N67无新增自启动。
  完整编辑与持久化按用户要求暂未接入；新子仓库仅本地远端，真机时序和触控待验证。
- 2026-12-10：新增独立 Apache-2.0 `Chaos-Module-Brightness` Cube 子仓库（本地提交41f2764），
  随 `--all --approve-cube all` 内置、默认启用，覆盖CH-DISPLAY-001；按Figma7:434/7:687复用
  全部共享组件，保留当前亮度、600/1200、自定义无响应占位和自动亮度，移除2000选项。
  Core公开52字节可选宿主亮度尾表，固件差异只在精确目标符号；两目标AP实际入口探针、
  模块单测、ARM布局/交互/停用模型、四模块官方回归、完整native及64项Python测试通过。
  四模块回归同时修复管理列表仅比较状态导致重新投递名称不刷新的问题，以及点击时改选
  后台新插入模块的问题。FileManagement仅修正测试宿主的指定字段初始化（e227503）。
  P67安装器版本递增1.2.12；N67无新增开机自启动。亮度子仓库远端尚未发布，正式分发待提供
  可获取远端；光学亮度、光感、功耗、触控及重启行为待真机。详细接口与命令见plugin-docs/brightness.md。
- 2026-12-09：通过本地 Figma+EX 核对「确认删除」（37:395 / 40:423），重写 Cube
  模块删除页为完整共享 `page_surface`，独立「删除模块」页头、时钟和返回按钮，避免继续
  叠加在「模块管理」页头上；共享删除组件保留右上红色垃圾桶、中央图标和确认文字，
  下方居中显示灰色模块名称。返回取消；确认请求被后台接受后才离开；非可删除状态不绑定
  确认回调。重建整页时同步替换时钟句柄。`python3 build.py --all --approve-cube all`、
  两目标产物检查与官方 Cube ARM 模型检查通过；新增 P67 定向检查覆盖取消、确认、重复事件、
  列表刷新和时钟生命周期。真机显示与操作待验证。
- 2026-12-08：修复安装器预览槽。社区打包工具（`Projects/图标包定制/山荼skat/skat/iconpack_tool.py`）
  与 25 个可用容器证实，预览是 Vela 私有图记录：`0x0410/尺寸/长度` + 标记 `e0 21 a5 5a` +
  `(解压长度<<4|1)` + BGRA 调色板 + RLE。此前漏写 `+16` 长度字，设备会把首个 RLE 控制字节
  当长度、预览解不出。`toolchain/preview.py` 现按 LVGL bin 的 `dsize` 写入，
  `verify_artifacts.py` 用 `decode_preview()` 按设备规则整段解码校验；两个样本与本项目
  产物都能恰好解出 162304 字节且流无剩余。两目标重建、64 项单测、两目标 ARM 检查通过。
- 2026-12-08：对照用户提供的 p67 10p043 图标包安装器（25 个可在设备正常加载的容器）
  确认安装器容器的版本字段只能用 `0x0001xxxx` 家族（样本全部 `0x00010100`，旧 Chaos
  发布包 `0x00010207`），而本项目曾按 Core 语义写成 `0x00020000`（2.0.0）——这是当时
  唯一与样本不同的字段。p67 已改回 `0x0001020B`（1.2.11，仍高于槽位已装的 1.2.10），
  结构与样本逐字段一致（`+0x10=0x800`、`+0x14=0x10000`、`+0x1C=1`、主题名 `样式1`、
  `_lua/_Lua/`、type 5 单表、预览 `0x410`）。两目标重建、64 项单测与
  `verify_artifacts.py --cube-intake` 通过。真机加载待验；若仍只能强制加载，
  下一步检查容器资源条数（本项目 19/21，样本 14–15）并抓设备安装日志。
- 2026-12-08：按 12-04 的表盘调研（ADR-012）补齐安装器容器头。p67 `vela_resource.bin` 中
  `120917385439` 证实固件认可的 Lua 表盘就是 0xA8 单表 + `_lua/<目录>/*.lua` + `pair[6]`，
  类型化表只属于编译型表盘；与旧 Chaos 编辑器导出逐字段比对后，本打包器唯一缺失的是
  **+0x100 主题名**。现由 `installer/package.py` 按 profile `watchface_style` 写入 `样式1`，
  `verify_artifacts.py` 校验非空，两目标安装器重建通过。真机是否仍只能强制加载待验证。
- 2026-12-08：模块列表只显示有部署的模块，删除后立即消失，不再保留无用的占位行；
  删除确认改用共享 `delete_confirmation`（Figma 40:423，垃圾桶确认 + 页头取消），
  删除页按整页坐标系渲染（与返回按钮同排，不再被内容容器整体下移）；承载它的整页层与
  `card()` 一样先 `object_flatten` 去掉固件主题的卡片样式，否则那层会盖住时钟、标题和返回键，
  并把 `delete_confirm.bin`/`delete_symbol.bin` 纳入 Core 资产目录部署（此前文件管理器
  删除页在设备上取不到这两张图标）。两目标 `run_official_cube_checks.py` 覆盖删除页取消、
  确认、按钮同行、失败重试、列表移除与重新投递后恢复；`run_file_tools_checks.py`、
  `run_p67_cube_intake_checks.py`、`run_n67_cube_checks.py` 与 `verify_artifacts.py --cube-intake` 通过。
- 2026-12-08：恢复 `--approve-cube all` 的随包内置（合流时 build.py 与 Core 丢掉了 `bundle_cubes`
  与 `bundled`/`.enabled` 路径，而校验脚本和文档仍按内置检查）。安装器重新携带
  `cube-<id>.cube` 资产并纳入资源目录指纹与载荷校验；Core 在部署缺失或摘要不符时从该副本
  重新执行归档、映像、目标与 ABI 检查后落成部署，`/data/chaos/cube-<id>.enabled` 记录开关偏好，
  随包模块默认启用，关闭与删除写入 `0` 后重启仍保持关闭。两目标 `run_official_cube_checks.py`
  覆盖随包重新部署与偏好写入；`run_p67_cube_intake_checks.py`、`run_n67_cube_checks.py`、
  `run_file_tools_checks.py`、`verify_artifacts.py --cube-intake`、64 项 Python 单测通过。
  本机无 Lua 解释器，`loader_updates.lua` 只做了 `luac -p` 语法检查；真机待验收。
- 2026-12-07：修复手环模块管理关闭后无法再次开启。详情页改为共享「开启」开关，关闭只在 UI
  线程停用回调并保留已校验部署，再次开启走同一归档、映像、目标及 ABI 校验；「删除部署文件，
  释放空间」改为独立确认动作，清理失败仍显示可重试。手机编号 `stop` 保持清理语义与 `disabled`
  回执，手环关闭结果为 `inactive`、快照为 `inactive_with_files`。p67 与 n67 的
  `run_official_cube_checks.py` ARM 检查覆盖关闭、离线重开、删除确认与停用失败重试；
  `run_p67_cube_intake_checks.py`、`run_n67_cube_checks.py`、`run_file_tools_checks.py` 与
  `verify_artifacts.py --cube-intake` 通过。真机待验收。

- 2026-12-06：FileManagement `99d1c53`（0.5.0）与共享组件 `afdf402`，Core集成 `4415aa0`。
  实现CH-FILE-002的PNG/JPEG/BMP查看、分段UTF-8/HEX，以及CH-FILE-003中的文件删除确认（重命名/目录删除未实现）。
  Figma五个页面逐层核对，查看面板324×480/圆角36、间距10，长路径与内容按实际高度增长。
  两目标全量编译通过；主机50项Rust、64项Python与文件管理C业务回归通过。
  实际P67/N67 ARM检查覆盖三种图片像素/描述符、跨页UTF-8/HEX、释放与缓存失效、取消删除、
  链接替换拒绝、删除失败重试、成功刷新及图片前台停用。原有两模块联合回归、外部包原生加载/启停/预览回归，
  两目标安装器静态与Lua场景通过。未新增真机/整机Mirage结论，剩余功能与验证边界见 [文件查看与删除](plugin-docs/file-tools.md)。
- Core `49329f9` / `07796a3` 恢复标准构建「Core 更多 → 插件管理」，列表包含未启用与无独立页面模块，详情提供共享组件开关、版本与进入页面，支持 CH-INFO-001 / CH-FILE-001 的模块入口与启停。`--approve-cube all` 将设备就绪包纳入安装器和不可变资产指纹，Core 加载后默认激活；每模块 `.enabled` 偏好原子提交，手动关闭后重启保持关闭。完整规则见 [Cube 插件管理](plugin-docs/cube-management.md)。
- 本轮两目标全量与空目录 Core 均编译通过。主机49项Rust、62项Python及文件管理C回归通过；实际P67/N67 ARM联合回归覆盖首次默认激活、主页卡片、管理入口/详情/返回、无独立页面开关、离线重开、停用隔离、设置保留、重启保持关闭、偏好提交失败、损坏随包归档和无效偏好拒绝。显式外部包的两目标接收、页面、停用和重传回归通过。N67空目录Core原有12组ARM检查通过。两目标安装器载荷静态检查与P67 35项、N67专用Lua安装场景通过。VFS/GUI/任务为模型，未新增真机或Mirage验收；N67不新增自启动。
- Core `3742c2a`、`c8735de` 发布批准目录和批量运行状态，查询和启停回执带请求编号。P67 使用真实 AP 和文件管理 0.4.0 的 ARM 验证覆盖短读、状态刷新、拒绝截断请求、清理重试及无部署时的状态。相同宿主逻辑与 N67 重定位、文件预览和生命周期一道通过 ARM 测试。
- 安卓同步器 `1ae3161` 接入原生 `.cube` 导入、目标和整包 SHA-256 匹配、批量队列、传输进度与真实状态。Flutter 回环验证旧答复、重复启用、停用后重传和设置保留，同时使用 P67 与 N67 实际产物测试导入。[Android 同步器提交](https://github.com/Chaos-Module/Chaos-Android-Sync/commit/1ae3161)
- P67 独立 Mirage 实例现场加载 `c8735de`，用固件文件通道递交带编号的请求。响应从 `active` 到 `disabled`，确认归档与部署映像卸下，设置样本仍可读。重新发布归档后同次开机恢复 `active`，两次批量查询分别得到对应编号的 `disabled` 和 `active`。当前 Core 安装器内含 Cube 接收和生命周期，ChaosConnect 的设备侧蓝牙服务待接入。
- Windows 主机跑通 39 项 Rust、50 项 Python 检查，以及本次 P67 表盘安装器的 35 项升级、启动和重置场景。Android 全量 203 项测试通过。
- ChaosConnect Core 已实现安卓 CCN1 帧、会话授权、定长暂存与模块文件路由，并接到 Cube worker 的批准路径。主机验证覆盖未授权访问、授权超时、断线清理、错误 CRC 与目标路径限制。安卓 `FileEngine` 连接真实 Rust 会话进程完成握手、目录读回、暂存上传和发布。两目标构建、P67 Cube 与 N67 资源监测 ARM 回归通过。
- P67 的 SPP 注册适配器 `746b322` 通过精确 AP 的 ARM 模拟，覆盖 UUID、单连接监听以及注册、监听、停止和注销失败。`python tests/run_p67_spp_probe.py <AP> --mirage-module <probe.ko>` 同时生成 Mirage 探针。独立 Mirage 实例刚开机的探针报告 `start=002`，蓝牙服务就绪后重测获得 `start=000` 和 `stop=000`。此测试覆盖设备侧监听生命周期。手机连接、CCN1 收发、手环授权界面和真机验收待补。
- `2567718`、`a5ab34e`、`b404f7c` 增加串口分帧收发和 P67 回调交接。主机覆盖短读短写、阻塞超时、断开时清理暂存和过期授权。真实 Android `FileEngine` 通过 Rust 串口任务的测试入口完成握手、读取目录、拒绝访问设置文件和发布归档。P67 ARM 探针验证连接及断开回调的 ABI、忽略其他通道和服务、拒绝异常代理名，以及队列溢出时丢弃旧事件。更新后的 Mirage 探针仍可启动和停止监听。实际代理收发和授权页面待接入。
- `c359d5b`、`77cb2c0`、`443e2ec` 接入 P67 蓝牙代理的本地套接字、对端配对和加密检查，以及手环主动启用的连接任务。ARM 模型覆盖加密及配对组合、IPC 失败、代理端口冲突和断开请求。当次 Mirage 探针报告 `local=000`、`unknown-peer=000`、`worker=000`，覆盖双向本地收发、发送背压、对端关闭、未知地址拒绝和两轮连接任务启停。任务尚未从手环页面触发，已配对手机到手环的实际蓝牙载荷仍待验收。
- `e464468` 为 P67 新增「更多 → ChaosConnect」，连接页和会话权限页采用「无源流沙」共享组件。精确 AP 和实际 ARM 构建覆盖设置导航、开关启动任务、过期请求拒绝、投递／查看／拒绝反馈和页面退出清理定时器。Mirage P67 确认当前 Core 和 `chaos.cube` 任务加载，本次未进入新页面完成整机目视检查。P67 与 N67 的官方模块均通过安装、启停和重传 ARM 回归。手机到手环的实际蓝牙投递和真机验收待补。
- Core `274c1fc` 开放只读 `cube.status` 快照，Android `7a5bf65` 使用快照呈现「仅查看模块状态」。两端用实际 CCN1 编解码跑通只读会话，并确认读取不创建状态请求、只读会话不能提交写入。Flutter 全量 206 项通过，其中包含只读抽屉刷新和授权提示。保留投递会话的编号回执，设备端保留归档校验和停用回收。[同步器提交](https://github.com/Chaos-Module/Chaos-Android-Sync/commit/7a5bf65)
- `c539105`、`97455a3` 为两目标提供「更多 → 模块管理」。精确 AP 的 ARM 模拟执行真实的页面与模块回调，覆盖取消、离开确认页、确认停用、回收部署文件、保留设置、手机并发请求及带编号回执、重传恢复。P67 另覆盖停用失败后重试以及部署清理失败后的自动重试。标准 N67 空清单页面通过回归。
- P67 Mirage 用 `c539105` 对应的 Core 和两个实际官方归档，核对五份界面素材回读。通过虚拟机文件通道执行资源监测启用、停用与重传，同次开机确认归档和 KO 回收、文件管理保持启用、设置样本保留，重传后两模块均为 `active`。管理按钮触控由 ARM 模拟验证，Mirage 尚未完成新管理页的目视检查。实际蓝牙投递和实机验收待补。

### P5 资源监测

- `CH-INFO-001` 的采样业务由 [ResourceMonitor 346a0a0](https://github.com/Chaos-Module/Chaos-Module-ResourceMonitor/commit/346a0a0) 提供原生 `.cube`。两款目标的普通 Core 产物已移除静态采样符号。资源监测0.3.0由子模块激活时注册三张主页卡片，Core通用主页通过强制依赖的共享组件渲染；停用成功后卡片移除，归档和部署映像回收，模块设置保留。
- P67 和 N67 用实际 ARM 模块构建验证了启用后的首页读数、错误样本失效、停用、清理和重传恢复。默认 N67 Core 回归通过 12 组。P67 原文件管理包继续通过生命周期和页面回归。
- P67 Mirage 在同一宿主启用文件管理和资源监测。停用资源监测后，文件管理仍为 `active`，资源监测设置样本可读。实机读数准确性、长期运行和 ChaosConnect 蓝牙投递待验。

### P5 文件管理

- 文件管理 0.5.0 提供删除文件、删除空目录和确认页。Core 后台执行后报告真实结果，成功刷新列表，删除当前目录后回到上级。P67 和 N67 的 ARM 联调使用实际 Core 与独立模块映像，覆盖退出确认、普通文件、空目录、非空目录、条目变更、受保护路径与实际结果反馈。主机回归和两款安装器的静态检查通过。
- P67 Mirage 使用原厂加载器确认更新后的 Core 和文件管理 0.5.0 可投递并达到 `active`。固件命令另验证非空目录拒绝删除并保留文件、重复建目录失败、普通重命名会覆盖同名文件。新建和拒绝覆盖的重命名还需串起手环名称输入和固件操作，删除页的真机触控待验。
- 文件管理 0.6.0 通过共享「无源流沙」键盘创建目录。两目标使用自身的实际 ARM 产物，验证大小写和数字符号输入、返回取消、空名称不能提交、同名文件保留、修改名称重试、成功后刷新及进入新目录。P67 Mirage 确认 0.6.0 达到 `active`，新建页面触控仍待验。另实测固件 `mv` 只接受两个路径，拒绝 `-n`，样本保持原内容。重命名还需验证拒绝覆盖的固件接口。图片预览、中文输入、实机升级和蓝牙继续待验。
- P67 Mirage 的 `/data` 为 YAFFS，硬链接调用返回 errno 38。P67 和 N67 的精确 AP 与现有 VFS 绑定均未提供可验证的拒绝覆盖重命名入口。文件重命名仍待找到原子拒绝覆盖的路径。

### P5 应用管理

- `6d2b4ea` 验证两目标精确 AP 的原厂应用查询，覆盖空列表、当前注册项、16 位 ID 和注册变更后的查询。P67 Mirage 的运行注册表有 49 项，安装数据库有 50 项，49 项包名相符。加载同目标的 Core 后，实际注册表加入 ID `0xCD`、包名 `chaos` 的新记录。N67 安装数据库有 44 项，当前运行注册表仅有 ARM 验证。应用清单需要基于实时注册表快照，安装数据库提供补充元数据。后续 P67 应用登记、显示名称、启动和管理界面的结果见下条。
- 2026-12-16，ApplicationManagement 0.1.0 通过主机、ARM 和隔离 Mirage 验证，对应 CH-APP-001 至 007。系统项仅展示，快应用支持详情、打开、显隐、排除和确认卸载。冷启动恢复可能需要再重启一次。见[固件记录](firmwares/p67-3.101.043/abi/applications.md)。

### Core 原生包预检

`python build.py --target <target> --check-cube <package>` 校验 CBM1 的固件身份和 ABI、ZIP/CRC、模块与资源摘要、图标和 ARM ELF 结构，并输出包与模块的 SHA-256。P67 和 N67 分别使用该目标构建的文件管理 0.4.0 包，两平台均拒绝对方的包。主机回归覆盖资源路径、错误固件、CRC、摘要和 ELF 浮点 ABI。设备内导入、回调注册、无源流沙界面、启停和真机结果按目标记录。

`822ec74` 将原生 Cube 宿主编入两目标的标准安装包。标准构建发布空批准目录，按目标配置 `--approve-cube` 可加入已审查的包。P67 在 Mirage 从标准 Core 启动 Cube 后台任务，读回目标目录和带请求编号的空状态。N67 的标准 Core 通过 12 组 ARM 检查，包含无源流沙「更多」的空态、页面退出和宿主定时器。两目标现有批准包继续通过原生安装、界面、停用和重传回归。

P67 的 `--approve-cube` 变体接收预检过的原生包。Core 后台接管投递中的成品，按构建时固定的整包 SHA-256 和长度验证。回读归档时提取原生映像，再独立回读校验映像摘要，最后发布归档和以摘要标识的映像。截断、附加数据和摘要不一致会被拒绝，保留此前已验证的文件。写入或重命名失败时保留接管的包以供重试。设备仓内的 `verified` 表示归档和映像通过验证。随包资源在启用前另行部署。

P67 Core 接到显式加载请求后，再校验归档与映像，由后台线程调用原厂 `insmod`。模块构造器通过 Core 注册的 `/dev/cube` 提交 `CBR1`，Core 核对加载任务、模块 ID、页数、ABI 和五个回调的边界。Core 在 UI 线程调用模块的激活和停用回调。激活失败时调用停用回调回滚，停用失败仍保留模块状态。停用成功后清理归档及映像文件并保留设置。清理失败会重试，文件缺失时再次启用返回 `delivery_required`。重传同一批准版本后可复用本次启动中驻留的原生映像，机器码内存到重启时释放。

运行 `python tests/run_p67_cube_intake_checks.py <vela_ap.bin> dist/p67-3.101.043/cube-intake`，使用精确 AP 的原厂加载器执行 Core 和文件管理 0.4.0 ARM 产物。模拟 VFS 与任务上下文覆盖短读短写、回读损坏、发布失败重试、加载二次校验、原生注册、激活与停用、失败回滚、UI 暂停后恢复、未执行请求取消、部署清理失败重试和保留设置后的重传。

P67 联调版通过 Chaos-UI-Components 将启用的 Cube 功能显示在「更多 → 工具」。ARM 模拟覆盖进入子目录、前后翻页、文件信息、文本与 HEX 预览和返回，以及前台停用时退回工具页并移除入口。文件预览在读取前检查目录项类型，已替换为链接的条目会显示读取失败。

### P67 Cube 文件管理与 Mirage 验收进度

- 在独立 Mirage P67 `3.101.043` 实例，用原厂 `insmod` 加载 Core 联调映像，通过虚拟 NAND 放入实际文件管理 0.4.0 包，再由运行中的 Core 完成接收与校验。旧联调版在息屏时返回 `ui_unavailable` 并消费请求；`9474f39` 修复后保留 `waiting_ui`，充电唤醒后原请求变为 `active`。同一次启动内核对 `disabled` 时归档和映像已删除且测试文本保留，再启用得到 `delivery_required`，重新投递得到 `verified`，随后成功恢复 `active`。
- 用 `9474f39` 干净构建的 Core 和实际资源，从 Mirage 原生设置点进 Chaos，再通过「更多 → 工具」打开文件管理。触控验证滚动、分页、子目录、文件信息、文本预览、返回和手动 HEX，预览内容与写入的 `note.txt` 一致。
- `25fe266` 接入共享卡片换行，优先在路径、连字符和下划线处分行，保留原文件名。ARM 模拟核对中英文混合长名和完整路径、卡片高度、点击和后续按钮位置。Mirage 用独立测试文件核对列表与详情中的名称和路径都能显示到 `.txt`，操作按钮可滚动到达。表盘安装器入口、手机蓝牙及实机仍待验收。
- 用 `25fe266` 构建的 P67 `chaos-installer.bin`，将容器中的实际 Lua 和资源放进独立 Mirage 实例。固件 Lua 执行安装流程，实际文件操作部署了六份 Core 资源和 `chaos_core.ko`，离线回读逐项与容器内容一致。固件 `insmod` 返回成功，Lua 状态确认 Core 已加载。测试提供页面事件和定时器回调，系统表盘导入、表盘内触控、驻留升级和实机仍待验收。
- `a4922bf` 的包预检生成随包资源的相对路径、长度、偏移和摘要，包含空文件、空目录与 ZIP 中省略的父目录。`6623994` 在启用前建立 Cube 约定的 `/data/cube/<id>/settings/`，拒绝普通文件占位。Mirage 使用文件管理 0.4.0 核对目录创建和 `active`，写入设置样本后停用，确认状态变为 `disabled`、包与部署映像已清理、设置样本可读。
- `279475b` 在 `insmod` 前按已批准归档部署 `resources/`，逐文件回读摘要并替换目录。P67 审批拒绝超出设备目录记录的单段名称。取消或激活失败后恢复上一份资源。ARM 模拟验证资源回读损坏、目录发布失败、安装中断后恢复、启用取消、停用清理重试和重传。Mirage 用 `tests/prepare_cube_resource_fixture.py` 生成的文件管理测试包，核对中文资源内容与包一致，旧文件已替换，空文件和空目录保留。停用后仅剩设置目录，本次启动内重传可重建资源并到达 `active`。测试通过虚拟 NAND 和固件命令投递。手机蓝牙、断电恢复和实机仍待验收。
- 在同一 Mirage P67 启动中并行运行文件管理资源测试包和 Cube 官方 `launcher-layout` 1.0.0 示例，两个入口同时出现在「更多 → 工具」。应用列表示例最初使用 Core 未实现的 `ROW_RADIO`，导致页面读取失败。`19fcbec` 接入共享组件 `79368ca` 后，触控可在「RW列表」和「原版列表」间切换，选中指示随模块回调更新。停用文件管理时应用列表保持可打开，文件管理重传后恢复资源。再停用应用列表，文件管理保持 `active`，应用列表的两份设置记录保留。测试通过固件命令投递，实际蓝牙与手环验收待补。

### N67 Cube 第二目标进度

- N67 `3.1.190` 的 `band9pro-3.1.190` 包使用相同 CBM1/CBA1 契约。N67 构建从 ELF 导出的 `cube_plugin` 生成 `module.n67b`，拒绝构造器、错误的模块 ID 或 ABI，以及未指向有效 Thumb 代码的回调。`--approve-cube` 输出含重定位数据的实际投递包，必须使用输出目录里的 `.cube`。P67 保持原厂 `insmod` 和 CBR1 注册。
- 基于 FileManagement `a6510c9` 的同一业务源独立生成 N67 `.cube`，两个目标均拒绝接受对方的包。`tests/run_n67_cube_checks.py <AP> <package> --intake-build dist/n67-3.1.190/cube-intake` 执行实际 ARM 重定位和 Core。先在两个基址运行模块，再验证 Core 拒绝截断包和临时替换的映像、共享界面打开文件预览、停用释放资源且保留设置，以及同一开机周期内重传。调度、MPU、缓存、文件系统和 GUI 服务为模型。主机回归 39 项 Rust、50 项 Python 通过，默认 N67 Core 通过 12 组精确 AP 测试。P67 的 Cube ARM 联调及两目标静态产物检查通过。
- Mirage 已将精确固件导入独立 N67 实例。固件有启动日志，仍未提供可用的 NSH 或界面。测试用实例从同一固件补齐缺失的 NFC 数据后仍未取得 NSH，应继续核对整机启动。实机运行、蓝牙投递和 N67 运行资源上限仍待核实。

- Core `41c204e` 的默认安装包已移除旧插件管理页和投递线程。两目标全量构建、安装包静态检查和 38 项 Rust／42 项 Python 主机检查通过。旧探针通过显式 `--p2-probe` 独立构建。
- [Cube 目录 SDK](https://github.com/Chaos-Module/Cube/commit/59501b3) 提供渲染回调内的只读目录分页，原 ABI 1 模块使用原表。宿主目录回归及 Cube 主平台 ARM 模拟通过。
- 文件管理 `a6510c9` 已生成 `file_management.cube` 0.4.0。构建器验证了 ARM ELF 与包结构，业务主机回归覆盖分页、进入子目录、刷新、返回与读失败后保留列表。同步接入 [Cube 只读预览接口](https://github.com/Chaos-Module/Cube/commit/b8dfe5245e5c341c900e280e51daf6eeda08e9e1)，支持前 2 KiB UTF-8 文本及前 256 字节 HEX，回归覆盖短读、截断的多字节字符、空文件、读取失败和旧宿主表。两套主机回归与 Cube ARM 宿主模拟通过。图片查看和写操作待实现。
- 在独立 Mirage P67 实例核对精确 AP 摘要，重启后用系统加载器同时加载本次 Core 与 Cube。Cube 状态节点已可读，原生包已投至 `/data/cube/plugin`。本次读到的应用注册与导入计数为零，端到端 UI、导入、启停及实机仍待验证。

## 迁移前的进度

以下为变更前的研发记录，Core ABI 2 和 `.chaos-module` 的模拟结果作为迁移参考。

插件设备路径：`/data/chaos/plugin/<模块文件夹>/module.elf`，允许同目录`module.chaos-module`共存（ELF优先）。
目录支持连字符，目录名与SDK ID分开；按可信载荷识别改名目录，重复身份拒绝操作。
进入管理页后台重读，列表→详情→开启开关→进入插件页面；停用保留文件。
详情按Figma130:934复用InfoCard/ActionCard，新ToggleCard在组件库实现。
实际构建、目录/组件模拟与真机证据分开；构建摘要目录的加载限制仍存在。
本轮功能提交f4e8f84，UI库9baa6ea，Example65d87c7；双目标目录与画廊模拟通过，34Rust/42Python主机检查通过，真机待验收。

最新构建规则：`python3 build.py --all` 直接生成所有目标完整Core，包含插件管理和独立模块投递支持；不要求Example或--p2-probe。安装原路径dist/<target>/chaos-installer.bin。后端真机/恢复仍待验收。下方早期“仅实验构建启用”描述为历史状态。

P1 已有手动注入和系统设置入口的实机反馈，完整开机、恢复和页面回归仍待验收。P2 已进入独立模块验证。下方的 P0 记录和早期验收表保留历史状态。

业务按真实功能拆仓。首个是 [FileManagement](https://github.com/Chaos-Module/Chaos-Module-FileManagement)，Core 固定 `6ef7212`（保留本地 N67 支持历史，合入远端分页及独立构建）。HelloWorld已由用户删除，不恢复；Cube/组件开发示例使用独立Example仓库。组织显示名为 **Chaos-Studio**，GitHub 路径为 `Chaos-Module`。DeviceInformation 演示已从 Core 的子模块与验收组合中移除。私有模块源码需要组织授权。

| P2 检查 | 当前证据 |
| --- | --- |
| 两份独立 ARM 模块和 SDK | Rust 1.99.0 分别构建；描述符、回调重定位和未定义符号检查通过。文件管理通过 ABI 2 可选目录接口读取 `/data` 的首批记录，生成诊断预览 |
| 原厂加载器 | 精确 `3.101.043` AP 的模拟中，原厂 `insmod` 加载两份模块，返回正确的驻留描述符并拒绝重复加载名。Core 实验产物通过了运行中接收已投递文件、工作任务校验、UI owner 激活、目录读取与篡改包拒绝的整链路模拟 |
| P4 启停闭环 | P67 实验 Core 能在运行中加载模块，停用后清除部署与暂存文件并保留用户文件和设置。重新启用须重新投递同一构建的文件，校验完成后可复用驻留记录。重启后可识别和清理残留文件，由用户重新启用。ARM 模拟已通过，手环验收待完成 |
| 手机投递 | [Chaos Android 同步器](https://github.com/Chaos-Module/Chaos-Android-Sync/tree/main) 已独立迁入 `main`，保留 P4 验证提交 `427eb3d`。内置文件管理实验模块，支持 60% 可拖动抽屉、状态刷新、批量启停、进度、失败重试和诊断预览。迁移后的全量 Flutter 回归通过 217 项，实际蓝牙联调待完成 |
| Cube 第三方开发 | Cube 支持 `--host chaos`，生成 ARM ELF 与 `.chaos-module`。Core 构建者通过 `--approve-module` 固定已审查包的摘要。Android 导入后与官方模块共用队列；Cube 示例通过原厂 ARM 加载器模拟的启停、清理和重传。实机蓝牙、发行签名与运行时更换批准目录待验收 |

```sh
python3 build.py --target p67-3.101.043 --module hello_world
python3 build.py --target p67-3.101.043 --module file_management
python3 tests/run_arm_module_checks.py dist/p67-3.101.043/modules
python3 tests/run_p67_stock_module_checks.py /path/to/vela_ap.bin dist/p67-3.101.043/modules
python3 build.py --target p67-3.101.043 --p2-probe
python3 tests/run_p67_core_probe_checks.py /path/to/vela_ap.bin dist/p67-3.101.043/p2-probe
```

### 当前可复现基线（2026-12-05）

Core 的 `4472497` 恢复了干净检出的主机回归。生命周期用例链接实际 FileManagement 和测试描述符；本项目继续保留用户删除 HelloWorld 的结果。Windows 使用 Android NDK 的 Clang/LLD 运行 `python tests/run_native_checks.py`，33 项 Rust 检查与 40 项 Python 检查通过。

FileManagement `478045f` 声明支持项目已有的两个目录适配目标。使用下列命令独立构建相同源码，P67 ELF 和 N67 模块容器通过各自的描述符、目标和静态结构检查。

```text
python build.py --target p67-3.101.043 --module file_management
python build.py --target n67-3.1.190 --module file_management
```

FileManagement `0026dda` 将预览推进到可操作的只读页面。从「插件管理 → 文件管理」打开 `/data`，每页八项并显示类型，支持上一页、下一页、刷新、空目录及读失败提示。Core 的 ABI 2 可选表尾提供无需激活上下文的读取回调。宿主关闭页面后，迟到的点击不再读取目录。独立模块单元检查 2 项通过，Core 主机检查 36 项 Rust 与 40 项 Python 通过。P67 和 N67 的独立产物均通过目标静态检查。

真机需针对两台手环各验一次：启用后打开文件管理，验证八项以上时能翻页、最后一页不会翻出空白页，刷新回到第一页，退出或停用后入口与部署文件按既定生命周期清理，重新投递后可再打开。Figma 当前需要登录查看，页面沿用已核验的共享标题、按钮及列表样式，详细对照待补。子目录导航、文件详情与写操作尚未完成，P5 以及后续各阶段继续按验收表推进。

### N67 和独立组件插件（2026-12-05）

N67 同样支持 `--target n67-3.1.190 --p2-probe`，复用本仓 N67 materializer，
将 Core bootstrap / module descriptor 入口模式分开；共用投递、SHA、UI owner启停协议。
HelloWorld/FileManagement 两个子仓分别提交 N67 target 声明，未下沉固件分支。
SDK ABI 2 可选页面扩展和 UI ABI 1 已接入；插件页资源由 Core 管理。

独立 [Chaos-Example-Module](https://github.com/Chaos-Module/Chaos-Example-Module)
不加入 Submodule，使用 `--module-path` 构建。已在两个目标生成包，并通过真实编译
Core/模块的组件画廊模拟（按钮、设置开关、进度、文字更新/变色、关闭/重进/停用）。
P67 用精确 AP 原厂加载器，N67 用实际 staged/Core/materializer；GUI/VFS/调度/
MPU/cache 为模型边界。实际命令及支持范围见 [插件文档](plugin-docs/README.md)。
普通包不启用实验，N67不增加自启动。新版本热替换、卸载、真机及恢复仍未通过。

### P4 实验投递协议

手动启动 `--p2-probe` 生成的 Core 后，可以连续发起多次请求。后台发布 `/data/chaos/p2.catalog`，供同步器只读核对协议、目标固件和各模块摘要。`dist/p67-3.101.043/p2-probe/build-report.json` 的 `p2_probe` 列出目标 AP、长度、SHA-256、模块 ID 和手环投递路径。`file_management` 的投递路径为 `/data/chaos/p2-file_management.ko.incoming`。

新版 Android 同步器将官方模块和 Cube 包收口到同一抽屉。Core 构建自动选取已登记、匹配目标且使用 ABI 2 的官方子模块，要求清洁工作树和精确 gitlink。`--approve-module FILE` 可加入经审查的第三方包，构建前校验目标、ABI、ELF 结构、长度与摘要。手环仅接受该次构建批准的摘要。同步器内置资产更新时跳过 Hello World 与第三方包，后者由用户导入并保存在手机私有目录。开发与验收见 Android 仓库的 `docs/CORE-MODULES.md`。

请求每次使用一个新的 16 位小写十六进制 token，文本以换行结束。启用先上传并关闭文件，再将临时请求文件同目录重命名为 `p2.request`。停用和查询只提交请求。等待 `p2.result` 中出现对应 token 后继续发下一条，防止单请求邮箱被覆盖。

```text
0000000000000001 enable file_management
0000000000000002 disable file_management
0000000000000003 status file_management
0000000000000004 status *
```

结果首行是 `token 模块ID 状态`，启用成功与单项状态查询可附诊断预览。目录协议 2 支持 `status *`，返回 `token * statuses` 及多行 `模块ID 状态`，用于一次刷新全部模块。`active` 和 `already_active` 表示启用，`disabled` 表示相关部署文件已清除。`stop_failed` 保留包，`cleanup_pending` 可再次停用以重试，`inactive_with_files` 表示有文件但模块处于停用状态。`delivery_required` 表示缺少新投递文件，`unverified` 表示长度或摘要不符。其他文件读写、装载及激活错误分别返回 `delivery_failed`、`deployment_failed`、`load_failed` 和 `activation_failed`。`restart_required` 表示驻留描述符异常或失败激活后无法安全回收。请求无法解析时丢弃，调用端使用超时恢复。手环侧由 ARM 模拟验证，同步器客户端由 CCN1 回环验证。

P4 最小管理闭环已交付 P67 实验实现。蓝牙传输、设备端长期运行与恢复仍待手环联调。文件管理首版部署件只有 `.ko`，携带独立资源目录的模块还需覆盖资源清理。文件管理的导航、分页、文件预览和修改操作属于 P5，系统美化仍按实际功能独立拆仓。P8 继续完成可信包来源、独立发行和 Cube 第三方模块投递。

以下保留 2026-12-04 的 P0 基线与各阶段原始验收记录。文档、主机检查、静态产物和真机结果分别记录。

## P0：初始化与完整静态功能基线

状态：**P0已完成（文档、资料治理与静态功能基线）并停止；P1未开始。** 没有正式业务开发、ELF/KO构建或设备加载。

| 项目 | 状态 | 证据 / 边界 |
|---|---|---|
| 完整读取根开发规范、保留原文件 | 已完成 | `AGENTS.md`，仅规范文件名大小写 |
| 初始化主Git仓库、独立小提交 | 已完成 | main；按文件/盘点领域分步提交，无远端/推送 |
| Apache-2.0许可证与研究忽略规则 | 已完成 | 官方LICENSE；Research、用户图稿、原始固件/逆向数据库/秘密/输出忽略 |
| 研究清单与来源/接触记录 | 已完成 | REFERENCES、PROVENANCE；原私人清单备份在忽略的.local |
| 固定旧Chaos及其他登记参考版本 | 已完成 | 三个真实Git Commit；保留研究工作树本地改动 |
| 固件与二手文档身份 | 已完成摘要登记 | p67 AP与外部副本一致，n67候选AP实测摘要；未建立ABI绑定或运行时身份检测 |
| 架构决策及门禁 | 已完成文档 | ARCHITECTURE；动态后端、ABI编码、模块格式、工具链未冻结 |
| 旧完整仓库功能台账 | 已完成静态基线 | 109条；p67 64/64页、122/122固定控制项、36个CCN1码、RW6 14/14页映射 |
| 基本入口/配置/安装恢复/通信/实验与历史差异 | 已完成静态盘点 | FEATURE-PARITY A–H；不把README、占位菜单或历史预测当实测 |
| README与阶段路线 | 已建立 | 明确只有P0文档，无可安装产物 |
| 文档/功能映射/忽略/Git最终审计 | 已通过 | 9文件、13链接、109记录、全部页面/控制/协议映射、207证据定位、12忽略样例与3研究仓库保留检查 |
| 旧版与新版真机行为 | 未验证 | 未连接设备，旧报告不继承为本项目PASS；不阻塞P0静态清单交付 |

P0验收口径：完成新仓库、许可与资料治理、固定参考提交、全部可识别源码入口的功能/边界台账、架构及分阶段路线。当前没有真机和外部客户端源码，实际运行行为与这些外部项目的完整源码复核保留为明确待验证项；不宣称达成旧功能等效或设备加载成功。

## P1：最小原生加载与主页（主机/静态产物已完成，真机待验证）

按下列顺序推进；一次只扩大最小探针所需范围：

1. **目标身份证据**：核对p67实物、精确AP、build/运行时身份及OTA拒绝条件；区分`10p`/`10pro`资料名称，建立首个Device/Target记录。缺资料时保持未批准，不能猜别名或借其他固件地址。
2. **最小ABI与工具链**：仅恢复加载/日志/分配/原生注册/UI所需接口，逐条记录参数、Thumb、调用约定、浮点、布局、线程、所有权和证据；实测Rust/LLVM/no_std/运行库后固定版本与锁文件。
3. **独立构建入口**：Python自动发现Target、绑定生成、编译/链接、必要ELF布局处理、产物报告。独立实现工具，拒绝未知目标和缺绑定，缓存按真实指纹隔离，不依赖Research参与正式构建。
4. **静态ELF/KO闸门**：验证ARM/ISA/浮点ABI、入口、节/段/对齐、重定位、符号及目标身份；确认原厂加载实际要求后实现后处理。未知格式/未定义导入不得默认为支持。
5. **独立手动Loader与Core注册**：先验证最小、非持久化手动加载，原生入口与UI owner；记录状态/错误及重复加载防护，提供实际ELF、KO和最小安装/手动投递产物。禁止自动注册开机启动。
6. **HelloWorld UI**：先用Figma+EX深入查看最新设计和组件，独立实现公共壳/卡片、导航及必要生命周期。若形成独立业务HelloWorld，从建立之初就是真实子仓库及Submodule；不能用普通目录暂代，最迟P2完成独立构建链。
7. **真机验收**：精确p67手动加载、桌面入口、进出页面、异常/重复加载、息屏唤醒和基本资源占用；记录产物摘要、动作、结果与恢复通道。没有设备继续主机构建与静态审查，真机保持未验证。
8. **阶段交付**：更新来源、Feature ID（CH-DEV-001及公共注册链），保存实际构建命令/工具链/Commit/摘要/产物位置与验证等级。P1门禁没有通过时不把后端视为定型。

P1实际入口：

```bash
python3 build.py --list-targets
python3 build.py --target p67-3.101.043
python3 build.py --target p67-3.101.043 --core
python3 build.py --target p67-3.101.043 --clean
python3 build.py --target p67-3.101.043 --regen-assets   # 需要本地 design/Chaos/
python3 tests/verify_artifacts.py p67-3.101.043
```

### P1实际结果（2026-12-04，主机/静态）

| 项 | 状态 | 证据 |
|---|---|---|
| Device/Target 配置 | 完成 | `devices/p67/device.toml`、`firmwares/p67-3.101.043/{profile,capabilities}.toml` |
| Symbol/ABI 绑定 | 完成（注册链 + UI + 时钟，共 26 条） | `symbols/{core,ui,system}.toml`，地址取自 Canopus p67-3.101.043 证据库，逐条标注 proven/static |
| 交叉编译 | 完成 | Rust 1.99.0 / thumbv8m.main-none-eabi，`relocation-model=static`，`force-unwind-tables=no` |
| 段合并与后处理 | 完成 | `toolchain/module.ld` → `.text/.rodata/.data/.init_array/.bss`，无 `.ARM.exidx`，0 未定义符号 |
| Core 最小运行框架 | 完成（静态） | `core/`：init_array 入口、64B app descriptor、116B page descriptor、主页挂载与卸载 |
| 原生应用注册 | 完成（静态） | app_id 0xC8（旧版真机验证值）+ display_name 回调 + app_lookup 前置/后置校验；见 ADR-010 |
| 资源占用检测子模块 | 完成（静态链接） | `modules/Chaos-Module-ResourceMonitor`（独立仓 + submodule），CPU/内存真实采样 |
| Chaos 主页 | 完成（像素级还原设计稿） | 两张设计稿导出的整页图 + 4 个运行时 label + 2 个 bar |
| Watchface Lua Loader | 完成（静态） | 5 页设计稿整图、部署原语沿用旧 Chaos、固件身份检测 |
| 安装包 | 完成 | `chaos-installer.bin` 150,908 字节，10 个资源 |
| 真机 | **未验证** | 无 p67 真机连接与恢复证据 |

主页 CPU / 内存读数为真实采样（由子模块发布）；存储暂无提供者，保持 `--`。

## P2–P9 验收条件

| 阶段 | 最小目标 | 通过条件 |
|---|---|---|
| P2 | HelloWorld 开发示例与 FileManagement 业务模块独立构建、加载并访问 Core API Table | 主机构建/静态产物与真机结果分开；核验跨KO/注册桥、UI注册、错误/重复加载、生命周期及资源；据实选择后端。自研Loader或静态备选须实测ADR并经用户确认后扩大 |
| P3 | 最小第二固件/机型 | 同一业务源码另目标验证，严禁串用ABI；只冻结实际需要的SDK ABI、Manifest、模块格式与目标规则；二进制复用另证 |
| P4 | 公共框架与最小管理闭环 | 独立安装、启停、诊断、数据管理；owner与在途回调清理明确，不安全撤销则重启生效 |
| P5 | 基础功能逐项重写 | 设备信息完善→文件→应用→表盘→字体→图标，每项SDK/Adapter/模块/UI/构建/主机/真机证据闭环 |
| P6 | 系统设置逐项重写 | 亮度、显示、防误触、震动、日期时间、缓存、设置扩展及台账遗漏，保存/恢复/错误行为等效 |
| P7 | 高级功能逐项重写 | 截图、录屏、背景模糊/桌面、灵动点/触控点、诊断、终端、网络/PAN等；实验项按真实能力分级 |
| P8 | ChaosConnect与独立发行/安装恢复 | 授权、包完整性/可信来源、独立更新、Full/Lite/Custom清单、回退与恢复；Link只在owner/IPC证据支持时拆分 |
| P9 | 全功能、多目标与发布验收 | 对照台账逐项确认操作/系统副作用/配置迁移/回收/稳定性，完成可信发布、错误目标拒绝及恢复；差异由用户决定 |

用户可按真实依赖调整顺序，但不取消全功能目标或跳过架构门禁；任何阶段不一次开发所有业务模块。

## 当前待解决问题

- **设备与恢复**：尚未建立本任务可用的p67真机连接与独立恢复证据，P1/P2设备门禁待满足。
- **固件身份/ABI**：只有镜像摘要与二手线索，没有运行时等价身份、批准Symbol或原厂跨KO解析/服务表发现证据。
- **来源授权**：AGPL参考仅研究；Shell++、SysPatch、第三方图形/字体/拼音表和R-OTHER原证据/许可待补。高风险组件要安排独立实现及审查，不声称当前Agent满足严格净室。
- **外部客户端**：Android、插件、制作台的独立仓库/Commit未登记，设备侧接口已盘点，客户端行为待源码和设备补证。
- **设计**：现有本地用户图稿保留，最新Figma URL/修订未固定，P1 UI前按规范研究，不在P0实现UI。
- **独立模块可获取性**：当前没有子仓库或远端授权。后续本地真实仓库实验必须说明公开递归克隆/发布阻塞，不自动创建或推送远端。
- **第二目标**：n67有AP但未批准；.036等候选条件需评估，不以同型号或地址相似证明兼容。

## 可复核命令与结果

以下为P0资料/文档核验，**没有构建命令或二进制产物**：

```sh
# 查看新项目提交与范围
git status --short --branch
git log --reverse --oneline
git ls-files
git diff --check
# 固定旧版页面与远程控制清单（只读Git对象）
git -C Research/Chaos-Module show b2dcd6b9315552d5becce52a2181cc322f8f9a51:supervisor/src/page/registry.rs
git -C Research/Chaos-Module show b2dcd6b9315552d5becce52a2181cc322f8f9a51:supervisor/src/control_catalog.rs
# 研究仓库状态与提交，保留原有本地改动
git -C Research/Chaos-Module status --short
git -C Research/Canopus rev-parse HEAD
git -C Research/Minecraft rev-parse HEAD
# 指纹（本地固件不分发）
shasum -a 256 Research/Firmware/10p-p67/3.101.043/miwear.watch.p67tc_v3.101.043_full_a4ce8564/vela_ap.bin
# 应忽略研究/输出/秘密；应不忽略未来锁文件
git check-ignore Research/example build/example dist/example .local/example .env sample.i64 sample.bin
git check-ignore Cargo.lock
```

`git check-ignore Cargo.lock`实际退出1且无输出，表示未来正式锁文件可纳入版本管理；不是失败。最终结果如下。


### P0实际验收结果（2026-12-04）

| 检查 / 实际命令类别 | 结果 |
|---|---|
| `git ls-files` / Python标准库根文件集合核验 | PASS：恰为规定的9个根文件，无源码、原始资料、资源、gitlink或产物入库 |
| Python Markdown本地链接检查 | PASS：13个文件链接目标存在 |
| Python固定Git对象与台账交叉核验 | PASS：109个唯一功能ID且每条含状态；64/64 p67页面；122/122固定控制ID；36/36 CCN1操作码；14/14 RW6页；无漏项/重复控制ID/未定义功能引用 |
| Python固定源码路径与行号检查 | PASS：207个源码/文档定位存在，行号未越界 |
| `git check-ignore`正反例 | PASS：12类资料/输出/秘密/缓存样例被忽略，Cargo.lock/README/REFERENCES不忽略 |
| AP与文档摘要/副本比对 | PASS：p67 AP为519307…5756ec，13,795,728字节；n67候选AP与三份文档完整SHA-256已入REFERENCES；p67外部副本及OtherDocs副本一致 |
| 三研究仓库`rev-parse HEAD`/`status --porcelain`/`git diff HEAD`摘要 | PASS：与本次只读盘点快照一致；保留旧Chaos单个本地改动和Minecraft两个缓存，Canopus仍干净 |
| `git diff --check` / 提交前`git diff --cached --check` | PASS：本次各提交均通过 |
| `git status --porcelain` / `git remote` | 审计时工作树干净，未配置远端，未推送；验收记录提交后再确认 |
| 新项目构建、ELF/KO、安装、真机 | **未执行 / 无产物 / 未验证**；P0无build.py或工具链，不运行或复用旧项目测试结果 |

审计以Python标准库临时脚本执行，无新依赖/测试框架或正式业务代码；本地结果保存在忽略的`.local/p0-validation.json`，公开可复核基线为本文件、REFERENCES与FEATURE-PARITY索引。P0静态范围没有未完成项；真机与客户端源码、许可、运行时身份和加载风险继续保持上文待解决状态。

### 小粒度提交索引

以下为验收记录提交前的实际Git历史；本节本身的提交由`git log --reverse --oneline`补全，最终Hash见任务报告。子仓库未创建，研究仓库未提交或改写。

| Commit | 内容 |
|---|---|
| `31a0fc9` | chore: initialize repository with development rules |
| `4526408` | chore: exclude research assets and generated files |
| `82c2df3` | chore: add official Apache-2.0 license |
| `00c4e6a` | docs: pin research sources and firmware fingerprints |
| `01e15b6` | docs: establish provenance and independent implementation boundaries |
| `474e282` | docs: record architecture decisions and loading gates |
| `720071f` | docs(parity): inventory core device and management behaviors |
| `ec9c0a0` | docs(parity): inventory appearance input and capture behaviors |
| `bbfdf53` | docs(parity): inventory terminal network and remote interfaces |
| `1d31767` | docs(parity): inventory installation recovery and legacy platform limits |
| `05986aa` | docs(parity): map all native pages and fixed remote controls |
| `a7810cf` | docs(parity): audit protocols legacy pages and verification gaps |
| `2dfbde2` | docs: extend research coverage to legacy ports and service components |
| `2d88213` | docs: record additional source exposure and asset provenance risks |
| `eac819a` | docs: add project overview and P0 scope |
| `77d7089` | docs: define staged roadmap and P1 acceptance tasks |
| `87614a5` | docs: mark P0 static baseline complete |


最终复核补充：验收记录提交后观察到`.gitignore`持续出现任务外改动（先增加末尾空行，随后追加`/*.MD`与`/*.md`规则，来源未确认）。保留未提交，不代用户暂存或清理；根Markdown已被跟踪，不会被新规则从Git移除。此前所有已提交内容的空白检查通过，最后一次工作树`git diff --check`退出0；工作树仍有`.gitignore`修改，不能称为干净。P0文档与静态盘点结果不变，Research/秘密/产物的忽略规则仍通过检查。

## 2026-12-04：设置底部入口与空白主页修复

对应 CH-INSTALL-002、CH-INSTALL-004 的 settings 子项；CH-INFO-001 的主页显示前置条件。修改仅主仓库，两个子仓库 gitlink 不变。

- `858bcf5`：修正 app_install 的 void ABI，通过注册表确认结果后继续发布入口。
- `1d5502f`：图片按 create(parent,NULL) → set_src 绑定资源，修复主页静态层未加载。
- `10bf2b5`：固件原始设置表与布局入目标 ABI 配置；全局/live 表写前校验；列表重建等待不再受8次限制；相同状态不反复写闪存。
- 同步记录精确 AP 调用点、独立审查、研究副本无 Git 元数据及来源接触边界，见 `firmwares/p67-3.101.043/abi/runtime.md`、PROVENANCE、REFERENCES。本记录提交 Hash 由任务报告给出。

实际执行：

```sh
rustc --edition=2021 --test tests/app_registration.rs -o /tmp/chaos-app-tests
/tmp/chaos-app-tests
rustc --edition=2021 --test tests/ui_images.rs -o /tmp/chaos-image-tests
/tmp/chaos-image-tests
rustc --edition=2021 --test tests/settings_entry.rs -o /tmp/chaos-settings-tests
/tmp/chaos-settings-tests
python3 -m unittest discover -s tests -p test_settings_abi.py
python3 build.py --target p67-3.101.043
/tmp/chaos-validation-env/bin/python tests/verify_artifacts.py p67-3.101.043
/opt/homebrew/opt/lua/bin/luac -p loader/watchface/loader.lua
/opt/homebrew/opt/lua/bin/lua tests/run_loader.lua dist/p67-3.101.043/assets
```

| 验证 | 实际结果 |
|---|---|
| 注册/生命周期、图片、设置预检/重试、构建配置 | 8项主机测试通过；ABI配置拒绝测试含12类错误输入 |
| 精确 AP / 设置表 | 重算 AP SHA-256 符合 REFERENCES；offset 0xD0FB8C 十字逐项与配置一致 |
| 独立固件审查 | void注册契约、create→set_src、页面回调/所有权、设置表均复核；无新增阻塞问题 |
| ARM 构建 | Rust 1.99.0、thumbv8m.main-none-eabi；ELF32 little-endian ET_REL EM_ARM、init_array存在、0未定义符号；已有4条mem内建函数签名警告保留 |
| Core / 安装测试包 | `dist/p67-3.101.043/chaos_core.ko` 11,584字节；`chaos-installer.bin` 211,739字节 |
| 安装包 / 页面资源 | 10项容器资源、preview、ELF静态检查通过；7张页面图在动态区域外逐像素一致 |
| Lua | 语法检查通过；现有无界面模拟测试37节点、14点击区域通过（不是设备执行） |
| Git | 主仓细粒度提交，无推送；子仓状态不变 |
| 真机、第二目标、持久化回退 | 未执行 / 未验证；P1设备门禁和P2后端选择不因此通过 |

临时 Python 验证环境仅装 Pillow 13.0.0 用于现有像素比对，不是设备依赖。新产物为内部手动加载测试包，已有发布许可与恢复门禁仍保留。下一步：设备重启清除旧驻留回调后，使用新测试包手动注入，检查设置底部入口与应用列表入口均显示主页，再验收滚动、返回重进、息屏唤醒及 timer 回收；未知 Hook 必须拒绝，不用热卸载绕过。

## 2026-12-04：注入完成后界面卡死的定位与补充检查

用户复现基线为 `867e35a` 原版安装包（216,235 字节，SHA-256 `3adb02764b1376445569b0ad042eadfd64a69713727f2075bf82aea35e1980e6`）。用户报告：出现“已注入Chaos”后界面不响应，NSH 的 `date` 正常；关闭“注入到设置”后不再卡死。由此排查范围收敛到设置注入回调，不能将同步 `insmod` 阻塞解释成已确认根因。

`a2a1bf0` 增加诊断阶段文件 `/data/chaos/settings.trace` 和 Rust panic 标记 `/data/chaos/panic.state`；各阶段最多写一次，重建重试不会无限写闪存。这个包保留原始 Lua 与 Hook/刷新行为，只用于定位。Core 17,428 字节，安装包 217,391 字节，SHA-256 `3de1eceff99f9e66da7717bb5b3502e103f8e71df18678cd9f5f09dad61e84e6`。已通过主机检查、ARM 构建、容器/ELF 静态校验和上传后回下载字节核对；设备结果仍待用户回传。

用户随后报告诊断包仍卡住且当时无法使用 NSH。已改为请求在重启后、重新打开注入表盘之前读取持久化阶段文件；尚未收到文件内容，不能据此推定整个内核已崩溃或某个具体调用已确定失败。

后续相关修正（用户已扩大排查范围）：

| 提交 | 内容与验证 |
|---|---|
| `e89c414` | `--clean` 在删除前校验已登记目标；临时目录回归证明原版可越界删除，修正后拒绝并保留旁侧文件 |
| `cb26436` + `2c5ddcf` | C 内存函数及 AEABI 转发使用编译器要求的指针类型；完整 ARM 构建通过，原 4 条运行时符号签名告警消除 |
| `dc6aa44` | `--core` 实际跳过安装器；独立清理构建验证仅产出 ELF/KO/报告，完整构建仍产出正常安装包 |
| `a554d21` | 从精确 AP 的 `/proc/modules` CSV 识别驻留 Core，保留旧 `/dev/chaos` 探测；模拟测试覆盖已驻留拒绝及相似名称放行 |
| `85018f2` | 生成绑定内容不变时保留源文件 mtime；单元测试及实际 Cargo 缓存复用通过，统一检查入口纳入全部 Python 回归 |
| `a22552e` | README 更新到当前 P1 源码、子模块及实际构建/测试方式 |

对应 CH-INSTALL-001/002/004/007 及公共构建路径。两个业务子仓库 gitlink 未变，所有提交仅在本地工作分支，未向 GitHub 推送。完整主机检查包含 18 项 Rust 检查与 7 项 Python 回归，Lua 模拟与安装容器/ELF 静态检查通过；未执行设计稿像素比对，因为本工作区没有本地设计源。

以上为定位初期记录。后续根因与修正如下，设备验收仍需与主机结果区分。

### `f4bc49e`：ARM 内存辅助函数递归修正

用户重启后读出 `settings.trace` 为 `02 global-preflight`，`panic.state` 不存在。这将故障范围缩小到设置表读取及指纹预检，尚未执行 Hook 写入或刷新。

独立检查用户使用的原版 `867e35a` ELF：`__aeabi_memcpy` 的 `0xF60` Thumb 尾跳重定位仍指向 `__aeabi_memcpy` 自身；`__aeabi_memmove` 的 `0xF68` 调用也指向自身。包装函数调用 C 名称 `memcpy` / `memmove`，被 LLVM 按内建函数再次降为 AEABI 调用。设置表预检复制 40 字节数组时进入该循环，不会产生 Rust panic。

修正后 C 入口和 AEABI 入口分别调用普通 Rust 名称的逐字节 volatile 实现。ELF 校验增加内存辅助函数调用图检查，合并同地址别名，拒绝直接/间接递归；原版产物被实际拒绝。新增四项标准库 ELF 回归覆盖正常转发、自递归、别名和间接循环。

使用 pyelftools 0.32 + Unicorn 2.1.4 实际加载并重定位 ARM ELF：原版 `__aeabi_memcpy` 在 50,000 条指令预算内不返回；修正后 65 项复制、双向重叠移动、零长度、填充、清零及 canary 检查通过。完整主机检查为 18 项 Rust + 11 项 Python；Lua 模拟、ARM 构建、8 组内存辅助入口调用图及容器/ELF 静态检查通过。

修复测试包：Core 17,452 字节，安装包 217,737 字节，SHA-256 `4897b47c0ac43f3211d6169c295fd5f5fa37b2000e07d0db05b61541b28053c0`。已上传到用户指定 Hostize，并回下载逐字节核对；仍保留设置阶段文件以支持进一步复测。

**用户真机反馈通过："注入正常，设置入口也能打开"。** 这确认本轮手动注入及设置入口可用，原卡死问题在该用户设备上不再复现。此结论不扩大为第二目标、长期稳定性、恢复、自启动或全部页面生命周期的验收。

## 2026-12-04：完成Core软件设置与关于的主机实现

承接当前工作区c3dad12及此前f4bc49e内存辅助递归修复；既有用户真机反馈“注入正常，设置入口也能打开”保留，本轮没有将历史候选包/主机结论覆盖该事实。新增页面的实机验收独立待测。

用户本次范围：主页右上角“⋯”进入软件设置；关于及其内容由Core持有。根据追加指令，软件设置只显示关于；ChaosConnect、应用图标卡片暂不做，主页工具标题和未实现卡片全部去除。Figma软件设置2:80、关于2:112逐层读取，原型连接与几何已核对。

| Commit / 仓库 | 本轮完成 |
|---|---|
| 主仓7c96d98 | Cargo版本、真实UTC编译日期；SOURCE_DATE_EPOCH可复现；日期calendar用例 |
| 主仓cb6ffb0 / 2f2acb8 | 普通Card/flat/颜色/字体事实绑定、256B设备属性读取；修正timer删除地址 |
| UI子仓d3cd45b12ccab90f1a50f04a866cb9706ca5d37a | 原生Info/Navigation/Contributors/TitledHeader，运行时借用字符串、完整UTF8长值换行 |
| 主仓6083adb | 0/1/2三页注册、真实组件驱动、更多→关于、返回、滚动、独立时钟生命周期及生产链集成检查；gitlink已更新 |
| 主仓f5bacec | 包含返回/关于logo资源，主页内容图裁为336×400去掉占位工具，Loader部署清单同步 |
| 主仓e983ac0 / 0b0590c | ARM审计补MOVW/MOVT，原图/调色板差异检查和工具区删除门禁 |

旧功能映射：CH-INFO-003（关于，按用户授权放Core）、CH-INSTALL-002（原生页内导航）、CH-INFO-001（保留真实统计，去掉未实现工具占位）。整个About历史功能台账及其他模块不因此全部完成。ResourceMonitor子仓6ccb2d2未改；没有推送。

实际命令与结果：

```sh
python3 tests/run_native_checks.py
rustc --edition=2021 --test core/build.rs -o /tmp/chaos-build-date-tests
/tmp/chaos-build-date-tests
python3 build.py --target p67-3.101.043 --core
python3 build.py --target p67-3.101.043
python3 -m unittest discover -s tests -p 'test_*.py'
/tmp/chaos-validation-env/bin/python tests/run_arm_memory_checks.py dist/p67-3.101.043/chaos_core.elf
/tmp/chaos-validation-env/bin/python tests/verify_artifacts.py p67-3.101.043
/opt/homebrew/opt/lua/bin/luac -p dist/p67-3.101.043/loader.lua
/opt/homebrew/opt/lua/bin/lua tests/run_loader.lua dist/p67-3.101.043/assets
```

20项Rust运行逻辑+1项构建日期用例通过；Python最终14项通过。集成用例执行生产主页、Core pages、组件驱动、真实组件子库及about_data，固件边界mock；覆盖三页注册、更多/关于点击、未实现项不存在、真实属性来源及失败、长型号全文/高度、pause/resume去重与destroy后迟到tick。最终ARM构建无新告警，ELF32 ARM ET_REL、init_array、0未定义符号、8组内存helper调用图通过；65项Unicorn实际ARM内存指令检查通过。可选审计依赖安装在临时主机环境，初次缺依赖及不支持47/48的审计错误已解决，没有绕过检查。rustfmt未随固定工具链安装，未擅自变更编译工具链。

13资源安装容器/preview/ELF、七张既有设计图非动态区像素比对通过（主页content为336×400）；返回图导出逐像素相同，关于logo适配I8最大通道差8并保留原始PNG。Lua语法与38节点/14点击区模拟通过。精确AP核实新UI绑定及47/48原生loader支持，独立限定审查无剩余阻断意见。没有执行新页面真机、OTA/第二目标、自动启动或恢复验收。

代码输入主仓0b0590c，Core26,848字节，SHA-256 8bb8577bd2a97e49d159d50ece98e95e34b94cee450ea98709d27fcea03dc9ec；内部测试包dist/p67-3.101.043/chaos-installer-core-pages-0b0590c.bin与默认包相同，228,054字节，SHA-256 43488432cb2ae81d7243f14680faae1015735f54f729546f06e2d65acac5b850。源实际Core版本V0.1.0，当前编译日期2026-12-04（UTC），不是设计样本V0.0.0/2026-01-01；设备两值留给运行时读取。core-pages-verification.json存于忽略dist，原始固件和研究资料未入包。

下一步：在p67/3.101.043重启后用新包手动注入，验证右上角“⋯”、关于完整滚动、返回栈、真实型号/固件、息屏恢复和重复进入。此前注入/系统设置入口通过不能替代这些新增页面的真机验证。长期许可、发布来源及P2动态架构门禁仍按既有规则。

## 2026-12-04：Core信息三项补正

对应CH-INFO-003及安装器显示：0c5c34d将编译时间改为YYYY-MM-DD HH:MM（北京时间UTC+8），保持SOURCE_DATE_EPOCH可复现；363545c解决ro.product.model缺失时的设备显示，优先实际属性，否则严格匹配运行时固件版本与完整Build后采用本项目Device登记名；fdccf1e将表盘Chaos版本文案改Core，构建时从同一Cargo.toml注入版本，无独立2.0.0常量。关于与表盘共用Core包版本来源，当前为0.1.0。

参考用户指定课程表p67资料，AP身份与本目标一致，仅借鉴Device与Firmware分离登记事实。没有复制其ABI头或受限实现，没有以未知目标回退为p67。新增主机用例覆盖属性正常、属性缺失且精确匹配、版本错误、Build错误、全部属性不可读、Core版本模板及本地时间跨日。主机21项Rust运行逻辑、2项构建日期用例、15项Python通过；完整ARM构建、65项内存指令、13资源容器/ELF/图片、构建Lua语法和Core:0.1.0实际文本检查通过。本轮没有真机复测。两个子仓均未改动，无远端推送。

实际执行python3 tests/run_native_checks.py；rustc --edition=2021 --test core/build.rs -o /tmp/chaos-build-time-tests并运行；python3 build.py --target p67-3.101.043；临时Python环境执行tests/verify_artifacts.py及tests/run_arm_memory_checks.py；Lua运行tests/run_loader.lua dist/p67-3.101.043/assets dist/p67-3.101.043/loader.lua 0.1.0。

代码输入fdccf1e80984e18b0399e8e9e48428e7d7618340，Core27324字节，SHA-256 49bc5530265a94215c18382b8ada0a69f9f08349685c7187fa3ba3df20b64895。dist/p67-3.101.043/chaos-installer-core-info-fdccf1e.bin与默认包相同，228619字节，SHA-256 49703e44af3dc8e8a830c8bbbf48244ddf6279114ec6d1745630c749b9f45fe9。实际嵌入BUILD_TIME为2026-12-04 19:12。下一步在设备重启后验证表盘Core版本、关于页设备名及分钟时间；显示回退机型不等同于读到了缺失的型号属性，不掩盖未知固件或其他属性读取失败。

## 2026-12-04：运行设备两行与圆角安全区

用户实机截图显示型号被十字符硬切成三行，末行接近圆角。按明确要求修正，Figma只读复核运行设备卡片2:192的324宽/36圆角/20左右内边距及28字号。组件子仓86bb2ef新增按词换行wrap_words，ASCII一格、其他UTF8字符两格，型号用17格；Xiaomi Smart Band\n10 Pro及Ceramic型号均两行，不切开单词，不截断内容。多行正文保持284宽、每行37高，底部安全留白从14增加到20；单行设计不变。Core f249dbf按共享组件高度安排后续卡片，主仓1189689修正主机测试的跨换行空格归一化，未修改设备数据来源。

实际python3 tests/run_native_checks.py通过22项Rust/15项Python；python3 build.py --target p67-3.101.043成功；临时审计环境执行tests/verify_artifacts.py和tests/run_arm_memory_checks.py，容器/ELF/资源及65项ARM检查通过。生产页集成断言型号正文精确两行、label284×74、卡片底部20px。仅构建默认dist/p67-3.101.043/chaos-installer.bin（230411字节），没有额外命名副本。新安全区与真实字体布局仍待设备复测；未宣称模拟字体测试等同实机。对应CH-INFO-003，ResourceMonitor未改，无推送。


## 2026-12-04：表盘磁盘更新与自启动协议适配（自启动仍阻塞）

用户要求参考旧Chaos更新行为及指定MIBAND10PRO-AUTORUN接入规范。对应CH-INSTALL-001/003/006/007。旧版仅作行为研究；外部仓库未修改，没有推送。

| Commit | 内容 |
|---|---|
| 36ed044 | KO/表盘共享按资源内容生成的不可变目录，避免驻留Core更新中读到混合图片 |
| a4f096c | Core入口先比对精确AP只读version/完整Build/NUL，再调用固件API；主机逐字节错误输入检查 |
| 14ee56a | 完整包校验、分块临时文件/回读/rename、KO最后提交；驻留只更新磁盘；rc.d协议与故障用例 |
| bb684f1 / 9592e17 | 来源及协议记录、容器实际脚本/KO/资源命名空间及校验表一致性检查 |
| b479dff | 幂等注册无额外属性快照写盘，错误概要限定卡片宽度 |
| e3c8727 | 最新Figma底图；上卡注册、下卡取消注册；重复注册不会反向取消 |
| 0408e2e | 自启动能力按现有profile门禁渲染为false，禁止新增注册；仍允许在错误固件下撤销已知自己的片段 |

自启动**没有完成**。独立审查核实lv_timer_create会直接修改全局链表并同步调用resume回调，不能把它当作NSH→UI投递。UIKit before/after刷新、平台页面表、媒体及data_proxy固定consumer都不满足；C++任务队列的UI实例及对象所有权未证实，未采用。保留`loader.persistent_autoload=false`；生产表盘注册按钮明确报未验证，不写片段，取消注册可用。没有添加新Loader后端、控制设备或假DQ实现，也未修改管理器的系统启动链、总闸或flash。下一项是精确固件主UI安全投递接口取证与最小非持久化NSH加载验证，通过后才能重新审查自启动门禁。

实际验证：`python3 tests/run_native_checks.py`通过23项Rust/16项Python；后续仅Lua/打包改变再次运行16项Python通过。`python3 build.py --target p67-3.101.043`成功；`luac -p dist/p67-3.101.043/loader.lua`及`lua tests/run_loader.lua dist/p67-3.101.043/assets dist/p67-3.101.043/loader.lua 0.1.0`通过。`lua tests/loader_updates.lua dist/p67-3.101.043`最终21场景通过：首次安装、驻留更新、配置/旧资源保留、损坏包/开关并发/短写/关闭/回读/rename失败、未知驻留不加载不清理、未知固件拒绝、生产自启动门禁拒绝，以及错误固件仍可取消；协议注册分支仅使用显式host-only能力模型测试，不能混称生产自启动已通过。独立审查确认门禁前置是必需条件。

临时审计环境运行`tests/verify_artifacts.py p67-3.101.043`及`tests/run_arm_memory_checks.py dist/p67-3.101.043/chaos_core.elf`，13资源容器、ELF、资源路径/校验表一致性、最新自启动底图非动态像素以及65项实际ARM内存指令检查通过。Core29,624字节，SHA-256 `50b6faaf1c881e55260eecb5e64c4884ed3f56f1b28c220faa24cdf6bb63845a`；默认安装包236,863字节，SHA-256 `f4aabbabd542335c457a8cebf7864789fb3e2b1d453f9aa4d6386e10f5134c19`，路径`dist/p67-3.101.043/chaos-installer.bin`，最终代码输入936b4bd（仅文案补正已有注册的取消提示）。没有另存带后缀安装包。两个子仓gitlink分别保持ResourceMonitor6ccb2d2、UI86bb2ef，无修改。

本轮无真机更新、开机或断电恢复验证，不取代用户先前“注入正常、设置入口可打开”的已有反馈，也不宣告P2动态模块或持久化发布门禁通过。包载荷Adler-32不是签名，正式发行来源/恢复门禁继续保留。

独立复核0408e2e确认生产包注册第一条即被门禁拒绝、RC_PATH没有写入旁路、取消路径只删除逐字匹配自己的片段，错误固件仍允许恢复撤销；显式主机协议模型未进入产物。936b4bd补正有旧片段时显示“已注册，请先取消”，重新完整构建与21场景通过。


## 2026-12-04：恢复实际注册入口，分开记录开机验证状态

用户明确指出注册按旧Chaos逻辑接入即可。重新核对职责：注册只投递自己的`/data/rc.d/chaos.sh`，应用启动链及开机执行由外部管理器负责。上一节将“开机尚未验证”扩大为“禁止写注册片段”的产品限制现已撤销；此前禁用状态只作为历史记录，不代表当前包行为。

主仓`1e5648a`删除AUTORUN_SUPPORTED模板和注册拒绝分支；生产表盘“注册自启动”在检查精确目标、已部署KO/资源及已有管理器后写入纯命令片段；重复注册跳过写入，“取消注册自启动”删除自己内容完全匹配的片段。两者均不执行片段、不加载/卸载模块、不修改管理器总闸和/data/rc，完成后提示到管理器应用/重建。保留所有权/错误回读与未知目标检查，未改Core/native代码。

构建报告分为`autostart_registration=rc.d`和`persistent_autoload_verified=false`，后者只记录实机验证状态。21组Lua场景直接执行实际打包脚本，删除先前host-only替换开关；覆盖实际注册/取消、幂等、不执行启动命令、缺管理器、片段写入失败、外来/不可读脚本保护和错误固件下撤销。Python16项、Lua语法/38节点UI模拟、安装器13资源/ELF/资源路径校验及非动态像素比对通过。

实际执行`python3 build.py --target p67-3.101.043`成功，只更新默认安装包`dist/p67-3.101.043/chaos-installer.bin`，236,619字节，SHA-256 `82bbdf4c147030fc6432a4f78ddf2b2f80ba67e8b6cb1de2448055c9da4ecfda`。Core仍为29,624字节，SHA-256 `50b6faaf1c881e55260eecb5e64c4884ed3f56f1b28c220faa24cdf6bb63845a`，未改native行为，无须重复ARM指令检查。两个子仓保持ResourceMonitor6ccb2d2/UI86bb2ef且工作树无修改，没有推送。对应CH-INSTALL-003；设备上的注册、管理器应用、开机UI及恢复仍需真机验证，不将主机通过标为开机通过。


## 2026-12-04：清除重置确认提示（CH-INSTALL-006）

按用户更新Figma“Lua清除重置”118:875实现。`caf05ea`新增原始PNG、动态时钟遮罩/I8资源及打包清单，14资源容器与非动态像素核对通过；`11968de`将设置页“清除重置”改为只打开提示，左上返回设置并取消，右上红色垃圾桶仅在本次确认页仍有效时执行清除。打开/取消不进行文件IO，确认在IO之前消费，返回/导航/重复/迟到点击不能继承旧确认；加载流水线运行时不能打开或执行清除。

确认后沿用已有边界：先撤销内容匹配的自有启动片段；驻留/状态不可知时保留KO及资源，自动进入日志说明去管理器重建并重启后再清除。外来/不可读/无法删除的启动片段拒绝，清除命令失败时进入日志，不展示成功、不自动重试；成功返回主页。没有更改Core、固件绑定、自启动注册行为或业务子仓。

实际执行`python3 build.py --target p67-3.101.043`成功，默认`dist/p67-3.101.043/chaos-installer.bin`255,541字节，SHA-256 `138d8c173fafacbdaedb8803ead3580bd967ab5a575561f952128d3a2807128a`。Core保持29,624字节及上轮摘要不变，没有另存安装包副本。`luac -p loader/watchface/loader.lua`、`lua tests/run_loader.lua dist/p67-3.101.043/assets dist/p67-3.101.043/loader.lua 0.1.0`通过（43节点、5底图、16点击区）；`lua tests/loader_updates.lua dist/p67-3.101.043`24场景通过，新增打开/取消零写盘、未打开时确认无效、确认后仅清理自己数据、重复确认、删除失败可见错误，并让既有驻留/未知状态/外来脚本测试经过确认页再执行。16项Python通过；临时验证环境执行`tests/verify_artifacts.py p67-3.101.043`，14资源、容器脚本/KO一致性、ELF、八张整页非动态像素检查通过，新提示页除时钟外与设计相同。未改ARM代码，不重复指令测试。

ResourceMonitor保持6ccb2d224e58cac8af5ae2d2f6112f2ddbaa32b4、UI保持86bb2ef527a2026f3f0a6f32dc0d8f1cc181c885，主仓和两子仓状态已核对，无推送。实机字体时钟/触控返回、重启后实际清除仍待设备验收，不把主机模拟标为真机通过。


## 2026-12-04：修正在线重置和确认后的导航（CH-INSTALL-006）

用户实机反馈：清除被要求先重启，确认后进入日志。原因是此前把整个安装目录与用户数据一起删除，驻留保护又直接中止并跳日志。`f16fde7`改为保留`chaos_core.ko`和完整`assets/`资源树，仅重置其他配置、诊断、用户文件/子目录及自己的启动片段，无需重启；未知驻留状态同样可清理数据，不重复加载或卸载Core。

红色按钮消费本次确认后立即回主页，通过已有协程timer分拍清理，完成显示“清除完成”；失败留在主页显示失败概要，详细日志由用户主动打开。成功后两个开关及内存设置恢复默认，旧确认不再生效。只读NSH ls在64KiB上限内枚举根目录项，解析完整列表并校验范围；普通文件通过Lua API删除，子目录通过Lua rename移至固定`.reset-trash`再删除，任意目录名不进入shell。清理结束再次枚举核对，不用整目录rm绕过运行文件保护。目录异常、截断、符号链接格式、路径越界或删除错误不冒称成功；不存在强制日志导航。

实际`python3 build.py --target p67-3.101.043`成功，默认`dist/p67-3.101.043/chaos-installer.bin`258,605字节，SHA-256 `fbec6db565b5ae1d3b2f798c61c04bd489435445883a69b6af04b6c7ec0db635`。Core29,624字节、SHA-256 `50b6faaf1c881e55260eecb5e64c4884ed3f56f1b28c220faa24cdf6bb63845a`与前轮完全相同，未改native ABI/代码，不重复ARM指令检查，没有额外安装包副本。

`luac -p loader/watchface/loader.lua`、实际打包Lua UI模拟（43节点、5底图、16点击区）及`tests/loader_updates.lua`26场景通过；新增驻留/未知状态在线清理、配置/日志/隐藏文件及含空格嵌套子目录删除、所有新旧资源保持、主页成功/失败结果、固定shell路径和目录列表错误拒绝，既有取消零写盘/重复确认等保留。16项Python与`tests/verify_artifacts.py p67-3.101.043`14资源容器/ELF/脚本及资源一致性/非动态像素检查通过。两个业务子仓gitlink及内容未变，无推送。真机在线清理仍待复测；此前“需要重启/进入日志”反馈不算本轮修正通过，旧章节只记录历史行为。


## 2026-12-04：新增 Xiaomi Smart Band 9 Pro / N67 3.1.190（第二目标主机通过）

用户指定精确固件及 MC 安装行为，要求 UI 完全沿用组件库。已登记 `n67-3.1.190`：Cortex-M33/soft ABI、336×480、LVGL8，AP SHA-256 `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`。外部固件/MC 只读，没有原厂字节、AGPL 实现或 MC 资源进入构建。主要来源与边界见 REFERENCES/PROVENANCE，实际 ABI/风险见 firmwares/n67-3.1.190/abi/runtime.md。

| Commit | 配套实现 |
|---|---|
| 7e40433 | 精确 Device/Target 身份和符号证据 |
| d2b2d7e / ad47a6a / 58bac20 | 独立 ELF 检查计划、完整校验后重定位、Lua 自有缓冲验证 |
| 2f2cef9 / 5dc89f1 | 按目标隔离绑定/Cargo 缓存、共享资源无损 v8 转换 |
| 7df04c3 | 同一组件/主页/更多/关于、60B app/112B page 与设置底部入口适配 |
| 386d5bf / c37b010 | 两级原生加载、NSH 后同步 UI 控制确认、默认完整安装包 |
| 3ac5711 | 只提取经过严格验证的 ROPI 段，正确允许链接器字符串合并标记 |
| 8b616c7 | 清理失败保留 Lua owner 并拒绝重试，覆盖写成功但回读失败 |
| c932b05 | 错误后端/UI/AP 拒绝、目标隔离回归、包与当前 ELF 一致性检查、构建元数据 |
| 8eeeba4 | 精确 ABI、能力与主机/设备验证状态分开记录 |

实际执行 `python3 build.py --target n67-3.1.190` 成功，仅输出默认 `dist/n67-3.1.190/chaos-installer.bin`，没有另存后缀包。Core KO 31,604 字节（仅中间检查产物），实际加载 flatbundle 的映像 13,748 字节、163 条运行时 fixup；stage0 596 字节、stage1 1,283 字节。完整包 4,794,281 字节（v8 ARGB 资源较大），SHA-256 `e6b87c8b74eabdf4cc8a1ae7aad7c68d5386114b96538a4f8d61277c0763ed40`。build-report.json 记录本次源码/工具链/AP/载荷摘要；发行签名、恢复和设备门禁未通过。

本轮实际验证（临时审计 Python 使用 pyelftools0.32/Unicorn2.1.4/Pillow，Lua 使用 Homebrew Lua）：

- `tests/run_native_checks.py`：23 项 Rust、27 项 Python 全通过；含真实编译 ELF、两个基址 ARM 执行、先验证再写及真实 stage 段契约，未跳过 Unicorn。
- `tests/run_n67_core_checks.py <精确AP>`：10 项实际 ARM stage→Core 检查通过；分配/MPU失败、错误身份/短读/损坏包回收、NSH阶段不碰UI、R注册三页/幂等、设置14→15行、主页→更多→关于→返回、属性/字体/颜色、pause/destroy timer回收。固件 API、缓存/MPU/VFS/GUI 是模型边界。
- `tests/loader_updates.lua dist/n67-3.1.190`：2 组实际打包 Lua 流程通过；身份/完整Build/载荷错误均在 native执行前拒绝。
- `tests/n67_backend.lua <实际backend>`：9 场景通过，含失败清理与强制GC后owner保留、阻止重试、bitmap写成功读回失败；`tests/n67_workspace.lua` 所有只读所有权/布局/边界场景通过。
- `tests/verify_artifacts.py n67-3.1.190`：17资源容器、当前ELF/bundle对应、额外载荷摘要/目标文本、图片转换与规范资源一致、整页非动态像素检查通过。`tests/run_arm_memory_checks.py dist/n67-3.1.190/chaos_core.elf`：65项通过。
- `python3 build.py --target p67-3.101.043` 与实际打包 Lua UI 模型/26组更新、自启动注册、在线重置场景通过回归；P67 Core仍29,624字节。两个目标没有共用机器码或缓存输入。

未修改两个子仓，固定 ResourceMonitor `6ccb2d224e58cac8af5ae2d2f6112f2ddbaa32b4`、UI `86bb2ef527a2026f3f0a6f32dc0d8f1cc181c885`，工作树无修改，无推送。对应 CH-INSTALL-001/002/007/010、CH-INFO-003；CH-INSTALL-003 在 N67 明确未支持，禁止生成 p67 insmod 自启动脚本。

独立审查已经复核 ABI、失败后回调/内存所有权及 holder 修复。**没有 N67 真机结果**，不宣称屏幕/字体/滚动一致或注入成功。临时 MPU bitmap/RNR 事务对其他固件加载器尚非原子，缓存一致性、Lua 解释器销毁后的恢复仍未验证；环境级 owner 不能替代设备恢复验证。下一项是 N67 非持久化手动注入、真实页面/指标、并发/缓存及恢复验收。P2 独立模块与 P3 真机门禁保持未通过，不能把第二目标主机构建当成动态后端定型。


## 2026-12-04：修复 N67 注入的 UpVal/TValue 失败（CH-INSTALL-001/007）

用户真机截图为 n67_backend:39 unexpected closed UpVal/TValue layout，设置入口未执行。此反馈证明上一轮还未进入原生加载，不能把之前模拟成功当作注入可用。752892e修正两处根因：holder原先捕获仍活跃acquire帧里的root，UpVal尚未关闭；同时把8字节Value的第二个word(+20)误当tag，正确为UpVal+24。现在由独立工厂返回后检查，保持v+8必须指向自身+16、完整32字节范围、TString tag/长度/数据校验，错误布局和open栈地址继续拒绝。

测试从预置closed模型扩展为真实Lua帧及官方Lua5.4.0 VM。tests/n67_workspace_runtime.c从真实UpVal读取closed状态/类型/串长，仅将主机地址规范化为独立核实的N67偏移；91241c0在每次读取间强制GC。旧实现与只改工厂的版本均实际复现截图错误，修复后通过。纯Lua回归包括活动帧检测、tag+20毒值及旧模型拒绝、open/尾边界/读取失败和holder存活。未引入固件原件或上游代码到产品。

实际执行：`python3 build.py --target n67-3.1.190`成功；实际Lua5.4.0执行workspace测试、生成backend的9个场景、实际打包安装器2组流程均通过。`tests/run_n67_core_checks.py <精确AP>`10项ARM stage/Core、`tests/verify_artifacts.py n67-3.1.190`17资源/包与ELF对应/校验表/非动态像素通过；P67原包26个安装更新/注册/重置场景以Lua5.4.0回归通过。C桥用-Wall -Wextra -Werror构建，通过真实capture关闭与多次GC。未修改原生Core/stages/组件资源，不重复无关Rust/ARM helper测试。

默认包仍为 `dist/n67-3.1.190/chaos-installer.bin`，4,794,498字节，SHA-256 `a676fd1566a9710a8661681977bc134f2194f80b27e12acfc361c78501796f85`；Core KO仍31,604字节及SHA-256 `4facf794a3870f3597c186a1bdf01cd0daa4566dd55915f671768c91d8253f23`，没有后缀副本。改动关键文件loader/n67/workspace.lua及对应测试，独立审查通过。ResourceMonitor/UI两个子仓保持原gitlink及无修改，没有推送。当前修复主机通过，**真机工作区校验及后续注入未复测**；既有缓存/MPU并发/恢复门禁不因本次修正而通过。下一项为用户安装此默认新包后的N67注入验收。


## 2026-12-04：修复N67第二步创建资源目录失败，按用户要求简化身份检查

用户新截图停在“无法创建资源目录”，没有native执行。eca4e41修正精确固件mkdir -p缺陷：绝对路径首slash变空串，且EEXIST可能保留负返回。启动与资源部署对N67改为依次plain mkdir /data/chaos、assets、固定generation；已存在目录不按shell状态中断，真实文件暂存/回读/rename仍报告缺目录/权限/满盘错误，不新增目录探针。P67原命令不变。

66d8fb2按用户直接要求将N67运行时身份仅设为3.1.190：Lua native_identity、两级C stage及Core生成策略一致，boot_identity.match_build=false；关于机型的属性回退同步遵守该策略。P67仍默认版本+完整Build。构建来源AP、包结构/载荷及内存边界用于正确性，不冒充额外设备Build核对。

实际运行python3 build.py --target n67-3.1.190成功，Lua5.4.0实际打包流程5组通过，覆盖空根目录、已有generation返回EEXIST、目录真失败阻止Core提交/native执行、版本正确Build不同仍加载且不读Build、错误版本/损坏载荷拒绝。实际ARM stage/Core10项通过，本轮把ROM Build改为OTHER_BUILD后仍成功注册/导航，错误版本仍拒绝。Rust23项/Python27项、65项ARM内存、17资源包/ELF对应/像素检查通过。P67重新构建并通过26组实际包安装/更新/自启动/重置回归，规则未改变。独立审查通过，无代码遗漏。

默认dist/n67-3.1.190/chaos-installer.bin为4,794,443字节，SHA-256 4533086764072cd5cadc311be2874eb6773bd691b40ace050036fa440d41154d；Core31,496字节，SHA-256 6f136cf84e15623159f088c46e6b1e6178ae33012927f8dd8492b3150bcb3350；stage0/1为519/1210字节。没有后缀副本、子仓修改或推送。对应CH-INSTALL-001/007，真机第二步及后续注入待复测，下一项为此默认新包的N67验收；既有缓存/MPU并发等门禁状态不变。

## 2026-12-04：批量构建所有已登记目标安装包

构建器新增 `python3 build.py --all`，自动发现 `firmwares/*/profile.toml`，依次沿用完整单目标流程生成 `dist/<target>/chaos-installer.bin` 及构建报告；目标失败即停止并返回失败。与 `--target`、`--list-targets` 互斥，空目标清单报错。支持 `--core`、`--regen-assets`；`--all --clean` 仅清理登记目标，附加 `--core` 时清理后构建Core，保留未登记输出。

代码与回归提交 `32d6605`，关键文件 `build.py`、`tests/test_build_cli.py`；README、ADR-008同步使用语义。对应公共构建/安装链 CH-INSTALL-001，无新增业务模块，两个子仓及gitlink未修改，未推送。保留任务开始时已有的 `core/src/platform_lvgl8.rs`、N67 native symbols和ARM检查脚本修改，不纳入本次提交；生成包包含这些现有修复，报告如实记录 `source_dirty=true`。

实际执行 `python3 -m unittest discover -s tests -p test_build_cli.py`，6项通过（含批量选项、空清单、选择冲突、失败传播、清理范围）。`python3 build.py --all` 成功构建N67、P67：安装包分别4,794,476、263,455字节。系统Python执行产物检查时缺Pillow，改用已有 `/tmp/chaos-validation-env/bin/python tests/verify_artifacts.py <target>`，两个目标的容器、ELF、载荷对应及资源像素检查均通过。真机未验证，本次不改变加载后端或阶段门禁；下一项仍为N67现有修复包的真机复测。


## 2026-12-04：P67仅检查固件版本并修复资源目录创建失败

对应CH-INSTALL-001/007及CH-INFO-003身份回退。用户直接要求P67与N67一样仅检测版本，并反馈[ERR]无法创建资源目录。2a8ce90将P67启动/资源部署的mkdir -p改为逐层普通mkdir；目录已存在返回非零不再中断，由真实资源暂存/回读/rename判断结果，真实缺目录或写入失败仍阻止核心提交和执行。此处不声称重新证明P67具有N67相同固件内部缺陷。

23ed43a将P67 Profile设match_build=false，同步主机测试默认身份配置；Core启动及机型回退只要求3.101.043，不读取Build。Lua去掉Build模板和getprop比较，复用会话启动时的版本检测；同一安装器会话多次注入/更新只查一次版本。删除循环后多余的Core载荷重复校验，包损坏检查和暂存完整性检查保留。关键文件build.py、loader/watchface/loader.lua、P67 profile及身份/安装回归测试。两个子仓未改、gitlink未变，无推送。

实际验证：python3 build.py --all成功；P67安装包dist/p67-3.101.043/chaos-installer.bin为262,847字节，Core KO 29,508字节。N67包4,793,976字节，包含任务开始时已有N67修复，报告如实source_dirty=true，本次不提交该三文件。Lua5.4.0执行tests/loader_updates.lua：P67 28场景、N67 5组通过，包括首次空目录、已有目录EEXIST、每层目录真失败、驻留更新失败保留旧KO、Build不同仍安装、版本错误仍拒绝、仅一次版本查询。实际包UI模型43节点/5图片/16点击区通过。/tmp/chaos-validation-env/bin/python tests/run_native_checks.py：23 Rust及31 Python测试通过，含版本每字节/NUL错误拒绝与禁止读取Build。tests/run_arm_memory_checks.py对P67实际ELF 65项通过；tests/verify_artifacts.py两个目标容器/ELF/载荷/资源像素检查通过。

本次为主机及静态产物通过，P67资源目录与新版本策略真机待复测。下一项为该默认安装包的P67首次/重复安装验证；已有N67真机与动态模块门禁不因本次通过。无新增业务模块或加载后端决策。


## 2026-12-04：修复 N67 资源模块用户内存识别（CH-INFO-001）

已只读核对用户指定N67 AP，7,775,288字节，SHA-256 3e264bc2…f82f。实际meminfo_read 0x0C3859A0的输出为Umem名称前置带冒号、六数字列；原模块只接受名称后置七数字列，导致内存样本无效。独立检查初始化与用户memalign共用的堆cell，确认Umem而非Kmem/img_cache，以及total/used/free的bytes单位，指令与来源记录在目标abi/runtime.md。

ResourceMonitor子仓ff1f058独立增加该NuttX文本格式解析及回归，9916081补充输入说明；主仓77f0c0c更新gitlink并新增tests/run_n67_memory_checks.py。模块仍只使用宿主chaos_fs_read、无固件地址或机型分支；Core/SDK未新增业务接口。先前保留的platform_lvgl8、N67 native symbols及run_n67_core_checks三个未提交修改未纳入本次提交，产物包含这些已有修复，构建报告如实source_dirty=true。UI子仓86bb2ef未变，无推送；ResourceMonitor新提交尚未推送，远端可获取性仍未验证。

实际验证：子仓rustc --edition=2021 --test src/lib.rs -o /tmp/chaos-resource-n67-tests及运行，6项通过；主仓/tmp/chaos-validation-env/bin/python tests/run_native_checks.py共25 Rust/31 Python通过。python3 build.py --all成功，N67 Core KO31,652字节、默认安装包dist/n67-3.1.190/chaos-installer.bin为4,794,177字节，P67安装包262,988字节。tests/verify_artifacts.py两个目标的容器/ELF/载荷/资源像素检查通过；N67实际ELF的65项ARM内存辅助函数检查通过。

新探针对精确AP运行真实meminfo/procfs偏移指令，合成三类heap/mallinfo统计，验证1024及1/17/79字节读取与EOF；snprintf和外部ROM memcpy显式模型。旧编译模块对同样输入实际复现主页无内存读数，修复后实际编译模块→宿主IO→Core主页显示合成的6.0M/16.0M；坏值、截断和缺失文件变--，恢复正常输入后恢复显示，句柄无泄漏。固件原件仅作探针输入，不参与正式构建或提交。

本次主机/静态产物通过，无新真机读数；下一项为默认N67包更新并重启后核对内存卡片、与设备procfs实际数值对照及长期采样。动态模块/P2与N67缓存等门禁不因本轮通过而改变。


## 2026-12-05：Core主页工具区及组件库调用规则

按用户要求在统计区下方加入工具标题、更多和文件管理两张卡片。只读检查最新Figma主页2:3、标题2:230、单卡2:168、列表7:673，标题32px、x20/y493；卡片324×106、圆角36、左20垂直居中、间距8。Core滚动内容从y80开始，标题/卡片相对坐标为413/463/577，尾部20留白；不改变已有统计底图和采样链。更多卡片打开现有Core页1，右上更多入口保留。文件管理按用户明确回复仅新增入口、暂不跳转，CH-FILE-001业务不标记完成。

UI子仓5c91acf先登记卡片设计，ffe3158实现ActionCard；7ab8815登记持久化组件规则与标题/留白组件，5569fa9实现SectionHeading/ListSpacer，817fb77补充最终入口行为。主仓c496e43接入标题/卡片及回归，19a385f收口标题/留白调用并记录用户规则。主仓及UI子仓AGENTS明确：页面统一调用组件库，缺组件先加库再调用。关键文件core/src/homepage.rs、UI子仓src/lib.rs、tests/homepage_runtime.rs、tests/run_n67_core_checks.py；没有复制固件地址到组件库、扩展业务接口、改Figma或新增文件管理空仓。

实际执行/tmp/chaos-validation-env/bin/python tests/run_native_checks.py：25 Rust及31 Python测试通过，含卡片布局/颜色/父级滚动容器、更多有效点击与无效事件拒绝、文件入口不跳转、列表尾部空间、暂停/销毁无遗留计时器。UI子仓rustc --edition=2021 --test src/lib.rs的4项已有测试通过。python3 build.py --all成功：P67 Core30,272字节、默认安装包263,612字节；N67 Core32,280字节、默认安装包4,795,428字节。精确N67 AP上tests/run_n67_core_checks.py共12组ARM产物/固件控件及服务模型检查通过，新增实际编译的工具标题/卡片几何、颜色、动作和更多导航检查。tests/verify_artifacts.py两个目标的既有图片/资源、容器、ELF及载荷对应检查通过；静态图片校验不代表新增原生字形和滚动真机通过。

对应CH-INSTALL-002/CH-INFO-001主页组合及CH-FILE-001入口准备。ResourceMonitor子仓仍9916081，未修改；UI子仓新gitlink817fb77。没有推送，新增子仓提交的远端可获取性未验证。真机尚未验收，下一项为两个默认包更新并重启后的主页向下滚动、更多进入/返回和文件卡片展示检查。


## 2026-12-05：N67移除整个Lua自启动入口，仅P67保留

用户明确要求仅P67可以有自启动。838fdeb修改公共Lua的目标显示策略：N67不创建自启动入口、页面、状态文本或注册/撤销回调，清除重置不再读写P67 rc.d片段，也不提示前往管理器重建。N67设置页去掉自启动行后，清除/日志点击区域由347/429上移至263/345。P67原按钮、页面和行为保留。

build.py按目标筛选资源；N67不再打包loader_autostart.bin，并清理dist/assets内该旧生成页；已有编辑器资源复制流程同步清理副本。toolchain/assets.py只对N67派生设置图删除84px行段，336×517变336×433，不改原始图稿或规范资源。P67设置图逐字节与规范资源一致。Figma读取返回503，已按规范回退只读核对本地设置图并可视检查派生图，证据见REFERENCES。

实际python3 build.py --all成功：N67默认dist/n67-3.1.190/chaos-installer.bin为4,037,693字节（16资源），P67为263,963字节（14资源）；两个Core未改源，KO仍32,280/30,272字节。Lua5.4.0执行tests/loader_updates.lua：N67六组（含无自启动页/回调、压缩后的重置/日志导航、重置不访问P67片段）和P67 28场景通过。tests/run_loader.lua对P67实际包43节点/5图片/16点击区通过。tests/verify_artifacts.py两个目标容器/ELF/载荷/资源像素检查通过；N67派生设置图与移行后的参考逐像素一致，P67保持原布局。新增目标隔离测试确认P67资源保留、N67裁行和旧生成页清理。

对应CH-INSTALL-003及CH-INSTALL-007。只修改主仓build.py、Lua、资产处理和相关测试，两个子仓及gitlink未修改，没有推送。仅主机/静态检查通过，真机界面与导航待复测；下一项为默认N67新包的设置页、清除重置和日志入口验收。

Python全量检查：系统python3执行32项通过但跳过1项Unicorn检查；改用已有/tmp/chaos-validation-env/bin/python -m unittest discover -s tests -p test_*.py后32项全部通过、无跳过。


## 2026-12-05：区分工具更多与Core更多，文件管理移入工具页

用户明确澄清：主页工具分组的更多应打开单独的工具页，标题为工具，文件管理卡片放在该页。9573149新增TOOLS_ID=3及独立State/timer、静态chaos_tools描述符，注册页数3→4；主页右上仍进入Core更多页1，工具更多进入页3。文件入口从主页移至工具页第一行（内容y6/全屏y86），按此前明确选择保持不可跳转，主页工具更多底部留20px。工具页标题/卡片/留白均复用组件库，返回交给系统导航，暂停/销毁取消自己的时钟。

UI子仓ed3ebb3先登记PageContent，2288466实现共享页面内容容器，07bbc88更新最终导航说明；主仓ffe2984将Core更多/关于/工具的内容容器统一调用组件库，滚动方向/滚动条由目标适配继续配置。关键文件core/src/{homepage,core_pages,app}.rs、UI子仓src/lib.rs、tests/{app_registration,homepage_runtime}.rs及run_n67_core_checks.py。未新增文件管理业务或空仓，ResourceMonitor仍9916081，Lua的N67无自启动/P67有自启动策略保持。

实际/tmp/chaos-validation-env/bin/python tests/run_native_checks.py：26 Rust及32 Python通过，含四页注册、主页无文件卡片、两个更多路由分别1/3、工具标题及文件卡片属于独立根、返回、重复resume不重复建树/timer、工具销毁不影响Core更多时钟以及晚到回调拒绝。UI子仓rustc --edition=2021 --test src/lib.rs已有4测试通过。python3 build.py --all成功：N67 Core33,208字节/默认安装包4,039,042字节，P67 Core31,220字节/默认安装包264,911字节。

精确N67 AP下tests/run_n67_core_checks.py 12组通过，实际编译ARM代码注册四页，工具更多路由3、工具页显示标题/文件入口并可返回，右上入口仍路由1，四页销毁后无计时器。tests/verify_artifacts.py两个目标容器/ELF/载荷对应/既有图像检查通过。固件UI/VFS模型与静态图像校验不替代新原生页面真机验收；本轮没有新真机结果。下一项为两默认包更新重启后复测两个入口、工具页返回与文件卡片。两个仓库独立提交，无远端推送。


## 2026-12-05：工具更多页的顶部标题与分组层级

按用户最新澄清，独立页3顶部标题为更多，内容区新增工具分组标题，并位于文件管理卡片上方。dfd1d81复用组件库TitledHeader/SectionHeading/ActionCard/ListSpacer：页头更多y35，内容区工具x20/y6（全屏y86），文件管理卡片x6/y56（全屏y136），卡片下留20px。文件管理仍暂不跳转，两个更多入口的路由、四页注册及timer生命周期不变。UI子仓d03f6f8仅同步使用说明，没有组件代码/API变化；ResourceMonitor未修改。

实际/tmp/chaos-validation-env/bin/python tests/run_native_checks.py的26 Rust及32 Python通过；主机断言确认更多属于固定页头、工具和文件卡片属于同一滚动容器且无重叠。python3 build.py --all成功：N67 Core33,380字节/默认包4,039,265字节，P67 Core31,384字节/默认包265,075字节。精确AP下tests/run_n67_core_checks.py的12组ARM产物/服务模型检查通过，新增布局断言同步验证顶部更多、分组工具及下方卡片。没有新资源或原生绑定变更，不重复固件/图片来源研究。

对应CH-INSTALL-002工具页展示，CH-FILE-001仍仅入口。关键文件core/src/core_pages.rs、tests/homepage_runtime.rs、tests/run_n67_core_checks.py；同步README和UI子仓说明，未推送。主机及构建检查通过，真机显示待复测；下一项为默认安装包更新重启后确认该页标题层级、滚动及返回。


## 2026-12-05：拉取远端并合并本地工具页调整

按用户要求fetch主仓及已初始化子仓的origin，将origin/main 0d80cf2（本地原先落后25提交）与本地13674ae合并，保留dfd1d81的顶部更多/工具分组/下方文件卡片及对应回归，没有rebase或历史重写。本次Git自动合并成功，无未解决文本冲突或必要代码修补。新增HelloWorld/FileManagement子模块按远端精确gitlink获取并初始化；固定HelloWorld32452ff、FileManagement6e28a14、ResourceMonitor9916081、本地UI说明d03f6f8，四个子仓均无内容修改。原有UI本地说明领先origin/main一提交，未推送。

合并验证实际执行：/tmp/chaos-validation-env/bin/python tests/run_native_checks.py通过31 Rust/34 Python，无跳过；cargo test --locked -p chaos-sdk --lib编译通过（该crate无内置测试）。python3 build.py --all成功生成两个默认安装包，另运行--target p67-3.101.043 --p2-probe生成独立实验目录。run_arm_module_checks.py、run_p67_stock_module_checks.py和run_p67_core_probe_checks.py均通过，验证两个模块共享SDK、原厂加载器描述符、实时投递/拒绝/释放/再次投递；后两者使用精确P67 AP和固件服务模型。

N67的run_n67_core_checks.py十二组及run_n67_memory_checks.py通过，保持本地标题布局和内存失效/恢复行为；两目标verify_artifacts.py通过。Lua5.4.0的loader_updates.lua保持P67 28场景、N67六组通过，N67无自启动、P67有自启动策略保留。正式包仍位于dist/<target>/chaos-installer.bin，实验Core位于dist/p67-3.101.043/p2-probe/，不把实验后端标为真机完成。仅合并并验证本地仓库，没有推送或设备安装；下一项为用户复核合并结果及后续真机验收。


## 2026-12-05：N67 独立插件、组件示例和插件文档

用户明确要求 N67 支持第三方插件，以及独立 Example 仓库和 plugin-docs。
对应 CH-INSTALL-002 的模块注册基础，并新增独立插件开发能力；并未完成旧版远程安装权限或
第三方市场。文件管理原入口继续按用户选择只展示，不把目录预览当完整业务。

主仓关键实现：toolchain/business_module.py、module_package.py、n67_loader.py，
core/src/platform/n67_modules.rs、modules.rs、plugin_pages.rs、p2_probe.rs及SDK。
N67固件新绑定有精确AP反汇编证据，见目标abi/runtime.md；只读参考符号JSON，
未导入MC/Canopus实现或固件。独立Example remote已配置为用户给定URL，不登记gitlink。

实际运行主机检查33 Rust / 38 Python通过（无跳过），SDK测试构建通过；
Example两个目标分别生成运行载荷和.chaos-module，批准后两份实验安装包均构建通过。
run_n67_module_checks.py实际执行三个独立模块和组件画廊；run_p67_core_probe_checks.py
验证原厂加载器实时投递/拒绝/启停/重传，run_p67_gallery_checks.py验证编译Demo的
全部组件展示和互动、关闭后旧回调不再访问句柄、重进和停用当前页。均为主机ARM模型。
包回归新增错目标/长度/损坏/尾随数据及Core/模块模式混用拒绝，实际C重定位器验证descriptor偏移和回调在两基址下正确修正；N67分配失败、MPU耗尽/配置失败均释放临时内存、恢复PRIMASK，并可重新投递成功。
普通--all仍可生成两目标安装包，原有UI与N67无自启动规则保留。

本轮未真机安装、未做蓝牙或断电验收、未推送。各仓Commit由任务报告列出；
主机通过不冻结生产后端。下一项为两目标实验包重启后手动注入和独立插件真机验收。


本轮固定源码：Example `b93823d`，共享组件库 `b1e185e`，HelloWorld `84708af`，
FileManagement `03bb895`；ResourceMonitor仍为 `9916081`。Example在用户指定Projects目录，
remote为用户提供的真实URL，源码/锁文件/许可证已提交，全部仓库无推送。


补充交付检查：两目标普通/实验四份安装包均通过verify_artifacts（实验目录用新增
--p2-probe选项，按父目标而非目录名计算资源namespace与N67图片策略）。普通N67的
run_n67_core_checks十二组和实际Lua5.4.0打包安装器六组场景通过，保留无自启动规则。


## 2026-12-05：插件管理入口移动到 Core 更多

用户明确插件属于Core。将工具更多页里的“插件”移除，在主页右上角打开的Core
更多页、关于上方加入“插件管理 / 管理第三方chaos插件”双行导航卡片；
管理页顶部同样改名“插件管理”。管理列表复用共享NavigationCard，展示实际注册
页标题和本次批准包版本；未登记作者不套用设计示例。工具页保留工具标题和文件管理入口。
本次无新增SDK/ABI或组件，未启用普通包的实验投递开关。

修改core/src/core_pages.rs、plugin_pages.rs、p2_probe.rs及build.py的批准版本数据；
更新插件文档及独立Example README导航。主机33 Rust/38 Python通过；两目标实验Core
携带已批准Example构建成功，P67/N67 ARM模型覆盖工具页不含插件、Core更多卡片
位置与点击路由、插件管理标题/双行卡片、真实版本和Demo回退/重进。设计只读；
无本轮真机结果，无推送。对应CH-INSTALL-002的Core入口归属与展示。


## 2026-12-05：默认全量 Core 构建包含插件支持

用户明确只需要Core全量编译，不要求Demo或另选实验包。修正build.py：默认--all、
--target及--core均编入现有插件管理、SDK页面扩展与当前目标的独立模块后端；--core
仅跳过安装打包。默认安装位置仍为dist/<target>/chaos-installer.bin。旧--p2-probe
只选择隔离输出目录，不再作为Core功能开关。未自动加入外部Example、未加载任何插件；
官方摘要目录仍来自清洁的精确gitlink，额外包批准仍要显式指定单一目标。

报告增加plugin_management_enabled及module_delivery，p2_probe保留为读取兼容别名。
默认完整包保持SHA/目标/ABI检查、N67无自启动，以及真机/缓存/恢复待验收状态。
对应CH-INSTALL-002的Core构建与入口，未宣告动态架构生产定型。

实际执行python3 build.py --all，两目标默认安装包生成成功；报告及静态产物检查
确认包含管理页与投递服务，批准目录无example_module。主机33 Rust/40 Python通过；
精确AP的P67原厂loader投递回归、默认Core管理页路由/空列表检查通过，N67 staged/Core
十二组、内存采样回归通过，N67独立模块与失败回收流程继续按现有模型验证。
安装器Lua检查和最终产物报告随本次交付核对。未推送、未执行真机安装。


## 2026-12-05：固定插件目录、进入自动刷新和模拟器两格式导入

用户固定/data/chaos/plugin/<模块名称文件夹>/module.elf，并要求每次进入管理页
实时读取；随后明确允许.elf/.chaos-module共存，使用模拟器直接导入。目录名称采用
稳定module ID，构建输出plugin/<id>/module.elf为可复制的正确目标载荷；独立Example
还输出同目录module.chaos-module，两者可直接导入模拟器，ELF优先且损坏不回退。
包仅作为CHM1分发封装，仍以Core批准的目标载荷长度/SHA判断可执行性，未批准项可见但不执行。

页面进入/恢复和从模块返回时请求worker扫描，显示读取/空/错误/校验/启用状态；
文件新增删除替换在下一次进入更新。至多64项、512目录记录，稳定排序，离开后不重建隐藏页。
点击可用项在后台复制到同目录stage、回读核对、rename再调用原后端，页面绘制和激活
仍在UI owner。已运行代码不因删除/替换文件热卸载。部分截图状态用现有组件，不新增重复UI。

保留用户提交a60690c删除HelloWorld；构建器移除该仓硬编码门禁，host生命周期改用
明确的测试夹具+实际FileManagement模块，ARM回归不再依赖残留旧产物。补齐编译器为
快照产生的__aeabi_memmove4，实际ARM80项内存检查覆盖重叠、对齐、零长度和canary。

关键实现：core/src/plugin_files.rs、p2_probe.rs、plugin_pages.rs、platform/directory.rs；
build.py和business_module.py生成新部署树与报告。P67/N67的run_plugin_directory_checks
执行实际Core/模块指令，通过目录增删替换、损坏/未批准、直接CHM1导入、共存优先级、
错误恢复、过期刷新与64项边界；其他固件服务仍为模型，无本轮真机结果。
P67原厂loader的新路径投递/拒绝/停用/重试通过，独立Example两个目标画廊/互动/返回
与重进通过；N67三个资源失败场景的回收/重试保持。主机34 Rust/41 Python通过。
默认python3 build.py --all继续生成两目标完整Core，额外Example仍需明确批准。
无新固件地址、无SDK ABI变动、无推送。对应CH-INSTALL-002模块发现和入口基础。

## 2026-12-05：P67 从 1.2.7 Alpha 迁移自启动

对应 CH-INSTALL-003/004/007。容器版本递增到 1.2.9。安装器的取消注册操作只迁移已验证的原版 Alpha 启动片段，并在原目录之外保留备份。未知、修改过的片段以及不一致的备份均原样保留。升级时设置开关沿用旧值，用户可手动调整后更新。真机开机、外部管理器重建和旧版回退待验收。

## 2026-12-05：P67 旧自启动变体与人工确认

CH-INSTALL-003/007。兼容版表盘容器版本递增到 1.2.10，增加六种已核验历史片段。遇到未识别内容，只有用户在同一页短时重复选择取消注册，且仍为同一份文件，才把唯一目标片段移到可恢复备份。原文件字节和现有备份保留，外部管理器继续负责重建。实机迁移、自启动重建及重启待验收。

## 2026-12-05：Chaos 2.0.0 版本标识

用户确认 Chaos-Module-Core 是 Chaos 2.0.0 的重构版。Core 版本由 Cargo 清单提供，旧安装器迁移逻辑沿用。P67 表盘 ID 保留，容器版本提高到 0x00020000，以覆盖 1.2.10 过渡安装器。CH-INSTALL-007 的实机覆盖与重启待复测。


## 2026-12-05：同步远端并合并插件与文件管理改动

合入Core远端`416fa27`及其12个提交，保留本地插件目录扫描、连字符目录识别、
启用开关详情页、两格式导入和用户删除HelloWorld的结果。SDK页面目录扩展、
FileManagement分页、跨平台主机检查、Chaos2.0.0标识及P67旧安装器迁移同时保留。
FileManagement在`6ef7212`合并本地`03bb895`和远端`d903d3f`，两条历史均可追溯。

主机37项Rust/42项Python、两目标完整Core编译、两目标静态产物检查、P67原厂加载器
以及P67 35项/N67 6项安装器Lua场景通过。目录回归更新为实际进入FileManagement页面
并返回插件详情，模拟器指令预算按真实载荷大小有界增加；不改变设备校验或执行路径。
真机加载、分页及安装器迁移验收仍待完成。推送结果以本次Git远端核对为准。


同步复查时远端新增SDK子目录接口`3604051`，继续合入，并保留插件管理的有界目录扫描。
主机检查更新为38项Rust/42项Python通过，两个目标完整Core重新编译通过。
SDK支持/data子目录的路径校验与可选ABI表尾；FileManagement页面仍保持远端0.2.0实际功能边界。


再次同步远端`bae6923`，保留现行Cube业务运行时迁移计划、ADR-015及AGENTS分工更新。
本轮完成文档与既有实现的Git合并；迁移实施与验收仍按现行计划推进，历史插件验证记录保留。


### 2026-12-05：模块注册主页卡片

对应CH-INFO-001。主页不再预留CPU/内存/存储卡片，ResourceMonitor `4661271` 在激活时
注册标题、顺序、进度样式和刷新回调，数字格式化回到业务仓。Core只管理有界注册、共享组件、
布局与页面生命周期；UI库`0ec77f5`增加HomeReadoutCard，几何来自只读Figma7:689。
组件库保持Core强制依赖，新增回归防止变为optional。

SDK保留Cube基本表和旧采样尾，新增28字节主页扩展。注册数组、回调、owner、UTF-8、
数量和重复键验证后复制；失败激活及容量不足不发布，停用按owner回收。旧实验主页单独保留。
P67与N67已执行实际模块/Core ARM指令，核对未启用无卡片、启用出现、坏值失效、
停用移除并保留设置及同次启动重传；P67另覆盖卡片几何、工具区重排、暂停和恢复。
真机、Mirage新版外观、长期功耗仍待验收，不继承此前旧版显示结果。


本轮实现Core `9b518be` / SDK `ec298c4`，ResourceMonitor `4661271`，UI库 `0ec77f5`。
`python3 build.py --all` 完成两目标标准Core；各目标资源包通过cube_authoring独立构建并
用`--approve-cube build/<target>/resource-cube/resource_monitor.cube`生成验证变体。
49项Rust/51项Python主机检查通过，包括模块自主注册和格式化、owner/映像边界、错误定义、
复制语义、失败激活、重复键、数量上限及按owner移除；P67原厂loader与N67 materializer
执行新版模块，P67还验证停用失败保留卡片。所有新增提交仅本地保存，本轮没有推送授权。


安装器修复`05b4b13`按实际主页模式生成资源清单。标准Cube包删除home_content.bin，
生成目录中的旧副本也被移除；只在显式p2-probe中携带旧底图。资源指纹、Lua暂存/回读校验、
容器文件清单和静态验证采用同一清单。两目标标准产物及P67旧探针静态检查通过，P67 35项/
N67 6项安装器Lua回归通过，主机更新为49项Rust/52项Python。


### 2026-12-05：--approve-cube all

实现按精确gitlink发现、目标筛选、独立C/Rust编译与Cube预检。用户可运行
`python3 build.py --all --approve-cube all`或`python3 build.py --approve-cube --all`，
为所有当前目标分别编译全部兼容官方业务包并加入Core兼容目录。
FileManagement `4c16a47`和ResourceMonitor `9ac6d1c`提供cube/build.toml；UI库由Core强制链接。
构建脚本没有导入外部Cube工具实现或依赖Research。C声明以本仓已验证宿主ABI独立编写，
文件管理模块C主机回归通过；无专用图标的文件管理沿用现有Chaos图标转换成CBM1要求的格式。

P67/N67各自生成文件管理0.4.0和资源监测0.3.0包。`tests/run_official_cube_checks.py <AP>
<dist/target/cube-intake>`执行实际两个模块及Core指令，覆盖兼容目录、独立加载、模块主页卡片、
文件管理页面、停用资源监测不关闭文件管理、设置保留与重传。P67使用原厂加载器，N67使用实际
materializer；VFS/UI/任务为模型，未新增真机或Mirage验收结论。两目标安装包静态检查通过。


本轮实现Core `408b78a`，C ABI/编译入口 `1c7eedf`，FileManagement最终gitlink `c4d4739`、
ResourceMonitor `9ac6d1c`。主机49项Rust、61项Python及文件管理C业务回归通过；
P67/N67的两模块联合ARM回归与完整产物静态检查通过。生成的每模块报告保存精确源码gitlink、
映像/包摘要、目标身份；汇总报告列出不适用目标和共享依赖。没有推送或真机验收。

2026-12-10用户补充：所有子仓库只在本项目modules保留唯一工作副本；根AGENTS已记录。亮度与熄屏本地引用已改到modules，剩余相同外层副本移入废纸篓，不重新创建。


2026-12-10 Keyboard（CH-INPUT-001本次用户范围）：独立Cube 9cb6ec1、共享组件78659ac；默认标准Core打包启用，管理专属“测试”页面，公共有界UTF-8会话接口，主机及两目标ARM模型通过，65项Python测试和两目标安装器检查通过。实机输入手势/长时运行、中文拼音及旧版其余输入功能未覆盖；P67 26px字体使用已核验24px映射，整数描边2px，见plugin-docs/keyboard.md。


2026-12-10 Keyboard0.2.0：中文Figma280:300/375核对、完整AOSP词频数据65105条、全拼/词组候选/翻页/UTF-8容量检查实现；共享组件保存字母/符号/候选滚动位置，解决输入/退格后回到开头。两个AP原始X接口探针、两目标实际Core/Cube中文/滚动模型、native和66项Python及安装器检查通过，真机待验。P67安装器1.2.15。


2026-12-11 Keyboard0.3.0/CH-INPUT-001修复：移除输入方式卡片，收起右侧47px语言键直接中英切换；UI64字节紧凑输入预览确保首字母/完整拼音可见；修复重绘前连点被忽略，防旧候选误选。组件7测、模块C测、native/66项Python及两目标ARM/六模块回归通过。P67安装器1.2.16，真机触控待验。

2026-12-12：ScreenFlip/DateSettings/TimeSettings/SystemAbout/NSHTerminal均实现0.2.0，两个精确目标生成独立Cube；共享组件、可选SDK、配置、RTC、原生旋转/关于/PTY适配接通。主机、静态产物和真实Core/Cube ARM模型验证；实际触控/RTC/信号/长期回收仍待真机。详见plugin-docs/system-settings.md。

2026-12-12截图修复与管理详情：NSH20px、单选卡动态高度、删除模块文案、Figma130:934彩色操作与真实版本均通过两目标ARM模型；原生关于页补共享文字高度和按AP锚点重排，覆盖长短名称切换。真机外观仍待用户复核，相关证据见plugin-docs/system-settings.md和cube-management.md。

### 2026-12-12 native About and N67 rotation fixes

- Native device-name labels use character-width wrapping at 304px. Ceramic
  presets place only “版” on the second line. Selection cards retain their
  narrower word wrapping. Raw settings remain complete.
- Removed the invalid call into N67's Lua rotation handler. Rotation now
  dispatches the verified driver update callback after changing orientation.
  Exact AP and compiled Core checks cover callback arguments and restoration.
  Device acceptance of rendering and touch remains pending.

2026-12-12 六个独立 Cube 的阶段状态、旧版 ID、验证边界及来源见 [机型清单](plugin-docs/cube-targets.md) 和 [来源记录](plugin-docs/settings-provenance.md)。P67 全量 13 个、N67 全量 12 个。只在 P67 打包蓝牙名称。四个开发中模块排除，未真机验收。

2026-12-12 快应用 CH-QUICK-001/002 修复回调自递归，独立状态机与 P67 adapter 补齐图标启动、首帧等待、截图退出和 native 完成/frame fence 退役。主机 50 轮与编译 ARM 50 轮通过，两个精确目标全量构建检查。Mirage/真机视觉和稳定性仍待修复产物复测，证据见 firmwares/p67-3.101.043/abi/transitions.md。

### 2026-12-13：N67 注入后重启 / Kmem 大包分配

CH-INSTALL-001/002/007。读取用户指定 Mirage 日志及「完成 About 页面设计」会话后，
在既有独立镜像副本复现。断点确认 Stage1 为完整 Core bundle 申请 229068 字节 Kmem，
最大空闲块仅172464字节；固件 mm_heap/mm_malloc.c:310 主动 panic，尚未进入 UI 注册。
主仓 adae5eb 将临时 bundle 改为已核验用户堆 memalign/ufree 配对，小型 Stage1 仍用 Kmem。
未改 About 页面、固件身份、包校验或模块契约。具体现场见目标 abi/runtime.md。

实际构建：`PATH=/opt/homebrew/opt/llvm/bin:$PATH .venv-test/bin/python build.py --target n67-3.1.190 --approve-cube all`。
12份兼容 Cube 及安装器成功生成。旧包 ARM 回归实际暴露第二次 Kmem 大额申请；修复后
`tests/run_n67_core_checks.py <AP> dist/n67-3.1.190/cube-intake --loader-only` 9项通过，
`python -m unittest tests.test_n67_loader` 8项通过，
`tests/verify_artifacts.py n67-3.1.190 --cube-intake`通过。完整Core/UI模型本轮在既有主页
工具坐标断言失败，未记为通过；未将无关布局修改纳入此任务。

独立Mirage副本以调试器将新Stage1替入原有分配后，返回0、驻留Core成功，Lua原始握手及
清理完成，界面显示“已注入Chaos”，未再次重启。该实验保留原Core载荷，不等同于新安装器
完整导入验收；新包全流程和真机待复测。当前产物
`dist/n67-3.1.190/cube-intake/chaos-installer.bin` 6241832字节，SHA-256
`1e5af662d2d12d0dde6a428d701fac609bed80f40965ecf997fdcc0b6702070f`；
Core KO 288372字节，Stage1 1272字节。子仓未由本任务修改或提交，未推送。
下一项为新安装器重新导入、重启后手动注入和入口验收。

交付补记：提交后的全目录重编译因并行工作留下FloatingDot/ScreenCapture未提交修改，
按clean/pinned子仓门禁拒绝。本任务保留这些改动，未绕过门禁；先前已通过构建和产物检查的
上述安装器未被失败尝试覆盖，报告如实记录构建时尚未提交的修复。独立诊断VM已停止。

2026-12-12 CH-CAP-003/CH-CAP-004（ScreenCapture `5c57583`）：修复管理列表只扫单目录缺陷，改为同时扫 `/data/offlinelog` 和 `/data/chaos/media` 两个存储根目录并合并展示；BMP 预览超出 Core 预览缓冲（256KB）时改为明确提示，不再以错误退出。主仓 `1774025` 已更新子模块指针。CH-CAP-003/004 状态维持 S/N0/V0，真机完整展示与触控待验。

## 2026-12-13 · P67 字体与图标

对应 CH-FONT-001 至 003、CH-ICON-001 至 005、CH-BEAUTY-007。新增 FontManagement 0.1.0、IconManagement 0.1.0、SystemAppearance 0.7.0 和 236 字节 P67 宿主接口。原图、名称和重启设置可从旧清单读取。主表盘包含 20 份受审批的 Cube，N67 保持 12 份。资源包使用独立表盘投递。用法、来源及验证命令见[字体与图标](plugin-docs/theme.md)。

- Core f6f28f4 已在指定 Mirage P67 注册，20 个模块全部激活。通过文件系统导入测试资源，验证文楷替换、重启恢复、两枚桌面动态图标播放、还原官方字体和官方图标。
- 主机 74 项 Python 测试、两目标产物和模块清单检查通过。ARM 用例覆盖字体包装对象的还原顺序、点击确认、清单失效、动态播放和停止回收。Lua 模型覆盖空槽安装、静态与动态混合 CIPK、读回、损坏、同名、满槽和清单提交失败。
- 实体手环待验收。重点检查独立资源表盘写入、设置和交通卡页面的图像覆盖范围、不同字体的缺字和连续切换时内存占用。


## 2026-12-15 P67 3.101.043 安装器 1.2.20

- 本批次共 19 个 Cube。系统美化 0.8.0 统一承载 CH-FONT-001 至 003、CH-ICON-001 至 005、CH-BEAUTY-001 至 007、CH-LAUNCH-003。原独立字体、图标 gitlink 已移除。SDK 保持原前缀，系统美化至少需要 236 字节，健康数据修改至少需要 240 字节。
- 整机模拟使用与目标 AP 摘要完全匹配的 P67 隔离实例。核对实时与静态共用参数、六区、三键和模糊按钮，以及旧表盘 Lua 和原资源投递。回读字节一致，字体 1/1、图标 56/56。独立绘制的三键沿用实测布局和选中状态，未嵌入旧的 RW7 位图。
- HealthDataEdit 0.2.0 更新当日本机计步和成对睡眠视图。模拟器确认步数在改大、改小、跨分钟及重启后仍生效。系统睡眠应用能在同次运行中收到刷新，10 小时和 8 小时的 25% 深睡均与预期相符。合成数据回归另覆盖部分写入、并发变化、发布和通知失败。
- 「更多」底部编辑入口提供三段卡片管理。按稳定 ID 保存工具顺序、隐藏状态和主页顺序。模拟器转场、拖动、重启恢复及 ARM 的失败回滚均已检查。新增的健康和卡片功能没有伪造旧功能编号。
- 主机、固件绑定、ARM 和容器验证方式见 [P67 迁移记录](plugin-docs/p67-ports.md)、[资源包投递](plugin-docs/theme.md) 与 [本机健康适配](firmwares/p67-3.101.043/abi/health.md)。后续需要实体手环验证手机传输、连续滑动与功耗、长时计步和重启恢复。手机和云端健康同步未测，不将整机模拟记作真机通过。

## 2026-12-16 P67 应用管理与功能扩展包

- 标准安装器 1.2.21 适用 `p67-3.101.043`，包含 19 个 Cube。应用管理 `9be98a4` 和系统美化默认放在主页工具区，「更多」固定在工具末位。组件库 `5ebe175` 提供状态卡、双列按钮、确认组件、品牌信息卡与投递面板。Figma 对照和宿主接口见[组件说明](plugin-docs/ui-components.md)。
- 独立功能扩展包仅支持 3.101.043。旧健康仓已退出主仓清单，业务页面和独立表盘在外部分发。主页及设置保留公开入口。未安装时「购买扩展包」无点击动作。标准构建只读固件目录的批准元数据，不能通过普通包路径占用受限角色。4.103.053 标准安装器 1.2.22 保留 18 个模块，不包含应用管理及功能扩展包。
- 隔离 Mirage 中标准安装器和独立表盘可分别选用。投递前后活动模块从 19 个变为 20 个。公开入口、停用后手动启用、重复投递、错误摘要、重启恢复、移除回到未安装状态已用 ARM 检查。标准安装改为分块校验大资源，避免在 Lua 同时保存完整包和副本。用法见[迁移记录](plugin-docs/p67-ports.md)。
- 应用管理仅在合成应用清单上执行原厂卸载。单项、隐藏项、批量均能回读确认。系统可能保留 quickapp/system 内的数据。已核对冷启动后隐藏项不出现，恢复需要重启时提示自动滚到可见位置。实机仍需验证长时运行、手机重新同步、投递与恢复。新应用管理 gitlink 使用本地唯一工作副本，正式发布需配置可获取的远端。

## CH-INSTALL-006 安装器整目录重置

P67 3.101.043、4.103.053 和 N67 3.1.190 的 Lua 确认重置统一删除整个 `/data/chaos`。P65 手动版没有重置入口。三个目标的 `--approve-cube all` 构建、`verify_artifacts.py --cube-intake` 与打包 Lua 内存文件系统重置检查通过。真机仍需确认递归删除结果及重启后状态。

### P67 扩展区入口

3.101.043 的独立扩展包通过审批元数据 `home_pages` 声明主页入口。Core 从已启用的 Cube 读取页面标题，校验页号后直接打开，返回时回到主页。仅未安装时在主页显示管理卡，停用时隐藏扩展区。“更多”保留管理入口，不参与工具卡编辑。P67 ARM 模型已验证直达、返回、停用、卸载和重新投递，真机待测。

### P67 系统美化 · 多面板实时模糊

控制中心、小部件、通知中心及通知页共用 Launcher 的屏幕坐标裁切和 V3 帧缓存。只在实时模式切换经校验的原生预览与页面可见性。3.101.043 隔离 Mirage 使用定时变色表盘，水平和垂直慢拖至半屏并保持，确认三个面板的真实根节点可见、预览隐藏、背景像素随时间改变，复测 Launcher 和控制中心完全展开。ARM 系统美化回归覆盖静态冻结、休眠、异常帧、关闭恢复。4.103.053 通过原厂 AP 绘制队列、面板适配、采样测试，未做整机拖动验证。两目标构建和静态产物检查通过；真机帧率、功耗和手势切换仍待验证。

### Release 分发构建（2026-12-17）

`python3 build.py --all --release` 和 `python3 tests/verify_release.py` 主机通过。N67 3.1.190、P67 3.101.043、P67 4.103.053 分别输出 12、19、18 个独立 Cube。仅 Core 表盘无 Cube 资源，完整版内置包与独立文件逐字节一致。两种安装方式的真机安装、后续独立投递及升级待验证。

### 2026-12-17 P67 独立扩展宿主与共享输入

- `p67-3.101.043` 批准外部分发包 0.1.0 的三个主页入口。标准包仍含 19 个官方 Cube。应用服务按批准角色区分读目录、大小、打开和管理写操作。本地宿主尾表为 252 字节，共享 UI 尾表为 108 字节。接口和权限见[应用服务](firmwares/p67-3.101.043/abi/applications.md)与[组件说明](plugin-docs/ui-components.md)。
- 两种布局的组件库各 38 项检查通过。精确 AP、应用事务、认证记录、ARM 应用管理、50 轮转场和安装器检查通过。隔离 Mirage 使用合成快应用验证主页、关于页转入、取消、启动、返回桌面和重复进入。没有改写原厂系统密码或使用用户真实应用做测试。实体设备的佩戴变化、休眠恢复、续航和其他唤起入口待验收。
- 共享表盘 ID 的 P67 安装器按升级顺序分别为 1.2.29 和 1.2.30。`build.py --target <目标> --release` 及 `tests/verify_release.py <目标>` 验证了 3.101.043 的 19 份和 4.103.053 的 18 份标准 Cube。后者没有独立扩展槽。主仓不包含付费业务仓、投递表盘或业务包，外部包另行验证两种标准安装器与 Core 映像均未包含其归档或原生映像。

### 更多与扩展包购买（2026-12-18）

「更多 → 加入QQ群聊」展示两个交流群。支持独立扩展包的目标在未安装时可从「购买扩展包」
查看二维码和群号。P67 3.101.043 的 ARM 模拟已验证入口、卡片位置及返回，真机扫码和滑动待验。

### CH-LOG-001 日志级别

P67 3.101.043 的 LogLevel Cube 提供八级独立开关、仅开启 EMERG 和全部关闭。只在启用时恢复有效记录，模块设置优先，缺失时读取旧 LOG1。仅匹配构建摘要的官方模块可以调用日志服务。旧版远程编号未接入。

子仓 tests/mask.c 覆盖 256 种掩码和失败路径。release 与 verify_release.py 校验两个安装包、20 个 Cube。tests/run_log_level_checks.py 使用匹配 AP、release/full 下的 Core 与 Cube 验证恢复、系统值变化后的切换、两个预设和设置写入。UI 与文件系统为模型，待真机验证显示、重启恢复及实际日志输出。

### P67 3.101.043 表盘部署提速（2026-12-18）

安装器 7cab8b3 在构建时隔离 4.103.053 的兼容初始化。3.101.043 核对设备版本后直接从表盘包分块读写，检查长度、文件结尾与 Adler-32，逐字节相同且校验通过的已安装文件跳过重写。资源先于 Core 提交。确认没有驻留实例时调用一次 `insmod`，已驻留或状态未知时只更新磁盘。4.103.053 保留兼容部署，N67 继续使用原生后端。

- `python build.py --target p67-3.101.043 --release`、`python tests/verify_release.py p67-3.101.043`、容器和 ELF 校验通过。Lua 5.4 执行 `tests/loader_updates.lua` 的 38 个 043 场景通过，053 兼容路径另测。测试包沿用上一份测试包的系统美化 3aa44d4，未修改主仓固定的子模块引用。
- Mirage 独立 043 实例中使用固件 Lua、实际文件系统和模拟点击、定时器。20 个公开包内容不变，首次部署至调用 `insmod` 前的单次读数从约 9.34 秒缩至 4.14 秒，逐文件 shell 复制及移动从各 41 次降至 0。未计真实界面调度、模块注册和激活。
- 独立 Lua 命令行与系统界面同时运行时观察到进程异常，不能据此确认表盘内的完整交互。分开验证时，回读的 Core 与安装器一致，直接加载后注册成功。空目录与已部署两种情况下均复查到 20 个模块激活。系统表盘导入、触控和真实手环耗时待测。

### P67 3.101.043 后台加载与彻底清除（2026-12-18）

- `cb2509f` 让 24 KiB 栈的 Cube 工作线程在启动和大包校验期间主动让出 CPU。保留归档与模块摘要校验。其他栈规格仍使用 512 字节缓冲。
- `b54f389` 和 `0f1a226` 将 043 文件任务按约 6 毫秒的预算分段，同时限制单轮字节数。单次文件系统调用无法抢占。表盘仅在版本相符且确认未驻留时后台提交一次加载，清除旧回执后等待本次 UI 注册结果。应用注册成功后各 Cube 仍在陆续激活。
- `0874c5c` 保留普通重置。043 选择「清除重置 → 彻底清除 Chaos → 右上角垃圾桶」会清理安装目录及归属可核对的模块目录、配置和私有媒体。遇到驻留或状态不明，先撤销可识别的启动片段。如使用自启动管理器，应用或重建配置后重启，再次确认。共享 Cube 根目录只尝试删除空目录。系统表盘列表中的安装器需另行移除。
- 执行 `python build.py --target p67-3.101.043 --release`、`python tests/verify_release.py p67-3.101.043`、容器与 ELF 检查、`tests/run_official_cube_checks.py` 和 Lua 5.4 `tests/loader_updates.lua`。043 两个版本各通过 53 个模拟场景。053 兼容部署及普通重置回归通过。用 Mirage 导出的实际目录清单和 20 份归档在模拟文件系统中验证清除，固件侧只用临时目录验证删除语义。
- 独立 Mirage 实例回读 Core 一致。最终包替换后的两次观测，从后台命令发出到首次读到应用注册回执约 1.57 秒和 1.33 秒，到 20 个模块全部激活约 8.21 秒和 4.41 秒。首次部署期间额外点亮过屏幕。另一次试验有三个模块仍在等待 UI。时间包含轮询开销，不含表盘部署，无法据此推算实际手环耗时。表盘内触控、熄屏恢复和真机卸载仍待验证。
- 本地测试包沿用系统美化 `3aa44d4`（0.8.1）。主仓固定的 `7edeee0` 未变更。测试包 SHA-256 为 `7a1ae7c8880f3b1159520862db67306b089affcbe8aaacc1fba100bee6622c52`。

### P67 注入设置返回与页面转场（2026-12-18）

- CH-INSTALL-003 · `6e9e100`、`ec42bf0` 在注入设置左上角复用 72×72 返回图标，保留 Figma 7:504 的标题返回交互。两个入口都只回到加载器主页。043 精简版与完整版分别通过 54 项 Lua 场景，053 通过返回、清除、独立部署路径回归。
- CH-APP-001 · `88c3a70` 将应用大小扫描和被动刷新移至滑动结束后。同一渲染回调的列表和大小查询共用宿主清单，操作与确认仍独立校验。每轮最多 24 步，每 4 步检查 3 ms 预算，单次文件调用不可抢占。ARM 模型进入 Clock 详情时，挂载阶段清单读取由 2 次降至 1 次，详情路径打开由 24 次降至 0 次。插入两次后台刷新后，两个页面仍保留到弹簧结束。
- `3483df6` 让 Cube 前后页保持原尺寸，仅裁剪后页被挡住的区域，跳过重复位置及透明度写入。以 16 ms 步长单独对照连续滑动，24 帧前后页坐标与明暗一致。按每帧可绘宽度累加，后页从 6207 降至 2499 像素，未计入裁剪成本。实机帧率与触控延迟待测。
- `python build.py --target p67-3.101.043 --release`、`python tests/verify_release.py p67-3.101.043`、容器与 ELF 检查通过。`tests/run_native_checks.py --native-only` 及动效、应用管理、官方 Cube、文件工具的 ARM 回归通过。独立 Mirage 3.101.043 回读包内 Core 后直接加载，确认原生注册及 20 个模块激活。整包安装和连续快速返回需在手环复测。
- 本地验证构建 `81cbc29` 与主仓 `3483df6` 的源码树只差系统美化子仓，沿用可用的 `3aa44d4`，主仓仍指定 `7edeee0`。完整测试包 SHA-256 为 `9a97f1d7b7bedffc236fdb03c50bea7b25650b6cf4beb16073f3daefd7d338dd`。

### P67 3.101.043 控制中心和应用列表修复

- CH-BEAUTY-001/002：读取原厂 charge_cont.bin 的 I8 遮罩，将黑色部分与当前模糊帧合成。按钮玻璃在原生背景绘制结束后提交，不占用图标子节点。关闭时恢复原始遮罩和按钮样式。
- CH-LAUNCH-001：原厂 0x0C515444 会跳过独立动画未结束的图标。切换 RW6 参数时等待网格和图标都空闲，合并期间的设置，只刷新最终布局。
- 通过 --approve-cube all 构建和 tests/run_appearance_checks.py 的 system_appearance ARM 回归。隔离 Mirage 使用同一构建的 Core 和 Cube，在浅色测试表盘查看展开和部分拖动的电池背景，切换勿扰开关，切换图标布局、关闭三项 RW6 设置并返回滚动。release 另行构建并通过 verify_release.py，尚未在实体设备验收。

### P67 3.101.043 表盘目录直接加载

仅 Core 和完整包直接从安装器解包位置读取图片、内置 Cube 和手动加载的 chaos_core.bin。手动注入检查当前表盘路径、资源存在性和 Core Adler-32，不再逐个 cp、mv 或复制资源目录。安装器表盘必须保留，删除或替换会影响依赖它的资源。自启动注册仍使用 /data/chaos/chaos_core.ko，注册或已注册版本更新时才单独保存并核验。其他目标沿用原部署方式。

两个 release 包各通过 36 项 Lua 场景，分发和常规完整构建产物校验通过。隔离 Mirage 中完整版从表盘目录 insmod 成功，主页与系统美化可打开。未实测实体设备耗时和重启自启动。

### CH-CACHE-001 · P67 3.101.043 缓存清理

独立 CacheManagement Cube 通过可选的 260 字节宿主表访问限域目录。仅在本地页面二次确认后分批清理。诊断日志也在清理范围，保留根目录、两代 Chaos 媒体及临时文件，未授权健康缓存目录。单目录最多 400 项，向下最多 8 层。删除前复核名称、类型和大小，清理结果仅累计成功删除的文件大小。

主机边界测试见子仓 tests/bounds.c。运行 `python3 build.py --target p67-3.101.043 release` 后，以对应 AP 和 build/p67-3.101.043/release/full 为参数运行 tests/run_cache_management_checks.py。ARM 验证使用模拟文件系统，真机文件系统耗时、界面和空间变化待验收。旧版仅用作行为参考，未接入远程删除。

### CH-APP-001 · P67 3.101.043 应用管理与通用左右转场

- `e49932a`、`641ba3f` 让直接打开的 Cube 根页在没有内部返回动作时跟随右滑。子目录、输入、确认和跨模块返回仍由原页面处理。回到已保留的首页后，资源读数由下一次定时刷新更新，正常间隔 1 秒。
- `c4b4b90` 限制控件注册与释放时的扫描范围。`8f61612` 最多复用 30 秒内核验过的应用列表展示数据，转场后复核版本。启动、修改和卸载仍读取当前清单。没有可用预览时仍走同步读取。
- `09a9c23` 在标准左右转场第一次绘制时计入至多 15 毫秒的建页耗时。跟手、反向打断和模块卡片展开保留原行为。
- 主机检查 `python tests/run_native_checks.py --native-only` 通过。以 `python build.py --target p67-3.101.043 --release` 构建，`python tests/verify_release.py p67-3.101.043` 校验两种安装器与 21 个 Cube 通过，完整版另通过容器及 ELF 校验。CH-INSTALL-003 加载器回归两种安装器各通过 56 项。
- 此版未使用虚拟机测试动效。实体手环待对比首次进入、短时间再次进入、右滑松手及中途取消，另核对首页到更多的连续进出。尚无实机帧率数据。

### P67 3.101.043 · 通用左右转场收尾（含 CH-APP-001）

- `426b25d` 保留原弹簧起步和主体位移，进入最后十分之一屏后按当前速度连续减速。普通帧先绘制精确终点，下一次回调再清理旧页面。手势跟随、改向与模块卡片展开继续沿用原交互。
- `94d6e90` 只复位要保留且发生偏移的图层。旧页移除时随父层一起释放遮罩，返回时保留原列表位置。
- 336 像素宽、每 16 毫秒采样一次，标准进入和返回末段的剩余距离从 11、9、7、6、0 变为 11、8、5、3、1、0 像素，均约 400 毫秒到达终点。数据来自主机定点运算，未测设备帧率。
- `python tests/run_native_checks.py --native-only` 通过，含 3 项收尾回归。`python build.py --target p67-3.101.043 --release` 与 `python tests/verify_release.py p67-3.101.043` 通过。完整版容器和 ELF 校验通过，两款安装器各通过 56 项加载器场景。未用虚拟机测试动效。实机待复测首页与更多、应用管理和右滑松手时的最后几帧。

### CH-APP-001 · P67 3.101.043 应用管理返回时的界面调度

- 从详情回列表时，Core `c59bf6a` 先创建原位置可见的卡片和上下半屏的预留内容，再按滚动位置补齐其余卡片。组件库 `07a2cc5` 与实际绘制共用行高计算，Core 在 `d83cb88` 锁定该版本。应用管理 Cube 仍为 `7fe1195`。
- 从列表回首页时，`bcd2942` 在页面隐藏后立即结束页面逻辑，分批删除卡片。最多保留一组待释放控件，暂停或销毁时清空。`67d5f07` 让视觉刷新避开按下和右滑移动，手指停住 100 毫秒后允许视觉服务继续执行。原有左右转场曲线和模块卡片展开保持不变。
- `4d37a3d`、`bb72b7e` 将展示清单复核与目录统计错开。复核每次最多读 16 段，每段 512 字节，约 2 毫秒后在段间让出执行时间，单次文件系统调用仍可能超时。核验失败或缓存过期时走完整读取。打开、修改、卸载继续按当前清单核验。
- `python tests/run_native_checks.py --native-only` 通过，含手势、卡片队列及 22 项应用存储和事务测试。`python build.py --target p67-3.101.043 --release` 以干净提交 `bb72b7e` 构建，`python tests/verify_release.py p67-3.101.043` 校验两款安装器和 21 个 Cube 通过。完整版容器、ELF、内嵌 Core 与 Cube 字节核对通过。两款安装器各通过 56 项加载器场景。
- 未用虚拟机测试动效。实机待测详情返回后的列表位置、从列表右滑回首页、松手取消及快速再次进入。尚无实机帧率数据。

### CH-APP-001 · P67 3.101.043 应用管理进页

- `e2c239c` 让首页快捷入口和「更多」共用清单预览。按列表原位置先创建可见区域和上下半屏的状态卡片，屏外卡片在转场后分批创建。标准转场、手势、卡片样式不变。
- `1c61cf5` 在应用管理启用期间最多保留一份已解析的展示数据，不保留清单原文和回执。仅在首页或「更多」空闲时提前分段核对。30 秒有效期不变，超时后须完整匹配才能再次使用。没有可用预览、文件变化或核验失败时，进页仍需同步读取。启动、修改和卸载仍走实时核验。
- `tests/status_rows.rs`（`f512fe1`）用 7 张单行标题和包名卡片分别测试一次创建与分批创建。转场前卡片控件和标签的创建次数由 49 降为 14，补齐后均为 49，列表底部坐标相同。这是主机计数，不代表设备帧率。
- `python tests/run_native_checks.py --native-only` 通过，含 24 项应用存储与事务测试。新增控件计数用例另单独通过。以干净提交 `1c61cf5` 执行 `python build.py --target p67-3.101.043 --release`，`python tests/verify_release.py p67-3.101.043` 通过，两款安装器各通过 56 项加载器场景。完整版的容器、ELF、内嵌 Core 和 21 个 Cube 已校验。未使用虚拟机测试动效。实机待对比从首页和「更多」进入、立即返回再进，以及停留超过 30 秒后再次进入。

### P67 3.101.043 · 通用左右切页的绘制节奏（含 CH-APP-001）

- `2bf4544` 将已按左上角定位的页面、裁切层和前景改为只写变化的 X。核对该目标 AP 的 `lvx_object_align`，X、Y、对齐对应属性 8、9、10，X 最终调用与现有 `home_style_set` 相同的局部样式接口，选择器为 0。其他目标继续走组件库定位。保留视差、遮罩、弹簧、手势打断和模块卡片展开。
- `9e3e3d4` 在转场临时遮罩上监听 LVGL 主绘制结束。8 ms 定时回调只在上一姿态已绘制或距上次推进已满 15 ms 时推进，合并过早的回调并保留完整时间差。拖动直接跟手。不可订阅时用原定时器。绘制回调不修改控件、不写文件。
- `ff09eb7` 和后续主机测试覆盖 336 px 双向逐像素位置、重复输入、改向、计时中断、监听及定时器创建失败。以 14、19、16、18、15、18 ms 为一组重复三次，假定每个界面调度周期均已绘制上一帧，原 15 ms 定时器在 300 ms 内可推进 15 次，新调度推进 18 次。这只验证调度行为。
- `d9d41aa` 在「更多 → 动效预览」底部用共享信息卡显示最近最多 120 个绘制间隔的平均值、最长值和超过 20 ms 的次数。只统计同一次转场中已观察到的遮罩绘制，分块绘制只取首次，松手重新计时，排除零间隔及至少一秒的时钟跳变。未观察到有效间隔时不显示。计数不含建页耗时，不能代表显示面板的实际刷新率。
- `python tests/run_native_checks.py --native-only`、`python build.py --target p67-3.101.043 --release` 和 `python tests/verify_release.py p67-3.101.043` 通过。完整包内的 21 个 Cube、Core、ELF 和容器校验通过，两款安装器各通过 56 项 Lua 场景。完整包 SHA-256 为 `6d0b4b87cd641d9715c860b0e5d9226d147d3298b07a3f4d9f994051d5ac5f6c`。
- 未使用虚拟机测试动效。实机待测首页与更多连续切换、应用管理列表与详情、右滑取消和快速反向。60 Hz 的单帧预算约为 16.67 ms，尚未实测是否稳定达到。

### P67 快应用自定义字体重绘（CH-FONT-001..003）

字体管理器链表头变化时提前检查，保留 450 ms 周期检查以覆盖原地重置。实际替换后合并前台重绘，绘制繁忙时延后并重新解析页面。3.101.043 的 ARM 主题模型在修复前复现替换后无重绘，修复后通过双字体、繁忙帧、空闲无重复重绘和原地重置用例。3.101.043 与 4.103.053 均通过 `--approve-cube all` 构建和 `verify_artifacts.py --cube-intake`。两版快应用真机视觉效果待验。

### P67 3.101.043 · 注入与 ChaosConnect 联调（2026-12-19）

**交付范围**　Core `35af547` 完整包配套 [Android 同步器](https://github.com/Chaos-Module/Chaos-Android-Sync/commit/cc6518dd9e036a1ab1d2b6726341f73bebc084ee) `cc6518d`，版本 2.0.0+21，ARM64 Release。操作步骤见 [README](README.md)。本轮覆盖 CH-CONNECT-002/003/004/006/007 的部分行为，仍待实机验收。

**043 注入**

- `0320d10` 在 Core 未驻留且未注册当前自启动项时，Lua 先核对构建清单中批准的 Cube 的包头和长度。无法定位文件尾时回退完整扫描。驻留更新、已注册自启动、Core 和界面资源保留完整校验。同长度的包体损坏可能到原生阶段才被发现。模块生效前仍检查包与映像 SHA-256、目标、ABI 和授权。注入回执只确认 Core 已注册。
- `175bed9` 用 LLD 预先处理同一代码段内 7,818 处固定分支，保留依赖加载地址的重定位，逐项核对分支目标。移除多余符号后复核加载段。`e91d3f6` 将 043 UI 注册定时器从 50 ms 调整为 16 ms。`dd4fc45`、`05d7c4d`、`7b188c5` 缩短模块激活和手机投递的轮询等待，提取资源时对已验证的无关数据直接定位跳过。
- 比较上次完整包 `d9d41aa` 和本次完整包，主机 Lua 手动冷启动场景下，读取量从 3,443,242 降至 702,308 字节，回调从 166 降至 40 次。其中 21 个 Cube 的 Lua 预读从 2,526,746 降至 84 字节。条件为文件可定位、固定时钟、立即收到注册结果。
- 对同一版新 Core 比较预链接前后的对象，804,804 字节降至 580,708 字节。`35af547` 用 043 原厂加载器在两个加载基址核对代码、数据和注册回调，单独校验由临时堆分配确定的定时器指针。按每 10,000 条 ARM 指令计数，加载阶段约从 1,015 万条降至 154 万条。这两组数据的基准不同，实际手环耗时待测。

**连接、权限与来源**

- `677a08e`、`e5fcd00` 在用户主动操作时调用 043 系统蓝牙扫描模式接口，开放可取消的 60 秒发现窗口。手机发起搜索和系统配对。SPP 须核对配对和加密状态。`3d7b4e3`、`fdddd23` 将手环的授权提示绑定到本次会话，60 秒内未批准或链路失活 15 秒即失效。新连接须重新授权。
- `093e629`、`b30d38d` 支持 CCN1 有序传输、回显测速和单独授权的截录屏只读视图。块大小为 2,048 字节，窗口为 4。只公开限定目录中符合命名规则的截录屏文件。模块投递走受限邮箱。未开放通用文件写入、远程终端、开发者权限和旧版美化包直传，未迁移手环主动扫描手机。
- 对照 [旧 Chaos](https://github.com/WenHuaYiYang/Chaos-Module/tree/b2dcd6b9315552d5becce52a2181cc322f8f9a51) 的 `docs/CHAOSCONNECT-ANDROID.md`、`supervisor/bridge/android_radio.inc`、`chaos_files.c`、`chaos_connect.c` 和 `supervisor/src/connect_permission.rs`，核对 UUID、载波、协议与授权行为。旧仓采用 AGPL-3.0，仓库所有者已授权其自有实现迁入。此处基于新会话层与固件适配层实现，未复制旧版内存配对门禁写入或自动确认逻辑。第三方许可保持不变。固件只作为本地主机测试输入。

**验证记录**

- `python tests/run_native_checks.py --native-only`、`python build.py --target p67-3.101.043 --release`、`python tests/verify_release.py p67-3.101.043` 通过。两款安装器各通过 57 个 Lua 场景。完整包 SHA-256 为 `e11635f966c8d9983a33d90af60da90f799b4cb9af9e3d46d38e7c38c08ed83b`。
- 以匹配的 043 AP 执行 `python tests/run_p67_core_link_checks.py <AP> build/p67-3.101.043/release/full`、`tests/run_p67_connect_worker.py` 和 `tests/run_official_cube_checks.py` 通过。验证覆盖原厂加载器、连接任务、超时、断开恢复、手环授权和官方模块。无真实蓝牙链路。
- Android 通过 222 项 Flutter 测试和 4 项打包工具测试，含 Dart 与 Rust 的进程回环。`flutter build apk --release --target-platform android-arm64 --no-pub` 产物已核对包名、原发布签名及 APK 内 21 个 Cube 与完整包的字节和摘要。APK SHA-256 为 `fc5c26b506e1e6ca31b6892bab3e05695cf480dbc4eed26e3a36741218aece89`。
- 实机待验首次手动注入和更新、模块就绪、发现到期恢复、已配对直连、新配对、拒绝后重连、回显测速、批量模块投递和截录屏导出。

### P67 3.101.043 · ChaosConnect 业务通道补齐（2026-12-19）

- `ad396c1` 将远程终端、受限文件树和系统美化包直传接入同一条经授权的 CCN1 会话。文件树只允许 `/data` 下通过适配层校验的路径，终端由 Core 管理 lease 和回收，字体/图标包在私有暂存目录完成格式、CRC、资源内容和索引并发校验后才原子发布到固定槽位。手机不能提交任意安装路径，也不能绕过目标、ABI 或权限检查。
- 手环权限页保留“完整访问”快捷入口，新增模块管理、文件浏览、上传、修改、系统美化包、远程终端和截屏录屏逐项选择。权限撤销会立即关闭文件句柄、终端和未完成投递。安卓设备页显示每项有效权限，并保留只读媒体树兼容路径。
- 系统美化字体改为同一 UI tick 内创建并替换全部已发现的 MiSans 字体面，移除两面一批和 450ms 延迟检查。快应用稍后创建的文字会在下一次 UI tick 使用同一替换族，不再按字号逐个出现。
- 主机交叉编译、8 项连接会话测试、Flutter 设备/投递/文件回归通过。`build.py --target p67-3.101.043 --release` 与 `tests/verify_release.py p67-3.101.043` 通过。未完成实体蓝牙链路和手环持久化验收。`tests/run_native_checks.py --native-only` 的既有 GyroPointer 主机链接在本机 clang 报 `_fltused`，已记录，Core/Cube 之前的检查已通过。

### P8 · Full 与 Little 同批发布及手机重装

- P67 3.101.043 使用同一批官方模块构建 Full 和 Little。Full 含全部公开 Cube，Little 仅含 Core、运行资源和审批摘要。两者都保留 ChaosConnect。
- 手机端移除等待清理回执，删除部署归档、映像和资源并保留设置。关闭开关仍可保留部署。Little 再次安装需要手机发送匹配的包，成功安装的模块重启后重新校验。Full 可优先从表盘恢复，表盘副本随表盘保留。
- 在隔离的 P67 Mirage 实例以安卓客户端生成请求，通过测试文件通道验证文件管理安装、移除、保留设置及重装。编译产物测试覆盖重启、旧布局迁移、清理失败重试和本次连接授权。实际手机蓝牙传输、物理手环剩余空间与重启仍须真机验收。
- 发布前运行 `tests/verify_release.py` 并在 Android 仓使用 `tool/bundle_core_modules.py --release --verify-apk` 复核最终包。安装器、手机及手环审批信息不一致时不得使用未批准的模块代替。

### P67 043 模块传输与时间设置

- 已授权的 ChaosConnect Cube 上传由 UI 定时器申请独立屏幕会话，提交、取消、断联、时钟不可用或 15 秒无进度时释放。状态查询和普通文件传输不续期。没有修改用户息屏时间。
- 时间设置仍用 HHMM，RTC 写入本地当日 HH:MM:00。日期设置仍保留时分秒。
- 主机日历、CCN1、亮屏生命周期及 043 精确 AP 会话测试通过。实际面板、息屏手势、蓝牙队列和 RTC 同步待真机验收。

### P7 · 系统美化「OS27蜂窝」设计与验证计划

**状态**　已分析用户提供的 12.567 秒视频和两张截图，参照 Apple《在 Apple Watch 上打开 App》中的主屏幕与网格视图正面图核对两层布局。Dynamic Honeycomb 和 Vertical Honeycomb 是「OS27蜂窝」内连续的两层。原「蜂窝视图」仍对应 CH-LAUNCH-002。以下为实现计划，尚未接入设备。先在 `p67-3.101.043` 验证，再用 `p65-3.100.031` 核对宽屏和原生导航差异。参考画面只用于测量，应用图标沿用设备当前资源。

#### 交互与画面

- **表盘 → 最近应用**　视频 1.966–2.333 秒中，表盘先模糊，上排图标从外向内收拢，下排和蜂窝键依次落位。第一次上滑按原生启动器展开进度驱动，抵消图标在父容器上的重复位移。先验证原生裁剪范围，半拖停住时图标和表盘采样都应停在对应位置，反向拖回时连续还原。快速触发可先用约 340 ms 的完整入场时长。
- **第一层 Dynamic Honeycomb**　中心 1 个，六边形外圈 5 个，正下方固定「全部应用」蜂窝键。按正面图估算，以短边 `W` 为基准，外圈半径约 `0.34W`，中心直径约 `0.30W`，外围直径约 `0.26W`。Chaos 按最近使用顺序展示。建议最近一次成功进入前台的可见应用放中间，其他依次从正上方顺时针排列，跳过底部。去重后不足六个时按当前可见列表补位，仍不足则留空。蜂窝键不占用应用索引，不可排序、删除或触发原生编辑。
- **最近应用 → 全部应用**　第二次上滑和点蜂窝键共用一段可逆转场。视频 3.433–3.899 秒中，最近应用先上移淡出，底部蜂窝键在原位放大，约 3.666 秒网格从下方展开，背景压暗至黑色。按手势进度先收起最近图标，再为同一批原生对象切换布局，避免同一图标需要同时位于两个位置。返回时反向收拢至蜂窝键，参考 7.200–7.533 秒。
- **第二层 Vertical Honeycomb**　按原生顺序布局，每 7 项排成两行。以水平中心距 `p ≈ 0.25W` 为起点，三列横向偏移为 `(-1,0,1)p`，四列为 `(-1.5,-0.5,0.5,1.5)p`，行距约 `0.866p`。末行不足时居中。正面图中，四列最外侧图标中心距中轴约 `1.35p`，内侧约 `0.5p`。因此应同时压缩边缘的中心距和图标直径，滚动时按当前位置连续重算，参考 4.566–5.367 秒。临近屏边和圆角时再缩成小点并裁掉。纵向可见行数随屏幕高度变化。点按以当前绘制位置为准，边缘小点不响应误触。
- **拖动与退出**　横向回弹按用户描述设计，录像没有可独立计时的完整横拖。先试 `0.13W` 的软限幅，松手约 260 ms 回中，保留垂直位置及惯性。按住能接管回弹，停住惯性的一次触摸不启动应用。单次触摸最多跨一级。全部应用滚到顶部后重新下拉回最近，再下拉交还表盘。取消触摸、反向拖回和息屏均不得误触发应用。

#### 实现顺序与验收

1. 在 [系统美化设置](modules/Chaos-Module-SystemAppearance/src/main.c) 用共享开关新增「OS27蜂窝」，与「蜂窝视图」并列且互斥。保留 `GRID` 的 `0..7` 与 `8` 含义，新模式用显式判等，RW6 位判断仅限 `0..7`。保留切换前的布局、按钮样式和 `LAST_GRID`，退出时恢复。旧配置默认不启用。旧蜂窝的边缘缩放、间距和双轴惯性不变。
2. 先验证[前台页面](core/src/platform/p67_transitions/foreground.rs)与[原生图标](core/src/platform/p67_display/grid/native.rs)的身份对应，覆盖系统应用、快应用、外部入口、取消解锁和启动失败。Core 仅通过版本化的可选 SDK 接口提供经核验的前台变化、图标身份和原生展开进度。Cube 在内存中管理最近顺序，按可见列表过滤隐藏、卸载及无权展示的项。列表重建时重新匹配，禁用时清空。沿用原生点击与应用锁。通过共享组件提供独立蜂窝键，避免挪用原生布局按钮。旧宿主缺少所需能力时保留原布局。
3. 在 SystemAppearance 中新增独立布局、手势和动画状态，复用 [Core 蜂窝渲染](core/src/platform/p67_display/grid.rs) 的当前子对象枚举、缩放定位、几何回读、动画定时器和编辑交接。保留旧 `Frame` 和 `appearance_camera` 契约。新模式按需扩展透明度和背景遮罩，使用[既有模糊纹理](core/src/platform/p67_display/grid/live.rs)做屏幕坐标裁剪，局部效果不改写全局模糊开关。每帧只计算一次布局，布局回调只读这一帧的几何结果。停稳、离屏、息屏时释放动画定时器。
4. 主机覆盖 0、1、6、7、8、末行不足、128 项及超限回退，验证两档屏幕、配置迁移、首滑不穿透和反复切换。Mirage 对照半拖停顿、逆向取消、点击与上滑等价、惯性中重新按下、长按编辑返回、主题替换和停用恢复。真机在同一表盘、图标数和模糊设置下对照原蜂窝的帧耗时、峰值内存、空闲唤醒与耗电，分别记录结果。

### P7 · OS26蜂窝（Vertical Honeycomb）

- 按用户调整后的顺序，先交付独立的单层「OS26蜂窝」。系统美化 0.9.0 的「应用列表设置」通过共享开关选择 `GRID=9`，原蜂窝 CH-LAUNCH-002 保持 `GRID=8`。在系统图标网格中，从表盘上滑直接进入全部应用。OS27 后续可复用 [纵向蜂窝布局与手势](modules/Chaos-Module-SystemAppearance/src/vertical_honeycomb.rs)，最近应用层和固定蜂窝键仍待开发。
- 图标按 3、4 列交替，末行居中，边缘连续缩小。纵向惯性和横向回弹独立。复用原生网格渲染与编辑交接。同批 Core 提供当前图标数和纯图标模式，避免旧宿主首帧末行偏移及图文模式标题残留。
- 336×480 和 432×514 各通过 28 项 Rust 测试及 C 设置页测试。P67 043 ARM 系统美化回归通过。`p67-3.101.043`、`p65-3.100.031`、`p67-4.103.053` 均通过 `build.py --target <目标> --approve-cube all` 构建与 `tests/verify_artifacts.py <目标> --cube-intake` 校验。
- P67 043 隔离 Mirage 已验证上滑半途停住、双向横拖松手回中、纵向滚动、末行第 39 项居中并可打开、顶部重新下拉返回表盘、长按进入原生编辑和退出恢复。关闭开关后原 RW6 选项及三列图文布局恢复。其余目标交互、真机帧耗时和耗电待测。

## 2026-12-31 · P4 / P8 · AstroBox V5

- `p67-3.101.043` 增加插件载波、三份配对、十项权限、设置注册表和原生 Cube 投递。共享组件固定 `e44e1ea`。协议、能力边界、来源和复测步骤见 [AstroBox V5](plugin-docs/astrobox-v5.md)。对应 CH-CONNECT-001/004/006/007/009/010，保持 N1/V1。
- 插件 `codex/astrobox-v5` 的 `725b8b8` 用官方 CLI 打包，`.abp` SHA-256 `00e947dfd74c2e4d0285baf345dd2b9ac85c62f65baabe094783a7d9cf36f6df`。macOS AstroBox 2.3.0 实际加载并呈现未连接页。浏览器沙箱覆盖 320/390/900 px。官方 WASI 加载已打包脚本并连接 ARM 模型，覆盖本地拖入、分块确认、部署、重连。官方模块回归及 Full、Little、21 包发布校验通过。
- 原生主机检查含 103 项 Python 用例，共享 UI 41 项，独立会话及签名 6 项通过。ARM 模型验证手环页面授权、未授权拒绝、设置读写、撤权清理、安装、启停、卸载、重启后权限恢复。隔离测试公钥构建另验签名扩展安装、升级、降级和错误签名拒绝。
- 下一步在 043 实机验证 L2 与 Android SPP 共存、存储、时钟和显示设置、签名升级重启与断电回退，复测真实 AstroBox 拖入和在线资源回调。暂不将主机结果外推至其他目标或真机。

### AstroBox V5 1.1.0 自动连接

- 旧 Chaos `b2dcd6b` 和旧插件 `11f62d5` 的设备发现与宿主蓝牙复用行为已核对。CH-CONNECT-001/004/009 在 `p67-3.101.043` 支持自动跟随 AstroBox 已连接设备、无输入首次握手、手环本地逐项授权。临时身份只在首次授权时持久化，撤销后旧授权失效。插件 `main` 的 `81d43f1` 直接在仓库根目录维护，Core 实现 `045a3e0`，联调 `36e4aef`。
- 根目录打包 SHA-256 `bf60c3187e71f46c5a3e7e0f34fe3f64e6ba911fefb841a5a999ea935ae3bf61`。macOS AstroBox 2.3.0 加载新版，显示「概览」与「等待 AstroBox 连接设备」。8 项插件测试、21 包与 63 个损坏变体、三个网页宽度、7 项会话与签名测试、WASI 与 ARM 联调、隔离密钥升级、Android SPP 模拟回归、Full / Little 和 21 包发布校验通过。宿主显示手环未连接，真实蓝牙自动握手和重连待验证。

### AstroBox V5 · P65 031 与 N67 190

- CH-CONNECT-001/004/006/007/009/010 部分实现，保持 N1/V1。`p65-3.100.031` 和 `n67-3.1.190` 的 Full 与 Little 已接入自动握手、设备端插件权限、设置及 Cube 管理。Android 在 P65 沿用 SPP，在 N67 与插件分流 SAR，修正帧应答长度头。1.1.0 兼容，插件 1.1.1 `02a8474` 统一手表和手环提示。
- [ARM 复测](plugin-docs/astrobox-v5.md) 在四份发布构建上覆盖开关、错误 Build 拒绝、授权和撤权、重连、目录、亮度写入回读、同批 Cube 分块暂存和待部署文件清理。P65 的 20 个、N67 的 14 个独立 Cube 和四个安装器通过发布校验。P67 的 V5、WASI 及 Android 模拟回归通过。
- 仍需两款真机验证实际蓝牙收发、系统消息与 Android 共存、随机源、授权重启持久化、界面操作和 Cube 部署启停。P65 单页手动版和预览版不含 Connect。

### RW6 3.100.031 安装目录与注入日志

- CH-INSTALL-001/002 在隔离 Mirage 复现目录不匹配。已安装的 Full 表盘位于 `979820260926`，其中 Lua 和 Core 与发布包一致。原 RW6 容器头与加载器要求 `990000000065`。从 `4527646` 起，普通构建、Full 和 Little 的表盘 ID 与编辑器工程统一固定为 `979820260926`，仅为旧安装目录保留 `990000000065`。首次加载前写入并回读目录编号，Core 注册时固定本次使用的图标、页面和 Cube 路径。
- 安装器的「注入设置/注入日志 → 注入日志」显示本次检查、加载和注册过程，长日志首行显示最近结果。`tests/loader_updates.lua` 对 Full 和 Little 各验证 13 个场景。`tests/run_p65_core_loader.py` 验证 ARM 注册、目录选择和无效编号拒绝。`tests/verify_release.py` 检查两份安装器和 20 个独立 Cube。
- 调整 ID 前，隔离 Mirage 在 `979820260926` 加载 Full 后进入 Chaos 主页，在 `990000000065` 启动 Little 后进入用户协议。截短测试副本的 `chaos_core.bin` 后，日志明确显示校验失败且未加载 Core。未验证真机和外部工具重导出的行为。

### 2026-12-15 · 小米手环 9 Pro 3.1.190

- `CH-APP-001..007`、`CH-BEAUTY`、`CH-LAUNCH-001..003`、`CH-FONT` 和 `CH-ICON` 相关模块接入精确目标。应用管理、系统美化通过公有 Cube 分发。独立签名扩展沿用独立仓库和投递表盘。
- 隔离 Mirage 验证了三个模块同时加载、应用列表、扩展入口、健康页面、四个背景区域、布局切换和 OS27 启动。主机验证了 v1 记录、图标转换、包身份和加载器。未提升真机验收状态。范围和限制见 [N67 ABI 记录](firmwares/n67-3.1.190/abi/runtime.md)。
