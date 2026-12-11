# 无源流沙动效

2026-12-11，用户批准按六步实施。基线 Core `126e551`、共享组件 `0034b8c`。
状态分别记录设计、主机、ARM 模型、Mirage 和真机，所有项的真机验收均待完成。

## 参考与设计依据

视觉对照基准固定为 **watchOS 27**。所有控件的最终轨迹与节奏都需要对应的手表样本。
下表记录已经找到的来源及其证据边界。尚未取得具体控件样本的项目继续保持待核对。

| 参考 | 来源与时间点 | 对应台账 | 当前证据 |
|---|---|---|---|
| W27-01 | [Apple watchOS 27](https://www.apple.com/os/watchos/) 的动态应用网格 | M01–M03 | 官方页面确认新版入口；具体转场轨迹待录像测量 |
| W27-02 | 同页的Smart Stack及[官方使用说明](https://support.apple.com/guide/watch/see-widgets-in-the-smart-stack-apdecf142fb9/27/watchos/27) | M12、M14 | 官方确认浏览、选中与打开；惯性曲线待测量 |
| W27-03 | [watchOS Group Lab 37:42](https://developer.apple.com/videos/play/wwdc2026/8014/?time=2262) | M06–M09、M12 | Apple确认交互反馈、滚动层级与27版改进；具体开关运动待手表样本 |
| W27-04 | [watchOS Group Lab 42:50](https://developer.apple.com/videos/play/wwdc2026/8014/?time=2570) | M13 | Apple确认手表Control Center采用新重排接口；实际拖放时间待测量 |
| W27-05 | watchOS 27 设置、输入及确认操作的完整手表录像 | M07、M09–M11、M17–M27 | 待补充与逐项核对 |

Apple通用弹簧讲解用于数学实现与连续性验证。初始参数的单元测试只证明计算行为，
与watchOS 27视觉一致的结论须另有参考样本和对照结果。

- Apple [Motion](https://developer.apple.com/design/human-interface-guidelines/motion)、
  [Animate with springs](https://developer.apple.com/videos/play/wwdc2023/10158/)，
  重点核对手势松开后的速度衔接、弹簧目标变化、短反馈和动画打断。
- watchOS 27 [Group Lab 37:42](https://developer.apple.com/videos/play/wwdc2026/8014/?time=2262)，
  观察交互反馈和滚动层级。公开资料没有提供全部系统控件的原始参数。
- 只读 Figma [主页 2:3](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=2-3)、
  [开关 109:963](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=109-963)、
  [亮度 7:434](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=7-434)、
  [中文键盘 280:300](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=280-300)。
  本轮读取层级及属性并放大检查。开关样本标注轨道 152×92、滑块72×72、内距10，
  业务页沿用库中按比例适配的76×46规格。中文键盘512×196、内距6、间距4。
  动画新增的时间与幅度来自本次用户批准的方案，需实测调校。
- 研究仅涉及公开说明和视觉行为，代码在 Apache-2.0 组件库独立实现。

## 统一规则

按下立即反馈，移出和滚动取消点击。反向操作继承当前位置与速度。
按钮80ms收紧、180ms恢复，开关220ms，布局240ms，页面320ms，键盘300ms，文本120ms。
弹簧以无过冲为基线。各时间是首轮主要运动时间，收尾以位置与速度阈值确定。
业务结果以真实回执为准。动画过程的对象、回调与定时器属于页面，离开或销毁即清理。
减少动态效果使用短过渡或立即完成，保留状态、文本和操作能力。

## 控件台账

表内设计已定义，实现和运行证据在后文逐项更新。静态元素跟随父布局。

| ID | 控件与对应实现 | 状态和行为 | 验收 |
|---|---|---|---|
| M01 | PageSurface / PageContent | 进入、返回、暂停、恢复、销毁；反向可打断 | 途中返回、熄屏无残留 |
| M02 | 卡片到详情 | 来源锚点、展开、收回 | 原滚动位置恢复 |
| M03 | PageHeader / TitledHeader / header_title_offset | 返回及更多按压；标题随路由过渡 | 安全区、连点返回 |
| M04 | Label / 时钟 | 局部文字更新 | 位置稳定、UTF-8完整 |
| M05 | Card / InfoCard / WrappingInfoCard / ContributorsCard | 高度和内容变化 | 长名、后续卡片补位 |
| M06 | ActionCard / NavigationCard / Row | 按压、松开、拖离取消、禁用 | 命中范围稳定、只点击一次 |
| M07 | Button / 图标按钮 / 危险按钮 | 按压、处理中、成功、失败 | 异步回执及重复提交 |
| M08 | SectionHeading / ListSpacer | 跟随布局 | 无独立装饰运动 |
| M09 | Switch / ToggleCard / compact_toggle_card | 开、关、快速反向、异步等待与失败恢复 | 轨道/滑块同步、速度连续 |
| M10 | RadioCard | 选择切换 | 原选项退出、新选项进入 |
| M11 | 多选 / 批量项 | 勾选和数量更新 | 选中内容与实际操作一致 |
| M12 | 垂直列表 / 滚动条 | 拖动、惯性、边界回弹 | 点击与滚动仲裁 |
| M13 | 列表增删与排序 | 稳定ID、退出与补位 | 保留阅读锚点 |
| M14 | 分页 / 刷新 / 目录导航 | 等待、内容切换、失败 | 路径和页码一致 |
| M15 | HomeReadoutCard / CardReadout | 数值、无效样本与进度变化 | 新样本合并、无虚假数值 |
| M16 | 已知进度 / 未知进度 | 实际进度、等待、完成 | 100%与业务完成对应 |
| M17 | 提示 / 空态 / 错误 | 出现、重试、恢复 | 重要结果持续可读 |
| M18 | delete_confirmation | 进入、取消、提交、结果 | 过期确认拒绝 |
| M19 | viewer_panel / viewer_text / HEX | 打开、滚动、返回 | 阅读位置稳定 |
| M20 | viewer_image | 加载、成功、失败 | 图像描述符有效至退出 |
| M21 | keyboard_panel_stateful | 面板展开和收起 | 调用页恢复、取消输入 |
| M22 | keyboard_keycap / keyboard | 按压、恢复、快速输入 | 输入不等待动画 |
| M23 | 退格 / 空格 / 确定 / 收起 | 点击、长按、接受与取消 | 每次确认一次 |
| M24 | keyboard_language_key / 大小写 / 符号切换 | 状态变化及滚动恢复 | 各模式位置独立 |
| M25 | input_preview / 中文候选栏 | 拼音与候选更新、选择 | 旧候选点击拒绝 |
| M26 | numeric_keyboard_panel | 九宫格、预览、确认 | 数值校验后应用 |
| M27 | 长文本 / 跑马灯 | 停留、移动、阅读停顿 | 退出停止 |
| M28 | 灵动点 / 触控点 | 拖动、吸附、展开、收回 | 业务尚未实现，组件规范待接入 |
| M29 | Lua安装器 | 按压、开关、阶段进度、结果 | 更新、日志、恢复与退出 |
| M30 | 后续滑块 / 选项卡 / 抽屉 / 选择器 | 手势驱动、归位、可打断 | 新组件接入同一规范 |

亮度、熄屏、遮盖熄屏、权限、文件管理、模块管理和资源监测使用上述共享行为。
设计稿中的未来业务按台账持续跟踪，不能以现有模块测试替代其运行验收。

## 六步交付与门禁

1. 参考与台账。本文登记控件、设计来源、状态和验收场景。完成设计盘点。
2. 公共基础。实现有界、无堆的运动状态，弹簧/颜色过渡、速度衔接、打断和减少动态效果。
   调度和资源由Core页面拥有，目标绘制能力经Adapter提供，现有ABI前缀保持兼容。
3. 控件画廊。展示按钮、图标、卡片、开关、单选、进度和正常/取消/反向操作。
4. 导航与列表。主页到模块详情完整链路、文件目录、确认页、布局增删和阅读位置。
5. 输入与异步业务。中英文、符号与数字，安装/权限/启停/删除和断连，正确传递业务状态。
6. 页面审计与性能。P67/N67分别记录主机、ARM、Mirage和真机证据，以及帧耗时、延迟、
   内存和重复操作；与Apple参考对照轨迹、主要运动完成时间、过冲和收尾。

## 验证记录

- 2026-12-11，步骤1设计盘点完成。Core工作树基于最新远端隔离创建。
  步骤2至6待实施。没有新增真机结果。
- 共享组件新增Q15临界阻尼弹簧、颜色插值及定长轨道。16项组件主机测试通过，
  包含反向、松手速度、帧间隔一致、容量、页面代次取消及定点收尾。
- Core正在接入共享行动卡的按压背景反馈。实际生产owner的主机模型验证按下、释放、
  滚动取消、树清理、迟到timer拒绝和减少动态效果。P67原生构建在清除浮点及长除法
  导入后生成196744B、零未定义符号的KO。该构建含本轮未提交代码，按压显示与
  输入事件对象布局仍待Mirage核对；完整步骤2、控件画廊及其余步骤继续实施。
- Core `c1a91bb` / 组件 `703daf4` 已生成两目标携带六个业务包的完整安装器。
  P67 KO207152B，N67 KO169476B，均通过零未定义符号构建门禁。
  `tests/run_motion_checks.py <精确AP> dist/<target>/cube-intake`在两目标执行真实ARM
  按压、释放、反向、滚动取消、稳定命中区、原点击、暂停销毁和迟到timer拒绝，GUI与时钟为模型。
  原六模块联合ARM回归在两目标通过，66项Python主机回归通过。
  修正验证器的点击过滤选择以及P67原厂loader对8字节BSS的4字节间隙检查，未放宽生产校验。
  Windows主机图像解码检查现使用DLL导出和匹配的CRT分配器。
