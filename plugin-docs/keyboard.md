# 默认内置键盘 Cube

对应旧功能 `CH-INPUT-001`，包含中文全拼、词组候选、英文大小写、数字符号、空格、
Unicode退格和收起。独立源码仅位于 `modules/Chaos-Module-Keyboard`，Apache-2.0。
键盘 0.5.1 和共享组件均按主仓 gitlink 固定版本，入口使用同一套公共输入会话。

## 使用和编译

模块管理 → 键盘 → 进入插件页面 → 对话测试、混合输入测试或数字测试。页面属于模块；Core 主页、工具更多不显示键盘。
测试页保存最近一次接受的输入，停用后清空。公共输入Provider独占注册，其他模块可请求。

```sh
# 每个目标默认构建、打包并启用键盘，不增加其余业务。
python3 build.py --all
# 每个目标打包全部受支持的业务，包括键盘；组件库始终为必需依赖。
python3 build.py --all --approve-cube all
# 指定目标，默认携带键盘；不加--core会生成完整安装器。
python3 build.py --target p67-3.101.043
```

两个完整安装包分别在：
`dist/p67-3.101.043/cube-intake/chaos-installer.bin`、
`dist/n67-3.1.190/cube-intake/chaos-installer.bin`。
独立包为 `dist/<target>/cube-modules/keyboard/keyboard.cube`。
`--core`仍构建默认键盘和随包资源，但跳过安装器封装；`--p2-probe`保留旧实验路径。
键盘默认启用，用户仍可在管理页停用；停用后公共输入请求返回 `-19`。
P67安装器版本为1.2.16。N67继续没有自启动入口。

## 设计与交互

### 0.5.1 · 2026-12-12

