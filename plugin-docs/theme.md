# 小米手环 10 Pro 的字体与图标

适配 P67 3.101.043。字体、桌面图标和 Chaos 自身图标统一由系统美化 0.8.0 提供。全量安装器只需一个 `system_appearance.cube`。用户资源单独投递，沿用已有槽位。

## 使用

- 「工具 → 更多 → 系统美化」中选择「更换字体」或「更换图标」。点官方项还原。再次点击已选的自定义项进入删除确认页，左上角返回或右滑可取消。
- 首页右上角的「更多 → 应用图标」控制 Chaos 自身图标。可选原版、动态、暗色土豆、暗色图标。全新安装默认原版，升级保留已有选择。关闭系统美化后隐藏此入口。
- 「重启后设置」分别控制恢复图标、字体和模糊。下次模块激活时读取。运动专用字形保持官方设置。字体子集可能缺字。
- 通过表盘渠道传入新版资源包，打开对应表盘点「安装」。完成后重新进入选择页。每类最多 8 个槽位。同名或满槽时保留原文件。更换同名资源前，先确认删除旧包。

### ChaosConnect 直传

新版安卓同步器可以在 ChaosConnect 的“系统美化包”权限获得授权后直接发送字体或图标包。Core 使用独立的 0x60–0x66 投递事务，逐文件检查名称、长度、CRC 和字体/图标内容，完成后将私有暂存目录移动到固定槽位并原子更新 `index.txt`。传输中断或权限撤销会清理暂存内容，旧索引和正在使用的包不会被半包覆盖。手机只选择包名和内容，不能指定手环路径。

字体替换在同一 UI tick 中准备全部已发现的 MiSans 字体面并一起更新。快应用后创建的文字会在后续 UI tick 复用同一字体族，不再按字号分批替换。实体手环上的首屏是否完全无可见旧字形仍需复测。

## 旧版投递包

- 直投旧字体前先启用系统美化并切回「官方字体」。旧脚本会在发送槽位请求前写入文件，可能覆盖同名资源。存在正在使用的自定义字体时，兼容接口拒绝首次握手。若已有其他服务占用设备名，使用下面的新版投递方式。
- 旧图标包沿用 CIPK 和旧目录。安装完重新进入「更换图标」，按包内短名选择。文件名可能与短名不同。
- 推荐保留原始文件，并把下方命令的输出写入新路径。打包器只从符合格式的单样式旧容器中取出 `_lua/fontpack/font.ttf` 或 `_lua/iconpack/pack.bin`，检查资源边界、类型和内容。新版表盘只含本项目投递脚本和校验后的数据，不运行或转发旧脚本和 KO。只使用来源可信且有权安装的资源。

## 构建

需要 Python、Pillow、fontTools。Lua 集成测试另需 lupa。将 $ap 指向 3.101.043 的 vela_ap.bin。

~~~powershell
py -3.14 -X utf8 build.py --target p67-3.101.043 --approve-cube all
py -3.14 -X utf8 -m toolchain.theme_pack font 文楷 path/to/font.ttf dist/font.bin
py -3.14 -X utf8 -m toolchain.theme_pack icons MyIcons path/to/icons dist/icons.bin --cipk dist/icons.cipk
py -3.14 -X utf8 -m toolchain.theme_pack icons Legacy path/to/legacy.cipk dist/legacy.bin
py -3.14 -X utf8 -m toolchain.theme_pack font 自定义 path/to/old-font.bin dist/new-font.bin
py -3.14 -X utf8 -m toolchain.theme_pack icons MyIcons path/to/old-icons.bin dist/new-icons.bin
py -3.14 -X utf8 tests/run_theme_delivery_checks.py path/to/old-font.bin path/to/old-icons.bin
py -3.14 -X utf8 tests/run_theme_firmware_checks.py $ap
py -3.14 -X utf8 tests/run_appearance_checks.py $ap dist/p67-3.101.043/cube-intake theme
~~~

短名最多 12 个 UTF-8 字节，图标包使用 ASCII。支持单字体 TTF/OTF。图标目录为单层，可放置 alarm.png、settings.gif、原生 .bin 和带静态封面的 settings_anim.bin。打包器保留 GIF 时序，生成 96×96 DGF1、CIA1 索引和 CIPK。传统静态包可省略动画索引。系统界面使用原生静态图。文件名见[映射表](../core/src/platform/p67_display/theme/mapping.rs)。资源安装器使用独立表盘 ID，分块回读校验后提交清单。

## 实现与来源

- P67 宿主表的 236 字节前缀提供主题服务，按精确目标的内置审批表分配角色。设置模块通过公共接口查询并跳转。确认页复用共享组件、左右转场、单次点击许可和清单复核。资源类型、槽位或名称变化都需要重新确认。
- 保留 /data/chaos/font/st1.ttf 到 st8.ttf 和 /data/chaos/icons/01 到 08。两类 index.txt 各 8 行，每行 16 字节。新设置写入带校验的 /data/chaos/theme.v2。首次运行兼容 CBR1、AIC2。重新进页发现新资源。为原字体表盘保留本地 `/dev/chaos` 的 192 字节状态和单一 16 字节字体槽请求，仅受理 UI 线程和有效槽号。校验实际清单与 SFNT 表目录后回执。停用后拒绝请求，不提供其他旧命令。
- 字体后端只替换匹配的 MiSans 包装对象，保留原始记录和回退指针。停用时先还原再释放。图标映射到当前原生图片对象，保留原注册表。固件自绘和无法识别的图像保持原样。
- 对照[旧仓 b2dcd6b9](https://github.com/WenHuaYiYang/Chaos-Module/tree/b2dcd6b9315552d5becce52a2181cc322f8f9a51)。经权利人授权，旧项目自有的 DGF1 解码器、文件名映射、GIF/CIPK 工具、Chaos 静态和动态素材按 Apache-2.0 迁入。来源详见文件头和系统美化仓库 README 中的原素材提交。对照字体管理器、目录格式与交互后实现新适配层。未引入 Corona 或 Canopus 源码。用户资源沿用各自许可。
- [P67 设计稿](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=85-89) 对应 85:89、85:168、85:250、85:274、85:296、87:614、2:80。受固件字号限制，确认文字用共享 MiSans 28，较长的 ASCII 名称用 24，与稿件的 30 有差异。

## 验证边界

- ARM 模型验证登记与释放顺序、运动字体排除、确认与取消、清单变化、动画可见性、偏好位、旧字体短读、重复帧、截断字体及停用。主机测试解析新生成的表盘并执行其中的 Lua，覆盖回读、失败回滚、同名与满槽。
- P67 3.101.043 隔离 Mirage 用表盘测试入口运行两份旧包原有的 Lua 和资源。先投递图标，再在同一实例投递字体。两者同时启用后，重启并再次加载 Core，主页数字字形、原生启动器图标及两个选择页均恢复。控制中心也可显示线性图标。切回官方后，停机从测试 NAND 回读，两类资源仍与原文件逐字节一致，字体 1/1，图标 56/56。未提交用户资源。
- 以上验证覆盖本地投递和设备端应用。手机蓝牙传输、实体手环持久化、长时间运行和异常掉电仍待实测。
