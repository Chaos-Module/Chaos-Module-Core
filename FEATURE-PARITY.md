# 旧 Chaos 功能等效台账

盘点日期：2026-12-04；固定旧版 `WenHuaYiYang/Chaos-Module@b2dcd6b9315552d5becce52a2181cc322f8f9a51`（R-CHAOS）。本台账的范围是该提交的 p67 主线、安装/通信/构建入口及仓库内 RW6 适配线，不以 README 初始清单代替源码盘点。读取 Git 提交对象，不使用有本地改动的工作树网页资源。

## 状态与阅读方法

- 旧版证据等级：`S`＝已找到源码菜单/处理逻辑与静态行为；`E`＝实验实现，未证明可用；`H`＝历史/已移除；`U`＝文档或设计提到，但未确认真实实现；`P`＝明确占位/未接通。所有旧版真机操作、持久化副作用及回收均未由本次复测。
- 新版每项 `N0`＝未实现；验证 `V0`＝仅完成旧版静态盘点，新版主机/ELF/真机均未验证。表中的 `S/N0/V0` 不能解释成旧功能真机通过或新版完成。
- “新仓库”全部为**规划名称**，没有创建、URL 或 gitlink。表中 `DeviceInformation` 表示计划 `Chaos-Module-DeviceInformation`，其他同理；运行 ID 将独立定义。Core、Framework、Platform、Presentation、Installer、Toolchain、ChaosConnect client 是公共基础设施/交付边界，不冒充业务模块仓库。
- SDK 栏均为能力需求，不是已存在的 API。设备栏的 `043` 指精确 p67 3.101.043，所有固件接口仍需新项目核验。
- 默认差异：新版实现为空，没有宣布删除任何旧真实功能；先逐个纵向迁移。未确认/已移除项保留证据与决策，不能算作已迁移。旧文件路径用于研究数据行为，不冻结新版数据格式或未经授权迁移用户配置。
- 证据路径均相对固定旧仓库；可复核：`git -C Research/Chaos-Module show b2dcd6b9315552d5becce52a2181cc322f8f9a51:<路径>`。下文行号对应该提交，后续 Commit 不改变本基线。

