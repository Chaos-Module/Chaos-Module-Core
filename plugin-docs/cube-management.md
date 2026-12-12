# Cube 插件管理

标准 Core 首页右上角「更多 → 模块管理」列出**已有部署**的模块。点击模块进入详情，用「开启」开关启停。
关闭只停用回调并保留已校验的部署，同一开关可以直接再次开启，不需要手机重投。
「删除模块」使用共享的 Figma 40:423 删除页：右上垃圾桶按钮确认，页头返回取消；
删除成功后模块**从列表消失**，不留占位行，重新投递包才会再次出现。
资源监测没有独立页面，它在启用时向主页注册卡片，停用后移除。页面和控件统一使用 Chaos-UI-Components。

## 全量编译与安装

```sh
python3 build.py --all --approve-cube all
```

按固件分别生成两份安装包：

- `dist/p67-3.101.043/cube-intake/chaos-installer.bin`
- `dist/n67-3.1.190/cube-intake/chaos-installer.bin`

安装器包含 Core、界面资源，以及 `--approve-cube all` 选中的模块包：每个包以
`cube-<id>.cube` 写进本次构建的不可变资源目录 `/data/chaos/assets/<指纹>/`，
参与资源目录指纹、安装器载荷校验和回读。安装并加载 Core 后，后台校验该副本（整包长度与
SHA-256、原生映像、目标与 ABI）并落成部署，再在 UI 线程激活，首次安装默认启用。
`dist/<target>/cube-intake/*.cube` 是同一份设备就绪包，也可由手机投递替换。
组件库始终链接进 Core，不是可停用的业务模块。
`--all` 单独使用仍只构建各目标的空兼容目录 Core；`--approve-cube all` 选择兼容业务包。
只构建一个目标可用 `python3 build.py --target p67-3.101.043 --approve-cube all`。

## 启用状态与文件

模块状态由 worker 维护并发布到 `cube.status`：`disabled`（无有效部署）、`inactive_with_files`
（已投递未启用）、`working`、`active`、`cleanup_pending`、`restart_required`。

每个模块在 `/data/cube/<id>/enabled` 保存单字节 `1`（开启）或 `0`（关闭），由 worker
通过临时文件和重命名写入。没有该文件时随包模块默认启用，外部登记包默认不启用；关闭与删除
写入 `0`，成功启用写入 `1`，因此关闭后重启 Core 或重装安装器仍保持关闭。无效内容只阻止
自动启用，手环开关仍可手动操作。

手环开关只在内存中置位，文件与加载操作仍由 worker 执行：

- 关闭：在 UI 所属线程停用回调，保留 `/data/cube/<id>/package.cube`、摘要命名的原生映像和资源，
  并写入偏好 `0`。状态回到 `inactive_with_files`，再次开启时复用同一部署。
- 删除部署：在 Figma 40:423 删除页确认后停用并移除上述部署文件与资源，保留 `/data/cube/<id>/settings`
  和业务数据，写入偏好 `0`；状态回到 `disabled` 后模块从列表移除，不再显示占位行。
  删除失败显示「正在回收部署空间」，可重试（此时模块仍在列表中）。
- 列表只包含有部署的模块。`disabled` 的模块不显示；重新投递 `.cube`（或手机编号请求）部署成功后
  才重新出现。随包模块在 Core 升级导致摘要不符时，启动会自动从
  `/data/chaos/assets/<指纹>/cube-<id>.cube` 重新执行同一套归档、映像、目标及 ABI 检查后落成部署，
  Core 不会静默接受摘要不符的旧包。

模块数据位于 `/data/cube/<id>/`。具体目录和包摘要见 `build-report.json` 的
`core_asset_directory` 与 `cube_intake.packages`（含 `bundled_asset`、`default_enabled`）。
运行中的机器码保留到重启，同版本重新启用可复用驻留记录；这不代表支持任意版本热替换或安全沙箱。

遮盖熄屏只有一页开关，入口与文件管理同处「工具」页。开关值由 Core 的 host 扩展
`get_touch_palm / set_touch_palm` 读写：

- p67 3.101.043：写屏幕服务 `0x2013_F43A`（+0xD2）后调 `0x0CA7_14B4`。
- n67 3.1.190：读取配置态 `0x200B5BD0`+0xD2，调用原生设置接口
  `0x0C44BAB4` 更新 `persist.screen.touch_palm`，再调用 `0x0C44B98C(1)`
  重新计算有效设置。双击亮屏、滑动亮屏及会话临时覆盖由固件管理。
  旧版误用的 +0x328 实际是双击亮屏有效态；新版恢复时依据固件配置纠正它，
  不强制改变用户的双击/滑动亮屏偏好。证据见目标 `abi/touch_palm.md`。

兼容配置保存在 `/data/chaos/disable-touch-palm.cfg`，由 worker 落盘，启动时恢复一次；
没有配置文件时不碰固件默认值。N67 的原生 palm 属性同时由固件持久化。

没有新增 N67 开机自启动；N67 需要先加载 Core。

## 从平铺目录升级

部署文件与模块配置共用 `/data/cube/<id>/`。其中 `package.cube` 是归档，P67 映像为
`<SHA-256>.ko`，N67 映像为 `<SHA-256>.n67b`。`enabled`、`state` 和 `load.state`
分别保存开关、投递状态和加载回执。配置与资源仍位于 `settings/` 和 `resources/`。