[三种键盘画板](https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=353-41)
使用[即时设计原稿](https://js.design/f/a3pnSZ?p=3Qw_8jbwL0&mode=programmer)的 336×480 矢量分层。
对话页保留原 Chaos More_B。预览文字在设备上由会话内容和系统字体替换。

- 对话页按左上角收起键盘，草稿保留，轻触输入框恢复。右侧箭头提交给调用模块。More 提供切换语言和取消输入。
- 混合输入最多展示三行。字母键 60×60，列步长 64、行步长 55，功能行高 60，底部显示横向滚动位置。
- 对话和混合输入共用中文候选条。输入拼音后，直接点候选词上屏，也可点右箭头展开，每组最多 12 项，长词跨列。展开时点“收起”或返回只关候选，保留拼音。选词后恢复原键位，剩余拼音继续组词。输入法沿用原来的全拼和离线词库。
- 键盘底条固定在 x128、y472，轨道为 80×6。正常滑动沿用原有比例，越界时与侧边条共用压缩与回弹，开启“减少动态效果”后不压缩。按压、展开和退出不引入外部动效。
- 数字输入采用 7、8、9 起始行，0 占两列，退格在右下角。混合与数字输入均通过右上角确认，返回取消。
- 键盘沿纵向进出。对话输入框与发送键一同移动，收起途中点输入框可从当前位置反向展开。混合与数字输入区只有短距离纵向位移。启用减少动态效果时直接到达终点。
- 需要本地原稿预览时，将原始 SVG 切图放在独立目录，设置环境变量 `CHAOS_KEYBOARD_SVG_DIR` 指向该目录，使用上面的完整构建命令。原始文件名为 `对话输入.svg`、`混合输入.svg` 和 `数字输入.svg`。转换器仅取对应图标图层，使用 Pillow 和 resvg_py，资源参与原有摘要校验。未指定目录时沿用仓库缓存。原始参考稿和本地转换产物不随仓库分发。

## 公共输入 ABI

`sdk/include/cube_plugin.h`：保留原56字节宿主前缀，追加输入至76字节，再追加会话generation至80字节；
共享UI保留原52字节前缀，追加键盘渲染函数至56字节，再追加中文候选渲染至60字节，以及紧凑输入预览至64字节。旧模块按原长度继续使用。
输入模块激活时注册Provider，声明其独立页面；注册成功的Provider自动不显示在工具列表。
管理页对已启用且有页面的模块显示通用“进入插件页面”卡片，不含键盘业务特判。

| 函数 | 调用范围 | 行为 |
| --- | --- | --- |
| `candidate_page(owner,candidates,flags)` | UI 表至少 84 字节并检查偏移 80 的函数指针 | flags 位 0 和 1 分别表示有上一组、下一组。翻组事件为 137、138，选词为 256 至 267。旧宿主保留原有候选与行控件。 |
| `request_styled_input(owner,initial,length,completion_action,style)` | 先检查宿主长度至少 148 字节及偏移 144 的函数指针 | 样式 3 为对话，样式 4 为百分比。百分比仍使用数字输入语义，读写结果只含数字。 |
| `register_input_provider(owner,page)` | 当前模块激活期间，UI线程 | 注册唯一Provider，检查有效页码；冲突-17 |
| `request_input(owner,initial,length)` | 当前调用模块的事件 | 复制≤512字节有效UTF-8，不含NUL/控制字符；忙-16，无Provider-19 |
| `read_input(owner,out,capacity,state)` | 当前模块渲染或事件 | 调用者读取自身结果；Provider读取当前会话。空间含NUL，状态1编辑、2接受、3取消 |
| `edit_input(owner,scalar)` | Provider当前事件 | 插入Unicode标量；`0x110000`按完整字符退格，满-28 |
| `finish_input(owner,accept)` | Provider当前事件 | 1接受、0取消并清空；恢复调用模块和原页面栈 |
| `keyboard(owner,mode)` | Provider会话页渲染 | 0小写、1大写、2符号；调用共享组件，不保留页面对象 |

所有可选函数先检查表长/ABI/函数指针。Core不保留模块提供的输入或结果缓冲区。
读取完成结果后消费会话；调用模块渲染时应立即复制结果到自身所有的存储。
`input_session(owner)`返回当前输入会话非零generation，接受/取消后下次请求改变；用于清空Provider临时拼音，防止取消后残留。返回0表示不在当前回调范围或没有会话。

一次只支持一个会话，不排队；结果未读取时新请求返回忙。只有提供者的事件能编辑。
Provider或调用者停用时清理会话，UI页生命周期取消在途输入。保留机器码的加载策略不变。
这是同地址空间原生模块接口，并非故障隔离或安全沙箱。

调用模块的典型逻辑：事件中检查80字节表，调用`request_input`；Core暂时切换到Provider；
接受/取消后自动返回该模块原页面；其render使用`read_input`读取状态2或3并更新自己的内容。
Provider决定字符和模式，Core只负责会话、所有者、复制、路由和通用渲染桥。

## 历史版本验证与边界

以下为早期版本的记录。当前尺寸和交互以 0.5.1 为准。

已完成普通`--all`及全量`--all --approve-cube all`两目标构建、主机native测试、66项Python测试，
两目标安装器静态检查。实际Core与Cube ARM模型验证管理专属入口、测试、大小写、空格、
UTF-8符号/退格、收起保存、返回取消和停用清理。独立所有者的会话边界由生产会话代码单测覆盖。中文词组、候选翻页、取消后新generation、输入/退格/选词保持字母176px、符号240px、候选80px的位置也通过两目标实际ARM模型。

```sh
python3 tests/run_native_checks.py
python3 tests/run_keyboard_cube_checks.py <精确目标AP> dist/<target>/cube-intake
python3 tests/run_official_cube_checks.py <精确目标AP> dist/<target>/cube-intake
python3 tests/verify_artifacts.py <target> --cube-intake
```

GUI、VFS与任务调度由模型提供；实机加载、横向手势、长输入、系统字体、蓝牙及长期运行待验。
本次基于公开接口、用户设计和本项目组件独立编写，没有读取或移植旧版键盘实现、拼音表、
AGPL Cube宿主或旧Chaos代码；旧功能台账的引用不代表移入其实现，也不宣称严格净室流程。

## 中文词库和交互（0.2.0）

中文键盘默认开启。按2026-12-11用户修正，收起键右侧是独立47px语言键，
中文显示EN切到英文，英文/符号显示中切到中文；英文123键进入符号，左箭头回字母。
输入页不再显示“输入方式”卡片。中文固定功能栏在336px设备上为47px收起、47px语言键、
171px候选栏、47px退格，间距4px/内距6px；
保持26px文字（P67映射24px），候选和字母各自横向滑动。

完整引入[AOSP原始词频数据](https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/+/49aebad1c1cfbbcaa9288ffed5161e79e57c3679/jni/data/rawdict_utf16_65105_freq.txt)，
固定提交49aebad1c1cfbbcaa9288ffed5161e79e57c3679，原blob28805ba68eb8df265c1d227fb99e841ff3302aef。
65,105条字词、38,991个拼音键，无删词。来源SHA-256和原始gzip保存在键盘子仓
`third_party/aosp/source.json`；独立生成器生成32键一块的前缀索引，736,448字节数据+4,876字节索引。
普通编译不联网、不解压原始词典，只编译提交的只读C表；检索和组合引擎由本项目独立编写，
没有导入AOSP输入法引擎。许可为Apache-2.0，包内`resources/licenses`包含LICENSE与原NOTICE，
遵循原有资源摘要、投递、清理规则。`cube/build.toml`的`licenses`字段显式声明这些文件。

- 连续全拼可选择完整词组，先显示最长匹配的词组前缀，再按该拼音组内的原词频排序。
- 比如`nihao`选择“你好”，`shurufa`选择“输入法”。选择前缀词后剩余拼音继续组合。
- 每组12候选，候选栏内滑动；输入页提供共享“上一组/下一组候选”卡片访问其余词。
- 空格选当前组首选；没有拼音时输入空格。退格先删拼音，拼音为空才删正文Unicode字符。
- 收起/切换语言先接受剩余拼音的首选词；无候选部分按原拼音保留。页头返回取消。
- 最大32个待组合字母、正文512 UTF-8字节。选词前检查整个词组容量，满时不写入半个词。
- 支持全拼词组，不宣称简拼、模糊音、统计整句解码、自学习、联网联想或下一词预测。

## 输入后滚动回到开头的修复

之前每次输入重建页面，所有新viewport都从0开始。现在共享`KeyboardScroll`在旧对象仍存活时
捕获实际滚动X，再在新组件布局后使用原生有界绝对滚动恢复，关闭动画；字母、符号、候选
分别保存，普通输入、退格、选词、大小写切换和布局往返不会跳回开头。新会话/新原生页重置，
销毁时丢弃句柄，避免对旧对象读坐标。实际内容缩短时由固件限制到有效范围。

两目标地址、参数、内存布局事实与AP探针分别见
`firmwares/<target>/abi/keyboard_scroll.md`、`tests/run_keyboard_scroll_abi_checks.py`。
业务与共享组件没有固件地址或私有对象偏移。已有研究元数据只用于定位候选接口；
正式绑定独立核对了精确AP并执行原始getter/setter指令，下层GUI服务仍是模型。

本轮66项Python与完整native测试、中文字典/模块C测试、两目标中文/滚动ARM模型、安装包静态检查通过。
实机连续滑动、字体覆盖、长时输入与加载耗时/内存继续待验。

## 2026-12-11：中文输入无可见反馈与连续按键修复

确认了两个独立问题：旧页面先显示112px语言卡片，再用最小480px文件查看器显示正文，
待组合拼音排在其后，落到204px输入区域之外；Core在等待150ms UI重绘时丢弃所有后续点击，
拼音连点会丢字。此前ARM用例每按一个字母都tick一次，只检查标签存在，没有检查是否在可视区，
因此未覆盖这两种实际交互。本轮修复了测试边界。

- 共享组件新增紧凑`input_preview`，直接显示正文UTF-8尾部和“拼音: ...”，
  不改动真实512字节正文。第一字母n就可见；过宽正文进一步缩短显示尾部，
  完整32字母拼音优先保留，卡片最多5行/184px，适合204px区域。
- UI追加可选`cube_input_ui_v1.input_preview`至64字节，旧60字节及全部前缀保持。
  只接受当前owner同步渲染，正文<=512字节UTF-8、拼音<=32 ASCII字母，指针不保留。
  Keyboard0.3.0检查完整表长后使用，旧宿主不能默默退回不可见的文件面板。
- 顶部独立`keyboard_language_key`在x57/y6/47×47，收起键x6；
  中文候选条改到x108/w171，英文shift为x108/w83、123为x195/w84。
  符号页同样保留收起和独立语言键，返回字母按钮在x108/w171。
- 旧对象和动作表仍存活、同一输入会话等待重绘时，继续按到的字符/空格/退格事件按顺序处理；
  不在回调内删除正在处理事件的对象。布局切换、选词和其他页面动作继续等待新帧，
  防止按旧候选“你”却选中新状态里的“你好”。

`tests/run_keyboard_cube_checks.py`现在不等待重绘连点HAO、QW，并插入旧候选点击；
验证完整nihao、候选不被误选、第一字母和完整拼音处于可视区、47px语言键位置，
同时继续检查字母/符号/候选的滚动保持、选择、返回取消和停用。两目标实际ARM模型通过；
完整native/66项Python及两目标六模块回归通过。

按用户授权阅读旧Chaos：`docs/KEYBOARD.md`，`supervisor/src/keyboard.rs`的说明、
输入区显示局部和索引行，及`supervisor/src/page/keyboard.rs`。该快照根许可为AGPL-3.0，
仅参考正文/待组合拼音同时可见、独立语言键等用户行为，不复制旧键盘/候选/固件包装实现或数据。
本地快照没有可确认的独立Git HEAD，文件SHA-256如下，不伪造参考Commit：

| 文件 | SHA-256 |
| --- | --- |
| docs/KEYBOARD.md | 039525054875a815d631f004262d1fbe2cf14e7a19842a551001bba9a23f5c2c |
| supervisor/src/keyboard.rs | b1a15e95a0617159d2ad1ff61b2f7e4fb9cbeb9b93b6504bf474d8726eec5f47 |
| supervisor/src/page/keyboard.rs | f54c6bb6475ffb99d8362ee94cb25cad1ac520c0650717c08134f9cb986dfb01 |

同一实现Agent接触过以上源码，不宣称严格净室隔离。Figma仍为只读，新的语言按钮位置
依据用户明确修正；所有新控件在共享组件仓实现。真机触控/字体覆盖/长时输入继续待验。


## 2026-12-11：纯数字九宫格与设置输入（0.4.0）

新增共享 `numeric_keyboard_panel`，沿用既有键帽与退格图标。面板218px，
三列104px宽、47px高、6px列/行间距，1–9，下排确定/0/退格；无字母、语言切换、
符号、滚动。Core为预览保留182px内容区；页头返回取消，确定接受并返回原业务页。
键盘自有页面新增“数字测试”，仍仅从模块管理进入。

CBA1 ABI版本仍为1，原80字节宿主前缀不变，追加至92字节（UI仍64字节）：

| ARM32偏移 | 函数 | 约定 |
| --- | --- | --- |
| 80 | request_numeric(owner, initial, length, completion_action) | 复制纯ASCII数字或空串；最多512字节。编辑时也拒绝其他字符。action=0由caller render读取，否则在恢复原页面后以caller自己的同步event通知接受/取消。 |
| 84 | input_kind(owner) | 当前回调的会话：0文本、1数字、UINT32_MAX无可访问会话。 |
| 88 | set_screen_timeout_ms(owner, ms) | 正的int32毫秒；仅本owner当前UI event，走精确固件原生属性/刷新。 |

通知后caller必须先read_input确认状态为ACCEPTED，再应用设置；取消、Provider停用、
校验失败不修改系统值。普通request_input保持原有render读取约定，不向旧模块投递新事件。
亮度自定义限制1–1200nit，保持自动亮度状态；自动熄屏修改限制1–2147483整数秒，
转换毫秒前校验溢出。输入空值/0/超范围显示输入无效；Provider未启用显示键盘不可用。
每次确认只应用一次。模块停用不回滚已经确认的系统设置。

构建报“requires clean, pinned submodule”时，应先在子仓提交，然后在主仓暂存/提交对应
的gitlink更新；不要绕过精确提交检查。完整构建仍为 `python3 build.py --all --approve-cube all`。
`tests/run_numeric_input_checks.py <AP> dist/<target>/cube-intake` 运行真实Core/模块ARM代码，
覆盖九宫格几何、跨模块输入、接受应用、取消/无效输入、自动亮度保持和Provider停用。
固件系统设置、GUI、VFS及线程仍有模型边界；真机触控、亮度和实际熄屏待验。
# 键盘输入规则

命令输入会通过 `input_kind=2` 标识，键盘打开时默认使用英文小写布局。NSH 的输入页使用该类型，因此不会先进入中文拼音页。

共享文字键盘的空格键右侧提供独立的 Enter 小按钮，事件值为 `CUBE_KEYBOARD_ENTER`（135）。它提交当前输入会话并沿用宿主的完成和回调路由，英文、中文、符号页面共用该行为。