## A. 信息、应用、表盘与本机文件

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-INFO-001 | 主页 0 | CPU、存储、内存统计，缺数据/息屏/返回时刷新处理 | procfs 与运行态统计 | 043 系统计数/文件系统 | DeviceInformation / 只读系统统计、UI、周期事件 | S/N0/V0 | `supervisor/src/page/home.rs:76`；`docs/HOME-STATS-FIX-20261116.md` | USAGE 只强调两圆环，源码还有 CPU；数值准确性/开销待真机 |
| CH-INFO-002 | 主页 0 统计下方 | 显示系统上次充电日期及完整天数；无记录/未来时间分别提示 | `persist.charge_timestamp`，只读 | 043 属性、localtime/时钟 | DeviceInformation / 属性读取、日历时间 | S/N0/V0 | `supervisor/src/page/home.rs:14`；`docs/LAST-CHARGE.md` | 不是模块自行记录插线时间；无真机读数 |
| CH-INFO-003 | 关于 18、许可 20/21 | 版本、构建时间、运行固件、作者与第三方许可分页 | 编译元数据、许可文本 | 原生 UI | About / 构建信息、许可展示、UI | S/N0/V0 | `supervisor/src/page/about.rs:111` | 新版必须显示自己的 Apache 及实际第三方声明，不复制旧许可资源 |
| CH-APP-001 | 应用 1 → 详情 29 | 原生/快应用列表、名称/包名/占用详情、启动；条目变化时更新 | 固件注册表、安装目录，详情分拍扫描 | 043 launcher/quickapp/VFS | ApplicationManagement / 枚举、详情、启动、UI | S/N0/V0 | `supervisor/src/page/appmgr.rs:255`、`:428`；`supervisor/src/appmgr/detail.rs` | 源注释仍写“P0 占位”，实际已有处理，不据注释误判未实现 |
| CH-APP-002 | 列表/详情隐藏与显示 | 普通隐藏保留注册记录，维护隐藏位/桌面图标 | `/data/chaos/appmgr_keep.bin`、apps.json | 043 注册链与持久化 | ApplicationManagement / 可见性、事务存储 | S/N0/V0 | `supervisor/src/appmgr/mode.rs`；`docs/APP-MANAGER.md` | 开机可能短暂可见；重新注册后的恢复待验证 |
| CH-APP-003 | 页 1 深度隐藏 | 已隐藏条目移出活动注册清单；切模式迁移；显示失败可要求重启 | `/data/apps.json_hide`、`appmgr_apply.cfg` | 043 注册/quickapp 补建 | ApplicationManagement / 模式迁移、错误与重启状态 | S/N0/V0 | `supervisor/src/appmgr/rewrite.rs`、`registry.rs`；`docs/APP-MANAGER.md` | 不直接沿用旧 JSON 改写代码；验证中断恢复 |
| CH-APP-004 | 批量页 30 | 全选/取消、隐藏/显示选中、确认删除选中，显示选中计数 | 当次选择集合 | 043 应用操作 | ApplicationManagement / 批量操作、确认、进度 | S/N0/V0 | `supervisor/src/page/appmgr.rs:560`；`supervisor/src/appmgr/ops.rs` | 批量失败、保护项、异步完成须逐项验收 |
| CH-APP-005 | 列表/详情排除项 | 切换是否参加批量操作，保存排除名单 | `/data/chaos/appmgr_excl.bin` | 应用稳定包名 | ApplicationManagement / 配置、稳定标识 | S/N0/V0 | `supervisor/src/appmgr/excl.rs`；`page/appmgr.rs:469` | 排除不等于卸载授权；保护行为待真机 |
| CH-APP-006 | 详情卸载 / 批量删除 | 原生确认框后排队卸载，反馈状态；应用消失可返回 | 安装记录及应用文件 | 043 卸载链/VFS | ApplicationManagement / 卸载、确认、错误返回 | S/N0/V0 | `supervisor/src/page/appmgr.rs:474`、`:495`；`supervisor/src/appmgr/ops.rs` | 真实系统副作用、失败回退待验证 |
| CH-APP-007 | 页 1 重新应用隐藏 / 进页自动比对 | 原生应用安装/卸载后重新施加隐藏名单，报告数量 | 隐藏名单与注册表快照 | 043 注册表变动 | ApplicationManagement / 应用变化事件、重应用 | S/N0/V0 | `supervisor/src/page/appmgr.rs:285`；`docs/USAGE.md` | 不影响可见应用的条件须独立确认 |
| CH-WF-001 | 表盘管理 10 → 切换 8 | 枚举内置/市场表盘，显示名称/ID、当前勾选、8项翻页及内置筛选，调用切换和刷新 | 固件表盘目录/节点；运行态筛选 | 043 表盘 API | WatchfaceManagement / 枚举、切换、UI | S/N0/V0 | `supervisor/src/page/watchface.rs:22`、`:61`；`supervisor/src/watchface.rs:163` | 不能把返回0单独当作显示生效 |
| CH-WF-002 | 页 10 摇一摇 → 9 | 启停摇动轮换，选择参与表盘、是否包含内置项 | `/data/chaos/shake.cfg`、`shake-wfaces.cfg` | 043 手势订阅、表盘生命周期 | WatchfaceManagement / 手势、配置、表盘切换 | S/N0/V0 | `supervisor/src/page/watchface.rs:84`；`supervisor/src/watchface.rs:665` | 节点变化/重启参与表保存、资源撤销待验证 |
| CH-WF-003 | USAGE 表盘管理描述 | 文档称可看占用和删除；页10实际只有摇动开关和两个列表入口，切换分支未见删除 | 表盘文件与登记 | 043 删除 API 未确认 | WatchfaceManagement / 待确认枚举与删除能力 | U/N0/V0 | `docs/USAGE.md`；`supervisor/src/page/watchface.rs:128` | 保留需求，不能标成旧版已可删除；RW6 明确删除未接通 |
| CH-FILE-001 | 主页 → 文件 50 | 默认 /data，上级/根目录浏览、刷新、8项分页、目录详情 | 文件系统；运行态路径/页码 | 043 VFS | FileManagement / 限域VFS、UI、目录句柄 | S/N0/V0 | `supervisor/src/page/file_manager.rs`；`supervisor/src/file_manager.rs` | 本机不依赖 ChaosConnect；/dev、/proc、/sys 限制须保持 |
| CH-FILE-002 | 文件详情 51 | 前2KiB文本；二进制前256字节HEX，避免执行文件 | 文件读取缓冲 | 043 VFS；有界文本展示 | FileManagement / 有界读取、文本/HEX展示 | S/N0/V0 | `docs/USAGE.md` 本机文件管理器；`supervisor/src/file_manager.rs` | 设计中的独立图片查看/独立HEX页不等于此提交实现 |
| CH-FILE-003 | 页50新建目录；51重命名/删除 | 名称及路径≤255字节，拒绝斜杠/点/控制字符/覆盖；仅删空目录，根不可删改，弹窗确认 | 目标路径及原生文件操作 | 043 VFS、键盘 | FileManagement / 路径验证、mkdir/rename/remove、确认 | S/N0/V0 | `supervisor/src/file_manager.rs:53`；`supervisor/src/file_path.rs` | 系统权限、短I/O、错误状态及资源释放待真机 |

