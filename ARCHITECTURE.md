# Chaos 架构与决策

## ADR-016：在 Chaos Core 内宿主化 Cube（已确定）

Chaos 安装器部署 Core，Chaos 应用统一提供 Cube 功能包的发现、管理和打开入口。文件管理等业务继续交付原生 `.cube`，ChaosConnect 继续内置并负责手机投递。显示层采用 Chaos「无源流沙」设计，通过 Chaos-UI-Components 渲染模块提交的内容与交互；模块保持 Cube SDK 契约。

Core 按公开的 CBM1 包协议、CBA1 回调和设备注册约定独立实现兼容层。Cube 工具仓保留自身许可，AGPL 实现不进入 Apache-2.0 Core。首先用已发布格式构建的 P67 文件管理包验证元数据、容器和 ABI、激活、无源流沙页面、卸停及回退。N67 按独立目标验证，P67 机器码仅用于其精确目标。此决定更新 ADR-015 的独立应用入口设计。

P67 联调版在验证归档和原生映像后，按构建时批准的偏移、长度和摘要暂存并回读资源，再提交至 `/data/cube/<id>/resources`。目录替换前写入恢复标记，取消、加载失败或可安全回滚的激活失败会恢复上一份资源。下一次启用可恢复中断的替换。已经启用或回调清理结果不明确时保留运行中的资源，成功停用后才清理。`settings/` 及其他业务数据留在独立路径。文件清理使用精确目标的目录接口和有界路径，无需执行 shell。

N67 联调版复用同一接收、资源部署、生命周期与界面。N67 的投递归档额外携带由已验 ELF 生成的 `module.n67b`，构建与产物校验逐字节比对。Core 在将要重定位的内存缓冲内再次核对摘要，再以本固件的装载器验证 CBA1 描述符并发布回调。P67 和 N67 均只接受已批准的整包摘要。N67 的动态加载和内存驻留目前已通过 ARM 模型，整机验收前不作为默认发行能力。

### P4 原生 Cube 投递约定

Core 后台在宿主可用时发布 `/data/chaos/cube.catalog`。首行为 `chaos-cube 1 <Core 目标> <AP SHA-256>`，其后每行记录模块 ID 与允许的整包 SHA-256。后台在状态变化时更新 `cube.status`。安卓同步器按目录筛选待投递的完整 `.cube` 包。

手机批量查询时向 `cube.status.request` 写入 16 位小写十六进制编号及换行。Core 用临时文件和重命名发布 `cube.status.reply`，首行是 `chaos-cube-status 1 <编号>`，其后每个批准模块有一条状态。状态为 `disabled`、`inactive_with_files`、`working`、`active`、`cleanup_pending` 或 `restart_required`。发送方须核对编号和条目完整性。

仅查看权限通过只读 `cube.status` 获得实时发布的最近一份完整状态。首行是 `chaos-cube-status 1`，条目仍与批准目录逐项匹配。刷新直接读取快照，上传归档、写入带编号请求、启用和停用需要投递权限。快照由 Core 后台写入临时文件并原子替换，设备端文件通道不允许手机覆盖该路径。

同步器先将归档上传至临时路径，再重命名为 `cube-<id>.incoming`。同样以临时文件和重命名提交带编号的 `cube-<id>.load` 或 `cube-<id>.stop`。Core 在 `cube-<id>.load.state` 发布对应编号与结果，完成后消费请求。手环本地诊断仍可用空请求文件读取裸状态。文件路径以批准报告为准，连接层完成读写与重命名授权。

停用确认以部署清理完成为准，保留模块设置和用户文件。回传前断连时，重连后主动刷新状态。批量启停按模块顺序处理，每项分别显示传送进度和设备结果。

### ChaosConnect 会话与 Cube 路由

