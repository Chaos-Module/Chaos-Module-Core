# P67 快应用过渡与生命周期

目标为 p67-3.101.043，AP SHA-256 为
`519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec`。

2026-12-12 用户报告开启两次后崩溃。指定 Mirage console.log 中有重复复位与
`Crash happened from board_crashdump`，没有 PC、寄存器或可用调用栈。
不能把这些日志当作故障地址证明。代码复核发现原实现 destroy 后清除保存的回调，
但应用描述符仍包含 wrapper，第二次 show 把 wrapper 记成 original，导致自递归。
新适配只替换逐项匹配的原生回调，每个 wrapper 调用确定的原生入口。
停用时枚举当前注册表恢复匹配项，不缓存可能已注销的应用指针。

| 接口事实 | P67 值 | 使用方式 |
|---|---|---|
| 应用注册表 | 0x200EB640 | +0x18 vtable，vtable+0x4C 为生命周期描述符查询 |
| 桌面注册节点查询 | 0x0CA69935 | 仅用于节点+0x0C 图标来源，不能写作生命周期描述符 |
| show vtable 槽、原表 | 0x200EB688、0x2CDE7D18 | 15 项逐一匹配，索引 6 为 show |
| show | 0x0CA6CC99 | 四个 u32，原样透传未知/deep-link 参数 |
| create、foreground | 0x0C547699、0x0C547765 | 三参返回 u32、单参无返回 |
| hide、destroy | 0x0C5475F9、0x0C54751D | 单参，截图发生在原生退出之前 |
| 描述符回调偏移 | 0x4C、0x50、0x5C、0x64 | ID 为 +0x16 u16，proxy 为 +4，root 为 proxy+0x2C |
| 初始化 56 字节 context | 0x0CA45609 | 实际 AP 指令执行验证默认 0x7FFF |
| IN、OUT | 0x0CA46249、0x0CA462D9 | AP 指令验证透明度、缩放、时长、pivot、完成回调参数 |
| 原生完成回调分发 | 0x0CA45C20 | 两个分量完成并清理过渡图像后传 lv_anim_t*，首字为源对象 |
| 图像分配、截图、销毁 | 0x0C587F39、0x0CAC0879、0x0CAC0DB9 | 336×480、格式 15，截图成功返回 1，描述符独立销毁 |
| GPU fence、PM stay/relax | 0x0C187BB1、0x0C1A78F1、0x0C1A79B5 | 平衡持有 0x200EB538，fence 返回 0 成功 |
| renderer 空闲 | display+58 bit1、display+680 layers | 拒绝渲染中与 layer+100 未完成任务，next 为 +108 |
| opacity 局部样式入口 | 0x002BD925 | 使用可执行 SRAM 别名，属性 95 为整体透明度 |

原生 IN 默认 alpha 0→255、scale 204→256。旧版快应用图标启动配方将起点 scale
改为 0x33，pivot 168/240。OUT 保留固件默认 alpha 255→0、scale 256→204。
两方向 200ms、delay 0。启动先完成原生动画并收到绘制通知，至少 240ms 后提交
已接受的 show 请求，再等待前台有效内容稳定后淡出 180ms。
退出在 hide/destroy 前捕获快应用画面并盖住，HOME 成为前台时立即启动原生 OUT。

所有 surface 使用共享 page_surface 和 image backend。native 完成回调只写原子通知。
停用或换应用时隐藏旧对象，等 native 完成及 frame fence 后删除对象，再等下一次
frame fence 后清图像缓存并释放截图。失败截图也走退役队列。维护定时器唯一，
停用后仅保留 Core 的资源清理能力，不保留 Cube 函数。没有退役资源时不做 GPU fence。

验证命令如下。

```sh
rustc --edition=2021 --test tests/transition_runtime.rs -o build/transition-runtime-test
build/transition-runtime-test
python3 build.py --target p67-3.101.043 --approve-cube all
.venv-test/bin/python tests/run_quickapp_hook_checks.py <精确P67 AP> dist/p67-3.101.043/cube-intake/chaos_core.elf
```

状态机 6 项测试包含 50 次启动/退出、重复点击、首帧缺失、外部删除、屏幕/前台改变、
中途停用、时间回绕、资源上限和绘图未空闲延迟释放。
ARM 检查运行编译后的 Core wrapper 50 次，验证 deep-link 参数、回调恢复、再次启用、
唯一维护 timer、外部表修改保留。原生 IN/OUT 参数读取和 context 初始化执行 AP 指令。
应用引擎、绘图、GPU、PM 及 UI 服务采用模型，不能代替 Mirage 实际渲染或真机验收。
用户反馈的实机故障尚需用修复产物复测，禁止将主机通过记为实机通过。

## Mirage 运行时地址核对

用户后续反馈动画无效。通过现有 Mirage QMP 辅助只读接口核对，设备处于 running，
show 表槽 0x200EB688 已指向 Core 在 PSRAM 中的副本，证明安装 Hook 已发生。
注册节点位于 0x3C 区域，Core 表与回调位于 0x3D 区域。
`info mtree` 明确报告 SRAM 0x20000000–0x2015FFFF、PSRAM 0x3C000000–0x3DFFFFFF，
执行别名 0x1C000000–0x1DFFFFFF、非缓存别名 0x38000000–0x39FFFFFF。
此前检查只允许 SRAM 和执行别名，错误拒绝应用描述符、显示对象及动画完成参数。
新范围检查包含完整数据区并对 p+n 溢出和上界校验，SRAM 范围收紧到实际映射。
ARM 测试把节点/描述符放在 0x3C、Core 数据放在 0x3D，旧产物实际复现 Hook
不安装到应用回调的断言失败，修复后重复生命周期检查通过。
只读检查未暂停、重启、写入设备内存或更改安装状态。
