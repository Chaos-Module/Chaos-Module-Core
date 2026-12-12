# 系统设置与 NSH 的研究来源

2026-12-12：只读研究旧Chaos的行为、配置、调用约定与原生页/PTY事实，并针对两个精确AP独立核验。
旧Chaos根许可AGPL-3.0，没有取得将实现纳入Apache-2.0的授权。
产品中的日历运算、适配、队列、任务启动、配置、UI组合及测试均为本项目独立实现；不复制、翻译或机械改写旧源文件。
研究与实现由同一Agent完成，不能声称严格净室隔离。

本地Research快照没有独立Git元数据，`git -C`会向上指向主仓库；不据此声称核验了旧仓Commit。
历史功能台账的参考基线b2dcd6b9315552d5becce52a2181cc322f8f9a51保持，实际本次接触内容用以下摘要固定：

| 相对Research/Chaos-Module的文件 | SHA-256 |
|---|---|
| supervisor/src/time_set.rs | `c854de5d5a725657c453015431e95aab9236cb4bbbfd157bf01b61ad98680779` |
| docs/SCREEN-ROTATION.md | `76e449bdbe5ecf39211a470d75f1a215c675f710682156135f3efec838d0d630` |
| supervisor/src/page/system.rs | `418d31a8f73dc66f9e9f1ba6eac9ec2d2b2daaa2d0b8619f028bfc54d733c666` |
| supervisor/src/device_name.rs | `63a807d1f060328b07427d1f10bc99a731db434989b05e2c1ab6c352c60411c6` |
| supervisor/src/device_model.rs | `db3635a9d3a3c5420df82f353ad1513f77ec2c274e1ec1c21aa5b421a836917f` |
| supervisor/src/system_text.rs | `fc1d1e558eb3d51a8a2828c781675ebc9d7784fd706fbb7ce2841bd874dd64cb` |
| supervisor/src/system_version.rs | `d73fc9b2f4341dc7f1daea0a8ad72b937251e5d61e27e4a4716478fa9bc6fd81` |
| docs/NSH-ABI.md | `ec844d9e1c42a740eb2929c2da219297b372e343110dd0f3b44a10f813623702` |
| docs/NSH-SPAWN.md | `f05ce1a40cff86ca83903786de735ffd1e47c13b160901aa48fdf9ee66de0fa5` |
| docs/NSH-PTY.md | `39927fbc89f6799f90bb5362713fef33e06d322d011ca57a782bcf2a4782d53c` |
| supervisor/src/fw_api/nsh.rs | `498b1e61dd2e628614f775770dc5097d9c87f405cccb5919e2304baf7ad8c156` |

接触范围：time_set日历操作；SCREEN-ROTATION行为说明；page/system预设；四个关于文本模块的接口、原生槽位和回调事实；
NSH三份文档与fw_api/nsh的API/路径部分。未将这些文件作为构建输入，也未提交固件或旧代码。

精确AP：P67 `519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec`；
N67 `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`。
固件只读反汇编与主机指令探针用于核验事实，原始镜像不再分发。
Figma只读查看44:1021/1037/1063/1079/1107/1143/1172/1201及85:28的布局、文字、组件、交互。
未修改原设计，未新增导出的商业字体或固件资源。

2026-12-12用户继续报告原生关于页名称换行重叠。研究接触扩展到system_version.rs的名称排版和相邻字段处理、fw_api/gfx.rs的align_to声明；不是复制实现。
实现仍复用本仓先前独立的共享折行算法，以新的通用ExistingLabelLayout处理尺寸，按两个精确AP重新执行恢复的字段拓扑重排。

新增实际接触gfx.rs SHA-256：`a382f30dd40db95d16789c8a81f8cdb62f57f23c388d94087f8575be3f2e4bf6`。system_version.rs/device_name.rs摘要与上表一致；同一Agent接触AGPL源，不声称净室隔离。

## 2026-12-12 设备反馈修正

本轮阅读旧 Chaos 的 system_version.rs、device_name.rs 和 screen_rotation.rs，
仅用于行为与接口研究，不声明严格净室隔离。新实现使用独立字符宽度估计对原生
304px标签进行折行，单选卡继续使用236px文字区域和空格断行。

