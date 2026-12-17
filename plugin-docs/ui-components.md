# 组件库和页面

插件使用 `chaos-ui = "=0.1.0"`。Core 构建器 patch 到固定 gitlink 对应的组件库。
**所有页面控件调用 Chaos-UI-Components**；需要新控件时先在组件库登记设计来源、
实现、验证、提交，然后再接入页面，不在插件重复绘制一套 LVGL。

## 原生 Cube 卡片

应用管理与扩展页使用 [cube_cards.h](../sdk/include/cube_cards.h)。先检查 `cube_cards(ui)`，组件表至少 104 字节，保留原有 92 字节前缀。所有字符串在同步绘制期间借用，动作 ID 为 0 表示不绑定操作。

| 入口 | 行为 |
|---|---|
| `status_card` | 状态卡支持标题和包名换行，两个 148×58 按钮可独立响应。批量页只给整卡分配动作，选中使用 `CUBE_CARD_SELECTED`。 |
| `styled_pair` | 157×74 双列按钮分别配置主次状态，保留 10 px 间隙。 |
| `edition` | 产品名、版本与品牌标识共用一张卡。 |
| `row` 与 `CUBE_ROW_PRIMARY` | 常规单行主操作。多行信息、分组标题、开关仍沿用已有接口。 |

卸载确认由宿主使用组件库的 `named_delete_confirmation` 渲染。滚动位置由 `identify_list` 标识，普通勾选沿用当前列表，翻页和新增错误提示切换到新位置。投递表盘及其选择器预览共用组件库 `lua/delivery.lua` 的文案和排版。设计来源和尺寸见[组件登记表](../modules/Chaos-UI-Components/README.md)。

## 长标题和遮蔽输入

[cube_keypad.h](../sdk/include/cube_keypad.h) 在卡片表后增加可选尾项。ARM32 的 UI 表至少为 108 字节。先用 `cube_keypad(ui)` 检查版本、长度及函数指针，旧宿主不支持时返回明确错误。

| 组件 | 页面组合方式 |
|---|---|
| 短菜单 | `CUBE_ROW_MENU \| CUBE_ROW_LINK` 调用共享单行菜单卡。336 宽屏使用 324×106 卡面，可容纳九个汉字。 |
| 应用和表盘名称 | `CUBE_ROW_SWITCH \| CUBE_ROW_WRAP` 为开关保留固定宽度。长名称自动换行，整卡仍是一个点击区域。 |
| 单选项 | `CUBE_ROW_RADIO` 按实际行数排版，选中项再加 `CUBE_ROW_CHECKED`。P67 单行高 106，双行高 149，标记直径 36。 |
| 独立数字输入 | `masked_keypad(owner, filled, base)` 作为页眉下唯一控件。仅传入 0 到 6 的已输入位数，组件不接收输入内容。 |

数字事件为 `base` 至 `base + 9`，删除为 `base + 10`。离开或暂停时宿主发送 `base + 11` 取消事件，不提供写入权限。调用方负责清除自己的输入、拒绝迟到事件，并在标题中指明用途。这个控件不提供设备解锁、系统认证或通用输入法的预览与历史功能。

## 获得绘制表

```rust
let drawing = unsafe { chaos_ui::PluginUi::from_raw(raw) }.ok_or(chaos_sdk::INVALID)?;
let backend = &drawing.backend;
let surface = unsafe { chaos_ui::page_surface(backend, root) };
let content = unsafe { chaos_ui::page_content(backend, surface) };
unsafe { (drawing.configure_content)(content); }
```

实际 extern render 返回 i32，需把错误转成负码，完整可编译写法见 Example。
PluginUi ARM32 布局为 88 字节：size+0、version+4、Backend+8（52）、
OverlayBackend+60（20）、back+80、configure_content+84。Backend/OverlayBackend
使用 repr(C) 函数表；其他组件的 Rust spec/result 不跨 ABI，留在插件自身编译单元。
表版本为 1；缺字段或错版本时拒绝渲染。业务不自行构造固件 Backend。

`drawing.back` 是宿主返回动作，传入 header 即可返回插件目录。
Core 在成功渲染后添加现有返回图标，插件不硬编码 Core 资源路径。
`configure_content` 由目标适配设置垂直滚动与滚动条，插件不猜测固件枚举。

## 全部现有组件和辅助函数

