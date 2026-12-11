# 亮度 Cube 模块

`modules/Chaos-Module-Brightness` 是独立 Apache-2.0 子仓库，ID `brightness`，
版本0.1.0，对应旧功能 `CH-DISPLAY-001`。随 `python3 build.py --all --approve-cube all`
编译进两目标安装器并按既有内置模块规则默认启用。入口在主页「工具 → 更多 → 亮度」。

按 Figma 7:434 / 7:687 显示当前目标亮度、600nit、1200nit、自定义、自动亮度。
2000nit 按用户要求移除；自定义按用户后续澄清仅预留，卡片不可点击，不弹窗、不跳转、不调节。
600/1200 点击立即应用，保持自动亮度原状态；自动开启时光感仍能随后改变目标。
关闭自动亮度时，Core 捕获并恢复当前目标，避免原生流程落回未初始化的手动值。
当前亮度在进入页面和操作后读取，不添加业务后台轮询或定时器；不代表光度计实测亮度。

所有 UI 经公共 `cube_ui_v1.row`：当前亮度为 InfoCard，两个预设为 ActionCard，
自定义为无点击回调的 ActionCard，自动亮度为 ToggleCard；固定页头、内容区、字体和配色
均由 Chaos-UI-Components 提供。尺寸324×112/106、间距8及开关前9像素与设计一致。

## SDK 可选宿主尾表

`cube_host_v1` 原0–35字节保持不变，新增：

| ARM32偏移 | 回调 | 契约 |
|---|---|---|
| 36 | `get_brightness(owner)` | 返回固件目标nit；负数不可用 |
| 40 | `set_brightness(owner, nit)` | 接受1–1200；不改变自动模式 |
| 44 | `get_auto_brightness(owner)` | 0关闭、1开启、负数不可用 |
| 48 | `set_auto_brightness(owner, enabled)` | 只接受0/1；关闭时保留当前目标 |

必须先检查 `host.size >= 52` 再访问尾表。旧宿主仍能加载该模块，但页面显示不可用，
不读取缺失字段。读接口限定UI线程，写接口还限定当前模块的同步UI事件；不能从后台、
render、已失效页面或其他owner写入。原模块前缀、描述符和Cube ABI版本1保持兼容。
SDK仅声明接口，目标符号和差异位于 `firmwares/<target>/symbols/brightness.toml`，
详细取证见对应 `abi/brightness.md`；模块不含固件地址或私有LVGL结构。

亮度预设只申请一次原生渐变，不保存新配置、不强制全功率、不把nit当作0–255手动刻度。
自动开关通过各目标原生服务执行，持久化行为沿用该固件。停用模块不回滚已经应用的系统设置。
这不是新的开机自启动入口，N67继续保持原有启动规则。

## 验证

```sh
clang -Wall -Wextra -Werror -I sdk/include modules/Chaos-Module-Brightness/src/main.c modules/Chaos-Module-Brightness/tests/module.c -o /tmp/brightness-test
/tmp/brightness-test
python3 tests/run_brightness_firmware_checks.py p67-3.101.043 /path/to/p67/vela_ap.bin
python3 tests/run_brightness_firmware_checks.py n67-3.1.190 /path/to/n67/vela_ap.bin
python3 tests/run_brightness_cube_checks.py /path/to/p67/vela_ap.bin dist/p67-3.101.043/cube-intake
python3 tests/run_brightness_cube_checks.py /path/to/n67/vela_ap.bin dist/n67-3.1.190/cube-intake
```

固件探针执行实际AP入口并模拟定时器/属性/日志边界；Cube探针运行实际模块与Core，模拟硬件调光。
物理亮度、光感调整、触控、耗电和重启后的系统行为待真机验证。
新子仓库当前由本机独立仓库提供，尚无远端发布；正式分发前需将gitlink提交发布到可获取远端。

## 来源与验证记录（2026-12-10）

本轮读取旧Chaos本地AGPL快照以研究行为和候选接口，没有取得代码复用授权，
没有宣称严格净室隔离，也没有将旧实现复制、翻译或机械改写进模块。
只读文件SHA-256：

- `supervisor/src/page/settings.rs`：`74353c90311d9e7039e6d4f01b69dc2320fcdedc3aad6b6d2ecf2146a8aaa5a8`
- `supervisor/src/fw_api/sys.rs`：`03fa41f702f76c5f244c0224c7a3254ddb54f66775236b264858e584859ad4dc`
- `supervisor/src/fw_api/fwaddr.rs`：`3bd9317d5f948d5df065169ac0f1b0503a8d7617ce521b780b90884b53dd9663`

两目标固件接口重新取证，无跨目标地址回退。代码与测试独立实现，模块LICENSE来自本项目
Apache-2.0正式文本，无新第三方依赖、字体或图形。Figma与Research保持只读。
模块单测、两目标精确AP入口探针、亮度ARM页面链路、四模块官方回归、完整native检查及
64项Python单测通过。P67安装器递增至1.2.12；N67启动规则不变。真机仍待验收。


2026-12-11用户新授权已替代上述历史占位范围：自定义/修改秒数现接入公共纯数字键盘，
接受后由原业务模块应用，取消/无效输入保留原值；见[keyboard.md的数字输入契约](keyboard.md)。
旧“自定义仅占位”的说明为0.1.0历史记录，不代表当前0.2.0行为。
