# 自动熄屏秒数 Cube

`modules/Chaos-Module-ScreenTimeout` 为独立 Apache-2.0 Git Submodule，ID `screen_timeout`，
版本0.1.0，对应 `CH-DISPLAY-002`。执行 `python3 build.py --all --approve-cube all`
后随 P67/N67 安装器内置并默认启用。入口为主页「工具 → 更多 → 自动熄屏秒数」。

## 本次功能与设计

只读核对 [Figma 自动熄屏秒数44:892](https://figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=44-892)
的设计上下文、逐层元数据和原型：当前稿只有「当前值」和「修改秒数」，无预设档位、
选中状态或编辑页；原型只定义返回旧设置页。用户再次确认本次仅显示当前值与自定义占位。
新版模块返回当前工具页，遵守独立业务的统一导航。

- 当前值读取固件配置的毫秒数，按旧版规则整除1000显示秒数，设计示例5不作为固定默认值。
- 「修改秒数」沿用设计稿文字，作为自定义占位，无点击回调、弹窗、跳转或调节效果。
- 本轮不实现预设、键盘、设置写入、配置迁移、持久化、注入恢复或周期采样。
- 临时常亮会话合成后的有效时间不会被当作用户配置，也不会保存到文件。
- 每次进入重新读取；未初始化/非正值显示「不可用」。停用不改变已有系统设置。

所有控件均调用 Chaos-UI-Components：titled_header / page_content / InfoCard / ActionCard / spacer。
共享组件库新增 `header_title_offset`，标题中心偏移14px；模块通过通用布局声明传参，
不直接实现LVGL。当前卡片(6,92)、324×112，修改卡片(6,216)、324×106；两卡间距12px、圆角36，
标题32px/数值28px和灰色数值样式复用组件库。占位卡片无事件，页面不另加实现说明文字。

## 可选SDK扩展

原CBA1描述符、宿主0–51字节与UI0–47字节前缀不变，ABI版本仍为1。

| 表 / ARM32大小 | 尾字段 | 约定 |
|---|---|---|
| `cube_host_v1` / 56 | 偏移52 `get_screen_timeout_ms(owner)` | UI owner内只读，正数为配置毫秒，负数为不可用/错误线程 |
| `cube_page_layout_ui_v1` / 52 | 偏移48 `configure_page(owner, title_x, top_gap)` | 仅当前owner的render起始、提交任何行之前；title_x在-24..24，额外top_gap在0..64 |

调用前须检查size和函数指针。页面声明(14,6)，在固定80px页头及默认6px首行间距后
将内容起点移到92。当前InfoCard后的默认8px间距再追加4px，共12px。
旧宿主不越界读尾表，读取能力缺失显示不可用；旧UI仍可用间隔行保留顶部空隙。
布局回调只能在同步render中使用，不能保留表指针到异步任务或页面关闭后调用。
文件工具原前缀仍保持48字节，新的共同布局尾表可由有/无目录能力的页面使用；文件接口
仍受原有owner、目录能力、路径与调用上下文约束。

目标绑定仅在 `firmwares/<target>/symbols/screen_timeout.toml`，原始AP取证与边界见
对应 `abi/screen_timeout.md`。本轮只新增只读服务，没有熄屏写接口。
N67继续保持现有启动规则，没有新增开机自启动。

## 构建与验证

```sh
python3 build.py --all --approve-cube all
python3 tests/run_screen_timeout_firmware_checks.py p67-3.101.043 /path/to/p67/vela_ap.bin
python3 tests/run_screen_timeout_firmware_checks.py n67-3.1.190 /path/to/n67/vela_ap.bin
python3 tests/run_screen_timeout_cube_checks.py /path/to/p67/vela_ap.bin dist/p67-3.101.043/cube-intake
python3 tests/run_screen_timeout_cube_checks.py /path/to/n67/vela_ap.bin dist/n67-3.1.190/cube-intake
```

模块单测、组件库测试、两目标精确AP/实际Cube ARM模型、五模块回归、完整native及64项Python单测
分别记录。GUI/VFS/线程及硬件仍有模型边界；真机触控、熄屏时序、稳定性待验收。
新子仓库只在本项目 `modules/Chaos-Module-ScreenTimeout` 保留一个工作副本，本地引用也指向该位置；
不在Projects根目录另建源码仓库。远端尚未发布，正式分发前须将gitlink提交发布到可获取远端。

## 来源边界（2026-12-10）

本轮同一Agent只读研究旧Chaos AGPL本地快照的行为与候选接口，不声称严格净室隔离。
实际输入SHA-256：

- `docs/SCREEN-SETTINGS.md`：`b278b9eed01128883531f7880bbe9925870761a85c4dadb8f9583426197e4d80`
- `supervisor/src/dimmer_timeout.rs`：`1732f3885fecd265e87b8801f67bb5262a46923d973bffc76d359dbd231b1e5f`
- `supervisor/src/fw_api/sys.rs`：`03fa41f702f76c5f244c0224c7a3254ddb54f66775236b264858e584859ad4dc`
- `supervisor/src/fw_api/fwaddr.rs`：`3bd9317d5f948d5df065169ac0f1b0503a8d7617ce521b780b90884b53dd9663`

基于重新核对的精确AP与设计事实独立实现，没有复制、翻译或机械改写旧配置编码、存储、
键盘、UI或固件包装实现。原始资料与Figma保持只读；只复用本项目已有Apache SDK、
组件及返回图标，无新第三方代码、字体或图形资产进入包。许可证沿用本项目Apache-2.0正式文本。


2026-12-11用户新授权已替代上述历史占位范围：自定义/修改秒数现接入公共纯数字键盘，
接受后由原业务模块应用，取消/无效输入保留原值；见[keyboard.md的数字输入契约](keyboard.md)。
旧“自定义仅占位”的说明为0.1.0历史记录，不代表当前0.2.0行为。
