# 系统设置与本地终端 Cube（2026-12-12）

五个功能分别维护在 `modules/Chaos-Module-ScreenFlip`、`DateSettings`、
`TimeSettings`、`SystemAbout`、`NSHTerminal` 的真实 Git 子仓库中。
均为 Apache-2.0（NSH终端0.2.1，其余0.2.0），支持 P67/3.101.043 和 N67/3.1.190。
全部页面通过公开 Cube UI 表调用 Chaos-UI-Components；业务源码没有固件地址或私有 LVGL 布局。

## 页面与行为

| 模块 / 旧功能 ID | 设计节点 | 实现 |
|---|---|---|
| ScreenFlip / CH-DISPLAY-004 | 44:1021 | 单张“屏幕翻转”开关，0/180°原生整屏与输入映射；首次修改保存原方向，成功停用恢复；本次运行生效，不写持久设置 |
| DateSettings / CH-TIME-002 | 44:1037 | 当前日期 MM/DD、“设置日期”；共享数字键盘输入四位 MMDD，验证当前年的闰日/月界，保存时保留最新年份和时分秒 |
| TimeSettings / CH-TIME-001 | 44:1063 | 目前时间 HH:MM、“设置时间”；共享数字键盘输入四位 HHMM，24小时制，保留保存时最新日期和秒 |
| SystemAbout / CH-SYSTEM-001..004 | 44:1079/1107/1143/1172/1201 | 设备名称、手环型号、手环系统、OS版本四页预设与自定义，RadioCard 选择，文字键盘，保存失败回退 |
| NSHTerminal / CH-NSH-001 | 85:28 | 固定输出框、五排双列按钮、本地独立 NSH/PTY 会话、键盘命令、回车、Ctrl-C、exit、重开、清屏和分页 |

设计上下文来自 [Chaos Figma](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=44-1021) 的逐层测量。
关于页四张卡宽324、高106、间隔10；日期/时间当前值卡112、操作卡106、间隔10。
终端输出324×263，按钮157×74，x=6/173、纵向间隔7，圆角37。
设计没有展开日期/时间编辑交互，编辑复用现有数字键盘，不声称设计定义了旧版滚轮。
终端输出区设计为空框，按用户实测反馈使用20px字体、按字符宽度估算换行，每页八行；普通NSH横幅和提示符保持完整，宽字按可用宽度换行。

日期和时间只在键盘确认后写 RTC；取消、无效值、键盘不可用均不写入。
RTC适配调用目标固件的原生 UTC 写入和成功后的系统时钟同步。
手机后续校时可能覆盖用户设置。跨时区/DST跳变尚未验收，当前算法按新旧本地字段的秒差更新；不要将其当作完整时区编辑器。

关于预设逐项遵循设计，包括“小米手环10 Pro 陶瓷版”等名称、M2551B1/M2553B1/M9178B13、
Xiaomi Hyper OS/HarmonyOS 和三个设计版本号。首次启用不覆盖原值；只有选择后才安装本 owner 的显示覆盖。
自定义为1–63 UTF-8字节，不允许控制字符。只改变系统关于页，不改变属性、蓝牙名称、硬件型号或加载目标识别。
配置是 `/data/cube/system_about/settings/config.bin`：CAB+版本1、四个选择字节、4×64字节自定义缓冲。
未知/损坏记录显示错误并保留原文件。更新先写私有 config.new，完整写入和关闭成功后 rename；原配置在失败时保持。
这是文件级替换，不承诺未经设备断电测试的持久化保证。
停用恢复原生创建/语言刷新回调；已经显示的原生文字在重新打开关于页后恢复。
P67原生有四个显示槽；N67没有系统品牌字段，因此通过共享 InfoCard 在其原生滚动内容底部补“手环系统”。
2026-12-12已修复原生关于页长文字重叠：共享fit_existing_label按实际换行设置304px宽及明确高度（42px行高+8px底部余量），再按精确AP原生锚点重排后续标题、值和N67尾部菜单；长转短重新计算，不累加位移。N67品牌卡在重排和布局同步后放到尾部菜单之后。真实字体/语言切换仍需设备复核。

终端点击“开始/重开”才启动本地会话，不开启远程访问。返回和进入键盘均保留会话。
命令最多511字节，确认追加换行；取消不发送，队列满保留草稿。TX1024、RX8192，历史8192字节；
溢出给出提示，处理UTF-8分片和基本ANSI CSI，不提供全屏VT编辑器。
输出由“更新输出/最新输出”等操作读取，不自动刷新整个页面。
Core后台线程独占PTY、生成独立NSH任务、复制0/1/2到slave；不会改UI任务标准输入输出。
停用先排队 exit 并返回忙，等真实EOF及waitpid回收后可再次停用；非合作命令不强行释放。
P67使用原生PTY信号。N67原生PTY没有前台信号处理，适配本会话console的前台claim/release回调，
在调度锁内核验当前子任务父PID后发SIGINT，拒绝已复用的PID，不修改全局console。