安卓客户端使用经典蓝牙 SPP，设备会话使用现有 WearPacket 和 CCN1。设备载波为每条已认证连接分配会话，设备端界面确认本次连接的读取或投递权限。授权过期、断连或闲置超时会清理会话句柄和未发布的暂存文件。CCN1 的握手字段用于协议协商，授权决定独立由设备端提供。[Android RFCOMM 接口](https://developer.android.com/develop/connectivity/bluetooth/connect-bluetooth-devices) · [openvela SPP 接口](https://github.com/open-vela/frameworks_bluetooth/blob/dev/framework/include/bt_spp.h)

Cube 路由以当前构建的批准目录映射文件名。手机上传至会话自己的暂存区，校验连续偏移、完整长度和 CRC 后才允许发布到标记或归档路径。发布时保留已有请求，Core 的 Cube worker 对归档执行整包 SHA-256 校验并负责实际加载。Rust 会话已通过安卓文件引擎的进程回环验证。

P67 的 SPP 适配器在独立任务创建客户端，为 ChaosConnect UUID 启动单连接监听，并由同一任务停止和注销。Mirage 的探针在蓝牙服务就绪后成功完成这一流程。开机接入需要处理服务未就绪时的注册失败。注销失败可能已经消耗句柄，适配器保留故障状态并停止重用它。代理回调在返回前复制对端地址、连接端口和本地代理名，通过有界队列传给任务。队列丢失事件时要求关闭当前流。任务只接收属于该服务句柄和通道的事件。[固件绑定及证据](firmwares/p67-3.101.043/symbols/spp.toml) · [openvela 回调约定](https://github.com/open-vela/frameworks_bluetooth/blob/dev/framework/include/bt_spp.h)

串口会话在当前回复发送完毕后再处理下一条命令，并以单调时间限制握手、等待用户确认和发送堵塞。每次重连分配新会话编号，断开会清理未发布的暂存。Android `FileEngine` 已通过进程回环执行这条收发路径。

P67 连接任务只在手环主动启用后启动，并校验当前固件的版本及 Build。它核对回调中的通道、服务句柄和代理名中的连接端口，再查询对端 BR/EDR 的配对和加密状态。通过检查后，非阻塞本地套接字把数据交给串口会话，由手环单独确认该会话的权限。停用撤销授权、关闭数据通道并停止监听。Mirage 已验证本地读写、背压、断开和连接任务的启停。手机实际蓝牙收发仍待联调。[openvela 设备连接状态接口](https://github.com/open-vela/frameworks_bluetooth/blob/dev/framework/include/bt_device.h)

P67 手环从「更多 → ChaosConnect」打开「无源流沙」连接页，使用共享开关、信息卡和行动卡。权限页绑定打开时的请求编号，只能为那次连接选择投递、查看或拒绝。选择后等待连接任务确认，再显示处理结果。退出授权页会停止 UI 定时器。连接开关仅在本次启动有效，设置页暂只提供会话授权。N67 仍使用其已验证的 Cube 宿主，设备端蓝牙适配待接入。

### Cube 主页卡片注册（2026-12-05）

Chaos-UI-Components 是Core非可选依赖，所有目标和构建模式必须编译并链接实际使用的组件。
组件库不是需要启用的业务模块。标准Cube主页不再绘制资源监测底图、固定读数句柄或业务占位卡片。
Core只组合页头、模块注册项和工具导航；没有注册项时工具区从内容y6开始。
标准安装器不携带home_content.bin，资源清单/指纹/Lua回读校验随实际模式生成；旧探针独立保留。

模块声明CBA1 `HOME_CARDS_FLAG`（沿用第30位扩展位），激活时检查主机表长度后调用
`register_home_cards(owner, cards, count)`。ARM32表前20字节保持Cube基本宿主，偏移20保留
旧采样注册，偏移24新增卡片注册，总长28；不声明扩展的模块仍读20字节。
SDK的`HomeHostApi`、`HomeCard`、`HomeCardValue`和回调均为repr(C)/extern C。

单个模块最多8项，Core共32项。每项80字节：size/key/64字节NUL结尾UTF-8标题/
是否显示进度/刷新函数指针。Core只在当前模块激活窗口接受匹配owner的注册，验证定义位于
已加载映像、回调在目标映像内、标题、结构大小、键唯一及数量，完整核对后复制。
失败激活不发布任何卡片，容量不足也不部分提交；停用失败保留原注册，成功停用按owner移除。

刷新回调收到模块键、只读资源函数和68字节输出（64字节文字、-1或0..100进度）。
模块自行决定业务标题、顺序、样式选择、采样及文字格式，Core不按模块ID或指标预留卡片。
输入字段1/2/3仍对应系统CPU、用户内存和数据存储；函数只在UI owner执行当前刷新回调时可用。
主页暂停/息屏停止刷新，恢复重用有效注册；卸载主页清除组件句柄，模块成功停用后不再回调。
资源监测0.3.0注册三项，Core通用布局通过组件库HomeReadoutCard绘制；未启用模块时没有这些卡片。
旧静态/probe主页保留在homepage_legacy.rs，仅用于显式旧探针和对应历史回归。

## ADR-015：Core 内置 ChaosConnect，Cube 承载业务功能（已确定）

ChaosConnect 保留在 Core，负责连接、会话授权、诊断、包投递与状态反馈。Core 同时维护自身的启动、安装、更新和恢复机制。文件管理、资源监测和其余业务由 Cube 宿主启用、运行和更新。每个业务仍是独立仓库，使用 Cube SDK，分别构建、验证和发布原生 `.cube` 包。

手机在授权后投递 Cube 包，Cube 负责验证、导入、启停和清理。两端的状态以实际导入与运行结果为准。迁移须验证停用释放的部署空间、设置与用户数据保留、重传和重新启用，记录驻留代码的回收边界。旧 Core `.chaos-module` 产物、审批目录和管理入口只用于迁移过渡，正式交付收口到 `.cube`。业务分仓与原有许可证保持。Cube 的 AGPL 宿主和 SDK 按其许可证分别维护，Core 不引入 Cube 的实现源码。Apache-2.0 业务仓集成所需的接口和构建入口逐项审查来源。

Cube 当前支持小米手环 10 Pro 固件 `3.101.043`。先验证这款手环上文件管理的开发、导入和运行流程。N67 的 Core 启动验证与 Cube 业务适配分别记录。以下 ADR 保留此前的设计和验证证据。

## 功能分仓、停用和重新投递

每个独立功能由 [Chaos-Studio](https://github.com/Chaos-Module) 组织中的独立仓库维护，Core 记录精确提交。第三方开发者可以使用 Cube 工具生成面向 Chaos 的模块源码。构建产物必须声明明确的宿主、固件目标和 SDK 版本，手机投递与设备加载按这些字段校验。现有 Cube 宿主的模块 ABI 与 Chaos 实验 ABI 分别验证。

停用首先阻止新业务并等待已有回调收尾。停用成功后移除手环上的可重建部署文件，保留模块选项、用户数据和供手机识别的最小记录。删除部署文件出错时可重试清理，并显示仍占用的存储。回调未安全停止前保留部署文件。装载器已经放入内存的机器码可以继续驻留到重启。

重新启用从手机选取内置、可信目录或用户导入的兼容包，并显示投递进度。接收中断保留停用状态。设备验证完身份、版本与文件内容后提交部署文件并启用，通过握手后显示入口。同一映像还驻留时可重新绑定，替换仍被调用的版本需要等停用和资源清理完成。部署路径与设置、用户数据分离。

2026-12-04补充：按用户明确要求，软件设置与关于（包括版本/编译日期/参与者内容）属于Core。主页page0、软件设置page1、关于page2分别使用静态固件页面描述符，交给原生导航管理返回；各页独立拥有clock/timer，pause/stop取消，destroy清引用。业务采样仍在ResourceMonitor子仓，没有扩展为Core业务特判。

新页使用共享组件库的原生InfoCard、NavigationCard、ContributorsCard、TitledHeader；Core的components驱动收口普通容器、扁平样式、字体、颜色、事件能力。普通卡片不复用带额外生命周期字段的xwin页面容器。无固件地址进入组件子仓。关于中的设备值从Platform属性API读取，显示缓冲由固件label setter复制；不存在跨函数保留临时Rust切片。长型号显式UTF-8换行，按实际行数扩展高度；未实现工具与两个设置占位项依用户指令移除。

状态：已具备 P1 Core、构建链与 `p67-3.101.043` Profile 的主机/静态验证；用户已真机确认修复包手动注入正常、设置入口可打开。精确运行时身份、完整页面生命周期与恢复门禁仍待验证，独立动态模块加载后端未定型。2026-12-04 入口及图片 ABI 修正见 [运行时证据](firmwares/p67-3.101.043/abi/runtime.md)，ARM 内存辅助函数递归修正及设备反馈见 ROADMAP。早期 ADR 的“未实现”描述保留为决策时背景，当前验收状态以 ROADMAP 最新记录为准。

## ADR-001：独立重写与业务边界（已确定）

新项目及官方业务仓库采用 Apache-2.0。以旧功能行为与独立验证事实为规格，拒绝未经兼容许可及授权的 AGPL 实现、脚本、链接器、UI 和资源。接触与审查规则见 [PROVENANCE.md](PROVENANCE.md)。

依赖方向：

```text
业务模块 → SDK → Core / Framework → Platform → Device / Firmware Adapter → Vela / NuttX
                              ↘ Presentation（主题、布局、交互适配）
                 Core → Loader Backend（机制待验证）
```

- Core：bootstrap、模块发现/兼容性/依赖、注册与生命周期，不维护设备信息、文件管理等业务特判。
- SDK：独立版本引用的安全 Rust API，模块无需反向嵌套主仓库。公共能力按当前纵向功能需求增长。
- Framework：具备 owner 的页面、导航、事件、任务、定时器、存储、日志与远程分发；不承诺 P0 已存在这些接口。
- Platform 与 Adapter：收口系统调用、固件 ABI、符号和私有结构，业务模块不读取裸地址、不按固件分支。
- Presentation：屏幕形状/分辨率/输入/主题与公共组件；UI 开发前查看最新 Figma+EX 页面与组件，差异必须记录。

## ADR-002：独立模块仓库（已确定）

每个独立业务功能使用真实 `Chaos-Module-<PascalCase>` Git 仓库和同名 submodule 目录，运行 ID 用稳定小写 snake_case。主仓库固定精确 gitlink；子仓库先提交，主仓库再提交集成指针。不得把普通目录当子仓库。

首个独立业务仓库为 `Chaos-Module-FileManagement`。`Chaos-Module-HelloWorld` 作为 Cube 开发参考和 ABI 测试样例保留。后续功能分仓按旧版真实功能和运行时启停边界推进，系统美化紧随文件管理。

## ADR-003：精确目标与证据（规则已确定，绑定未批准）

Device 记录硬件/ISA/屏幕/输入/加载器系列；Firmware Profile 记录精确镜像、AP SHA-256 或经验证的等价运行时身份、符号/ABI/布局/能力；Presentation 记录外观与交互差异。

`p67-3.101.043` 是初始 ID。`10p` / `10pro` 名称与镜像副本摘要一致不等于运行时身份已证明，不预注册别名。未知目标、OTA 身份变化、缺必需绑定/能力均拒绝相关构建或加载。

P1 需逐条核验 Symbol 名称、类型、来源、地址、Thumb 状态、调用约定、参数/返回值、软硬浮点、结构体对齐、线程、所有权与验证等级。Rust/C/ASM 机械绑定从同一批准数据生成；候选记录不能产生正式可调用绑定。P0 不发布地址表。

同一源码可跨目标构建；二进制复用还需 ISA、调用约定、SDK ABI、格式及环境的独立兼容性证据。P3 第二目标现为用户指定的 n67 3.1.190，完成主机/静态适配，真机门禁仍未通过；详见 ADR-014。

## ADR-004：动态模块边界（方向已确定，格式未冻结）

优先验证版本化 C ABI / `#[repr(C)]` API Table，字段应能校验版本与结构大小；入口、错误码、线程和分配/释放契约必须明确。边界禁止 Rust 默认布局、trait object、String/Vec 和 unwind。Rust 常规函数封装表调用，模块不重复实现系统 glue。

模块 Manifest 至少表达稳定 ID、名称/版本、入口、SDK ABI、机器码兼容条件、必需能力、依赖与资源；正式包附源码 Commit、工具链、目标身份、构建指纹、摘要与可信来源。字段编码、ABI 号、扩展名及签名方案待加载 PoC 和威胁验证，不在 P0 虚构常量或 schema。

Manager 必须拒绝重复 ID、依赖环、不兼容版本、缺能力和独占资源冲突；入口执行前完成所有相关校验。模块注册自己的 UI/服务/远程接口，Core 不知道业务内部结构。

## ADR-005：原生加载优先（研究中，不是已验证能力）

首选验证独立 `chaos_core.ko` 与独立业务 KO。原厂 loader 能否加载、导出/导入跨 KO 符号，能否经独立注册桥取得 SDK Table，以及 constructor 线程和重定位契约均未知。上游 NuttX 或其他框架的能力不能替代当前固件实测。

P1 先完成最小原生加载与 Core 注册；P2 验证两个独立模块取得 Table 并同时运行。旧路径所需段合并、sh_addr 修正与零未定义符号是研究线索，需对当前固件重新验证；独立编写后处理与校验工具。

决策顺序：原生跨 KO 符号 → 目标支持的接口发现/注册机制 → 若仍不可行才提出最小自研 loader 或静态备选 ADR。后二者必须提交实测依据并由用户确认后扩大，不提前实现平行框架，不把缺真机视作架构已定型。

验收必须分别记录 Core 加载、独立业务加载、接口获取/调用、双模块并存、原生页面注册、段/重定位、错误返回、重复加载、资源占用与恢复结果。主机编译或 ELF 校验通过不能标记设备加载成功。

`--p2-probe` 使用原厂 `insmod` 加载构建时固定摘要的 HelloWorld 和 FileManagement。后台工作任务在 Core 运行时接收投递请求，把上传内容复制到 Core 持有的暂存文件，关闭后回读长度与摘要，通过后重命名提交。UI owner 负责模块描述符注册和启停。停用成功后仅移除该模块固定部署路径，清理失败可重试。重新启用仍需新的投递，通过验证后可复用同一映像的驻留记录。单请求邮箱通过 token 关联结果，后台写完整结果后重命名发布。传输方串行投递和等待结果，Core 独占管理部署及暂存路径。精确 AP 模拟通过，持久化恢复、资源目录、手机接入、目标文件系统断电语义及手环功耗仍待验证。协议见 [ROADMAP.md](ROADMAP.md#p4-实验投递协议)。

## ADR-006：生命周期与恢复（规则已确定，机制待实现）

区分安装、启用、停用、更新、删除与释放机器码。首版不要求热卸载或运行时替换 Core。不能安全撤销的回调/Hook/代码必须明确重启生效；不能用 rmmod 后遗留悬空指针换取“卸载成功”。

UI、timer、event、task、Hook 与远程请求拥有明确模块 owner；停用阻止新业务、撤销资源并处理在途回调，异步完成和超时均需定义。共享地址空间不提供故障隔离或安全沙箱。

首次设备实验仅非持久化手动加载。自动启动/持久化发布须先证明错误目标拒绝、安全启动、失败回退和独立可达恢复入口。原始 Research 与用户工作区保持不变。

## ADR-007：远程与发行（范围确定，实现推迟）

ChaosConnect 以后负责官方模块发现、下载/校验、独立安装/更新/启停/状态和授权业务交互。路由由模块注册，Core 统一长度限制、权限、超时与 owner 调度；文件访问限制授权路径，危险操作确认，远程终端默认关闭。

Link 是否需要独立服务，取决于实际 BT owner、IPC 与生命周期证据；不阻塞最小离线 Core。旧插件 CPC2、私有 CCN1 和 Android SPP 都是行为研究对象，不直接复用旧协议实现，也不承诺新版立即兼容。

动态架构验证后 Full/Lite/Custom 共享兼容 Core，仅安装清单不同；增删普通模块不要求重编 Core 或在手机 LLD 拼接业务。正式发行目录与模块包格式在 PoC 后冻结。

## ADR-008：构建与阶段门禁（规则已确定，工具未实现）

设备侧 Rust 为主，必要时 C/ASM/Lua；主机构建 Python 优先。根据实际探针固定 Rust/LLVM 版本、依赖锁、no_std/ISA/浮点 ABI/运行库/入口和段格式；不继承旧项目浮动 nightly。

当前实现了 `build.py --list-targets` / `--target ... [--core|--clean|--regen-assets]`，以及 `--all` 按发现顺序逐目标构建安装包；三个目标选择参数互斥，批量构建沿用各目标校验与输出隔离，失败立即返回。`--module` / `--all-modules` / `--profile` 尚无实现。构建自动发现目标，隔离目标/ABI/工具链缓存，正式构建不依赖 Research。显式不支持的模块请求失败；all-modules 报告排除项。

## ADR-009：页面外观以设计稿整页图为准（P1 采用）

手搓 LVGL 对象永远差设计稿一截：圆角、字号、字距、抗锯齿都由固件主题决定，无法逐像素对齐。因此页面被拆成两层：

- **静态层**：设计稿导出的整页 PNG，在主机侧编码成 LVGL v9 I8 bin（`0x19` 魔数、调色板无损、RLE 压缩）。设计稿颜色数均 < 256，所以这一步是逐字节无损的。
- **动态层**：图片上被"挖空"的矩形（时钟、数值、进度条、开关、日志区）由运行时 label / bar 覆盖。挖空坐标在 `toolchain/assets.py` 与前端代码之间共用同一张表，不靠目测。

代价与边界：

- 图片是构建输入，随仓库提交；`design/` 仍是本地只读参考，普通构建不需要它，`--regen-assets` 才读。
- 文字换行、超长文本无法靠图片处理，日志页等区域仍需 label，字体回落到系统 MiSans。
- 该方案不处理主题切换与动态配色；P1 只有一套深色主题。

验证方式：`tests/verify_artifacts.py` 把每张 bin 解码回 RGBA，与设计稿逐像素比对（跳过挖空区），差异必须为 0。

## ADR-010：注册 ABI 与模块布局（P1 静态核验，真机待测）

`app_install` 按固定偏移读取，结构体尺寸不能猜：

| 结构 | 尺寸 | 关键偏移 |
|---|---|---|
| `launcher_app_descriptor` | 64 | package_name 8、icon 12、app_id 16、hidden 60 |
| `firmware_page_descriptor` | 116 | page_name 16、page_id 20、root_object 48、on_create 76、on_ui_destroy 100 |

两处用 `const _: () = assert!(size_of / offset_of)` 在编译期锁死，布局回归变成构建失败而不是设备内存损坏。

注册函数没有状态返回值；调用后以 `app_lookup` 确认记录存在，再发布应用入口和安排设置注入。页面描述符由注册表保存指针，须保持静态存活。`on_ui_destroy` 在 `+100`，其回调结束后固件删除 root。图片必须按 `create(parent, NULL)` → `set_src(image, source)` 两步设置。设置注入仅接受目标配置中固化的原始十字指纹，未知 owner 拒绝覆盖，列表重建 `-303` 不设短时截止；均仍需真机验证。

模块产物契约：ELF32 / little endian / ET_REL / EM_ARM，段合并为 `.text/.rodata/.data/.init_array/.bss`，丢弃 `.ARM.exidx`（本加载契约无 unwind 消费者），未定义符号必须为 0。


验证层次独立记录：未验证 → 主机通过 → 静态产物检查通过 → 真机通过；多目标与发布恢复另设门禁。每个实际修改独立 Conventional Commit；仅提交任务文件，不自动推送。阶段任务与证据见 [ROADMAP.md](ROADMAP.md)。

## ADR-011：业务功能一律独立子仓，Core 只做宿主（P1 起执行）

功能性的东西——哪怕是"读一下 CPU 占用"——不进 Core。`modules/` 下每个直接子目录
是真实 Git 仓库并用 submodule 登记，当前实例是 `Chaos-Module-ResourceMonitor`。

模块与系统之间的边界：

| 方向 | 方式 |
|---|---|
| 模块 → 系统 | 只能调宿主导出的 `chaos_*` 符号（文件读取、指标发布） |
| 系统 → 模块 | 宿主调模块导出的 `chaos_module_init` / `chaos_module_tick` |
| 模块拿不到的 | 固件绝对地址、结构体偏移、寄存器、直接 `transmute` 地址 |

P1 用 path 依赖把模块静态链接进 Core（动态加载器属 P2）。切换时模块源码不动，
只换符号解析来源——这条边界就是为了这个切换才先立起来的。

`no_std` 副作用：rustc 会为模块生成 `memcmp` / `__aeabi_memclr*` 调用，Core 负责
提供这些内建符号，否则 `insmod` 会以"未定义符号"拒绝整个模块。

## ADR-012：表盘容器存在三种互不兼容的格式（P1 打包器对不上 p67）

拿 p67 固件自带表盘（`vela_resource/romfs/.../watchface/*/resource.bin`，11 个）
逐字段对比后确认，至少存在三套布局：

| 来源 | version (+0x04) | pair[0].count | preview 位置 | 资源组织 |
|---|---|---|---|---|
| 旧 Chaos 安装器（2026-03 导出） | `0x00010000` | `0x80000000` | 资源之前（`0x1A8`） | 单一资源表，路径 `_lua/_Lua/` |
| p67 固件内置（11 个） | `0x0001000D` ~ `0x0001002D` | `0x80000000` | 资源之前（小偏移） | **类型化资源表** |
| Minecraft 研究工程（2026-11 编译） | `0x00000000` | `0` | 资源之后（`0x91CA8`） | `app/lua/` + `app/resources/` |

内置表盘的 pair 表语义与旧格式完全不同：

```
pair[0]      preview 段（count = 0x80000000 是标记，不是数量）
pair[i>=1]   第 (i-1) 型的资源表，每项 16 字节：
             (type << 24 | index, reserved, absolute_offset, length)
```

实测一个内置表盘：pair[1]=10 项(type 0, 16B 描述符)、pair[3]=25 项(type 2)、
pair[4]=3 项(type 3)、pair[7]=7 项(type 6)、pair[8]=29 项(type 7)。旧格式里
`pair[6].count` 表示资源数，在新格式里它是 0。

**P1 当前打包器产出的是旧格式**（ver `0x00010000`），因此与目标固件的内置表盘
不同构。表盘能被系统列出但行为异常，属于预期结果，不是打包脚本的偶发 bug。

要正确产出，需要先确定各 type 的语义（哪一型是 Lua、哪一型是图片、哪一型是
页面/控件描述符），再重写 `installer/package.py`。在拿到证据前不改：猜 type
编号会产出能装但渲染错乱的包，比明确失败更难查。


## ADR-013：驻留更新与自启动接入边界（P1主机实现，自启动门禁未通过）

安装表盘更新只提交磁盘KO，驻留时不卸载/重复加载；业务模块仍静态链接，独立模块更新留在P2。Core使用构建期按目标/资源名/内容求SHA-256的不可变资源目录，Loader先部署完整资源、回读核对，再rename同文件系统中的`.new` KO。旧资源不自动回收。Adler-32检测包内损坏，不取代可信发布签名；文件系统断电持久性和恢复仍待实机验收。

自启动只允许自己的`rc.d/chaos.sh`纯命令片段，不接管系统启动链或管理器总闸，注册/取消都需要管理器应用。按用户进一步明确的注册要求，允许写入待管理器应用的片段，注册和取消不会执行片段里的insmod。`loader.persistent_autoload=false`仅记录设备开机验证状态，构建报告分别输出`autostart_registration=rc.d`与`persistent_autoload_verified=false`。Core开机初始化中的UI线程上下文、恢复仍待验证，不把注册回读通过称为设备自启动通过；未修改native入口或采用未经核实的UI投递绑定。本次没有冻结新的动态Loader或新增Core控制设备。


清除重置按用户后续反馈改为在线数据重置：确认后回主页，分拍删除用户数据、配置及诊断文件，保留安装KO与完整assets树（包括旧资源目录），不再按驻留状态拒绝清理。取消/过期确认无副作用；错误仅更新主页状态和内存日志，不强制导航日志页。以固定路径NSH ls读取当前数据项，Lua文件API删除普通文件；子目录经rename移至固定临时名后递归删除，任意数据名不进入shell命令。清理后再次列举核对，只保留运行文件；不等同于卸载驻留代码或在线重置已安装的系统Hook。


## ADR-014：N67 精确目标与实验加载适配（主机通过，未冻结）

用户指定 Xiaomi Smart Band 9 Pro / N67 3.1.190，要求共用组件库并参考 MC 安装行为。已核实其精确 AP 3e264bc2…f82f、Cortex-M33/soft ABI、336×480 与 LVGL8；NSH 有 mw/exec，没有 insmod/rmmod，因此不能套用 p67 原生 modlib 安装。该证据及用户指定 MC 路径支持限定于本目标的内部实验后端，不代表 P2 动态业务模块或生产后端定型。

Device/Profile/Symbol/ABI 集中记录差异；target 私有的 platform_lvgl8、control_n67 与 loader/n67 实现固件适配。共享 UI、主页/更多/关于、组件及 ResourceMonitor 源码不按设备分支。v9 资源转换为 v8 BGRA8888，不改变规范资源像素；两个目标分别生成绑定与 Cargo 缓存，错误后端/UI/AP 配对拒绝构建。

N67 构建器把本项目 ET_REL 编为完整检查的内部 flatbundle。Lua 使用验证且持有的 TString span 运行 stage0；stage1 验证文件、完整重定位计划和身份，映射驻留 Core 后调用显式入口。Core 先注册同步 VFS 控制节点；NSH 返回后由 Lua UI 回调写入 R，再注册页面/设置 timer。没有把 NSH 的 timer 创建当作线程投递。驱动发布前失败可释放原生内存，发布后必须保留机器码。

临时代码映射在释放 owner 前禁用；失败保留环境级强引用并拒绝重试。统一驻留映像含可写数据，因此 MPU 使用 RWX；这不是隔离沙箱。临时区域 bitmap 与 MPU 寄存器操作尚未对其他固件加载器形成原子事务，缓存发布与解释器销毁也无真机结果。N67 不写自启动片段、不承诺热卸载、独立模块装载或可信发行。下一门禁为非持久化手动注入、线程/缓存/并发、真实 UI 和恢复验证，不能据模型通过扩大部署范围。


2026-12-04用户明确调整N67身份策略：运行时只核对版本3.1.190，不要求Build。Profile boot_identity.match_build=false生成Core策略，Lua与两级stage同步，P67保持默认版本+Build。AP摘要继续描述绑定/包来源，不进行实时设备hash读取。N67部署使用逐层plain mkdir避开固件mkdir -p缺陷，不按EEXIST中止，以实际文件暂存/回读/rename报告写入错误。载荷、重定位和内存边界检查仍是加载器正确性要求。


2026-12-04后续用户明确要求P67也仅核对版本：P67 Profile设为`boot_identity.match_build=false`，覆盖上段历史的P67版本+Build策略。Lua移除Build输入/比较并复用会话初始版本结果，Core手动及开机入口按Profile只比较版本含NUL，型号回退不再要求Build属性。两个目标共用逐层plain mkdir部署固定资源路径，不依赖mkdir -p返回值判定目录可用；目录已存在继续，真实文件暂存/回读/提交失败仍终止。包内损坏检测与加载边界检查维持现有契约。


2026-12-05用户明确要求页面的卡片等UI全部调用共享组件库，缺组件先在库中补充、验证和提交，规则已持久化到主仓及UI子仓AGENTS。本次工具区由SectionHeading、ActionCard、ListSpacer组合，Core只指定位置、文案与路由。更多复用已有Core页1；文件管理按用户明确选择只展示、无点击动作，等待独立业务模块接入，不在Core添加文件管理逻辑。标题和卡片归已有主页滚动列表及页面对象树，沿用原有pause/destroy生命周期。


2026-12-05按用户明确要求，仅P67可显示/使用Lua自启动入口。公共Loader根据目标生成P67完整设置页或N67紧凑设置页；N67不创建自启动页面、状态文本和操作回调，重置也不访问P67的rc.d片段。构建按目标排除N67自启动页资源，只对派生N67设置图移除该行并上移后续按钮；P67规范资源和自启动流程保留。本次不新增Core能力或改变原生加载机制。


2026-12-05用户澄清工具更多的独立导航：主页工具卡片路由至TOOLS_ID=3，右上入口继续路由SETTINGS_ID=1；工具页标题为“工具”，文件管理卡片移至该页且仍无业务动作。Core现在注册0主页/1更多/2关于/3工具四个原生页面，每页独立对象树、clock/timer和pause/destroy。工具页复用TitledHeader、ActionCard、ListSpacer，页面内容容器补为UI库PageContent，Core只组合内容和适配滚动方向，不添加文件管理业务。


2026-12-05后续文案/层级调整：TOOLS_ID=3仍为独立页面，顶部标题改为更多；内容区先放工具分组标题，再放文件管理卡片。使用现有TitledHeader、SectionHeading、ActionCard、ListSpacer，不改变路由、四页注册或生命周期。


### N67 independent module extension (2026-12-05)

At the user's request, the existing N67 flat-image backend also carries ABI 2
business modules in opt-in `--p2-probe` builds. Core and module entry modes are
separate and rejected across modes. The shared delivery/registry protocol is
unchanged; N67 alone owns materialization, allocation, thread and MPU details.
No hot code replacement or unload is introduced. Each first load consumes a
resident mapping; exhausted MPU regions refuse loading. Exact AP evidence and
modeled ARM verification are in firmwares/n67-3.1.190/abi/runtime.md. This does
not freeze a production backend or pass device/recovery gates.


### Plugin page ABI (2026-12-05)

ABI 2 keeps its existing base/directory prefixes and appends optional page
registration. Activation stages a copied title and resident render/close
callbacks; only successful activation publishes a directory entry. The UI
owner supplies a separate size/version-checked PluginUi ABI 1 containing the
repr(C) shared drawing tables. Components compile in the independent plugin;
firmware addresses and ABI translation remain in Core. Core owns a detachable
page subtree, invokes close before deleting it on pause/destroy/disable, and
rolls back partial renders. No activation-context pointer survives the call.

Plugins may be independent Git roots built with --module-path; they need not
be official submodules. The Example is intentionally external at the user's
request. New controls must first extend the shared component library. The
package/deployment and host API contracts are documented in plugin-docs.


### Full Core is the default build (2026-12-05)

The user requested all current Core functionality from the ordinary --all
command. The default build now includes plugin management, the ABI 2 page SDK,
and the existing per-target delivery backend. This changes build selection,
not loader validation or release status: target/ABI/digest checks, same-image
residency, manual installation and pending device/recovery gates remain.

--all builds complete installers into dist/<target>/chaos-installer.bin without
an Example repository. The official catalog is generated from clean pinned
submodules; extra external packages require an explicit --approve-module with
one target. --core skips packaging but retains all Core functionality. Legacy
--p2-probe selects only a separate output path, not additional capabilities.
Reports expose plugin_management_enabled=true and module_delivery; p2_probe
is retained as a compatibility alias for existing test/client report readers.


### Plugin filesystem discovery and simulator imports (2026-12-05)

At the user's request, device deployment uses
/data/chaos/plugin/<stable-module-id>/module.elf. A module.chaos-module may
coexist in the same directory. The ELF-named target payload takes priority;
only its absence selects CHM1 extraction. P67 uses ARM ET_REL; N67 keeps its
verified descriptor bundle backend under the common deployment filename.
Build output includes a ready-to-copy plugin/<id> tree and report device paths.

Each plugin page resume and return from a plugin page requests a fresh worker
scan. The UI displays a reading state; worker performs bounded directory/file
IO and SHA verification, then hands a snapshot to the UI owner via the existing
single-request handshake. Generation numbers reject stale results; hidden
pages are not rebuilt. No scanning runs in draw/click callbacks or continuously
per frame. Missing directories yield an empty state; errors and overflow are
visible. Safe IDs only, at most 64 cards and 512 directory records per scan.

Discovery does not imply approval or execution. Unknown modules are visible
but inert. Known payloads must match the build-pinned length/SHA before they
are marked ready; clicking stages/copies/rechecks the payload before native
load. Package metadata on-device is untrusted and not used to authorize or
label execution: host approval already validated target/AP/ABI and pinned exact
payload, UI uses the approved version. CHM1 magic and bounded manifest span
only locate that payload. File changes never hot-replace resident code.

Same-image reactivation may use a directly imported payload or package; no
incoming request is required from the simulator. Explicit disable keeps the
existing delete-deployed/stage/incoming contract and preserves package/user
files; deleting disk files does not unload active native callbacks. A refresh
hides missing files, without claiming release of resident code or device proof.


2026-12-05 插件导入与详情：文件夹名称不充当SDK身份，允许有界ASCII连字符文件夹，
由当前Core记录的完整载荷长度/SHA识别别名，点击时仍重新回读校验。重复身份保留可见错误，
不依赖遍历顺序选择。扫描/启停在worker，UI只接收快照；选择的目录通过单生产者邮箱复制，
启停与加载路径跟随所选目录。worker驻留槽在静态有界数组，不随批准数增加挤占8KiB任务栈。
列表/详情/插件页面分离，详情开关只启停行为，不删除安装文件；远程disable保持原有部署清理语义。
所有控件调用公共组件库，ToggleCard几何来自Figma130:957/959。构建摘要批准机制未因UI用语改变而删除。


### 官方Cube子模块全量构建

`--approve-cube all`依据Git索引中的modules/ gitlink自动发现官方子模块；初始化、HEAD与
固定gitlink匹配、清洁工作树是所有参与源码的构建前置条件。每个业务仓在cube/build.toml
声明schema=1、source（C或Rust）、targets及icon（file/script/shared三选一）。共享组件仓
继续由Core编译，只有Cube业务包参与该目录。目标不支持项在终端与报告中列出，不借其他固件包。
缺少业务构建声明、重复ID、源文件越界或编译期间源码变化都会失败，不能静默登记旧产物。

C模块使用sdk/include/cube_plugin.h的独立接口声明和本仓CBR1入口；Rust模块使用本仓SDK。
包构建、目标/AP/ABI/ELF预检完成后，将包送到原有prepare_cube_intake流程，N67继续生成独立
module.n67b投递数据。官方源码映像不静态合入Core；每个包保有自身加载和启停生命周期。
此开关沿用--approve-cube投递与启用语义。构建源报告位于dist/<target>/cube-modules/，
实际Core兼容目录与设备投递包位于dist/<target>/cube-intake/。