| API / 组件 | 使用与 Demo 覆盖 |
|---|---|
| `THEME` / Theme | 336×480，页头80；卡片宽324/x6/r36/#262626；20/24/26/28/32/40字体；不使用未支持字号 |
| `page_surface` | 全屏黑色容器，可由宿主单独删除；Demo 最外层 |
| `page_content` | y80 / 336×400 内容区；调用 configure_content |
| `page_header` / PageHeader | 时钟+72×72返回命中区；TitledHeader内部调用，不重复创建两个 header |
| `titled_header` | 32px标题 y35；Demo“组件测试”，绑定宿主返回 |
| `label` / LabelSpec | 文本、字号、颜色、坐标、居中；Demo状态文字 |
| `label_set_text` / `label_set_color` | 点击更新状态和变色 |
| `card` / CardSpec | 圆角表面；`CardSpec::at(x,y,h)` 默认宽324 |
| `card_with_background` / `action_card_with_background` | 任意不透明0xRRGGBB；例如THEME.accent=0x2478F5、THEME.danger=0xF52427；原card/action_card默认色不变，Backend ABI不变 |
| `fit_existing_label` / `ExistingLabelLayout` | 对宿主已有标签复用完整UTF-8折行并设置明确宽高；保留字体、颜色和点击处理；Adapter负责相邻对象的重新定位 |
| `card_title` / `card_value` | 卡片内标题20/14，副行20/61；传 NUL 结尾静态字节串 |
| `section_heading` | 左20、白色32；Demo分组标题 |
| `action_card` | 324×106单行入口；Some回调可点、None不可点，两种均覆盖 |
| `list_spacer` | 列表底部留白；height必须正数 |
| `info_card` / InfoCardSpec | 112高双行信息；title/value为借用的NUL串 |
| `info_card_lines` / `info_card_height` | 依行数扩高；Demo长中文和英文单词两例 |
| `wrap_text` / `wrap_words` | 在288字节输出内插入UTF-8换行；返回Option，超限须处理 |
| `navigation_card` | 带标题/副文的可点卡片；回调由插件决定导航/动作；Demo用于状态更新 |
| `contributors_card` | 256高、标题32、5行24；Demo显示5行测试文字 |
| `button` / ButtonSpec | Primary/Secondary/Danger三种；Demo危险样式仅更新UI |
| `toggle_card` / ToggleCard | 插件详情开启卡片324×106，开关76×46/滑块36/边距5，Some回调可点、None不可点；Demo新增“卡片开关” |
| `row` / RowSpec | 普通行或带开关行；整行点击，避免小开关成为唯一命中区 |
| `switch` / `switch_apply` | 独立78×50开关；Demo独立示例和设置行切换 |
| `card_readout` / ReadoutSpec | 文本+可选进度条；两种都展示；返回CardReadout |
| `update_readout` | 同时更新文字/百分比；None进度显示0，百分比限制0..100 |
| `usage_percent` | used/total的整数百分比；total0或used>total返回None，避免溢出 |

函数完整参数以组件库 `src/lib.rs` 为准，Demo `src/lib.rs` 是编译验证过的整页调用。
除表格标注的包装关系，Demo直接调用全部上述绘制/更新与辅助函数。

## 字符串、回调与资源

组件文本参数必须 NUL 结尾，不能传未终止的任意 &[u8]。普通文字通过宿主同步复制，
临时换行缓冲只需活到本次调用结束。静态文本用 `"文字\0".as_bytes()`。

共享组件的 object_on_click 绑定 CLICKED 事件，整行/按钮由组件管理命中区。
回调可通过当前页面保存的句柄调用更新函数；不得保存 activate 的 Host/context。
返回或停用后 close 清空所有句柄，迟到回调必须先检查页面是否仍有效。

组件不创建 timer，不持有页面外的对象，不包含固件地址。所有对象归父页。
插件不要 delete 固件 root；Core 删自己的子树。若自己引入无法撤销的回调、Hook或
线程，会破坏这个生命周期契约，不应把 deactivate 返回0冒充已安全清理。

自定义背景示例（父对象和回调归当前页面所有）：

```rust
chaos_ui::action_card_with_background(
    backend, content, y, 106, "进入模块页面\0".as_bytes(),
    chaos_ui::THEME.accent, Some(open),
);
```

插件详情Figma130:934采用灰色开关/信息、蓝色进入、红色删除卡；高度106/112/106/106，间隔8。
状态行读取批准包版本号。用户明确删除文案为“删除模块”，该措辞优先于设计示例“删除插件”。
新背景API直接调用现有Backend颜色原语，不扩展跨模块ABI，也没有增加图形资源。
