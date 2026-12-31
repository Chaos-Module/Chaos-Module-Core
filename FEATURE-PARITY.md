# 旧 Chaos 功能等效台账

盘点日期：2026-12-04；固定旧版 `WenHuaYiYang/Chaos-Module@b2dcd6b9315552d5becce52a2181cc322f8f9a51`（R-CHAOS）。本台账的范围是该提交的 p67 主线、安装/通信/构建入口及仓库内 RW6 适配线，不以 README 初始清单代替源码盘点。读取 Git 提交对象，不使用有本地改动的工作树网页资源。

## 状态与阅读方法

- 旧版证据等级：`S`＝已找到源码菜单/处理逻辑与静态行为；`E`＝实验实现，未证明可用；`H`＝历史/已移除；`U`＝文档或设计提到，但未确认真实实现；`P`＝明确占位/未接通。所有旧版真机操作、持久化副作用及回收均未由本次复测。
- 新版 `N0`＝未实现，`N1`＝部分实现。验证 `V0`＝仅完成旧版静态盘点，`V1`＝已通过主机或 ARM 模拟验证，仍待实机验收。
- “新仓库”栏目记录功能归属。`FileManagement` 已建立 [独立仓库](https://github.com/Chaos-Module/Chaos-Module-FileManagement) 并通过 gitlink 集成。其他规划与实际进度见 [ROADMAP.md](ROADMAP.md)。Core、Framework、Platform、Presentation、Installer、Toolchain、ChaosConnect client 是公共基础设施或交付边界。
- SDK 栏均为能力需求，不是已存在的 API。设备栏的 `043` 指精确 p67 3.101.043，所有固件接口仍需新项目核验。
- 新版按功能逐个迁移，已实现的范围在对应条目登记。未确认及已移除项保留证据与决策。旧文件路径用于研究数据行为，新版数据格式与用户配置迁移另行验收。
- 证据路径均相对固定旧仓库；可复核：`git -C Research/Chaos-Module show b2dcd6b9315552d5becce52a2181cc322f8f9a51:<路径>`。下文行号对应该提交，后续 Commit 不改变本基线。

## A. 信息、应用、表盘与本机文件

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-INFO-001 | 主页 0 | CPU、存储、内存统计，缺数据/息屏/返回时刷新处理 | procfs 与运行态统计 | P67/N67 系统计数和文件系统 | ResourceMonitor Cube / 模块注册主页卡片、只读资源接口、共享 UI | 主机与 ARM 模拟通过，P67 Mirage 启停通过 | `tests/run_p67_cube_intake_checks.py --resource-monitor` · `tests/run_n67_memory_checks.py` | 数值准确性和长期采样开销待真机 |
| CH-INFO-002 | 主页 0 统计下方 | 显示系统上次充电日期及完整天数；无记录/未来时间分别提示 | `persist.charge_timestamp`，只读 | 043 属性、localtime/时钟 | DeviceInformation / 属性读取、日历时间 | S/N0/V0 | `supervisor/src/page/home.rs:14`；`docs/LAST-CHARGE.md` | 不是模块自行记录插线时间；无真机读数 |
| CH-INFO-003 | 关于 18、许可 20/21 | 版本、构建时间、运行固件、作者与第三方许可分页 | 编译元数据、许可文本 | 原生 UI | About / 构建信息、许可展示、UI | S/N0/V0 | `supervisor/src/page/about.rs:111` | 新版必须显示自己的 Apache 及实际第三方声明，不复制旧许可资源 |
| CH-APP-001 | 应用 1 → 详情 29 | 原生/快应用列表、名称/包名/占用详情、启动；条目变化时更新 | 固件注册表、安装目录，详情分拍扫描 | 043 launcher/quickapp/VFS | ApplicationManagement / 枚举、详情、启动、UI | S/N1/V1 | `supervisor/src/page/appmgr.rs:255`、`:428`；`supervisor/src/appmgr/detail.rs`；`tests/run_native_app_registry_checks.py` | P67 Mirage 已验证快应用详情、大小与启动，系统项仅显示注册信息。见[核验记录](firmwares/p67-3.101.043/abi/applications.md) |
| CH-APP-002 | 列表/详情隐藏与显示 | 普通隐藏保留注册记录，维护隐藏位/桌面图标 | `/data/chaos/appmgr_keep.bin`、apps.json | 043 注册链与持久化 | ApplicationManagement / 可见性、事务存储 | S/N1/V1 | `supervisor/src/appmgr/mode.rs`；`docs/APP-MANAGER.md` | 普通隐藏、显示、桌面图标已在 Mirage 验证。开机初段可能短暂可见 |
| CH-APP-003 | 页 1 深度隐藏 | 已隐藏条目移出活动注册清单；切模式迁移；显示失败可要求重启 | `/data/apps.json_hide`、`appmgr_apply.cfg` | 043 注册/quickapp 补建 | ApplicationManagement / 模式迁移、错误与重启状态 | S/N1/V1 | `supervisor/src/appmgr/rewrite.rs`、`registry.rs`；`docs/APP-MANAGER.md` | 已验证双模式迁移和事务回滚。Mirage 冷启动隐藏有效，代理缺记录时恢复显示需重启 |
| CH-APP-004 | 批量页 30 | 全选/取消、隐藏/显示选中、确认删除选中，显示选中计数 | 当次选择集合 | 043 应用操作 | ApplicationManagement / 批量操作、确认、进度 | S/N1/V1 | `supervisor/src/page/appmgr.rs:560`；`supervisor/src/appmgr/ops.rs` | 跨页保留原索引，清单变化清空选择。Mirage 已验证两项批量隐藏、恢复和卸载 |
| CH-APP-005 | 列表/详情排除项 | 切换是否参加批量操作，保存排除名单 | `/data/chaos/appmgr_excl.bin` | 应用稳定包名 | ApplicationManagement / 配置、稳定标识 | S/N1/V1 | `supervisor/src/appmgr/excl.rs`；`supervisor/src/page/appmgr.rs:469` | 新设计在主列表保留排除项供单项操作，批量页过滤排除项及保护项。Mirage 已验证 |
| CH-APP-006 | 详情卸载 / 批量删除 | 原生确认框后排队卸载，反馈状态；应用消失可返回 | 安装记录及应用文件 | 043 卸载链/VFS | ApplicationManagement / 卸载、确认、错误返回 | S/N1/V1 | `supervisor/src/page/appmgr.rs:474`、`:495`；`supervisor/src/appmgr/ops.rs` | Mirage 只用合成应用验证单项、隐藏项及批量卸载。三方回读后才确认，原厂可保留 quickapp/system 目录 |
| CH-APP-007 | 页 1 重新应用隐藏 / 进页自动比对 | 原生应用安装/卸载后重新施加隐藏名单，报告数量 | 隐藏名单与注册表快照 | 043 注册表变动 | ApplicationManagement / 应用变化事件、重应用 | S/N1/V1 | `supervisor/src/page/appmgr.rs:285`；`docs/USAGE.md` | ARM 已验注册表更新、延迟上下文、手动重放和停用。手机重新绑定待实机验证 |
| CH-WF-001 | 表盘管理 10 → 切换 8 | 枚举内置/市场表盘，显示名称/ID、当前勾选、8项翻页及内置筛选，调用切换和刷新 | 固件表盘目录/节点；运行态筛选 | 043 表盘 API | WatchfaceManagement / 枚举、切换、UI | S/N0/V0 | `supervisor/src/page/watchface.rs:22`、`:61`；`supervisor/src/watchface.rs:163` | 不能把返回0单独当作显示生效 |
| CH-WF-002 | 页 10 摇一摇 → 9 | 启停摇动轮换，选择参与表盘、是否包含内置项 | `/data/chaos/shake.cfg`、`shake-wfaces.cfg` | 043 手势订阅、表盘生命周期 | WatchfaceManagement / 手势、配置、表盘切换 | S/N0/V0 | `supervisor/src/page/watchface.rs:84`；`supervisor/src/watchface.rs:665` | 节点变化/重启参与表保存、资源撤销待验证 |
| CH-WF-003 | USAGE 表盘管理描述 | 文档称可看占用和删除；页10实际只有摇动开关和两个列表入口，切换分支未见删除 | 表盘文件与登记 | 043 删除 API 未确认 | WatchfaceManagement / 待确认枚举与删除能力 | U/N0/V0 | `docs/USAGE.md`；`supervisor/src/page/watchface.rs:128` | 保留需求，不能标成旧版已可删除；RW6 明确删除未接通 |
| CH-FILE-001 | 主页 → 文件 50 | 默认 /data，上级/根目录浏览、刷新、8项分页、目录详情 | 文件系统；运行态路径/页码 | 043 VFS | FileManagement / Cube 目录 SDK、UI | S/N1/V1 | `supervisor/src/page/file_manager.rs`；`supervisor/src/file_manager.rs` | P67 Core 原生 `.cube` 已在 ARM 模拟及 Mirage 通过工具入口、子目录、分页和长文件名换行，停用隐藏已通过 ARM 模拟；实机待验收 |
| CH-FILE-002 | 文件详情 51 | 前2KiB文本；二进制前256字节HEX，避免执行文件 | 文件读取缓冲 | 043 VFS；有界文本展示 | FileManagement / Cube 有界读取、文本与 HEX 预览 | S/N1/V1 | `docs/USAGE.md` 本机文件管理器；`supervisor/src/file_manager.rs` | 0.5.0两目标ARM验证UTF-8/HEX分段翻页、PNG/JPEG/BMP像素与图像释放；此前Mirage验证文件详情、长路径、文本和HEX。新图片/删除的整机模拟与实机待验收 |
| CH-FILE-003 | 页50新建目录；51重命名/删除 | 名称及路径≤255字节，拒绝斜杠/点/控制字符/覆盖；仅删空目录，根不可删改，弹窗确认 | 目标路径及原生文件操作 | 043 VFS、键盘 | FileManagement / 路径验证、文件确认删除 | S/N1（部分）/V1 | `supervisor/src/file_manager.rs:53`；`supervisor/src/file_path.rs`；`tests/run_file_tools_checks.py` | 当前发布版只实现普通文件确认删除；两目标 ARM 模拟验证取消/确认与失败重试。新建目录、重命名、目录删除随远端模块一并回退，待按本地查看器架构重做 |

## B. 系统设置与公共输入

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-DISPLAY-001 | 设置14 → 亮度11 | 当前nit、预设和自动亮度 | 系统亮度状态 | P67-043 / N67-190 精确亮度接口 | Brightness Cube / SDK亮度尾表、共享InfoCard/ActionCard/ToggleCard | 两目标主机构建、静态产物及ARM模型通过；真机待验 | `plugin-docs/brightness.md`；两目标 `abi/brightness.md`；`tests/run_brightness_*_checks.py` | 用户指定600/1200取代旧600/2000；自定义仅预留，无调节反馈；nit为固件目标值，非实测亮度；物理光感/功耗待验 |
| CH-DISPLAY-002 | 设置自动熄屏秒数 | 旧版数字编辑、保存和注入恢复；临时常亮不能写回偏好 | 旧配置 `/data/chaos/dimmer-timeout.cfg` | P67-043 / N67-190 显示服务、UI owner | ScreenTimeout Cube / 只读timeout、共享UI | 按用户范围完成当前值与自定义占位；主机/ARM通过，真机待验 | `plugin-docs/screen-timeout.md`；两目标 `abi/screen_timeout.md`；`tests/run_screen_timeout_*_checks.py` | 用户明确本轮不接编辑、预设、保存及恢复；无副作用，不误读临时常亮；旧完整编辑等效仍待后续 |
| CH-DISPLAY-003 | 设置关闭遮盖熄屏 | 开关表示禁用palm息屏；两个目标都只改RAM，配置持久化并在启动恢复 | `/data/chaos/disable-touch-palm.cfg` | 043 touch_palm；9P 3.1.190 屏幕状态+0x328 | ScreenCover / 一页开关，宿主提供palm读写 | S/N1/V1 | `docs/SCREEN-SETTINGS.md:7`；`supervisor/src/touch_palm.rs`；`tests/run_official_cube_checks.py` | p67 `0x2013F43A`+`0x0CA714B4`；n67 `0x200B5EF8`+`0x0C44B8EC`；两目标ARM模拟验证开关、配置与重启恢复，实机待验 |
| CH-DISPLAY-004 | 设置屏幕翻转 | 0/180°整屏和触控同步翻转，仅本次运行 | RAM；旧screen-rotation.cfg被忽略 | 043 display/input | DisplaySettings / 显示旋转、输入映射 | S/N0/V0 | `supervisor/src/screen_rotation.rs`；`docs/SCREEN-SETTINGS.md:3` | 不误承诺旋转跨重启保留 |
| CH-HAPTIC-001 | 震动16 / 远程设置 / 灵动点 | 测试震动；系统震动临时启停；RW6强度选项单列后文 | 系统状态，临时mute | 043 haptics | VibrationSettings / 预设震动、mute状态 | S/N0/V0 | `supervisor/src/page/settings.rs:249`；`supervisor/src/control_catalog.rs:17`；`docs/FLOATING-BALL.md` | mute重启跟随系统；不假设任意波形/时长 |
| CH-HAPTIC-002 | 震动16 | 列表滑动震动、右滑返回震动两个独立开关，遵守系统mute | `/data/chaos/swipe_vib.cfg` | 043 原生滚动/返回事件 | VibrationSettings / UI事件、配置、资源owner | S/N0/V0 | `supervisor/src/page/settings.rs:229`；`docs/USAGE.md` | 模糊开启时也应生效；回调撤销需验证 |
| CH-TIME-001 | 时间2 / Android目录170 | 滚轮设时；远程本地日历时间写入，错误反馈 | RTC / 系统日历 | 043 时钟/struct tm | DateTimeSettings / 本地日期时间、RTC、滚轮 | S/N0/V0 | `supervisor/src/page/time.rs`；`supervisor/src/time_set.rs`；`supervisor/src/control_catalog.rs` | 不推定时区、闹钟联动效果已验证 |
| CH-TIME-002 | 日期3 | 日期滚轮、边界校验与保存 | RTC | 043 日历、UI | DateTimeSettings / 日期校验、RTC | S/N0/V0 | `supervisor/src/page/time.rs`；`supervisor/src/time_set.rs` | 跨月/闰年、取消及系统同步覆盖待验证 |
| CH-CACHE-001 | 缓存12 | 扫描四个cache/log目录，二次点击清理，统计删除/失败/释放量；递归深度有界 | `/data/cache`、`quickapp/cache`、`log`、`offlinelog` | 043 VFS | CacheManagement / 限域遍历、删除、进度 | S/N1/V1 | `supervisor/src/cacheclean.rs:35`、`:102`；`supervisor/src/page/settings.rs:161` | P67 独立 Cube。保留两代 Chaos 截图/录屏及临时文件。tests/run_cache_management_checks.py 已验证本地清理，未接远程删除，待真机 |
| CH-CACHE-002 | Android目录181/182 | 刷新资源缓存；重新应用字体与图标 | 资源缓存、当前选择 | 043 资源/字体/图标 | ResourceMaintenance / 缓存刷新、资源重应用 | S/N0/V0 | `supervisor/src/control_catalog.rs:115` | 不能让业务模块互调私有实现；SDK公共资源服务按需求提供 |
| CH-LOG-001 | 设置 → 日志级别44 | 八级独立掩码、只开EMERG；立即生效与保存，注入恢复一次 | `/data/chaos/log-level.cfg` | 043 setlogmask | LogLevel / SDK 日志掩码、模块设置与旧记录读取 | S/N1/V1 | `supervisor/src/page/settings.rs:36`；`supervisor/src/log_level.rs` | 控制系统日志，不是已移除的通用Chaos闪存日志 |
| CH-INPUT-001 | 键盘23及调用页 | 横向英文数字、大小写/空格/退格/清空/保存；中文拼音候选与更多面板；数字专用模式 | RAM输入、离线拼音表；不同用途字节上限 | 043 UI/输入/字体 | Framework公共输入 / 共享键盘与 Cube 按键回调 | S/N1/V1 | `supervisor/src/keyboard.rs:1`；`docs/KEYBOARD.md`；`tests/run_official_cube_checks.py` | 两目标 ARM 模拟使用紧凑英数及符号键盘；中文拼音、专用数字模式、实机触控待完成 |
| CH-SYSTEM-001 | 关于修改24 → 版本22 | 系统关于OS版本预设/自定义显示，非刷写固件版本 | 模块版本选择/自定义文本配置 | 043 关于页Hook | SystemCustomization / 安全Hook、文本配置 | S/N0/V0 | `supervisor/src/page/system.rs:38`；`supervisor/src/system_version.rs` | 运行时目标检测不能相信被改写的显示文字 |
| CH-SYSTEM-002 | 页24 → 系统文本25 | 修改系统名称文本，预设或自定义 | 模块文本配置 | 043 原生label与生命周期 | SystemCustomization / 文本Hook、键盘 | S/N0/V0 | `supervisor/src/system_text.rs`；`supervisor/src/page/system.rs:103` | 新版独立实现并支持恢复 |
| CH-SYSTEM-003 | 页24 → 设备名称26 | 关于页设备名称预设/自定义 | 模块名称配置 | 043 关于页 | SystemCustomization / 文本Hook、配置 | S/N0/V0 | `supervisor/src/device_name.rs`；`supervisor/src/page/system.rs:139` | 与手机蓝牙广播名是不同功能 |
| CH-SYSTEM-004 | 页24 → 型号27 | 关于页型号预设/自定义 | 模块型号配置 | 043 关于页 | SystemCustomization / 文本Hook、配置 | S/N0/V0 | `supervisor/src/device_model.rs`；`supervisor/src/page/system.rs:177` | 不改变真实硬件身份 |
| CH-SYSTEM-005 | 实验35 → 蓝牙名63 | 自定义开关、UTF-8名≤31字节、恢复默认；网络worker应用并重启后补发 | `/data/chaos/bt_name.txt` | 043 BR/EDR adapter/worker | BluetoothSettings / 蓝牙名、异步结果、配置 | E/N0/V0 | `supervisor/src/page/btname.rs:125`；`supervisor/src/bt_name.rs` | 系统设备名称可能先广播，几秒后重发；无线效果待真机 |

## C. 字体、图标、背景、桌面与全局交互

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-FONT-001 | 字体5 | 官方字体+最多8个自定义槽，刷新清单、切换/热替换；保护在用字体与进行中的切换 | `/data/chaos/font/st<n>.ttf`、`index.txt`、当前槽/字体face | 043 freetype/样式/资源生命周期 | SystemAppearance / 字体枚举、切换、UI owner、配置 | S/N1/V1 | `supervisor/src/font_list.rs`、`supervisor/src/font_apply.rs`、`supervisor/src/font_hot.rs`；`supervisor/src/page/beautify.rs:266` | SystemAppearance 0.8.0 统一管理。P67 Mirage 已验证实际字形切换和恢复官方，字形覆盖由输入字体决定。 |
| CH-FONT-002 | 再点已选字体 → 删除确认 | 原生确认框、切换/删除请求与状态刷新；官方项保护 | 字体槽及128字节清单 | 043 文件/字体所有权 | SystemAppearance / 确认、删除与句柄失效 | S/N1/V1 | `supervisor/src/font_list.rs:459`；`supervisor/src/page/beautify.rs` | 选中项二次点击进入共享左右转场。ARM 已测取消、清单变化拦截、确认删除和回退。 |
| CH-FONT-003 | 独立字体投递Lua | 验证字体、选择空闲槽、清单更新与IPC通知；主容器只带占位说明 | 字体文件、index、IPC槽位 | 043 容器/VFS/字体注册 | SystemAppearance（业务）+ Installer / 校验、资源安装 | S/N1/V1 | `installer/font_pack.lua`；`installer/font_moved.txt`；`supervisor/src/ipc.rs:336` | 旧投递表盘脚本和 TTF 在隔离 P67 中验证，1/1 逐字节一致。直投前切官方字体。新版也支持仅提取旧资源重新打包。 |
| CH-ICON-001 | 桌面图标6 | 图标包枚举、切换与系统原图标恢复；逐拍应用 | `/data/chaos/icons/<NN>/`、`index.txt` | 043 launcher资源/缓存 | SystemAppearance / 图标包、资源引用、UI owner | S/N1/V1 | `supervisor/src/icon_apply.rs`；`supervisor/src/page/beautify.rs:349` | SystemAppearance 0.8.0 统一管理。P67 Mirage 已验证启动器、控制中心与恢复官方，未改写系统注册表。 |
| CH-ICON-002 | 再点已选图标包 | 确认后删除包、更新清单及当前状态 | 图标资源与128字节清单 | 043 VFS/资源所有权 | SystemAppearance / 安全删除、确认、配置 | S/N1/V1 | `supervisor/src/icon_apply.rs:775`、`:912` | ARM 已验证原图恢复、确认、清单更新与分步清理。异常断电仍需真机测试。 |
| CH-ICON-003 | 动态包自动播放 | 静态/动态混合，可见图标播放，离桌面/息屏暂停，保留原时序 | 动画索引/帧与当前包 | 043 launcher可见性、时钟、内存 | SystemAppearance / 图像、定时器、可见性 | S/N1/V1 | `supervisor/src/icon_pack_animation.rs`；`docs/ICON-PACKS.md` | DGF1 按原延迟流式解码，CIA1 选择动画。ARM 验证可见性门控，实机帧率待测。 |
| CH-ICON-004 | 设置应用图标43 | Chaos自身四套96×96图标、默认动态、选择持久化；动态193帧5.2秒、按下/离桌面暂停 | `/data/chaos/app-icon.cfg`、应用图标素材 | 043 launcher自有条目 | SystemAppearance / 自有应用图标、动画生命周期 | S/N1/V1 | `supervisor/src/page/app_icon.rs`；`supervisor/src/dynamic_icon.rs`；`docs/DYNAMIC-ICON.md` | Chaos 自有素材经许可随 Cube 发布。应用图标页、默认动态播放已在 P67 Mirage 核对。 |
| CH-ICON-005 | CIPK投递Lua/构建工具 | 制作/安装静态及动画图标包，封面、短名、索引及旧格式兼容 | CIPK容器、图标/动画文件 | 043 Lua容器/VFS | SystemAppearance（业务）+ Installer/Toolchain / 包校验 | S/N1/V1 | `installer/icon_pack.lua`；`tools/build_icon_pack.py`；`docs/ICON-PACKS.md` | 支持 CIPK 与 GIF、PNG、原生图标输入。隔离 P67 旧包脚本投递 56/56 原样回读，含 I8 RLE。蓝牙整包侧载待实机验证。 |
| CH-BEAUTY-001 | 系统模糊4 / Android27 | 系统背景、V2、V3单选；远程目录另可选择省电原生滤波 | `/data/chaos/blur_algo.cfg`；旧blur_v2/corona配置迁移 | 043 多场景绘制/采样/Hook | SystemAppearance / 受控Hook、图像、场景、配置 | S/N1/V1 | `supervisor/src/page/beautify.rs:182`；`supervisor/src/corona_blur.rs:18`；`supervisor/src/control_catalog.rs:33` | 实时模式按 V3 的四向 Q12 行为重新实现。三类样本各 0–40 档与参考输出一致，未纳入旧的多引擎选择。 |
| CH-BEAUTY-002 | 区域15 | 四大背景区域及控制中心/启动器按钮独立开关，关闭恢复官方绘制；按钮默认关闭 | `blur_regions.cfg`、`blur_cc_buttons.cfg`、`blur_launcher_button.cfg` | 043 launcher/控制中心/小部件/通知 | SystemAppearance / 场景资源owner、恢复 | S/N1/V1 | `supervisor/src/page/beautify.rs:460`；`supervisor/src/cc_buttons_config.rs`、`supervisor/src/launcher_buttons_config.rs` | 六区可独立选择，两个按钮区域默认关闭。启动器按钮开关与模糊样式双向联动，切换 s541 时关闭。P67 Mirage 和 ARM 均已验证。 |
| CH-BEAUTY-003 | 参数52 → 背景55/按钮56 | 两组共21数值：强度0–40、亮度/饱和/对比0–200%、不透明度、RGB/染色比例、100–5000ms采集；分组重置 | `/data/chaos/blur_v2_params.cfg`，BVP1/2→BVP3 | 043 图像合成、配置/owner调度 | SystemAppearance / 参数校验、迁移、数字输入 | S/N1/V1 | `supervisor/src/blur_params.rs:3`；`supervisor/src/page/blur_params.rs` | 实时、静态共用 21 项参数和分组恢复。P67 Mirage 对照强度由 12 改为 26 后跨模式保留，ARM 验证按钮与背景间隔独立。 |
| CH-BEAUTY-004 | 旧选项7 | 静态表盘背景、自动截取替图、手动更新；新模糊关闭后才生效 | `background.cfg`、`bg_realtime.cfg`、生成背景 | 043 表盘采集/显示缓存 | SystemAppearance / 截图、场景资源、配置 | S/N1/V1 | `supervisor/src/page/beautify.rs:234`；`supervisor/src/background_home.rs` | 按本次需求改为冻结首帧后执行 V3，调参和关闭全部区域再打开都沿用原图。重新进入静态模式时更新，未移植旧自动替图方式。 |
| CH-BEAUTY-005 | 旧选项7透明背景 | 完全透明背景开关 | 同旧背景模式 | 043 层次/合成 | SystemAppearance / 场景透明与恢复 | E/N1/V1 | `supervisor/src/page/beautify.rs:238` | 旧版自身标实验；不能计为已稳定功能 |
| CH-BEAUTY-006 | 通知区域随模糊启停 | 通知无消息图标去黑底；关区域或恢复系统背景撤销 | 区域掩码、原资源引用 | 043 通知创建/销毁Hook | SystemAppearance / 资源替换、生命周期、恢复 | S/N1/V1 | `supervisor/src/notification_icon.rs`；`docs/NOTIFICATION-ICON-ABI.md` | ARM 检查空状态图标去黑底、停用恢复和原文件不变。实体手环待验收。 |
| CH-BEAUTY-007 | 美化13两个重启恢复开关 | 分别保存并恢复字体/图标选择与模糊启用，后台逐拍恢复 | `beautify-a.dat`、`beautify-b.dat`、`hook.cfg` | 043 开机UI owner及资源链 | SystemAppearance / 公共资源恢复、配置 | S/N1/V1 | `supervisor/src/page/beautify.rs:67`；`supervisor/src/beautify_restore.rs`；`supervisor/src/res_hook.rs:214` | 按 P67 设计稿拆成三个开关，读取 CBR1 与 AIC2，写入独立 theme.v2。重启恢复字体已在 Mirage 实测。 |
| CH-LAUNCH-001 | 应用列表28 | RW6缩放/排距/内缩三项，立即应用并保存 | `/data/chaos/applist.cfg` | 043 网格布局/仿射表 | SystemAppearance / 布局Adapter、配置 | S/N1/V1 | `supervisor/src/desktop_scale.rs:60`；`supervisor/src/page/beautify.rs:113` | 不将RW6参数/实现当作可复制素材；与蜂窝互斥 |
| CH-LAUNCH-002 | 页28蜂窝视图 | 双向拖动/惯性、边缘调距/缩放、边界返回、长按系统编辑/删除；最多128应用，超限保留原生 | `honeycomb.cfg`；缩放/间距运行态 | 043 原生列表/输入 | SystemAppearance / 输入、布局、事件owner | E/N1/V1 | `supervisor/src/honeycomb.rs`；`docs/HONEYCOMB.md:9` | 开关已持久化，USAGE每次手动开启说法过时；完整显示/帧率待验 |
| CH-LAUNCH-003 | 美化13 s541按钮 | 三种官方列表样式选择，关闭恢复原按钮；蜂窝时暂停，启用时退蜂窝 | `s541-launcher.cfg`、固件布局偏好 | 043 官方launcher、参考资源 | SystemAppearance / 布局偏好、UI | S/N1/V1 | `supervisor/src/s541_launcher.rs`；`docs/S541-LAUNCHER.md` | 共享组件按实测尺寸绘制，未嵌入原 RW7 素材。P67 Mirage 已点选纯图标、图文、列表，状态与布局一致，渐变和边缘有细微像素差别。 |
| CH-QUICK-001 | 快应用动画46 | 独立开启动画开关及快应用启动/创建效果 | `quickapp-animation.cfg` | 043 quickapp前台/创建 | QuickAppAnimation Cube / 原生生命周期、动画资源所有权 | S/N1/V1 | `supervisor/src/page/quickapp.rs:13`；`supervisor/src/quickapp_animation.rs`、`supervisor/src/quickapp_splash.rs` | 异常退出/屏幕翻转/停用后恢复待验 |
| CH-QUICK-002 | 页46关闭动画 | 独立关闭动画开关与退出转场 | `quickapp-close-animation.cfg` | 043 quickapp退出/导航 | QuickAppAnimation Cube / 原生退出、截图与动画资源所有权 | S/N1/V1 | `supervisor/src/page/quickapp.rs:14`；`supervisor/src/quickapp_exit.rs`；`docs/QUICKAPP-ANIMATION.md` | 不把开启/关闭合为单一配置 |
| CH-FLOAT-001 | 灵动点58/大小59 | 默认关闭，全局浮层、32–72六档、5档透明、长按拖动贴边/恢复右上、保存位置、电量环 | `floating-ball.cfg` | 043 顶层UI、输入、电池 | FloatingDot / 全局浮层owner、输入、电量 | S/N1/V1 | `supervisor/src/page/floating_ball.rs:117`；`supervisor/src/floating_ball/model.rs`；`docs/FLOATING-BALL.md` | 与其他应用并存、息屏隐藏/唤醒恢复待设备验收 |
| CH-FLOAT-002 | 功能选择60 / 弧带 | 三槽九种快捷项、重复项交换、空白收起；时间/亮度逐nit/截图/常亮/回表盘/震动/自动亮度/录屏/翻转 | 同配置，临时菜单状态 | 043 公共系统服务 | FloatingDot / SDK公共服务、菜单导航 | S/N1/V1 | `supervisor/src/page/floating_ball.rs:123`；`supervisor/src/floating_ball.rs`；`docs/FLOATING-BALL.md` | 截屏先隐藏浮层，不能调用其他模块私有实现 |
| CH-FLOAT-003 | 常亮快捷项 | 5/10/15分钟临时借用timeout，同项再次选择提前结束，关闭/主动息屏恢复 | RAM借用的原timeout、截止时间 | 043 屏幕服务/单调钟 | FloatingDot / 临时常亮句柄、取消、时钟 | S/N1/V1 | `supervisor/src/floating_ball/model.rs:11`；`docs/FLOATING-BALL.md` | 到期与用户改设置竞态、资源撤销须证明 |
| CH-POINTER-001 | 触控点61 | 转腕移动、停稳确认点击、碰边同向滑动、实体触摸接管、息屏暂停、切页回中暂停 | `gyro-pointer.cfg`；灵敏度25–300%、300–5000ms、1–30px、0–10s | 043 陀螺仪/虚拟输入/显示事件 | GyroPointer / 传感器订阅、虚拟输入owner、配置 | S/N1/V1 | `supervisor/src/page/gyro_pointer.rs:81`；`supervisor/src/gyro_pointer/logic.rs`；`docs/GYRO-POINTER.md` | 默认切页暂停2秒；方向、点击误触和解绑待真机 |
| CH-POWER-001 | 实验35极致省电 | 默认关闭，延长静置维护/模糊自愈/通知轮询；临时停按钮模糊，有工作仍快节拍 | `power_saver.cfg` | 043 维护与合成负载 | PowerSettings / 公共调度偏好、配置 | E/N0/V0 | `supervisor/src/power_mode.rs`；`supervisor/src/btpan.rs:710` | 功耗降低是待复测目标，不能仅凭节拍承诺节能 |

## D. 截图与录屏

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-CAP-001 | 截屏录屏38遮盖截屏 | 布防后等OFF/AOD，重按取消、60秒超时；远程/灵动点也可立即截屏；默认PNG可关为BMP；独立存储选择 | `capture.cfg`；media/offlinelog；日期序号文件 | 043 framebuffer布局、VFS、息屏事件 | ScreenCapture / 截图、显示事件、异步任务、文件 | S/N1/V1 | `docs/CAPTURE.md:3`；`supervisor/src/capture.rs`、`supervisor/src/capture_settings.rs` | 新旧命名均可管理；无有效日期用00000000；真实息屏画面待验 |
| CH-CAP-002 | 页38开始/结束录屏 | 后台录GIF目标15fps/APNG目标60fps；静止帧合并，息屏暂停；≤5分钟/约16MiB；采样率显示 | `.part`→完成文件，双目录，索引调色板 | 043 framebuffer/vsync/task/闪存 | ScreenCapture / 捕获任务、时钟、受控VFS | S/N1/V1 | `supervisor/src/capture.rs`、`supervisor/src/capture_format.rs`、`supervisor/src/capture_apng.rs`；`docs/CAPTURE.md` | 无声音；60fps是目标，非实测；忙/空间/写入失败需清理 |
| CH-CAP-003 | 录屏39 / 截图40 / 设置41、42 | 双目录汇总（`/data/offlinelog` 和 `/data/chaos/media`）、8项分页/刷新；录屏两击删除；录制格式和两类路径分别保存，下次操作生效 | CAP2→CAP3、用户媒体与遗留part | 043 VFS、确认、UI | ScreenCapture / 共享媒体目录服务 | S/N1/V1 | `supervisor/src/page/capture.rs:64`；`supervisor/src/capture_settings.rs`；ScreenCapture `28f6fbb` | 两套设置独立存放，宿主向灵动点共享拍摄偏好。两根目录均扫描合并展示（2026-12-12 fix） |
| CH-CAP-004 | 截图40 → 预览62 | 仅进入预览才解码BMP/PNG，损坏/不支持提示；原生确认删除并返回；P67 原生 chaos- 前缀截屏允许 512 KiB，其他路径 256 KiB，超限提示 | 图片缓冲、当前文件、CRC/解压 | 043 图像对象及生命周期 | ScreenCapture / 图像解码、内存owner、确认 | S/N1/V1 | `supervisor/src/page/capture.rs:403`；`supervisor/src/capture_decode.rs`；`docs/CAPTURE.md`；ScreenCapture `28f6fbb` | 预览、取消与确认删除返回原列表，真机内存与速度待验 |

## E. 终端、网络、网页与 ChaosConnect

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-NSH-001 | 本机终端31 | 单PTY会话、命令键盘、Ctrl-C、exit、开始/重开、清空；返回保留会话，非全屏VT | RAM收发/记录，RX8192/TX2048 | 043 task_spawn/PTY/ioctl/信号/回收 | Terminal / 终端句柄、有界IO、任务owner、UI | S/N0/V0 | `supervisor/src/terminal_ui.rs:254`、`supervisor/src/nsh.rs`、`supervisor/src/terminal_model.rs`；`docs/NSH-PTY.md` | 命令有系统副作用；不支持全屏编辑器，设备回收未复测 |
| CH-NET-001 | 实验35 → BTPAN32 | 启停、扫描选手机、配对确认、断连；先普通配对与SPP就绪，再PAN/NAP/DHCP | `btpan-peer.cfg`、当前peer与网络状态 | 043 BR/EDR、SDP、PAN、lwIP | BluetoothPan / 蓝牙owner、网络句柄、异步状态 | E/N0/V0 | `supervisor/src/btpan.rs:362`；`supervisor/network/src/pan_service.c`；`docs/BTPAN-ABI.md` | 需手机开蓝牙共享；等待约90秒可取消，不能把配对成功当联网 |
| CH-NET-002 | 网络信息34 | 连接设备、MAC、IP/掩码/网关/DNS、MTU与CID | 实际网络快照 | 043 网络worker | BluetoothPan / 只读网络状态 | S/N0/V0 | `supervisor/src/btpan.rs:461` | 无地址时保持未连接，不使用模拟数据 |
| CH-NET-003 | 蓝牙诊断36 | adapter/client、IPC结果、配对回调、L2CAP、错误、蓝牙名与事件列表 | RAM诊断快照 | 043 BT worker/IPC | Diagnostics / 蓝牙诊断快照、事件 | S/N0/V0 | `supervisor/src/btpan.rs:519` | 诊断显示不证明无线可用 |
| CH-NET-004 | 设置恢复fetch19 / 独立tun模块 | 帮助入口；实际独立bt-net与DNS拦截、分级布防和诊断节点 | `fetch-module.ko`、`fetch.cfg`、`/dev/tunentry`、`/dev/tunsvc` | 043 网络/MPU/异常路径 | NetworkTools / 待独立验证的网络/DNS后端 | E/N0/V0 | `supervisor/src/page/settings.rs:350`；`chaos-fetch/README.md`；`chaos-fetch/src/tun_module.c` | 页19只有说明，不是运行时开关；不直接复制trap/loader；与PAN区分 |
| CH-NET-005 | 安装器HTTPS部署 / capatch | 读取CA证书追加到固件curl使用的CA链；缺文件保持未应用，提供只读诊断 | `/data/ssl/ca.pem`、`capatch.elf`、`/dev/capatch` | 043 curl/mbedtls布局 | NetworkTools / 受控证书与TLS适配 | E/N0/V0 | `chaos-fetch/capatch/README.md`；`installer/chaos_installer.lua:391` | 保留证书验证；证书资源与patch实现都未批准复用 |
| CH-WEB-001 | 实验 → 网页33 | 默认关闭；设8–31字节ASCII密码后开启；Basic/WS授权、局域网状态与诊断 | 密码RAM、PAN IP，最多3 TCP客户端 | 043 PAN/lwIP、时钟 | WebConsole / 监听服务owner、认证、网络状态 | E/N0/V0 | `supervisor/network/web/chaos_httpd.c:411`；`docs/WEB-SERVER.md`；`docs/WEB-NSH.md` | 页提示仍有5字节旧文案，执行校验8字节；HTTP无TLS，不默认开放 |
| CH-WEB-002 | 网页终端 /ws/nsh、/api/nsh | 独立Web PTY，AUTH后创建，历史/Tab/Ctrl-C、输入≤1024字节；停服务/换密码/断网撤销 | 独立队列、单会话，异步停止 | 043 PTY、PAN worker | WebConsole（入口）+ Terminal（业务服务）/ SDK终端能力 | E/N0/V0 | `docs/WEB-NSH.md`；`supervisor/src/web_nsh.rs`；`chaos_httpd.c:432` | 不复用本机终端队列；STOPPING未回收不得重开 |
| CH-WEB-003 | 网页应用上传/运行/停止 | 单HTML≤16KiB驻RAM，经受限iframe在浏览器运行，重启清空 | RAM HTML；/api/apps/*、/app/ | HTTP服务与浏览器 | WebConsole / 有界上传、浏览器展示 | E/N0/V0 | `supervisor/network/web/chaos_httpd.c:510`；`docs/WEB-SERVER.md` | 不是安装或执行手环原生应用 |
| CH-WEB-004 | 网页设备重启 | 条件支持，响应送出后至少1.5秒，并等待终端回收，否则放弃 | 重启请求RAM | 043 单独task/固定reboot命令 | WebConsole / 明确确认、平台重启能力 | E/N0/V0 | `chaos_httpd.c:490`；`supervisor/network/src/net_glue.c`；`docs/WEB-NSH.md` | 原生重启未在本次执行，不能用主机桩当通过 |
| CH-WEB-005 | 网页设置 / 概览 | 主题、刷新间隔、字号、退出登录；显示实际系统/网络指标，缺字段为空 | 浏览器偏好，认证不写localStorage | 浏览器、HTTP状态快照 | WebConsole / 客户端偏好、系统信息 | E/N0/V0 | `supervisor/network/web/console.js`、`index.html`；`docs/WEB-SERVER.md` | 工作树生成头有本地修改，基线排除；无CPU/温度/录音/日志下载测量能力 |
| CH-CONNECT-001 | 信息 → ChaosConnect47启用 / AstroBox插件 | 默认关闭的持久总开关；CCN1经已认证WearPacket OTHER/L2承载，owner/BT loop分工、会话重置 | `bridge.cfg`、会话epoch及链路状态 | 043 私有传输/蓝牙owner | Core 内置 ChaosConnect / 载波、授权、路由、队列 | S/N1/V1 | `supervisor/bridge/bridge.c`、`chaos_connect.c`；`docs/24-FILE-BRIDGE.md` | P67 043、P65 031 和 N67 190 通过 AstroBox V5 自动跟随宿主连接。Android 在前两者保留 SPP，在 N67 共用 SAR 接收入口。开关仅本次启动有效，蓝牙实链路待测 |
| CH-CONNECT-002 | Android连接 | 标准经典SPP/RFCOMM载波，独立连接确认；不依赖AstroBox账号或PAN | 连接策略、carrier身份 | 043 标准蓝牙IPC/pipe/回调 | Core 内置 ChaosConnect + Android 同步器 / 载波隔离、异步IO | S/N1/V1 | `supervisor/bridge/android_radio.inc`；`docs/CHAOSCONNECT-ANDROID.md` | P67 验证 SPP 代理、授权状态和断线清理。Android 与 Rust 进程完成 CCN1 握手及投递回环。系统蓝牙实机互通待验 |
| CH-CONNECT-003 | 页47发起配对 → 53 | 独立启用蓝牙配对、扫描可配对手机/点选、确认；关闭停止本模块扫描/配对窗口/SPP并断串口 | `connect-radio.cfg` | 043 BR/EDR/SPP/BT owner | ChaosConnect / 扫描、配对窗口、取消与状态 | S/N1/V1 | `supervisor/src/connect_radio.rs`；`docs/CHAOSCONNECT-ANDROID.md:172` | P67 手环按需开放 60 秒系统发现窗口，支持提前取消。Android 发起搜索及系统配对。手环主动扫描手机未迁移，新配对待实机验证 |
| CH-CONNECT-004 | 权限48 → Android54 / 插件57 | 两载波分别连接允许/拒绝/询问，默认询问且只读；读/写/删改/开发者/控制独立；Android另有NSH及资源安装策略 | `connect-android.cfg`、`connect-plugin.cfg`、`connect-install.cfg` | 043 确认弹窗、亮屏/震动、owner邮箱 | Core 内置 ChaosConnect / 会话授权、确认、撤权 | S/N1/V1 | `supervisor/src/page/connect.rs:126`、`:161`；`supervisor/src/connect_permission.rs`；`chaos_files.c:959` | V5 三个配对位置、十项持久权限、敏感确认和撤销已通过 ARM 模拟。Android 仍按会话授权，亮屏和振动提示待验证 |
| CH-CONNECT-005 | 开发者策略49 / 远程请求 | 共用开启/关闭/询问，默认询问；token绑定本次会话，断连/HELLO/撤权失效，拒绝未提交系统写入 | `connect-permissions.cfg`；临时dev状态 | 043 UI确认、VFS门禁 | ChaosConnect / 临时授权、路径范围、撤销 | S/N0/V0 | `supervisor/src/connect_permission.rs`；`chaos_files.c:922`；`docs/24-FILE-BRIDGE.md:100` | /dev /proc /sys仍拒绝；与单独NSH权限不同 |
| CH-CONNECT-006 | 插件/Android文件API | 列目录/stat、读写、mkdir、复制、移动/重命名、删除/空目录；路径校验及权限；提交/中止上传 | 文件、暂存事务、完整性校验 | 043 VFS，正常范围/data | FileManagement（业务）+ ChaosConnect（入口）/ SDK文件路由 | S/N1/V1 | `supervisor/bridge/chaos_files.c:940`；`supervisor/bridge/chaos_io.c`；`docs/24-FILE-BRIDGE.md:46` | V5 仅传输批准的 Cube 文件及内嵌资源，无通用文件授权。设备暂存与撤权清理通过 ARM 模拟 |
| CH-CONNECT-007 | 传输协商 / 链路测速 | 协商块/窗口，CRC校验，分段短IO，真实数据回显测速，失败/断连清理 | CCN1帧/CRC，最大窗口8、块上限2048 | 蓝牙实际carrier容量与线程 | ChaosConnect / 有界编解码、校验、取消 | S/N1/V1 | `supervisor/bridge/chaos_connect.h:5`；`chaos_files.c:1020`；`docs/24-FILE-BRIDGE.md` | V5 按 MTU 协商，单请求顺序确认，每轮最多四块。Android 原窗口保持。无线吞吐待验证 |
| CH-CONNECT-008 | Android终端0x50–0x53 | OPEN/WRITE/READ/CLOSE及lease；独立权限默认关，撤权/断开异步停止；插件拒绝 | 远程独立PTY、token/队列 | 043 PTY与载波owner | Terminal（业务）+ ChaosConnect / SDK终端租约、撤权 | S/N0/V0 | `supervisor/bridge/chaos_terminal.inc`；`chaos_files.c:972`；`docs/CHAOSCONNECT-NSH.md` | 终端不受文件/data范围保护；插件终端已移除 |
| CH-CONNECT-009 | Android设置目录0x70–0x73 | LIST/WRITE/RESULT/APPLY；UI owner执行、实际值/关联补丁、会话token；固定目录与稳定应用/表盘快照 | 目录项及实际配置、应用1000..1063/表盘2000..2023 | 043 公共业务服务与UI调度 | ChaosConnect / 模块注册控制路由、权限、任务结果 | S/N1/V1 | `supervisor/src/control_catalog.rs`；`chaos_files.c:973`；`docs/CHAOSCONNECT-SETTINGS.md` | V5 使用独立认证命令 8c–8e，九项发现、六项可写，亮度回读已通过 ARM。Android 旧目录与应用、表盘快照仍未等效 |
| CH-CONNECT-010 | Android安装投递包0x60–0x66 | BEGIN/STATUS/OPEN/WRITE/END/COMMIT/ABORT；逐包确认，字体/CIPK资源；CRC及暂存后提交 | 独立安装策略；资源清单；总资源≤32MiB，缓存≤48MiB，≤256图标文件 | 043 VFS/资源槽与会话owner | FontManagement/IconManagement（资源业务）+ ChaosConnect/Installer / 资源安装事务 | S/N1/V1 | `supervisor/bridge/chaos_package.inc`；`docs/CHAOSCONNECT-DELIVERY.md` | V5 以批准的 Cube 及签名扩展为边界，原生部署、更新和拒绝降级通过 ARM。字体和 CIPK 沿用 Android 专用投递 |
| CH-CONNECT-011 | 连接日志17 | 32KiB内存环形日志；每页12条、刷新/翻页/长文滚动、两次确认清空；不记内容 | RAM，重启清空 | owner日志/原生UI | ChaosConnect / 有界日志、分页 | S/N0/V0 | `supervisor/src/connect_log.rs`、`supervisor/src/connect_log_buffer.rs`、`supervisor/src/page/connect_log.rs`；`docs/24-FILE-BRIDGE.md:86` | 同一读取命令不能区分预览/下载；旧闪存运行日志已删除 |

## F. 安装、系统入口、恢复、诊断与工具

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-INSTALL-001 | Lua安装器运行 | 分拍部署KO/图标/fetch/证书、64KiB比较/复制/回读，已相同跳写；旧模块存在则要求重启；insmod后握手 | `/data/chaos/sup.ko`、图标、SSL资源、状态 | 043 原生Lua容器、IO、loader | Installer公共交付 / 目标校验、部署事务、状态 | S/N0/V0 | `installer/chaos_installer.lua:680`；`docs/INSTALL.md` | 旧路径没有新项目要求的可信包/目标身份门禁；不得原样照搬 |
| CH-INSTALL-002 | 安装器注册/发布及本机入口 | 模块注册/dev/chaos、维护timer、原生页面/app入口和安装通知；命令1/2仅标记发布 | 固件页面/app注册链、驻留回调 | 043 原生loader/UI线程 | Core/Loader公共基础 + NativeEntry业务扩展 / 注册、owner、错误 | S/N0/V0 | `supervisor/src/lib.rs:128`；`supervisor/src/ipc.rs:313`；`installer/chaos_installer.lua:725` | 注册链不可安全热卸载；新版Core不包含其他业务 |
| CH-INSTALL-003 | 注入设置自启动安装/删除 | 管理/data/rc.d脚本，与外部autorun管理器协作；旧入口清理、提示到管理器重建 | `/data/rc.d/chaos.sh`、legacy rc配置 | 043 启动脚本执行环境 | Installer公共交付 / 自启动配置与恢复 | S/N0/V0 | `installer/chaos_installer.lua:545`、`:1061` | 新版P1仅手动非持久化；自动启动要先通过失败回退 |
| CH-INSTALL-004 | 注入设置三类入口开关 | settings注入、系统更新页附加Chaos入口、应用列表显示；运行前选择并保存 | `settings.cfg`、`system_update.cfg`、`launcher.cfg` | 043 settings/系统更新/launcher注册 | NativeEntry / 公共导航、受控Hook、配置 | S/N0/V0 | `installer/chaos_installer.lua:1077`；`supervisor/src/settings_entry.rs`、`supervisor/src/system_update_entry.rs`、`supervisor/src/launcher_entry.rs` | settings实现头注明Shell++来源，许可另审；不能复制；远程目录8仅控制launcher |
| CH-INSTALL-005 | fetch自启动开关 | 默认关闭，与Chaos自启动独立；部署fetch/CA/capatch及脚本，当前会话不加载；开启/关闭重启生效 | `fetch.cfg`、`/data/rc.d/chaos-fetch.sh` | 043 早期启动/DNS/TLS | Installer + NetworkTools / 启动意图、资源部署 | S/N0/V0 | `installer/chaos_installer.lua:669`、`:1110`；`docs/INSTALL.md` | 停用不热卸载已载fetch，不把帮助页19当开关 |
| CH-INSTALL-006 | 安装器清除重置 | 两次确认，删除Chaos/fetch自启动脚本，清除/data/chaos，提示重启再运行 | 所有Chaos用户配置/字体/图标/媒体可能受影响 | 043 VFS与外部管理器 | Installer公共交付 / 危险操作确认、范围、恢复 | S/N0/V0 | `installer/chaos_installer.lua:1036` | docs称无一键卸载；此按钮清文件而不释放驻留代码，不等于安全卸载，数据边界须用户决定 |
| CH-INSTALL-007 | 覆盖升级/旧包回退/故障恢复 | 磁盘替换后重启换代码；旧包重装回退；移除启动脚本或恢复出厂是文档恢复手段 | 配置保留、脚本、旧产物 | 043 重启/恢复通道 | Installer公共交付 / 重启意图、安全回退 | S/N0/V0 | `docs/INSTALL.md`；`installer/chaos_installer.lua:688` | 本次没有做设备恢复；新版必须先证明可达恢复入口 |
| CH-INSTALL-008 | 安装日志页 | 运行中可看分步路径/错误，最多96行、8行分页，内存日志与状态卡 | 安装器会话RAM | Lua UI/timer | Installer公共交付 / 有界日志、进度 | S/N0/V0 | `installer/chaos_installer.lua:109`、`:1126` | 与CH-CONNECT-011日志不同，不写闪存 |
| CH-INSTALL-009 | 安装器语言探测 | 读语言属性，中文/英文IPC；无可识别值默认中文 | 临时lang/allprop文件、LANG状态 | getprop、Lua IO | Installer + Framework本地化 / 属性读取、语言 | S/N0/V0 | `installer/chaos_installer.lua:192`、`:704`；`supervisor/src/ipc.rs:325` | 命令存在不代表所有页面已完整双语；新版需另行核对 |
| CH-INSTALL-010 | /dev/chaos IPC | 状态读取、16字节命令、注册/通知/入口/语言/字体/槽统计，防写重入；大read另有通道 | CHS2状态、slot/调试字段 | 043 fops/内存与线程 | Core/Installer公共控制面 / 版本ABI、长度检查 | S/N0/V0 | `supervisor/src/ipc.rs:313`、`:446`；`docs/ARCHITECTURE.md` | 旧单体内部协议不冻结为新SDK；未识别命令不能推定有副作用 |
| CH-DEBUG-001 | 关于版本连点5次 | 当次隐藏调试模式：四个圆环矩阵/构造参数、导出512KiB LVGL对象dump | `/data/chaos/lvgl_dump.bin`、RAM调试态 | 043 LVGL对象布局 | Diagnostics / 授权诊断导出、原生UI | S/N0/V0 | `supervisor/src/page/about.rs:67`、`:220` | 返回主页清调试态；不把私有布局扩散到业务 |
| CH-DEBUG-002 | 隐藏调试 → 37/45 | 可滚动系统/内存/注册/背景诊断与模糊状态文本，返回再进入刷新 | RAM快照 | 043 系统/Hook诊断接口 | Diagnostics / 只读诊断、滚动文本 | S/N0/V0 | `supervisor/src/debug_info.rs`；`supervisor/src/page/debug.rs:41` | 诊断不提供任意内存写或可靠性保证 |
| CH-DEBUG-003 | simlite.cfg / IPC0x51 | 模拟器安全模式保留页面框架，跳过部分系统Hook/后台服务 | `/data/chaos/simlite.cfg`、SIM_LITE | 特定模拟环境 | Core/Platform测试设施 / 能力隔离 | E/N0/V0 | `supervisor/src/lib.rs:157`；`supervisor/src/ipc.rs:327` | 模拟器成功不证明真机注册/后台功能正常 |
| CH-DEV-001 | 旧module示例 | 最小module_main/constructor写标记验证加载/exec，无业务UI | 固定scratch标记、状态 | 旧固件实验地址 | HelloWorld（未来真实子仓库）/ SDK日志、原生UI | E/N0/V0 | `module/src/lib.rs:1` | 示例不是已验证独立跨KO SDK，更不能复制scratch地址 |
| CH-BUILD-001 | tools/build.py及打包器 | 编译/链接、段合并、布局修正、符号检查、资源/容器打包、目标隔离与报告 | ELF/KO、容器、摘要/build-report | 旧浮动nightly/LLVM/Python/Node | Toolchain公共构建 / 独立ELF验证与打包 | S/N0/V0 | `docs/BUILD.md`；`tools/build_ko.sh`、`fix_ko_layout.py`、`verify_chaos_ko.py` | 本次只研究，不执行旧构建；新工具链与格式在P1/P2实测 |

## G. 其他平台、历史项与未确认能力

RW6 不是p67的别名。以下来自同一固定提交的 `ports/rw6/`，目标为Redmi Watch 6/p65，不能继承到首发Target。状态快照是旧项目自述，本次未运行其模拟器或真机测试。

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-RW6-001 | RW6页0/1/2/3/4/5/7/8/9/10/11/12 | 14页分支中已有主页/关于/应用、分拍缓存清理、亮度、时间/日期、震动、表盘切换和设置；对应A/B/C已有功能ID | p65私有配置、procfs、表盘 | p65 3.100.043独立地址/容器 | 对应既有规划模块 / p65 Adapter、Presentation | E/N0/V0 | `ports/rw6/README.md`；`ports/rw6/docs/STATUS.md`（相对此目录）；`ports/rw6/work/p65_chaos/src/lib.rs:3018` | 保留独立行为差异，不采用旧单文件分支，不宣布p65受支持 |
| CH-RW6-002 | RW6震动页7 | 标准/增强强度显示/操作、滑动震动与测试 | 运行态强度/请求 | p65 haptics私有ABI | VibrationSettings / 能力查询、预设强度 | E/N0/V0 | `ports/rw6/work/p65_chaos/src/lib.rs:1303`、`:3055` | p67当前菜单未见相同强度项；不能伪造通用支持 |
| CH-RW6-003 | RW6运行日志13 | 8条RAM环形日志、旧/新翻页、刷新、两次确认清空 | RAM日志，不等同p67日志17 | p65 UI | Diagnostics / 有界日志、分页 | E/N0/V0 | `ports/rw6/work/p65_chaos/src/lib.rs:1398`、`:3251` | p67通用闪存日志虽移除，RW6此入口仍存在，不能全局删除需求 |
| CH-RW6-004 | RW6内置心情表盘Lua投递 | 独立原生容器/播种与旧tar路径，手动安装；重启后需重跑 | 内置Lua槽、p65容器/图标/KO | p65 可写内置槽/loader；外部样本缺失 | Installer公共交付 / p65后端、恢复 | E/N0/V0 | `ports/rw6/README.md`；`ports/rw6/scripts/build_chaos_p65_watchface.py`（相对此目录） | 自动启动、字体全局/TTF、模糊后端、图标素材、摇动、表盘删除未接通 |
| CH-RW6-005 | RW6字体/背景/图标菜单6、11 | 字体/图标清单和背景/区域开关骨架，部分选择记录；核心后端有明确阻塞 | `beautify.cfg`、font/icons清单 | p65 缺对应验证能力 | FontManagement/IconManagement/SystemAppearance / 待验证适配 | P/N0/V0 | `ports/rw6/docs/STATUS.md`；`ports/rw6/work/p65_chaos/src/lib.rs:3039` | 不因有菜单或API返回0判功能完成；不取消未来等效目标 |
| CH-HISTORY-001 | 旧文件桥/CPC2 | CanopusConnect兼容/fake context旧机制已移除，由CCN1替代 | 历史协议 | 历史载波 | ChaosConnect / 仅保存差异 | H/N0/V0 | `docs/24-FILE-BRIDGE.md:3`；`docs/25-REMOTE-SCREEN-FEASIBILITY.md` | 远控可行性文档仍引用已移除链路，不当当前规格 |
| CH-HISTORY-002 | 插件终端 | 插件0.3.3后移除入口/轮询/NSH指令，Android独立终端保留 | 旧NSH位兼容读但无效 | 插件载波 | Terminal/ChaosConnect / 拒绝未支持能力 | H/N0/V0 | `docs/CHAOSCONNECT-PLUGIN-NSH-ACCESS.md`；`chaos_files.c:972` | 不能把旧权限位当可用插件终端 |
| CH-HISTORY-003 | p67旧运行日志/旧corona开关 | 通用闪存日志已移除；旧独立corona UI入口已退役，兼容配置仍处理 | 旧日志/旧corona配置 | 旧持久化/模糊链 | Diagnostics/SystemAppearance / 配置迁移需求 | H/N0/V0 | `docs/USAGE.md`；`supervisor/src/page/settings.rs`、`supervisor/src/page/beautify.rs` | 与现有内存日志、模糊模式及RW6日志分开记录 |
| CH-UNCONFIRMED-001 | 全系统远程画面/触摸 | 文档为可行性分析/预估，无当前screen路由与完整实现证据 | 提议中的屏幕流/输入协议 | framebuffer与虚拟输入尚待验证 | RemoteScreen（保留候选）/ 待明确需求 | U/N0/V0 | `docs/25-REMOTE-SCREEN-FEASIBILITY.md`；`chaos_files.c:984` | 不把预测fps/工期计为已有功能，不在P0开发 |
| CH-UNCONFIRMED-002 | 通用图片/独立HEX查看、录音/日志下载 | 本机文件只有文本/HEX前缀预览，截图有专用图片页；未见通用图片入口，网页明确不提供录音/日志下载 | 设计/未来需求；无实现数据契约 | 未确认 | FileManagement/Diagnostics候选 / 待核验 | U/N0/V0 | `docs/USAGE.md`；`docs/WEB-SERVER.md`；`supervisor/src/page/file_manager.rs` | 本次未阅读设计图内容；后续设计确认与旧真实行为分别记录 |


## H. 可复核覆盖索引

此索引只证明源代码入口均已归入台账，不证明入口能在设备成功执行。静态审计读取固定提交的971个路径清单，扫描174个相关源码文件的菜单/处理/路由/待实现关键字，并交叉检查专项文档、安装器与实验分支。扫描包括p67源码、桥接C/include、网页前端、Lua安装器、module示例及p65主实现；第三方库/素材没有作为新版实现输入。

### H1. p67页面：64 / 64

源：`supervisor/src/page/registry.rs` 的 `pages!`，与0–63连续ID核对；不用旧文档的62页计数。下面保留旧版枚举身份作为证据键，不采用其页面架构。容器/分组页面只列直接能力，其子导航分别列出。

| 页号 | 旧页面键 | 对应功能ID |
|---|---|---|
| 0 | Home | CH-INFO-001, CH-INFO-002 |
| 1 | AppMgr | CH-APP-001, CH-APP-002, CH-APP-003, CH-APP-004, CH-APP-005, CH-APP-006, CH-APP-007 |
| 2 | TimeSet | CH-TIME-001 |
| 3 | DateMd | CH-TIME-002 |
| 4 | Blur | CH-BEAUTY-001 |
| 5 | FontList | CH-FONT-001, CH-FONT-002 |
| 6 | IconSub | CH-ICON-001, CH-ICON-002, CH-ICON-003 |
| 7 | BlurLegacy | CH-BEAUTY-004, CH-BEAUTY-005 |
| 8 | WfList | CH-WF-001 |
| 9 | WfShake | CH-WF-002 |
| 10 | WfMgr | CH-WF-001, CH-WF-002, CH-WF-003 |
| 11 | Bright | CH-DISPLAY-001 |
| 12 | Cache | CH-CACHE-001 |
| 13 | Beautify | CH-BEAUTY-007, CH-LAUNCH-003 |
| 14 | Settings | CH-DISPLAY-002, CH-DISPLAY-003, CH-DISPLAY-004 |
| 15 | BlurZone | CH-BEAUTY-002, CH-BEAUTY-006 |
| 16 | Vibrate | CH-HAPTIC-001, CH-HAPTIC-002 |
| 17 | ConnectLog | CH-CONNECT-011 |
| 18 | About | CH-INFO-003, CH-DEBUG-001 |
| 19 | Fetch | CH-NET-004 |
| 20 | Licenses | CH-INFO-003 |
| 21 | LicenseText | CH-INFO-003 |
| 22 | SysVer | CH-SYSTEM-001 |
| 23 | Keyboard | CH-INPUT-001 |
| 24 | AboutMod | CH-SYSTEM-001, CH-SYSTEM-002, CH-SYSTEM-003, CH-SYSTEM-004 |
| 25 | SysText | CH-SYSTEM-002 |
| 26 | DevName | CH-SYSTEM-003 |
| 27 | DevModel | CH-SYSTEM-004 |
| 28 | AppList | CH-LAUNCH-001, CH-LAUNCH-002 |
| 29 | Detail | CH-APP-001, CH-APP-005, CH-APP-006 |
| 30 | Batch | CH-APP-004 |
| 31 | Nsh | CH-NSH-001 |
| 32 | Btpan | CH-NET-001 |
| 33 | WebSrv | CH-WEB-001, CH-WEB-002, CH-WEB-003, CH-WEB-004, CH-WEB-005 |
| 34 | NetInfo | CH-NET-002 |
| 35 | Exp | CH-NET-001, CH-NET-003, CH-SYSTEM-005, CH-POWER-001 |
| 36 | BtDiag | CH-NET-003 |
| 37 | Debug | CH-DEBUG-002 |
| 38 | Capture | CH-CAP-001, CH-CAP-002 |
| 39 | Recordings | CH-CAP-003 |
| 40 | Screenshots | CH-CAP-003 |
| 41 | RecordSet | CH-CAP-002, CH-CAP-003 |
| 42 | ShotSet | CH-CAP-001, CH-CAP-003 |
| 43 | AppIcon | CH-ICON-004 |
| 44 | LogLevel | CH-LOG-001 |
| 45 | BlurDebug | CH-DEBUG-002 |
| 46 | QuickappAnimation | CH-QUICK-001, CH-QUICK-002 |
| 47 | Connect | CH-CONNECT-001, CH-CONNECT-002 |
| 48 | ConnectPermissions | CH-CONNECT-004 |
| 49 | ConnectDevPolicy | CH-CONNECT-005 |
| 50 | Files | CH-FILE-001, CH-FILE-003 |
| 51 | FileDetail | CH-FILE-002, CH-FILE-003 |
| 52 | BlurParams | CH-BEAUTY-003 |
| 53 | ConnectPair | CH-CONNECT-003 |
| 54 | AndroidPermissions | CH-CONNECT-004, CH-CONNECT-008, CH-CONNECT-010 |
| 55 | BlurBackgroundParams | CH-BEAUTY-003 |
| 56 | BlurButtonParams | CH-BEAUTY-003 |
| 57 | PluginPermissions | CH-CONNECT-004, CH-HISTORY-002 |
| 58 | FloatingBall | CH-FLOAT-001, CH-FLOAT-002, CH-FLOAT-003 |
| 59 | FloatingBallSize | CH-FLOAT-001 |
| 60 | FloatingBallAction | CH-FLOAT-002 |
| 61 | GyroPointer | CH-POINTER-001 |
| 62 | ShotPreview | CH-CAP-004 |
| 63 | BtName | CH-SYSTEM-005 |

### H2. Android固定控制目录：122 / 122

源：`supervisor/src/control_catalog.rs:15` 至静态DEFS结尾。下表逐个列出实际存在的ID，分组并不暗示中间空号存在。动态应用1000–1063、表盘2000–2023另外由CH-CONNECT-009及CH-APP/CH-WF覆盖；快照上限是协议能力边界，不代表总安装上限。

| 固定控制ID集合 | 对应功能ID |
|---|---|
| 1,2 | CH-DISPLAY-001 |
| 3,11 | CH-HAPTIC-001 |
| 4 | CH-DISPLAY-004 |
| 5 | CH-DISPLAY-003 |
| 6 | CH-DISPLAY-002 |
| 7 | CH-ICON-004 |
| 8 | CH-INSTALL-004 |
| 9,10 | CH-HAPTIC-002 |
| 20 | CH-LAUNCH-003 |
| 21,22,23 | CH-LAUNCH-001 |
| 24 | CH-LAUNCH-002 |
| 25,26 | CH-BEAUTY-007 |
| 27 | CH-BEAUTY-001 |
| 28,29 | CH-BEAUTY-004, CH-BEAUTY-005 |
| 30,31,32,33,34,35 | CH-BEAUTY-002, CH-BEAUTY-006 |
| 36 | CH-BEAUTY-004 |
| 40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62 | CH-BEAUTY-003 |
| 70,71,72,73,74,75,76,77,78 | CH-LOG-001 |
| 80,81,84 | CH-CAP-001 |
| 82 | CH-CAP-003 |
| 83,85 | CH-CAP-002 |
| 86 | CH-CAP-001, CH-CAP-002 |
| 90 | CH-QUICK-001 |
| 91 | CH-QUICK-002 |
| 100,101,102,103,104 | CH-POINTER-001 |
| 110,111,112,113,114 | CH-FLOAT-001 |
| 115,116,117 | CH-FLOAT-002 |
| 130,131 | CH-SYSTEM-001 |
| 132,133 | CH-SYSTEM-002 |
| 134,135 | CH-SYSTEM-003 |
| 136,137 | CH-SYSTEM-004 |
| 150 | CH-FONT-001 |
| 151 | CH-ICON-001 |
| 152 | CH-FONT-002 |
| 153 | CH-ICON-002 |
| 160,161,164 | CH-WF-002 |
| 162,163 | CH-WF-001 |
| 170 | CH-TIME-001, CH-TIME-002 |
| 180 | CH-CACHE-001 |
| 181,182 | CH-CACHE-002 |
| 183 | CH-INFO-003 |
| 191,192 | CH-APP-002 |
| 193 | CH-APP-006 |
| 194,196 | CH-APP-001 |
| 195 | CH-APP-005 |
| 197 | CH-APP-003 |
| 198,199 | CH-APP-007 |
| 200,203,204,206,207 | CH-NET-001 |
| 201,202,208 | CH-WEB-001 |
| 205 | CH-NET-002 |

### H3. 通信、HTTP与本地IPC入口

CCN1分发源为 `supervisor/bridge/chaos_files.c:940`，固定头/常量为 `supervisor/bridge/chaos_connect.h`，安装与终端分别在两个include中。当前36个已识别操作码均归入台账：

| 操作码集合 | 行为 | 功能ID |
|---|---|---|
| 0x01,0x30,0x42,0x43 | HELLO、心跳/状态、权限状态、断开会话 | CH-CONNECT-001, CH-CONNECT-002, CH-CONNECT-004 |
| 0x02,0x03,0x04,0x05,0x06,0x07,0x08 | 目录/stat、新目录、文件/目录删除、改名/移动、复制 | CH-CONNECT-006 |
| 0x10,0x11,0x12 | 打开/分块读/关闭读 | CH-CONNECT-006, CH-CONNECT-007 |
| 0x20,0x21,0x22,0x23 | 打开写/分块写/CRC提交/中止 | CH-CONNECT-006, CH-CONNECT-007 |
| 0x31 | 真实链路回显测速 | CH-CONNECT-007 |
| 0x40,0x41 | 请求/查询开发者模式 | CH-CONNECT-005 |
| 0x50,0x51,0x52,0x53 | 远程PTY租约及IO，插件明确拒绝 | CH-CONNECT-008, CH-HISTORY-002 |
| 0x60,0x61,0x62,0x63,0x64,0x65,0x66 | 独立资源安装事务、状态与中止 | CH-CONNECT-010 |
| 0x70,0x71,0x72,0x73 | 设置目录/写入/异步结果/关联状态回读，仅Android | CH-CONNECT-009 |

HTTP分发源为 `supervisor/network/web/chaos_httpd.c:375`：首页/静态资源归CH-WEB-001/005；`/api/system/status`、`/api/system/metrics`、`/status`归CH-WEB-001；`/ws/nsh`、`/api/nsh/exec`、`/api/nsh/output`归CH-WEB-002；`/api/apps/upload`、`run`、`stop`及`/app/`归CH-WEB-003；`/api/system/reboot`归CH-WEB-004。认证、撤权、连接与缓冲上限属于对应功能行为，不是额外可用业务。

本地IPC源为 `supervisor/src/ipc.rs:418`：`CMD_INSTALL`子操作0/0x13注册、1/2仅发布标记、0x43通知、0x44设置入口、0x45系统更新入口、0x46桌面显示、0x18/19语言、0x22槽统计、0x30字体、0x51模拟模式均已有CH-INSTALL/CH-FONT/CH-DEBUG记录；`CMD_BOOT_DQ`将启动注册分拍投到UI timer。另存在Shell++设置请求兼容帧，归CH-INSTALL-004/010，来源许可需补。安装器还发送0x0A“恢复占位”，该INSTALL子命令在当前match没有实际分支，落入空操作；不能把状态回写ACTIVE误认成真实恢复功能。未知外层命令也可能只返回长度，不能据此认定成功。

### H4. RW6页面：14 / 14

源：`ports/rw6/work/p65_chaos/src/lib.rs:151` 与渲染/事件分支，状态交叉核对 `ports/rw6/docs/STATUS.md`。同一个页号可被次级视图复用，不等于更多独立注册页。非默认编译feature与遗留文件/存储代码不当作新的已可达页面。

| RW6页号 | 当前含义 | 对应功能ID |
|---|---|---|
| 0 | 主页/统计/导航 | CH-RW6-001, CH-INFO-001 |
| 1 | 关于 | CH-RW6-001, CH-INFO-003 |
| 2 | 应用管理 | CH-RW6-001, CH-APP-001, CH-APP-002 |
| 3 | 分拍缓存清理 | CH-RW6-001, CH-CACHE-001 |
| 4 | 亮度/自动亮度 | CH-RW6-001, CH-DISPLAY-001 |
| 5 | 时间（常量仍叫PAGE_FILES） | CH-RW6-001, CH-TIME-001 |
| 6 | 字体/图标/背景次级视图，后端部分未通 | CH-RW6-005 |
| 7 | 震动 | CH-RW6-002 |
| 8 | 日期（常量仍叫PAGE_STORAGE） | CH-RW6-001, CH-TIME-002 |
| 9 | 表盘切换 | CH-RW6-001, CH-WF-001 |
| 10 | 设置 | CH-RW6-001 |
| 11 | 系统美化入口/保存偏好 | CH-RW6-005 |
| 12 | 表盘管理入口 | CH-RW6-001, CH-WF-003 |
| 13 | 内存运行日志 | CH-RW6-003 |

### H5. 冲突、待补证据与验收要求

- **文档滞后**：旧README/USAGE未覆盖完整64页、中文输入、V3、PNG预览、上次充电等；Android文档还残留“控制位不执行动作”，但控制目录及0x70–73分发真实存在；优先采用固定源码和专项最新实现事实，不删除冲突记录。
- **旧注释滞后**：应用详情/批量仍标“P0占位”但有真实处理；`ROW_TODO`是待建行计数，不是未完成功能；字体主包的占位文件是明确设计，不等于已捆绑可用字体。
- **入口与后端有别**：表盘删除没有p67可达处理证据；RW6字体/模糊/摇动/删除等明确未通；远程屏幕流是可行性分析。它们保持U/P，不能拿设计、API返回0或文档预测补成S。
- **外部客户端缺源**：AstroBox插件、Android客户端、制作台的功能只能根据旧协议/文档辨识，未提供固定源码仓库与Commit，需后续登记后继续审计；不把客户端UI叙述当已复测。
- **数据兼容**：每个实际迁移功能要记录原配置版本/默认值/保存失败/迁移；本台账不自动授权清除或更改用户数据。系统关于四类文本配置分别为`system-version`、`system-text`、`device-name`、`device-model`的`.cfg/.txt`文件；新版格式尚未决定。
- **真机行为未复测**：本次没有连接设备或模拟器，不执行旧安装器、KO或有副作用命令，不复用旧测试结果为本项目PASS。所有功能的用户操作、持久化、系统副作用、异常恢复、启停/资源回收仍需精确Target的真机证据。
- **迁移验收模板**：对每个S/E项分别记录正常/取消/拒绝/无数据/输入边界/权限变化/短IO/忙或失败/息屏唤醒/返回重进/重启保存/重复启停/在途回调与回收结果；按功能裁剪用例。没有证据留“未验证”，不能只以页面能打开认定等效。

P0在本固定提交上形成109条独立需求/边界记录和可复核入口映射；后续真机或外部客户端研究发现新实际功能时追加稳定ID，不悄悄缩减全量等效目标。P0未开发或迁移任何业务功能。

## 2026-12-04：P1 入口缺陷修正

本节补充早期 N0/V0 基线，未把完整旧功能标为迁移完成。

| 旧功能 ID | 本次对应实现 / 关键文件 | 当前验证 | 剩余范围 |
|---|---|---|---|
| CH-INSTALL-002 | Core 原生注册：app_install 无状态返回，通过 lookup 确认；页面0生命周期；`core/src/{app,platform}.rs` | 主机注册/生命周期通过；ARM ELF/KO 静态通过 | 真机入口、退出/息屏、通知与其他旧 IPC 行为未验收 |
| CH-INSTALL-004（settings 子项） | 设置底部附加一行；`core/src/{lib,settings_entry}.rs`、`firmwares/p67-3.101.043/abi/settings.toml`；ARM 内存辅助函数递归修正 `f4bc49e` | 固件十字指纹核验、预检/重试、ARM 指令及构建检查通过；用户真机反馈注入正常、设置入口可打开 | 系统更新入口、完整生命周期与全部三开关联动不在本次验收范围 |
| CH-INFO-001（主页显示前置条件） | `core/src/{ui,platform}.rs` 创建图片后显式设置资源 | 图片调用顺序主机通过，七张页面资源静态比对通过 | 不代表统计功能全面等效或真机显示通过 |

## 2026-12-04：Core软件设置与关于

CH-INFO-003：按用户明确授权由Core提供关于；含品牌、实际Cargo版本、构建UTC日期、运行时型号与固件属性、设计稿提供的五位参与者。CH-INSTALL-002的页内导航扩展为0/1/2三页；软件设置只保留关于，右上角“⋯”可进入，返回交给固件导航。对应代码为core_pages/about_data/components及UI组件子仓d3cd45b。主机链路、ARM构建/内存指令及静态产物通过，新页面真机未验收。

用户本次明确取消尚未实现的ChaosConnect、应用图标卡片及主页工具区占位显示；相应完整功能仍保留原台账的未完成状态，不视为删除全量等效目标。CH-INFO-003旧许可分页等其他历史行为也不因本次关于信息页而标记全部等效。

CH-INFO-003补正：编译时间显示北京时间至分钟；设备型号先读实际属性，缺失时需同时精确核对固件版本与完整Build才回退Device登记；安装器文案Core版本与编译Core的Cargo包共用来源。主机/产物通过，设备回归待测。

CH-INFO-003设备型号排版补正：按词换行使当前英文型号正文两行，多行圆角底部安全区20px，后续卡片跟随实际高度；主机/产物通过，实机复测待定。


## 2026-12-04：表盘驻留更新与自启动适配增量

| 旧功能ID | 本次实现 | 实际验证 | 未完成部分 |
|---|---|---|---|
| CH-INSTALL-001/007 | 完整载荷校验、分块暂存/回读、KO最后rename；已驻留只更新磁盘、提示重启；默认保留配置，资源按内容隔离 | 主机故障注入、ARM构建/静态包检查通过；Mirage P67 固件 Lua 执行实际安装脚本，Core 与六份资源回读一致，`insmod` 成功；页面事件及定时器由测试驱动 | 系统表盘导入与触控、驻留升级、真机更新、断电持久性、回退恢复；P2独立业务KO更新 |
| CH-INSTALL-003 | 管理器协议：rc.d探针、单片段、所有权、幂等、注册/撤销；按最新Figma分为注册与取消按钮 | 实际打包Lua直接执行注册、重复注册、取消、缺管理器、写入失败和错误固件下撤销，主机通过；不再改脚本开关测试 | Core开机UI上下文、开机实际执行与恢复未验证；persistent_autoload仅标记验证状态，不禁用注册 |
| CH-INSTALL-006 | 清除前显示Figma确认页；返回取消，红色按钮确认后回主页分拍清除配置/诊断/用户文件和子目录及自己的启动片段，无需重启；保留KO/assets，开关恢复默认 | 主机确认/取消/重复点击/在线清理/含空格子目录/失败/越界拒绝通过，底图像素一致 | 实际设备清理及确认页触控、独立可达恢复入口验收 |


## 2026-12-04：N67 第二目标主机适配

| 旧功能 ID | N67 新版对应 | 实际验证 | 边界 |
|---|---|---|---|
| CH-INSTALL-001/002/007/010 | 精确身份拒绝、两级加载、同步控制节点确认、三页注册与设置底部入口；Loader/Platform/Core 公共基础 | 实际 ARM stage/Core 在模型中通过；实际打包 Lua 的成功/错误身份/损坏载荷流程通过 | 真机未测；内部 flatbundle 不是冻结 SDK，不提供旧 IPC 协议或独立业务模块加载 |
| CH-INFO-003 | 同一 Core 主页→更多→关于→返回，实际属性/精确 Profile 回退、Cargo 版本、分钟编译时间 | ARM 指令与共享页面/组件主机检查通过 | 字体、触控、滚动与真实显示待 N67 验收 |
| CH-INSTALL-003 | N67 自启动页面显示当前不支持，拒绝 p67 启动片段；P67 维持原有协议 | P67 26 场景回归通过；N67 不发出 insmod | 原厂无 modlib；开机路径另行研究，不能将未支持标成完成 |

组件与 ResourceMonitor 子仓源码和 gitlink 均未变；只在设备适配层翻译 LVGL8 ABI，图像转换相对现有规范资源逐像素一致。未新增业务特判，也未跳过 P2/P3 真机验收。


2026-12-04 CH-INFO-001（N67用户内存）：ResourceMonitor扩展名称前置/冒号+六数字列的procfs格式，精确选择Umem并将bytes转KiB；P67原名称后置格式保持。子仓实现ff1f058、说明9916081，主仓集成77f0c0c及tests/run_n67_memory_checks.py；精确AP证据见firmwares/n67-3.1.190/abi/runtime.md。6项模块测试、25项Rust/31项Python、实际固件读函数及编译模块→主页合成数据链路、两目标构建/静态产物检查通过；缺失/坏值/截断样本失效与恢复通过。真实N67读数、长时间采样和功耗尚未真机验收，不标记完整统计等效完成。


2026-12-05 CH-INSTALL-002/CH-INFO-001主页组合：统计区下方增加工具分组和更多/文件管理两张原生卡片，均调用共享组件库；更多打开现有Core页1，文件管理按用户明确选择仅展示入口、无跳转。CH-FILE-001/002/003业务仍未实现，本次没有创建空业务模块或标记文件管理等效完成。布局/事件/页面资源主机检查及N67 ARM执行模型通过，真机滚动、触控和字形待验证。


2026-12-05 CH-INSTALL-003（自启动目标范围）按用户要求仅P67保留注册/撤销UI；N67从入口不可用调整为完全移除自启动按钮、页面、状态/操作回调和资源。N67清除重置/日志入口上移，重置不访问P67的rc.d片段；P67注册/撤销回归通过。这里只记录用户确认的目标差异，不代表设备开机/恢复门禁通过。


2026-12-05 CH-INSTALL-002/CH-INFO-001主页导航澄清：工具分组“更多”进入独立原生页3（标题工具），右上角仍进入Core更多页1。文件管理卡片从主页移至工具页，仍仅展示、不跳转；CH-FILE-001/002/003业务状态不因此改变。四页面注册、两个更多入口区分、工具页返回/独立timer/销毁晚到回调均主机通过；两目标构建与静态产物、N67 ARM服务模型通过，真机显示/导航待复测。

CH-LAUNCH-001/002/003 的 Cube 宿主联调使用官方 `launcher-layout` 示例。Mirage P67 已验证它与文件管理同时启用、共享单选卡片触控、单独停用和设置保留。旧版的布局参数、长按编辑、渲染边界和实际手环行为仍待逐项验收。


2026-12-10 CH-INPUT-001：新增Keyboard独立Cube（9cb6ec1），按本次用户确认范围实现英文大小写、数字符号、空格、UTF-8退格、收起；默认标准Core打包启用，仅管理进入测试。Core公共输入会话+共享键盘组件，已主机/ARM模型验证，真机待验。旧行的紧凑键盘说明被本次最新设计替代；中文拼音/清空/专用数字模式及完整旧功能等效尚未完成，不能据此标记整个CH-INPUT-001完成。


2026-12-10 CH-INPUT-001补充：实现中文全拼/离线词组/候选分组/前缀组合，以及输入后保留滚动位置。完整65,105条AOSP字词表，约724KiB只读索引。无简拼、模糊音、统计整句、自学习或预测联想；真机待验。模块a647bf2、共享UI9cceb6c；主机及两目标实际ARM中文/滚动流程通过。


2026-12-11 CH-INPUT-001：中文预览和连点丢字修复，收起键右侧独立语言按钮。按旧版可见行为规格独立实现，未复制AGPL；两目标ARM加入不tick连点与可视区几何校验，不再把仅标签存在当作可见。真机验证仍待补。

2026-12-12：CH-DISPLAY-004、CH-TIME-001/002、CH-SYSTEM-001..004、CH-NSH-001分别对应五个独立Cube0.2.0，主机/静态/ARM模型通过，真机未验。日期/时间按新设计采用数字键盘而非旧滚轮；当前年月/秒保留，关于只改显示。终端本地单会话，不覆盖远程终端/全屏VT。具体行为、差异和边界见plugin-docs/system-settings.md。

2026-12-12截图修复与管理详情：NSH20px、单选卡动态高度、删除模块文案、Figma130:934彩色操作与真实版本均通过两目标ARM模型；原生关于页补共享文字高度和按AP锚点重排，覆盖长短名称切换。真机外观仍待用户复核，相关证据见plugin-docs/system-settings.md和cube-management.md。

2026-12-12 CH-CAP-003/CH-CAP-004：ScreenCapture `5c57583` 修复管理列表只扫单目录问题，改为同时扫描 `/data/offlinelog` 和 `/data/chaos/media` 两个存储根目录并合并展示。BMP 文件（473KB）超出 Core 预览缓冲（256KB）时改为明确提示文案，不再以错误退出。两项均为主机实现修复，真机完整展示和触控待验。

2026-12-13 P67 功能基线 `a09110e` 的四个模块已通过主机及 ARM 模型检查。上表旧行为列用于对照。当前实时模糊使用独立实现，按钮与背景分别调度，共 21 项参数。系统应用列表使用蜂窝与三项 RW6 开关。截屏与录屏由同一 Cube 提供。版本、差异、测试指令与实机待验项见[迁移记录](plugin-docs/p67-ports.md)。

## 2026-12-15 P67 新增功能和验证范围

本次卡片编辑和本机健康修改在旧版台账中没有独立旧 ID。按新功能登记，不计入旧版覆盖率。

- **更多与主页卡片**由 Core 的卡片目录和共享编辑控件提供。支持长按排序、拖入隐藏区、恢复、添加到主页、移除快捷入口及独立的主页顺序。ARM 验证失败回滚、跨启动恢复和禁用后再启用，隔离 Mirage 验证触摸与重启效果。
- **健康数据修改**在 12 月 15 日由 HealthDataEdit 0.2.0 和 P67 本地健康服务提供。隔离 Mirage 原生活力显示 4321 步，睡眠显示 8 小时，其中浅睡 6 小时、深睡 2 小时。只修改当天本机视图，未验证实体手环和云端。

复现命令、目标适配及边界见 [P67 迁移记录](plugin-docs/p67-ports.md) 和 [主题投递](plugin-docs/theme.md)。

## 2026-12-16 P67 应用管理与外置功能扩展包

CH-APP-001 至 007 已接入 ApplicationManagement 0.1.0。应用管理默认在工具分组内，「更多」固定在工具末位。主列表支持单独管理排除项，批量选择始终跳过它们。隔离模拟与 ARM 范围见[应用管理记录](firmwares/p67-3.101.043/abi/applications.md)，实体手环待验收。

健康数据修改已迁入仅支持 `p67-3.101.043` 的独立功能扩展包。原健康子模块不再登记或随标准安装器发布。标准主页单设扩展分组，未安装时保留不响应点击的「购买扩展包」卡片。单独投递、启停、更新和删除不改变工具顺序。该功能没有旧版 ID。

## 2026-12-18 P67 3.101.043 安装与清除

| 旧功能 | 当前行为 | 验证范围 |
| --- | --- | --- |
| CH-INSTALL-001、002、007 | 跨文件分段部署，后台提交一次加载并等待新注册回执。已驻留时仅更新磁盘 | Lua 模拟部署和错误回执、ARM 模型、Mirage 分别验证，真机交互待测 |
| CH-INSTALL-003、006 | 普通重置删除安装目录。额外选择彻底清除后再确认，清理可识别的启动片段及模块私有数据。运行中需重启后再次确认 | 模拟验证取消、失败重试、旧备份保护、陌生目录保留。未在用户设备删除数据 |
| CH-INSTALL-009 | 移除当前静态页面未使用的九次语言查询 | 保留中文界面。旧版中英文 IPC 对应能力仍待核对 |