## 公开 ABI

`sdk/include/cube_plugin.h` 中原92字节 `cube_host_v1` 前缀保持不变；32位ABI1通过size探测可选尾表：

| 表长 | 扩展 |
|---:|---|
| 104 | calendar：get_datetime / set_date / set_time，六个u32日历字段 |
| 112 | display：get_screen_flip / set_screen_flip |
| 128 | settings：read_config / write_config / set_system_about / request_text |
| 144 | terminal：terminal_start / terminal_write / terminal_read / terminal_close |

配置读允许activate及本owner的UI调用，容量1–512，数据不会截断；写仅允许本owner的当前UI事件，
最大512字节，以NOFOLLOW打开末级路径。目录由批准目录表提供，模块不传文件路径。
关于覆盖允许activate/event，Core复制文字，停用按owner清理。
终端读只允许render/event；start/write仅当前UI事件，close允许停用回调。busy=-16、unavailable=-19、
invalid=-22、capacity=-28、queue full=-11；不能把所有-16都解释成需重启。
72字节 `cube_controls_ui_v1` 保持原64字节UI前缀，增加text_panel和action_pair；
公共navigate模式3可离开模块，不授予文件访问能力。页面/队列资源归属由Core管理，业务不保存原生页面句柄。

## 构建与验证

```sh
python3 build.py --all --approve-cube all
.venv-test/bin/python tests/run_native_checks.py
.venv-test/bin/python tests/run_settings_cube_checks.py <exact-AP> dist/<target>/cube-intake
.venv-test/bin/python tests/run_official_cube_checks.py <exact-AP> dist/<target>/cube-intake
.venv-test/bin/python tests/run_calendar_firmware_checks.py <target> <exact-AP>
.venv-test/bin/python tests/run_rotation_firmware_checks.py <target> <exact-AP>
.venv-test/bin/python tests/run_terminal_firmware_checks.py <target> <exact-AP>
```

安装器：`dist/<target>/cube-intake/chaos-installer.bin`。
独立包：`dist/<target>/cube-modules/<id>/<id>.cube`。
两目标主机构建/ELF静态检查、模块C测试、日历/队列Rust测试和ARM组合模型已验证。
ARM组合执行真实Core/Cube指令，GUI、VFS、调度、RTC和PTY端点是明确模型；
原始AP探针另验证RTC dispatcher、旋转写入、NSH constructor/PTY/前台回调约定。
不代表物理屏幕/触控、RTC芯片、信号调度、真实终端命令或长期回收已通过真机验收。
研究接触及精确输入见 [来源记录](settings-provenance.md)；适配ABI证据位于各目标 `abi/`。

本轮子仓库提交：ScreenFlip `fbdf788`、DateSettings `5234c98`、TimeSettings `25675fe`、
SystemAbout `5d76674`、NSHTerminal `48d6963`、Chaos-UI-Components `d807a8e`。
源码改动均本地提交，未向远端推送。正式递归分发前仍须同步对应远端提交。

2026-12-12用户截图修正：设备名称单选卡在共享组件中按行数增高，文字宽236px，所有状态保留右侧选中标记区域；列表按实际高度加10px间隔。模块管理操作文案统一为“删除模块”，确认和清理行为保持。NSH20px字体在P67精确AP核验原生全局样式，N67复用字体工厂并缓存。

原生关于页本轮布局验证：run_about_layout_firmware_checks执行两份原始AP的字段排布指令，核对槽位顺序、相对对齐和组间距；run_settings_cube_checks用真实Core/Cube覆盖长→短→长、语言刷新和重新投递，图形布局仍为明确模型。

2026-12-12实机反馈修正：原生系统关于页按304px字符宽度排版，不使用单选卡
按空格断行的规则。“小米手环10 Pro 陶瓷版”和11 Pro陶瓷版的第二行只显示“版”。
保存与发布仍使用完整原文。短值恢复一行高度，后续字段跟随高度重新排布。

N67删除错误的Lua旋转处理器调用，改为更新已核验的驱动旋转位、失效现有根对象，
再调用driver+0x44更新回调。原始AP探针验证回调参数和两个方向，Core/Cube探针
覆盖启用与停用恢复。物理显示和触控验收仍需更新安装包后进行。

本轮验证通过 `python3 build.py --all --approve-cube all`，两款均包含11份批准包。
`run_native_checks.py`通过（含66项Python检查）；N67精确AP旋转探针通过；
两款`run_settings_cube_checks.py`通过，明确断言原生名称末行“版”、短值恢复、
语言刷新及重载。N67明确断言开启与停用各一次driver更新回调及driver参数。
两款`verify_artifacts.py --cube-intake`静态产物检查通过。真实GUI绘制与设备稳定性
仍待实机验收，以上ARM检查使用明确建模的GUI/硬件/文件系统边界。
