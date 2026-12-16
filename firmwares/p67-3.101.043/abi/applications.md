# P67 3.101.043 应用管理

适用范围仅为 [profile.toml](../profile.toml) 指定的 AP。运行时由官方应用管理 Cube 通过 [应用服务](../../../sdk/include/cube_applications.h) 调用。服务位于宿主 ABI 1 的偏移 244，要求至少 248 字节。固件地址集中在 [符号表](../symbols/applications.toml)，业务代码只接收值拷贝。设备调用在 UI 线程完成。

## 注册、显示和启动

| 接口 | 依据及使用条件 |
|---|---|
| 桌面列表 | 沿用已核对的应用注册表和查找接口。注册节点的包名、16 位 ID 和隐藏位分别位于 +8、+16 和 +60 的最低位。改位前核对 ID、节点、快应用上下文及包名。只改该位，调用 `app_launcher_remove` 摘除旧图标，显示时再调用原厂添加接口。 |
| 快应用代理 | `quickapp_proxy_slot` 指向已安装表。`quickapp_info` 成功返回 0，查无记录返回 -1。返回的 44 字节信息内含借用指针，包名、版本、20 字节指纹及原记录位于 +0、+12、+16、+32。指针只在当前调用使用。 |
| 重建注册 | 仅在代理确有对应已安装记录、指纹一致且 `quickapp_next_id` 可用时调用 `quickapp_register`。核对实际 ID 和 `quickapp_context`。未能重建时保留已恢复的清单并提示重启，不自行构造系统上下文。 |
| 启动、卸载 | `quickapp_launch` 接收包名和已安装指纹。`quickapp_uninstall` 无可靠返回值。系统可延迟处理运行中的应用，提交后按 6 个 UI 节拍查询一次，最多五次。只有清单、注册表和代理同时确认消失，才报告已卸载并清理对应偏好。 |

## 持久化和保护范围

- 以 `/data/apps.json` 和 `/data/apps.json_hide` 的 InstalledApps 记录为快应用来源。保留陌生字段和条目原文。系统注册项单独只读分页。普通隐藏写 KH01，深度隐藏移动原条目。排除表兼容 EX01 和带校验的 EX02，排除项仍可单独管理。模式配置识别旧的单字节和双字节记录。
- 两份清单和 `/data/chaos/` 内的 `appmgr_keep.bin`、`appmgr_excl.bin`、`appmgr_apply.cfg` 共同计算快照摘要。修改前重新读回，暂存、备份和事务记录分别校验。恢复只处理仍匹配事务摘要的文件，遇到外部改写立即停止。
- 单清单大于 64 KiB、总条目超过 64、包名重复或偏好损坏时仅允许受限查看。单清单读取上限 128 KiB。卸载需宿主前台确认，确认绑定模块、摘要和选择位图，只能使用一次。深度隐藏项临时回到活动清单时仍保留隐藏意图，超时未确认的在册项恢复隐藏。
- 停用时停止观察、释放扫描句柄。没有隐藏项且页面不可见时不重复扫描目录。详情统计最多遍历 8192 项，深度上限 8 层，遇到符号链接不向下跟随。

## 复核记录

行为对照旧 Chaos `b2dcd6b9` 的应用管理菜单、文档和源码，涵盖 CH-APP-001 至 007。依据固件和合成记录独立实现，未引入旧仓的代码、UI 或资源。页面对照 [应用管理](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=88-653)、列表 88:709、批量 88:753 与 88:754、详情 88:763。所有卡片、双列按钮及确认页使用共享组件。

在主仓根目录执行以下检查，AP 参数指向对应原厂 AP。

```sh
python3 build.py --target p67-3.101.043 --approve-cube all
python3 tests/run_p67_application_abi_checks.py "$AP"
python3 tests/run_application_management_checks.py "$AP" dist/p67-3.101.043/cube-intake
cargo test --locked --offline -p chaos_core --features cube-intake --test p67_app_transactions
```

第一项 ARM 检查验证六个函数入口和两个数据引用，并执行原厂代理和上下文查询指令。第二项执行构建出的 Core 与业务 Cube，设备服务由模型提供。事务用例覆盖中断恢复和外部变更。

隔离 Mirage 已验证打开快应用、两种隐藏模式、排除、启动器变化和取消卸载。深度隐藏后冷启动，原厂桌面未显示该合成应用。恢复时代理缺少注册数据，页面提示重启，重启后原厂桌面恢复图标。仅含两条合成记录的副本分别通过单项、隐藏项、两项批量卸载。清单和测试应用目录按原厂行为移除，`/data/quickapp/system/<包名>` 内仍有合成标记。Chaos 不递归清除此目录。未卸载用户应用，实体手环和手机重同步待验收。