重新取得并校验N67原始AP，SHA-256为
`3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`。
反汇编C46C720..C46C820确认0x0C46C721为Lua绑定，读取Lua参数并取得userdata，
不能接收原生display指针。C46C7F8..800通过driver+0x44调用更新回调，R0为driver。
删除6255b8e引入的错误绑定，适配器独立实现0/180方向位、失效区和驱动更新。
原始资料保持只读，不纳入构建和发行。

## 2026-12-12 六项 Cube

[构建和适配范围](cube-targets.md)列出旧版 ID 与 Figma 节点。只读查看 Figma 文件 `cZNPeF8Yc7roQqrffOHXr7` 和本地设计 PNG，未引入旧版代码、素材或字体。以下为本轮接触的 AGPL 旧 Chaos 行为说明、配置和调用边界资料。参考基线及同一开发者接触限制与上文一致。独立实现使用 Apache-2.0。原始 AP 不参与正式构建。P67 名称读写实测范围见 `tests/run_bluetooth_name_firmware_checks.py`。

| 相对旧版快照的文件 | SHA-256 |
|---|---|
| docs/GYRO-POINTER.md | `092ac57fbc926047f84a69f1cb87dc554abcfd01b623dccb3d2e673ef7da4869` |
| docs/FLOATING-BALL.md | `3bed3ba1f12cbf49c54840958e55cd08350a67a2f0f37e2fba30b8f6803a4add` |
| docs/CAPTURE.md | `0db2fc232b7fc3f738eb86605ea6856b345121222fd34235527b7d41281a9ae5` |
| docs/BTPAN-ABI.md | `1d1c8f62caeb848802c6ffa5594db3e159734f79922e755f3efec3b43361d2d4` |
| supervisor/src/power_mode.rs | `3dec3cb66f95f8888cc95a316de8c52500b286d463af651a5414ad2ec37ab922` |
| supervisor/src/bt_name.rs | `e0c84047f9a2329d59367e7bc071117be901508ef354c9953ed60d5906f0b540` |
| supervisor/src/device_name.rs | `63a807d1f060328b07427d1f10bc99a731db434989b05e2c1ab6c352c60411c6` |
| supervisor/network/src/bt_probe.c | `51113c5a37d11e0038f403b7cee66983d0dd1370bf85c234a08fea4045cf8050` |
| supervisor/src/quickapp_animation.rs | `cac3981b7ad80668a0054705cb72d2778a9a2dfb5428f4de919a19d610ec558c` |
| supervisor/src/quickapp_splash.rs | `4fe4a1a04457e6de6fecdf5027fa2dd8456faaeec74314b44f2f558741813ab9` |

## 2026-12-12 快应用崩溃与退出动画修正

同一 Agent 阅读以下旧 Chaos AGPL 快照以研究行为、接口事实和资源生命周期，不声称严格净室。
新实现使用独立的有界状态机、共享 UI 和目标适配器，未导入旧源文件、固件机器码或资源。
本地快照无独立 Git 元数据，按实际文件摘要记录。原始资料未修改。

| 输入，相对 Research/Chaos-Module | SHA-256 |
|---|---|
| supervisor/src/quickapp_animation.rs | `cac3981b7ad80668a0054705cb72d2778a9a2dfb5428f4de919a19d610ec558c` |
| supervisor/src/quickapp_splash.rs | `4fe4a1a04457e6de6fecdf5027fa2dd8456faaeec74314b44f2f558741813ab9` |
| supervisor/src/quickapp_exit.rs | `b7c47be98707442d18360f16fa0ff5598d25cb9dc4490c92a9c55e7260811bcb` |
| supervisor/src/fw_api/gfx.rs | `a382f30dd40db95d16789c8a81f8cdb62f57f23c388d94087f8575be3f2e4bf6` |
| supervisor/src/fw_api/sys.rs | `03fa41f702f76c5f244c0224c7a3254ddb54f66775236b264858e584859ad4dc` |
| supervisor/src/fw_api/glass.rs | `507b0ec4b17e3241d9c67bc1024c736aaedded604c0ffd28abae738e6dd922d4` |
| supervisor/corona_blur.c | `046c1405a80b0ad43a9ff09232ed8a7c2b882ef1813863e58a2fe0af59bdade2` |
| supervisor/corona_vendor/src/p67_blur_native.inc | `d1f2e4b7d365d7bdfbafe9444760c4a6d3e507ac53ddde1249358426d3b52dbd` |

验证边界及日志结论见 [P67 过渡接口记录](../firmwares/p67-3.101.043/abi/transitions.md)。
