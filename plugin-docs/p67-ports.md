# P67 旧版功能迁移记录

2026-12-13，Chaos Core 2.0.0，功能基线 `a09110e`，固件 3.101.043。手环入口、启动、安装、连接和生命周期由 Core 提供，四份业务代码分别随各自的 Cube 发布。UI 使用 Chaos-UI-Components，产品布局参考 [Chaos P67 336×480](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=2-2)。

## 来源与兼容性

源仓库为 [WenHuaYiYang/Chaos-Module](https://github.com/WenHuaYiYang/Chaos-Module/tree/b2dcd6b9315552d5becce52a2181cc322f8f9a51)。本次固定远端 master 的 `b2dcd6b9315552d5becce52a2181cc322f8f9a51`，本地旧开发分支的 `40c99795` 只用于对照。旧仓的默认许可为 AGPL-3.0。项目权利人于 2026-12-12 确认自有代码可按 Apache-2.0 移入新仓。下表列出直接迁入的部分及适配，原出处在各文件头保留。该授权不涵盖第三方代码。没有引入 Canopus、Corona 或 SysPatch 的实现及资源。

| Cube 版本 | 旧仓 supervisor/src 下的直接来源 | 迁入后的行为与边界 |
|---|---|---|
| GyroPointer 0.2.0 · 52c6502 | gyro_pointer/logic.rs、config.rs | 原校准、偏置、停留、触摸消抖、转向和边缘手势。P67 传感器及输入由宿主管理。 |
| FloatingDot 0.4.0 · 71e592c | floating_ball 的 model、pixels、curved 与授权字图 | 三槽九项、原电池图形、三段弧形菜单、四边停靠。长按 450 ms 拖动。常亮 5/10/15 分钟，重复选择关闭。长按亮度条再拖动可逐 nit 调整，当前 SDK 限定 1–1200 nit。 |
| ScreenCapture 0.4.0 · 28f6fbb | capture_format.rs、capture_settings.rs 中的设置结构和解析器 | GIF89a 差分与静帧合并，APNG 全帧。截屏与录屏各自保存目录和格式，灵动点读取同一套偏好。两个媒体目录合并、按类型分页，可预览 PNG/BMP。确认删除后回原列表。 |
| SystemAppearance 0.6.0 · 1ea332a | desktop_scale、honeycomb 几何与相机、background_pixels 分批任务、blur_params 参数校验 | 蜂窝与三项 RW6 设置互斥。启动器、控制中心、通知和小部件共用受控表盘快照。按钮和背景各自调色、采样，可按组重置。 |

构建配方 `rust_model` 只接受同一固定仓库内的 Rust 文件，入口仍为 C，使用稳定的 C ABI。P67 的宿主表扩展到 236 字节，第 232 字节偏移处追加[字体与图标接口](theme.md)，第 228 字节偏移处追加双间隔接口，保留旧单间隔接口。N67 继续使用 184 字节宿主。新包应和同一批次的 Core 配套使用。

旧设置由固件目录的 `legacy-settings.toml` 按内置模块分配。激活时先读自身的 `/data/cube/<id>/settings/config.bin`。仅在私有设置缺失时读取对应历史文件，旧文件保持原状。首次修改写入模块私有目录。损坏的旧记录不覆盖新配置。

| 历史文件 | 识别范围 |
|---|---|
| gyro-pointer.cfg | GTP1 至 GTP4 |
| floating-ball.cfg | DOT1、DOT2，兼容已有六字节 Cube 设置 |
| capture.cfg | CAP2、CAP3，旧三字节 Cube 设置的两类存放目录沿用同一个值 |
| blur_v2_params.cfg | BVP1 至 BVP3 共 21 个值。BVP3 第 6 项为按钮间隔，第 21 项为背景间隔。兼容 5/24/26/44 字节 Cube 记录。首次安装不自动开启背景 |

## 实时模糊和应用列表

- 自研滤波用滑动求和与边缘扩展，按横、纵、横、纵四遍处理 84×120 缩略图。采样来自 336×480 表盘，两层同一拍只借一次图，每层按自己的时钟刷新。默认 500 ms，允许 100–5000 ms。移动中暂停，静止 160 ms 后才可恢复。重复画面复用缓存，采集或滤波失败保留上一次有效结果。
- 对照 Figma 85:89、85:320、85:363、85:416、85:440、85:514。应用列表四张开关卡宽 324、高 106、间隔 8。蜂窝支持双轴拖动、惯性与长按交还系统编辑，最多 128 项。RW6 曲线仅用于已核验的系统三列布局。原生三种排列留在启动器的布局选择条。
- 控制按钮有官方、模糊、s541 同款按钮。布局选择条用共享图形，未移入其他固件图标。通知空状态图在内存副本中去黑底，不覆盖原资源。仅恢复仍由本模块控制的样式和对象。
- 同步 Core `05ec8fc` 时，远端未提供 FloatingDot `9d0b5bb` 和 UI `b0e1e97` 对象。当前固定已发布的 FloatingDot `71e592c` 和 UI `f23714a`。后者补齐宽屏与 identity_stack 接口。若原对象发布，需复核差异。

## 已验证范围

- 构建使用 `python build.py --target p67-3.101.043 --approve-cube all`。N67 回归使用 `n67-3.1.190`。加入字体和图标后分别有 20 和 12 个包。运行 `python tests/verify_full_cube_targets.py` 核对精确版本、包摘要和安装资源。
- `python tests/run_native_checks.py` 通过，含 C、Rust 与 74 项 Python 测试。`python modules/Chaos-Module-ScreenCapture/test_encoder.py` 对照 16 组编码图像。
- `python tests/run_appearance_checks.py <P67-AP> dist/p67-3.101.043/cube-intake` 运行四个模块和 Core 的 ARM 代码。覆盖网格保护、色值、动态冻结、通知图标回收、弧形菜单、常亮、亮度、触控点默认状态、两套媒体设置、双目录同名文件取消与确认删除。GUI、传感器外围、存储与显示使用模型。
- `python tests/run_official_cube_checks.py <AP> dist/<target>/cube-intake` 验证官方模块及管理器。`python tests/run_surface_firmware_checks.py <P67-AP>` 执行精确 AP 的布局、震动和电量指令。Mirage 先前的 18 模块注册记录对应 `8e647b6`，本轮不沿用该结果。

## P67 实机复测

1. 仅用 3.101.043，安装同一批次的完整 Core 和模块。先从系统三列纯图标布局检查三个 RW6 开关，再试蜂窝拖动、长按编辑、退出及恢复。三种控制按钮样式分别验证。
2. 打开实时模糊，回表盘停两秒。检查启动器、控制中心、通知空状态和小部件。打开控制中心按钮玻璃，单独改变按钮染色和背景间隔。检查滑动卡顿、停稳更新、静态冻结、全透和停用还原。全透仍是实验功能，部分系统自绘子层可能保持不透明。字体、图标及旧版跨模块开机恢复策略另行验收。
3. 灵动点测试四侧停靠、亮度、5/10/15 分钟常亮恢复。记录原熄屏时间，异常掉电时可能来不及恢复。触控点先保持手腕静止，再检查方向、漂移、停留确认、实体触摸接管和停用。
4. 测试遮盖截屏、灵动点截屏、PNG/BMP 预览和 GIF/APNG 保存。请只对测试文件执行删除。录屏上限 5 分钟或 16 MiB，APNG 全帧可能先到容量限制。目标帧率、功耗、唤醒和重启恢复尚未实测。
