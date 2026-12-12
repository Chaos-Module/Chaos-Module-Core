# P67 旧版功能迁移记录

2026-12-12，Chaos Core `8e647b6`，固件 3.101.043。手环入口、启动、安装、连接和生命周期由 Core 提供，四份业务代码分别随各自的 Cube 发布。UI 使用 Chaos-UI-Components，产品布局参考 [Chaos P67 336×480](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=2-2)。

## 来源与兼容性

源仓库为 [WenHuaYiYang/Chaos-Module](https://github.com/WenHuaYiYang/Chaos-Module/tree/b2dcd6b9315552d5becce52a2181cc322f8f9a51)。本次固定远端 master 的 `b2dcd6b9315552d5becce52a2181cc322f8f9a51`，本地旧开发分支的 `40c99795` 只用于对照。旧仓的默认许可为 AGPL-3.0。项目权利人于 2026-12-12 确认自有代码可按 Apache-2.0 移入新仓。下表列出直接迁入的部分及适配，原出处在各文件头保留。该授权不涵盖第三方代码。没有引入 Canopus、Corona 或 SysPatch 的实现及资源。

| Cube 版本 | 旧仓 supervisor/src 下的直接来源 | 迁入后的行为与边界 |
|---|---|---|
| GyroPointer 0.2.0 | gyro_pointer/logic.rs、config.rs | 原校准、偏置、停留、触摸消抖、转向和边缘手势。P67 传感器及输入由宿主管理。 |
| FloatingDot 0.3.0 | floating_ball/model.rs | 原槽位交换、停靠边和千分位定位。长按 450 ms 拖动，松手保存。保存失败回到旧位置。宿主使用共享按钮显示三个快捷位。 |
| ScreenCapture 0.3.0 | capture_format.rs、capture_settings.rs 中的设置结构和解析器 | GIF89a、调色板、LZW、变化矩形、旧媒体命名识别。相同画面合并延时。BMP、PNG、APNG 仍走 Cube 编码器。静态图可预览。 |
| SystemAppearance 0.3.0 | background_pixels.rs 的 BlurJob、blur_params.rs 的参数范围和解析器 | 调整了采样半径，使用旧版分两轮横纵处理。只处理启动器背景，提供强度、亮度、不透明度、饱和度、对比度、RGB、染色比例和采集间隔。 |

构建配方 `rust_model` 只接受同一固定仓库内的 Rust 文件，入口仍为 C，使用稳定的 C ABI。P67 的宿主表扩展到 208 字节，旧前缀保留。N67 不开放这些入口。新包应和同一批次的 Core 配套使用。

旧设置由固件目录的 `legacy-settings.toml` 按内置模块分配。激活时先读自身的 `/data/cube/<id>/settings/config.bin`。仅在私有设置缺失时读取对应历史文件，旧文件保持原状。首次修改写入模块私有目录。损坏的旧记录不覆盖新配置。

| 历史文件 | 识别范围 |
|---|---|
| gyro-pointer.cfg | GTP1 至 GTP4 |
| floating-ball.cfg | DOT1、DOT2，兼容已有六字节 Cube 设置 |
| capture.cfg | CAP2、CAP3，旧三字节 Cube 设置的两类存放目录沿用同一个值 |
| blur_v2_params.cfg | BVP1 至 BVP3，仅导入背景参数，首次安装不自动开启背景 |

## 验证记录与复测

- 构建命令为 `python build.py --target p67-3.101.043 --approve-cube all`。N67 回归使用 `n67-3.1.190`。分别有 18 和 12 个包。两目标均通过 `python tests/verify_full_cube_targets.py` 的精确版本、包摘要和安装资源核对。
- `python tests/run_native_checks.py` 通过，含 C 与 Rust 混合测试和 69 项 Python 测试。图片测试包括 336×480 的 BMP、PNG 预览，以及 GIF 合帧和 APNG 帧数。另运行 `python modules/Chaos-Module-ScreenCapture/test_encoder.py` 做 16 组图像对照。
- `python tests/run_surface_firmware_checks.py <P67-AP>` 执行指定摘要 AP 的布局、震动和电量指令。存储和刷新边界用模型代替。另通过 `python tests/verify_artifacts.py p67-3.101.043 --cube-intake` 和 `python tests/run_official_cube_checks.py <P67-AP> dist/p67-3.101.043/cube-intake`。部分安装器页面缺少本地参考图，未做逐像素比对。
- Mirage P67 已核对 Core、43 份资源及原生应用注册状态。目录中 18 个模块均为 active。这只覆盖部署和加载。未验收真机。请先在启动器切三种布局，启用背景后返回表盘停留两秒，再打开应用列表，最后停用模块检查恢复。随后测长按四边吸附、重新启用、方向、实体触摸接管、遮盖截屏、两种录屏及文件预览、删除确认。

## 后续顺序

1. 完成 CH-BEAUTY-001 至 007 的多区域、按钮、透明层、通知资源与恢复，核实 CH-LAUNCH-001 至 003 的网格、蜂窝和布局按钮。现有启动器背景仅在表盘可见时复采，未确认实机图层顺序和流畅度。
2. CH-FLOAT-002/003 补原版弧形交互、逐级亮度及 10、15 分钟常亮。当前常亮暂存用户超时值，关闭、息屏或 5 分钟到期尝试恢复，异常掉电前可能来不及恢复。CH-POINTER-001 需验证佩戴方向与漂移。CH-CAP-001 至 004 需验证遮盖取帧、录屏实测速率、空间不足和预览。录屏以 5 分钟或 16 MiB 中先到者为限，APNG 全帧写入可能很快到达上限。
3. 后续依旧版台账逐项核对 CH-FONT-001 至 003、CH-ICON-001 至 005、CH-APP-001 至 007、CH-WF-001 至 003。字体、图标、应用和表盘按各自功能仓实现。
4. 继续核对设备信息、震动、缓存和日志、系统设置、快应用、网络和连接、安装升级恢复。旧实验、历史入口、其他机型和已废弃 .chx 单独标注，不计入 P67 已完成功能。
