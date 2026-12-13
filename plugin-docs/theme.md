# 小米手环 10 Pro 的字体与图标

适配 P67 3.101.043。全量安装器内含系统美化、字体管理、图标管理三个独立 Cube 和 Chaos 自身图标。用户字体、桌面图标包单独安装，沿用已有槽位。N67 保留原来的 12 个模块。

## 使用

- 「工具 → 更多 → 系统美化」中选择「更换字体」或「更换图标」。点官方项还原。再次点击已选的自定义项进入删除确认页，左上角返回或右滑可取消。
- 首页右上角的「更多 → 应用图标」控制 Chaos 自身图标。可选原版、动态、暗色土豆、暗色图标。默认动态。关闭图标模块后隐藏此入口。
- 「重启后设置」分别控制恢复图标、字体和模糊。下次模块激活时读取。运动专用字形保持官方设置。字体子集可能缺字。
- 通过表盘渠道传入资源包，打开对应表盘点「安装」。完成后重新进入选择页。每类最多 8 个槽位。同名或满槽时保留原文件。更换同名资源前，先确认删除旧包。

## 构建

需要 Python、Pillow、fontTools。Lua 集成测试另需 lupa。将 $ap 指向 3.101.043 的 vela_ap.bin。

~~~powershell
py -3.14 -X utf8 build.py --target p67-3.101.043 --approve-cube all
py -3.14 -X utf8 -m toolchain.theme_pack font 文楷 path/to/font.ttf dist/font.bin
py -3.14 -X utf8 -m toolchain.theme_pack icons MyIcons path/to/icons dist/icons.bin --cipk dist/icons.cipk
py -3.14 -X utf8 -m toolchain.theme_pack icons Legacy path/to/legacy.cipk dist/legacy.bin
py -3.14 -X utf8 tests/run_theme_delivery_checks.py path/to/font.ttf
py -3.14 -X utf8 tests/run_theme_firmware_checks.py $ap
py -3.14 -X utf8 tests/run_appearance_checks.py $ap dist/p67-3.101.043/cube-intake theme
~~~

短名最多 12 个 UTF-8 字节，图标包使用 ASCII。支持单字体 TTF/OTF。图标目录为单层，可放置 alarm.png、settings.gif、原生 .bin 和带静态封面的 settings_anim.bin。打包器保留 GIF 时序，生成 96×96 DGF1、CIA1 索引和 CIPK。传统静态包可省略动画索引。系统界面使用原生静态图。文件名见[映射表](../core/src/platform/p67_display/theme/mapping.rs)。资源安装器使用独立表盘 ID，分块回读校验后提交清单。

## 实现与来源

- 236 字节 P67 宿主表追加主题服务，按精确目标的内置审批表分配角色。设置模块通过公共接口查询并跳转。确认页复用共享组件、左右转场、单次点击许可和清单复核。
- 保留 /data/chaos/font/st1.ttf 到 st8.ttf 和 /data/chaos/icons/01 到 08。两类 index.txt 各 8 行，每行 16 字节。新设置写入带校验的 /data/chaos/theme.v2。首次运行兼容 CBR1、AIC2。重新进页发现新资源，旧版设备 IPC 没有移入新版。
- 字体后端只替换匹配的 MiSans 包装对象，保留原始记录和回退指针。停用时先还原再释放。图标映射到当前原生图片对象，保留原注册表。固件自绘和无法识别的图像保持原样。
- 对照[旧仓 b2dcd6b9](https://github.com/WenHuaYiYang/Chaos-Module/tree/b2dcd6b9315552d5becce52a2181cc322f8f9a51)。经权利人授权，旧项目自有的 DGF1 解码器、文件名映射、GIF/CIPK 工具、Chaos 静态和动态素材按 Apache-2.0 迁入。来源详见文件头及 IconManagement 仓库。对照字体管理器、目录格式与交互后实现新适配层。未引入 Corona 或 Canopus 源码。用户资源沿用各自许可。
- [P67 设计稿](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=85-89) 对应 85:89、85:168、85:250、85:274、85:296、87:614、2:80。受固件字号限制，确认文字用共享 MiSans 28，较长的 ASCII 名称用 24，与稿件的 30 有差异。

## 验证边界

ARM 模型验证登记和释放顺序、运动字体排除、确认与取消、清单变化、图标主题、动画解码、可见性和偏好位。主机执行独立安装器 Lua，模拟界面和 Vela 文件操作。Mirage P67 验证真实模块注册、文楷切换与重启恢复、动态 Chaos 图标、系统设置图标动画和切回官方样式。测试资源通过虚拟机文件系统放入空槽。实体手环安装、全部系统图标、长期内存及断电恢复待验收。
