# Cube 插件管理

标准 Core 首页右上角「更多 → 插件管理」管理当前构建已校验的全部模块，未启用的模块也在列表。
点击模块进入详情，用“开启”开关启停，再用“进入插件页面”打开业务页面。资源监测没有独立页面，
它在启用时向主页注册卡片，停用后移除。页面和控件统一使用 Chaos-UI-Components。

## 全量编译与安装

```sh
python3 build.py --all --approve-cube all
```

按固件分别生成两份安装包：

- `dist/p67-3.101.043/cube-intake/chaos-installer.bin`
- `dist/n67-3.1.190/cube-intake/chaos-installer.bin`

安装器包含文件管理、资源监测、遮盖熄屏的独立 Cube 包。安装并加载 Core 后，后台校验及装载模块，
再在 UI 线程激活，初次安装默认开启。组件库始终链接进 Core，不是可停用的业务模块。
`--all` 单独使用仍只构建各目标的空兼容目录 Core；`--approve-cube all` 选择兼容业务包。
只构建一个目标可用 `python3 build.py --target p67-3.101.043 --approve-cube all`。

## 启用状态与文件

每个模块在 `/data/chaos/cube-<id>.enabled` 保存单字节 `1`（开启）或 `0`（关闭）。
关闭后重启 Core 或重装安装器会保留选择。修改操作先提交偏好文件，失败则显示读写错误，
不继续执行启停。空文件、额外字节和不可读文件阻止自动启用。没有该文件时，随包模块默认开启。

安装器将预检后的设备包放在本次构建的不可变资产目录：
`/data/chaos/assets/<指纹>/cube-<id>.cube`。指纹包含包内容。活动部署仍由 worker 使用
`/data/chaos/cube-<id>.cube` 及报告中的摘要命名原生映像；模块数据位于 `/data/cube/<id>/`。
具体目录和包摘要见 `build-report.json` 的 `core_asset_directory` 与 `cube_intake.packages`。

遮盖熄屏只有一页开关，入口与文件管理同处「工具」页。开关值由 Core 的 host 扩展
`get_touch_palm / set_touch_palm` 读写，两个目标都只改 RAM、不写 persist 属性：

- p67 3.101.043：写屏幕服务 `0x2013_F43A`（+0xD2）后调 `0x0CA7_14B4`。
- n67 3.1.190：读屏幕状态 `0x200B5BD0`+0x328，交给固件的 `0x0C44B8EC` 与 touch_attr
  一起应用；这是 `screen_session_set_touch_palm` 最终到达的同一个函数，不创建屏幕会话。

配置保存在 `/data/chaos/disable-touch-palm.cfg`，由 worker 落盘，启动时恢复一次；
没有配置文件时不碰固件默认值。

成功停用清理活动部署与资源，保留设置和业务数据。随包模块重新开启时从安装器已部署的包恢复，
仍经过完整归档、映像、目标及 ABI 检查。运行中的机器码保留到重启，同版本重新启用可复用驻留记录。
这不代表支持任意版本热替换或安全沙箱。没有新增 N67 开机自启动；N67 需要先加载 Core。

活动部署是否可用按内容判断，不按文件是否存在判断。升级 Core 后，`/data/chaos/cube-<id>.cube`
仍是上一版安装包，其摘要已不在当前批准目录中；启用时 Core 会用随包副本重建部署并通过同一套
归档、映像检查，不会因为旧文件残留而一直显示“安装包校验失败”。随包副本也缺失时保留原文件并
报告真实状态（缺少安装包或校验失败），不会静默接受或删除。

`--approve-cube FILE` 只登记显式外部包，仍使用原有手机/文件通道首次投递，管理详情可请求启用。
停用后需要重新投递包。`--approve-cube all` 同次追加的显式包也会随安装器打包，构建者应先审查。
不能直接导入未在当前构建兼容目录登记的包。旧 `.elf` / `.chaos-module` 目录属于 `--p2-probe`，
不是标准 Cube 管理目录。

## 验证范围

`tests/run_official_cube_checks.py <AP> dist/<target>/cube-intake` 执行实际 Core 与业务模块
ARM 指令，验证默认加载、模块卡片、管理路由、无独立页面模块开关、停用隔离、离线恢复、
重启后保留关闭选择、保存偏好失败、损坏包和无效偏好拒绝。VFS、GUI、调度为模型。
`tests/run_p67_cube_intake_checks.py <AP> dist/<target>/cube-intake` 另验证上一版部署残留时
从随包副本重建，以及随包副本缺失时保留原文件并报告校验失败。遮盖熄屏在
`run_official_cube_checks.py` 中验证两个目标的工具页入口、开关翻转、palm 字节与配置写入、
重启恢复（n67 走真实 `0x0C44B8EC` 应用路径的模型）。安装器载荷通过
`tests/verify_artifacts.py <target> --cube-intake` 与
`lua tests/loader_updates.lua dist/<target>/cube-intake` 检查。真机、断电恢复和长期运行待验收。