首次运行按批准 ID 迁移旧开关和部署。开关迁移失败时暂停该模块并重试，避免把关闭误判成首次安装。
归档须匹配本次批准摘要或同目标上一版目录中的摘要。旧目录只用于识别归属，不能授权加载。
历史映像仅在 ID、目标扩展名及文件内容摘要均匹配且目标不存在时移入对应目录。
不认识的文件和冲突项保留原处。历史映像仅归档，不参与运行或自动清理。
删除模块清理当前部署，不清除配置和这些历史备份。

`/data/chaos/` 仍保留 Core、安装器资源、全局目录和状态快照。ChaosConnect
沿用原有 `.incoming`、`.load`、`.stop` 以及 `.load.state` 协议路径，最后一项
由 Core 映射至私有目录。直接读取设备文件系统的工具应使用构建报告的实际路径。

## 手机投递与编号请求

同步器把 `.cube` 上传到临时路径，再重命名为 `cube-<id>.incoming`；worker 核对整包长度与
SHA-256，写入 `/data/cube/<id>/package.cube` 和摘要命名的原生映像，`/data/cube/<id>/state` 为 `verified`
表示接收成功。`cube-<id>.load` 请求启用的回执是 `active`；带编号请求写回
`<编号> <结果>`，完成后消费请求。编号 `stop` 是清理语义：先停用回调再删除部署文件，
回执 `disabled`（清理出错时为 `disabled_cleanup_pending`）。手环开关关闭不写文件，
也不覆盖手机编号回执；状态以 `cube.status` 快照为准。

`--approve-cube FILE` 只登记显式外部包，不随安装器打包，首次使用需要手机投递；投递后即可在
管理详情反复开关，删除部署后需要再次投递。没有有效部署时外部包启用返回 `delivery_required`。
不能直接导入未在当前构建兼容目录登记的包。旧 `.elf` / `.chaos-module` 目录属于 `--p2-probe`，
不是标准 Cube 管理目录。

## 验证范围

`tests/run_official_cube_checks.py <AP> dist/<target>/cube-intake` 执行实际 Core 与业务模块
ARM 指令，验证投递接收、模块卡片、管理路由、详情开关关闭后仍可再次开启、删除部署的
确认与清理重试、无法停用时的重试提示、随包副本重新部署以及手机编号回执。VFS、GUI、调度为模型。
`tests/run_p67_cube_intake_checks.py <AP> dist/<target>/cube-intake` 另验证摘要不符或缺失时
报告真实状态、清理重试和重新投递。安装器内 `cube-<id>.cube` 资产、资源目录指纹、载荷校验与
`default_enabled` 由 `tests/verify_artifacts.py` 逐项比对。遮盖熄屏在
`run_official_cube_checks.py` 中验证两个目标的工具页入口、开关翻转、palm 字节与配置写入；
`run_n67_touch_palm_checks.py <AP>` 另执行精确 AP 的原生 setter/refresh，验证唤醒开关不被修改、原生属性键、重复策略刷新、旧版有效态修复和会话覆盖（属性存储、IPC 与硬件仍为模型）。安装器载荷通过
`tests/verify_artifacts.py <target> --cube-intake` 与
`lua tests/loader_updates.lua dist/<target>/cube-intake` 检查。真机、断电恢复和长期运行待验收。


2026-12-10：标准Core默认打包并启用键盘Cube（普通`--all`亦包含）；完整命令和宿主76字节输入尾表见[键盘](keyboard.md)。有页面且已启用的模块详情新增通用“进入模块”卡片。输入Provider的页面只从管理页进入，不出现在主页/工具更多。


### 2026-12-11：N67 全模块同时启用

N67 只有 8 个 MPU 区域，固件和 Core 已占用部分。旧版每个原生模块单独占一个区域，
因此第 4 个及后续模块可能在启用后回到“已投递，未启用”，回执 `load_failed`。
加载器现在将独立校验、独立重定位的映像放入自己持有的 32 字节对齐内存片段，
小映像共享 64 KiB 分配；较大映像单独申请足够的空间。只映射自身实际持有的分配，
每个新映像发布前刷新缓存，失败回收未发布片段，不修改其他 MPU 区域。
六个当前官方模块合计使用两个模块区域，停用/重新启用仍复用驻留映像。
容量或硬件区域真正耗尽时继续拒绝加载；驻留机器码仍保留到重启。

## 2026-12-12 详情页设计复核

对应 Figma 130:934 的二级页面。列表和详情的标题均为“模块管理”。灰色“开启”卡106高，
名称与真实状态/版本信息卡至少112高；蓝色#2478F5“进入插件页面”和红色#F52427“删除模块”均106高，
卡宽324、x6、圆角36、间距8。后台处理状态会禁用重复操作；没有可进入页面的服务模块不显示进入卡。
“删除模块”沿用用户明确指定文案；仍进入原删除确认，不直接删除。列表入口仍为“模块管理”。
版本来自构建时已验证CBM1的同一批准目录，不采用设计的示例名称/版本。
设计原型信息卡连接ChaosConnect，与现有Cube详情无对应业务关系，本次保持信息只读和原启停/删除语义。
任意卡片背景通过组件库card_with_background/action_card_with_background设置，不在页面重写控件。
两目标ARM模型检查位置/颜色/高度、版本、进入独立页面、启停及删除流程，真实外观仍需设备复核。