## B. 系统设置与公共输入

| 旧功能 ID | 旧版入口 | 行为与边界 | 配置 / 数据 | 设备依赖 | 新仓库（规划） / 必要 SDK | 状态 | 证据 | 已知差异 / 待验证 |
|---|---|---|---|---|---|---|---|---|
| CH-DISPLAY-001 | 设置14 → 亮度11 | 当前nit、600/2000预设、手动调节与自动亮度 | 系统亮度状态 | 043 亮度/光感控制 | DisplaySettings / 亮度、安全范围、UI | S/N0/V0 | `supervisor/src/page/settings.rs:76`；`supervisor/src/control_catalog.rs:15` | UI与远程范围需分别核对，不以2000nit证明实测亮度 |
| CH-DISPLAY-002 | 设置自动熄屏秒数 | 数字键盘1–2147483秒，注入后恢复；临时常亮不能写回偏好 | `/data/chaos/dimmer-timeout.cfg` | 043 显示服务、UI owner | DisplaySettings / timeout、校验存储、临时借用 | S/N0/V0 | `docs/SCREEN-SETTINGS.md:4`；`supervisor/src/dimmer_timeout.rs` | 保存失败不应用新值；无设备测试 |
| CH-DISPLAY-003 | 设置关闭遮盖熄屏 | 开启表示禁用palm息屏；本次运行生效，保存失败提示 | `/data/chaos/disable-touch-palm.cfg` | 043 touch_palm | DisplaySettings / 遮盖行为、配置 | S/N0/V0 | `docs/SCREEN-SETTINGS.md:7`；`supervisor/src/touch_palm.rs` | 与遮盖截屏的触发条件有交互，需验收 |
| CH-DISPLAY-004 | 设置屏幕翻转 | 0/180°整屏和触控同步翻转，仅本次运行 | RAM；旧screen-rotation.cfg被忽略 | 043 display/input | DisplaySettings / 显示旋转、输入映射 | S/N0/V0 | `supervisor/src/screen_rotation.rs`；`docs/SCREEN-SETTINGS.md:3` | 不误承诺旋转跨重启保留 |
| CH-HAPTIC-001 | 震动16 / 远程设置 / 灵动点 | 测试震动；系统震动临时启停；RW6强度选项单列后文 | 系统状态，临时mute | 043 haptics | VibrationSettings / 预设震动、mute状态 | S/N0/V0 | `supervisor/src/page/settings.rs:249`；`control_catalog.rs:17`；`docs/FLOATING-BALL.md` | mute重启跟随系统；不假设任意波形/时长 |
| CH-HAPTIC-002 | 震动16 | 列表滑动震动、右滑返回震动两个独立开关，遵守系统mute | `/data/chaos/swipe_vib.cfg` | 043 原生滚动/返回事件 | VibrationSettings / UI事件、配置、资源owner | S/N0/V0 | `supervisor/src/page/settings.rs:229`；`docs/USAGE.md` | 模糊开启时也应生效；回调撤销需验证 |
| CH-TIME-001 | 时间2 / Android目录170 | 滚轮设时；远程本地日历时间写入，错误反馈 | RTC / 系统日历 | 043 时钟/struct tm | DateTimeSettings / 本地日期时间、RTC、滚轮 | S/N0/V0 | `supervisor/src/page/time.rs`；`supervisor/src/time_set.rs`；`control_catalog.rs` | 不推定时区、闹钟联动效果已验证 |
| CH-TIME-002 | 日期3 | 日期滚轮、边界校验与保存 | RTC | 043 日历、UI | DateTimeSettings / 日期校验、RTC | S/N0/V0 | `supervisor/src/page/time.rs`；`supervisor/src/time_set.rs` | 跨月/闰年、取消及系统同步覆盖待验证 |
| CH-CACHE-001 | 缓存12 | 扫描四个cache/log目录，二次点击清理，统计删除/失败/释放量；递归深度有界 | `/data/cache`、`quickapp/cache`、`log`、`offlinelog` | 043 VFS | CacheManagement / 限域遍历、删除、进度 | S/N0/V0 | `supervisor/src/cacheclean.rs:35`、`:102`；`page/settings.rs:161` | 保留两代Chaos截图/录屏及临时文件，不可机械全删日志 |
| CH-CACHE-002 | Android目录181/182 | 刷新资源缓存；重新应用字体与图标 | 资源缓存、当前选择 | 043 资源/字体/图标 | ResourceMaintenance / 缓存刷新、资源重应用 | S/N0/V0 | `supervisor/src/control_catalog.rs:115` | 不能让业务模块互调私有实现；SDK公共资源服务按需求提供 |
| CH-LOG-001 | 设置 → 日志级别44 | 八级独立掩码、只开EMERG；立即生效与保存，注入恢复一次 | `/data/chaos/log-level.cfg` | 043 setlogmask | Diagnostics / 日志掩码、校验存储 | S/N0/V0 | `supervisor/src/page/settings.rs:36`；`supervisor/src/log_level.rs` | 控制系统日志，不是已移除的通用Chaos闪存日志 |
| CH-INPUT-001 | 键盘23及调用页 | 横向英文数字、大小写/空格/退格/清空/保存；中文拼音候选与更多面板；数字专用模式 | RAM输入、离线拼音表；不同用途字节上限 | 043 UI/输入/字体 | Framework公共输入 / 模块使用SDK键盘 | S/N0/V0 | `supervisor/src/keyboard.rs:1`；`docs/KEYBOARD.md` | 文档落后于中文实现；不得复制拼音数据或键盘UI，需独立或兼容许可来源 |
| CH-SYSTEM-001 | 关于修改24 → 版本22 | 系统关于OS版本预设/自定义显示，非刷写固件版本 | 模块版本选择/自定义文本配置 | 043 关于页Hook | SystemCustomization / 安全Hook、文本配置 | S/N0/V0 | `supervisor/src/page/system.rs:38`；`supervisor/src/system_version.rs` | 运行时目标检测不能相信被改写的显示文字 |
| CH-SYSTEM-002 | 页24 → 系统文本25 | 修改系统名称文本，预设或自定义 | 模块文本配置 | 043 原生label与生命周期 | SystemCustomization / 文本Hook、键盘 | S/N0/V0 | `supervisor/src/system_text.rs`；`page/system.rs:103` | 新版独立实现并支持恢复 |
| CH-SYSTEM-003 | 页24 → 设备名称26 | 关于页设备名称预设/自定义 | 模块名称配置 | 043 关于页 | SystemCustomization / 文本Hook、配置 | S/N0/V0 | `supervisor/src/device_name.rs`；`page/system.rs:139` | 与手机蓝牙广播名是不同功能 |
| CH-SYSTEM-004 | 页24 → 型号27 | 关于页型号预设/自定义 | 模块型号配置 | 043 关于页 | SystemCustomization / 文本Hook、配置 | S/N0/V0 | `supervisor/src/device_model.rs`；`page/system.rs:177` | 不改变真实硬件身份 |
| CH-SYSTEM-005 | 实验35 → 蓝牙名63 | 自定义开关、UTF-8名≤31字节、恢复默认；网络worker应用并重启后补发 | `/data/chaos/bt_name.txt` | 043 BR/EDR adapter/worker | BluetoothSettings / 蓝牙名、异步结果、配置 | E/N0/V0 | `supervisor/src/page/btname.rs:125`；`supervisor/src/bt_name.rs` | 系统设备名称可能先广播，几秒后重发；无线效果待真机 |
