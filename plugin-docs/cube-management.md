# Cube 插件管理

标准 Core 首页右上角「更多 → 模块管理」管理当前构建已校验的全部模块，未部署或未启用的模块也在列表。
点击模块进入详情，用「开启」开关启停。关闭只停用回调并保留已校验的部署，同一开关可以直接再次开启，
不需要手机重投；「删除部署文件，释放空间」是独立动作，需二次确认后才移除部署文件。
资源监测没有独立页面，它在启用时向主页注册卡片，停用后移除。页面和控件统一使用 Chaos-UI-Components。

## 全量编译与安装

```sh
python3 build.py --all --approve-cube all
```

按固件分别生成两份安装包：

- `dist/p67-3.101.043/cube-intake/chaos-installer.bin`
- `dist/n67-3.1.190/cube-intake/chaos-installer.bin`

安装器包含 Core 与界面资源，`dist/<target>/cube-intake/*.cube` 是本次构建批准的模块包，
由手机投递到设备（见下文）。安装并加载 Core 后，后台校验投递的整包并装载模块，再在 UI 线程激活。
组件库始终链接进 Core，不是可停用的业务模块。
`--all` 单独使用仍只构建各目标的空兼容目录 Core；`--approve-cube all` 选择兼容业务包。
只构建一个目标可用 `python3 build.py --target p67-3.101.043 --approve-cube all`。

## 启用状态与文件

模块状态由 worker 维护并发布到 `cube.status`：`disabled`（无有效部署）、`inactive_with_files`
（已投递未启用）、`working`、`active`、`cleanup_pending`、`restart_required`。

手环开关只在内存中置位，文件与加载操作仍由 worker 执行：

- 关闭：在 UI 所属线程停用回调，保留 `/data/chaos/cube-<id>.cube`、摘要命名的原生映像和资源。
  状态回到 `inactive_with_files`，再次开启时复用同一部署，仍经过完整归档、映像、目标及 ABI 检查。
- 删除部署：确认后停用并移除上面这些部署文件与资源，保留 `/data/cube/<id>/settings` 和业务数据，
  状态回到 `disabled`，此后需要手机再次投递。删除失败显示「正在回收部署空间」，可重试。
- 部署缺失，或残留包摘要已不在当前批准目录中时，详情不显示开关，只提示「未部署，可由手机投递」，
  Core 不会静默接受摘要不符的旧包。

模块数据位于 `/data/cube/<id>/`。具体目录和包摘要见 `build-report.json` 的
`core_asset_directory` 与 `cube_intake.packages`。运行中的机器码保留到重启，同版本重新启用
可复用驻留记录；这不代表支持任意版本热替换或安全沙箱。

遮盖熄屏只有一页开关，入口与文件管理同处「工具」页。开关值由 Core 的 host 扩展
`get_touch_palm / set_touch_palm` 读写，两个目标都只改 RAM、不写 persist 属性：

- p67 3.101.043：写屏幕服务 `0x2013_F43A`（+0xD2）后调 `0x0CA7_14B4`。
- n67 3.1.190：读屏幕状态 `0x200B5BD0`+0x328，交给固件的 `0x0C44B8EC` 与 touch_attr
  一起应用；这是 `screen_session_set_touch_palm` 最终到达的同一个函数，不创建屏幕会话。

配置保存在 `/data/chaos/disable-touch-palm.cfg`，由 worker 落盘，启动时恢复一次；
没有配置文件时不碰固件默认值。

没有新增 N67 开机自启动；N67 需要先加载 Core。

## 手机投递与编号请求

同步器把 `.cube` 上传到临时路径，再重命名为 `cube-<id>.incoming`；worker 核对整包长度与
SHA-256，写入 `/data/chaos/cube-<id>.cube` 和摘要命名的原生映像，`cube-<id>.state` 为 `verified`
表示接收成功。`cube-<id>.load` 请求启用的回执是 `active`；带编号请求写回
`<编号> <结果>`，完成后消费请求。编号 `stop` 是清理语义：先停用回调再删除部署文件，
回执 `disabled`（清理出错时为 `disabled_cleanup_pending`）。手环开关关闭不写文件，
也不覆盖手机编号回执；状态以 `cube.status` 快照为准。

`--approve-cube FILE` 只登记显式外部包，与 `--approve-cube all` 选择的内置包一样需要手机
首次投递；投递后即可在管理详情反复开关。没有有效部署时启用返回 `delivery_required`。
不能直接导入未在当前构建兼容目录登记的包。旧 `.elf` / `.chaos-module` 目录属于 `--p2-probe`，
不是标准 Cube 管理目录。

## 验证范围

`tests/run_official_cube_checks.py <AP> dist/<target>/cube-intake` 执行实际 Core 与业务模块
ARM 指令，验证投递接收、模块卡片、管理路由、详情开关关闭后仍可再次开启、删除部署的
确认与清理重试、无法停用时的重试提示以及手机编号回执。VFS、GUI、调度为模型。
`tests/run_p67_cube_intake_checks.py <AP> dist/<target>/cube-intake` 另验证摘要不符或缺失时
报告真实状态、清理重试和重新投递。遮盖熄屏在
`run_official_cube_checks.py` 中验证两个目标的工具页入口、开关翻转、palm 字节与配置写入、
重启恢复（n67 走真实 `0x0C44B8EC` 应用路径的模型）。安装器载荷通过
`tests/verify_artifacts.py <target> --cube-intake` 与
`lua tests/loader_updates.lua dist/<target>/cube-intake` 检查。真机、断电恢复和长期运行待验收。
