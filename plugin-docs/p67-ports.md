# P67 旧版功能迁移记录

2026-12-15，Chaos Core 2.0.0，固件 3.101.043。Core 提供入口、连接、安装、恢复和卡片管理。业务随各自的 Cube 发布，字体和图标归入系统美化。UI 使用 Chaos-UI-Components，产品布局参考 [Chaos P67 336×480](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=2-2)。

## 来源与兼容性

源仓库为 [WenHuaYiYang/Chaos-Module](https://github.com/WenHuaYiYang/Chaos-Module/tree/b2dcd6b9315552d5becce52a2181cc322f8f9a51)。本次固定远端 master 的 `b2dcd6b9315552d5becce52a2181cc322f8f9a51`，本地旧开发分支的 `40c99795` 只用于对照。旧仓的默认许可为 AGPL-3.0。项目权利人于 2026-12-12 确认自有代码可按 Apache-2.0 移入新仓。下表列出直接迁入的部分及适配，原出处在各文件头保留。该授权不涵盖第三方代码。没有引入 Canopus、Corona 或 SysPatch 的实现及资源。

| Cube 版本 | 旧仓 supervisor/src 下的直接来源 | 迁入后的行为与边界 |
|---|---|---|
| GyroPointer 0.2.0 · 52c6502 | gyro_pointer/logic.rs、config.rs | 原校准、偏置、停留、触摸消抖、转向和边缘手势。P67 传感器及输入由宿主管理。 |
| FloatingDot 0.4.0 · 71e592c | floating_ball 的 model、pixels、curved 与授权字图 | 三槽九项、原电池图形、三段弧形菜单、四边停靠。长按 450 ms 拖动。常亮 5/10/15 分钟，重复选择关闭。长按亮度条再拖动可逐 nit 调整，当前 SDK 限定 1–1200 nit。 |
| ScreenCapture 0.4.0 · 28f6fbb | capture_format.rs、capture_settings.rs 中的设置结构和解析器 | GIF89a 差分与静帧合并，APNG 全帧。截屏与录屏各自保存目录和格式，灵动点读取同一套偏好。两个媒体目录合并、按类型分页，可预览 PNG/BMP。确认删除后回原列表。 |
| SystemAppearance 0.8.0 | desktop_scale、honeycomb 几何与相机、blur_params 参数校验、经授权的 Chaos 自有应用图标 | 实时、静态共用 V3 参数和六个区域。字体与图标使用同一模块的独立清单和确认页。 |

构建配方 `rust_model` 只接受同一固定仓库内的 Rust 文件，入口仍为 C。P67 宿主表保留既有前缀，偏移 228、232、236 分别为双间隔场景、[字体与图标](theme.md)、[本机健康数据](../firmwares/p67-3.101.043/abi/health.md)。系统美化要求至少 236 字节，健康数据修改要求 240 字节。使用同批次的 Core 和模块。

旧设置由固件目录的 `legacy-settings.toml` 按内置模块分配。激活时先读自身的 `/data/cube/<id>/settings/config.bin`。仅在私有设置缺失时读取对应历史文件，旧文件保持原状。首次修改写入模块私有目录。损坏的旧记录不覆盖新配置。

| 历史文件 | 识别范围 |
|---|---|
| gyro-pointer.cfg | GTP1 至 GTP4 |
| floating-ball.cfg | DOT1、DOT2，兼容已有六字节 Cube 设置 |
| capture.cfg | CAP2、CAP3，旧三字节 Cube 设置的两类存放目录沿用同一个值 |
| blur_v2_params.cfg | BVP1 至 BVP3，BVP3 第 6 项为按钮间隔，第 21 项为背景间隔。兼容 5/24/26/44/58 字节 Cube 配置，当前记录 60 字节。 |
| blur_algo.cfg、blur_regions.cfg、blur_cc_buttons.cfg、blur_launcher_button.cfg、s541-launcher.cfg | 首次迁移旧引擎开关和六区选择，保留 s541 与玻璃互斥关系。关闭重启恢复时不自动恢复模糊。 |

## 模糊和应用列表

- 对 336×480 表盘采样为 84×120，按 V3 的 Q12 四向递推处理。背景调色后双线性放大，按钮先插值到 168×240，再单独调色和裁圆角。实时模式在表盘、可见性和场景变化时刷新背景，可见玻璃按钮可周期采样。默认间隔 500 ms，可调范围 100–5000 ms。移动时暂停，停稳 160 ms 后可恢复。静态模式保存第一次成功采样的原图，调参和开关区域都复用它。
- 对照 Figma 85:89、85:320、85:363、85:416、85:440、85:514。应用列表四张开关卡宽 324、高 106、间隔 8。蜂窝支持双轴拖动、惯性与长按交还系统编辑，最多 128 项。RW6 曲线仅用于已核验的系统三列布局。原生三种排列留在启动器的布局选择条。
- 背景有通知列表、启动器、控制中心和小部件四区，控制中心按钮和启动器按钮独立设置，两个按钮区域默认关闭。启动器按钮开关与「控制按钮样式 → 模糊」联动，沿用原生点击行为。s541 三键按纯图标、图文、列表顺序直接切换官方布局。通知空状态图在内存副本中去黑底。只恢复仍由本模块控制的样式和对象。
- [系统美化使用说明](../modules/Chaos-Module-SystemAppearance/README.md) 记录配置版本、主题槽与第三方来源。旧仓仅用于已授权部分及行为研究，滤镜经三种样本各 41 档半径逐字节核对。旧版使用的 RW7 前景和轮廓没有单独的再分发授权记录。本次按测量尺寸独立绘制界面，构建和 Cargo 包均排除这些既有位图。三种状态的 BGRA 通道平均绝对偏差分别为 1.25、1.26、1.27（满量程 255）。

## 卡片和健康数据

- 在「更多」底部点「编辑」。在第一段长按 340 ms 排序，靠近边缘可滚动。左上角加号把卡片加入主页，右上角减号或拖入「已隐藏」区域将其从更多隐藏。第二段用加号恢复。第三段可拖动快捷入口和资源读数，减号移除主页快捷入口。隐藏不会移除已固定的入口。工具入口和键盘的可见性规则不变。
- 按模块 ID 和读数键将顺序保存在 `/data/chaos/cards.v1`。只有回读验证并发布成功后才改变顺序。停用后不显示对应卡片，重新启用时恢复。
- HealthDataEdit 0.2.0 通过受限 SDK 修改当天本机视图。数字输入后要确认修改，跨日、计步竞争、睡段重叠和格式异常都能阻止写入。睡眠支持 1–12 整小时和 0–100% 深睡，保留当天主睡段结束时刻。详情见[适配证据](../firmwares/p67-3.101.043/abi/health.md)。

## 已验证范围

- 构建使用 `python build.py --target p67-3.101.043 --approve-cube all`。P67 共 19 个 Cube。用 `python tests/verify_artifacts.py p67-3.101.043 --cube-intake` 校验容器，`tests/verify_full_cube_targets.py` 的 `verify("p67-3.101.043")` 核对各份交付文件和固定提交。
- `python tests/run_native_checks.py` 覆盖 C、Rust 与 76 项 Python 测试。卡片与健康的 ARM 回归分别为 `run_card_editor_checks.py`、`run_health_cube_checks.py`，参数与下一条相同。
- `python tests/run_appearance_checks.py <P67-AP> dist/p67-3.101.043/cube-intake` 运行四个模块和 Core 的 ARM 代码，另含主题场景。覆盖网格保护、色值、动态冻结、通知图标回收、弧形菜单、常亮、亮度、触控点默认状态、两套媒体设置、双目录同名文件取消与确认删除。GUI、传感器外围、存储与显示使用模型。
- `python tests/run_official_cube_checks.py <AP> dist/<target>/cube-intake` 验证官方模块及管理器。`python tests/run_surface_firmware_checks.py <P67-AP>` 执行精确 AP 的布局、震动和电量指令。Mirage 先前的 18 模块注册记录对应 `8e647b6`，本轮不沿用该结果。

## P67 实机复测

1. 仅用 3.101.043，安装同一批次的完整 Core 和模块。先从系统三列纯图标布局检查三个 RW6 开关，再试蜂窝拖动、长按编辑、退出及恢复。三种控制按钮样式分别验证。
2. 打开实时模糊，回表盘停两秒。检查启动器、控制中心、通知空状态和小部件。打开控制中心按钮玻璃，单独改变按钮染色和背景间隔。检查滑动卡顿、停稳更新、静态冻结、全透和停用还原。全透仍是实验功能，部分系统自绘子层可能保持不透明。还需检查字体、图标与重启恢复设置。
3. 灵动点测试四侧停靠、亮度、5/10/15 分钟常亮恢复。记录原熄屏时间，异常掉电时可能来不及恢复。触控点先保持手腕静止，再检查方向、漂移、停留确认、实体触摸接管和停用。
4. 测试遮盖截屏、灵动点截屏、PNG/BMP 预览和 GIF/APNG 保存。请只对测试文件执行删除。录屏上限 5 分钟或 16 MiB，APNG 全帧可能先到容量限制。目标帧率、功耗、唤醒和重启恢复尚未实测。
