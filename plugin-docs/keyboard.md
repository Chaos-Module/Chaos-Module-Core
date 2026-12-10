# 默认内置键盘 Cube

对应旧功能 `CH-INPUT-001` 的本次范围是用户确认的英文大小写、数字符号、空格、
Unicode 退格和收起。独立源码仅位于 `modules/Chaos-Module-Keyboard`，Apache-2.0。
当前真实子仓库提交 `a647bf2`，共享组件提交 `9cceb6c`；无已授权公开远端，
`.gitmodules` 指向唯一源码工作副本的本地路径。正式分发前仍需发布可获取的提交。

## 使用和编译

模块管理 → 键盘 → 进入模块 → 测试。页面属于模块；Core 主页、工具更多不显示键盘。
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
P67安装器版本为1.2.15。N67继续没有自启动入口。

## 设计与交互

最新设计：https://www.figma.com/design/cZNPeF8Yc7roQqrffOHXr7/Chaos-Module?node-id=281-41
核对节点281:41、281:47、281:53及固定功能栏280:225、280:150、280:74，以及中文键盘280:300、固定中文栏280:375、候选文字280:310。
MCP取得小写状态的详细结构和原始SVG；其余状态受到Starter额度限制，使用Figma+EX
只读核对。没有改动原设计。所有绘制通过共享 `keyboard_panel_stateful` / `keyboard_keycap` / `keyboard_candidate_strip`。

- 固定196px面板，6px内边距，47px圆键，顶部功能键固定。
- 字母区500px、符号区600px，横向滑动；字母步长50.25px，行步长43px。
- 下箭头收起并接受输入；页头返回取消本次修改；离开活动页取消，销毁清空会话。
- 大写锁定只改变输入大小写，键面按设计保持大写字形；符号页左箭头回英文。
- 原始SVG随组件仓保存；选中箭头沿用导出路径填充灰色，返回英文沿用已有左箭头。
- 无底部进度条；不添加设计外的提交、清空或独立数字页。

实际差异：固件整数坐标将1.5px描边取整为2px，部分半像素坐标取整。
N67使用原生动态26px字体；P67当前已验证原生字体仅24/28/32/40px，26px请求映射24px。
未导入新字体或借用其他目标ABI。实机字体与触控效果待验。

## 公共输入 ABI

`sdk/include/cube_plugin.h`：保留原56字节宿主前缀，追加输入至76字节，再追加会话generation至80字节；
共享UI保留原52字节前缀，追加键盘渲染函数至56字节，再追加中文候选渲染至60字节。旧模块按原长度继续使用。
输入模块激活时注册Provider，声明其独立页面；注册成功的Provider自动不显示在工具列表。
管理页对已启用且有页面的模块显示通用“进入模块”卡片，不含键盘业务特判。

| 函数 | 调用范围 | 行为 |
| --- | --- | --- |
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

## 验证与边界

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

中文键盘默认开启。输入页“输入方式”共享卡片循环中文→英文→数字符号；这是页面组合，
不在设计的候选栏内额外塞入语言键。设计原型没有定义语言切换或候选展开操作。
中文固定功能栏在336px设备上为47px收起、222px候选栏、47px退格，间距4px/内距6px；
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
