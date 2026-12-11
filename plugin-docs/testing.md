# 测试、验收与排障

## 主机与包检查

```sh
python3 tests/run_native_checks.py
cargo test --locked -p chaos-sdk --lib
python3 -m unittest discover -s tests -p test_module_package.py
```

测试依赖 Unicorn/pyelftools/Pillow 等；本地验证使用临时Python环境，
它们不是设备端依赖。缺失依赖时应安装到独立环境，不把跳过当测试通过。
模块构建器已检查ARM/描述符/未定义符号；N67额外检查bundle/fixup和入口模式。
包回归覆盖两个真实ARM载荷、错误目标、损坏、截断、尾部追加、ID/ABI和回调校验；实际C物化器核对两基址的descriptor/回调重定位。N67还验证分配失败、MPU耗尽/配置失败的清理和后续重试。

## 两目标真实ARM指令模拟

先用 `python3 build.py --target <target> --p2-probe` 构建每个目标的旧版探针。
测试组件画廊时，再为相应目标构建 Example，并在探针构建命令中追加 `--approve-module`。
使用对应**原始精确AP**（不提交或分发固件）：

```sh
python3 tests/run_n67_module_checks.py /path/to/n67/vela_ap.bin dist/n67-3.1.190/p2-probe
python3 tests/run_plugin_directory_checks.py /path/to/n67/vela_ap.bin dist/n67-3.1.190/p2-probe
python3 tests/run_plugin_directory_checks.py /path/to/p67/vela_ap.bin dist/p67-3.101.043/p2-probe
python3 tests/run_p67_core_probe_checks.py /path/to/p67/vela_ap.bin dist/p67-3.101.043/p2-probe
python3 tests/run_p67_gallery_checks.py /path/to/p67/vela_ap.bin dist/p67-3.101.043/p2-probe
python3 tests/verify_artifacts.py n67-3.1.190 --p2-probe
python3 tests/verify_artifacts.py p67-3.101.043 --p2-probe
```

N67运行实际编译的stage/Core/materializer和三个独立模块。P67运行精确AP的原厂
loader和实际Core/Example。检查缺投递、错SHA拒绝、模块同时驻留、目录输出、启停、
保留用户数据、同版本重传及页面渲染。Gallery覆盖组件、滚动配置、按钮/开关/进度/
文字变色、返回、关闭清空句柄、重进及当前页停用。

GUI/VFS/线程调度/MPU/cache由模型提供，像素渲染、触控、蓝牙、耗电、缓存一致性
与断电持久性没有因此通过。当前没有本轮独立插件真机结果。

## 真机测试顺序

1. 确认目标版本和恢复通道；重启清理旧驻留Core，手动启动对应实验安装包。
2. 读取catalog，核对target/AP/批准摘要；先投递一个模块，等待匹配token的active。
3. 从主页右上角的Core更多页打开插件管理，点列表进入详情；确认开启开关、真实插件信息和进入页面入口，再打开组件测试，逐屏滚动检查全部控件、字体、留白、返回图标。
4. 点三种按钮/交互卡片/设置行，检查文字变色、开关及进度；危险样式不做文件操作。
5. 插件页返回详情、详情返回列表，重进和息屏恢复；关闭开关确认文件仍保留，重新开启；测试停用失败时开关保持开启；检查没有遗留回调或错误入口。
6. 测错目标包/损坏包，确认被拒绝；重启后检查inactive_with_files与清理/恢复。
7. 分别记录P67/N67真实结果与日志，不把正常Core既有实机反馈当独立插件通过。

## 常见问题

| 现象 | 核对 |
|---|---|
| 没有“插件”入口 | 重新运行--all生成当前完整Core；确认安装dist/<target>/chaos-installer.bin；旧Core驻留须重启 |
| 插件目录为空 | 文件是否位于plugin/<模块文件夹>/module.elf或module.chaos-module？重新进入自动刷新；只有incoming不会列出 |
| 缺少插件校验信息 / 校验失败 | 核对当前Core批准目录及目标载荷；两格式共存优先ELF，不会用包掩盖损坏ELF |
| 新Demo仍显示旧内容 | 同版本驻留代码会复用；新代码需要更新批准Core并重启 |
| unverified | 上传的是包内目标载荷还是CHM1整包？catalog/report是否与当前Core一致？升级Core后旧部署摘要会与批准目录不符，随包模块启动时会从安装器的 `cube-<id>.cube` 资产重新部署，仍报错则核对资产目录是否部署成功；外部包删除部署后不在模块列表，需要重新投递 |
| build报--locked | 提交正确Cargo.lock，用相同SDK/UI patch生成；不要静默去掉正式构建锁 |
| N67 load_failed | 检查MPU/内存余量、bundle目标/头、cache/固件日志；不要尝试P67 insmod |
| 页面创建失败 | PluginUi版本/表长、root、内存和render返回值；close须处理部分初始化 |
| stop_failed / restart_required | 保留驻留文件，记录日志；无法安全恢复则重启 |
| 目录预览失败 | `/data`是否可读、read_data_directory扩展是否存在；当前不是任意路径接口 |

## 当前发布边界

没有发行签名、运行时更新批准目录、任意第三方包即装即用、不同版本热替换、热卸载、
插件资源目录安装/恢复、多模块依赖拓扑、通用timer/task/hook服务或稳定第三方市场。
这些不应作为已实现能力写进插件介绍。N67自启动仍不支持，只有P67保留该入口。


## 2026-12-05 目录识别与详情页回归

`tests/run_plugin_directory_checks.py <AP> dist/<target>` 在P67/N67实际编译Core上通过：
连字符目录、未知文件可见、两格式共存、别名摘要识别、重复身份、损坏后重试、
进入详情不加载、开关启停保留文件、无页面入口、返回后刷新及64项上限。
P67另注入停用失败，验证开关保持开启、提示失败且可重试。
`run_p67_gallery_checks.py` / `run_n67_module_checks.py` 在包含Example的Core上验证
列表→详情→进入插件页面→返回详情→重进，以及UI关闭与回调清理。
P67画廊还检查新增ToggleCard轨道76×46、滑块36×36、开关前后5px内边距。
主机34项Rust及42项Python通过，ARM内存函数80组通过。

主仓功能提交`f4e8f84`，组件库`9baa6ea`，Example `65d87c7`；均为本地提交，未推送。
这是Core公共基础设施，无直接对应的旧业务功能ID；真机像素/触控/启停验收仍待完成。

## Lua 安装器回归（2026-12-11）

P67/N67 共用 `loader/watchface/loader.lua`。Lua 安装流程仅以系统版本作为兼容性门禁，
不再预检包内文件的大小/Adler-32、阻止覆盖不同内容的资源，或在写盘后回读比对。
打开、读取、写入、关闭和原子替换失败仍会报错；驻留 Core 更新后仍需重启。
N67 原生加载后端的内存所有权、映像格式、ABI 和执行安全检查保持在加载层。

注入日志使用组件库 `lua/log_view.lua` 的固定视口，完整显示最多 96 行内容，
纵向滚动查看，CLEAR 清空；文字限制在内容区内，不覆盖下方按钮。

全量构建命令：

```sh
python3 build.py --all --approve-cube all
lua tests/loader_updates.lua dist/p67-3.101.043/cube-intake
lua tests/loader_updates.lua dist/n67-3.1.190/cube-intake
```

本次两目标编译、P67 33 项/N67 8 项 Lua 场景、8 项 Python 渲染/目标隔离测试、
两目标 `verify_artifacts.py --cube-intake` 均通过。产物为各目标
`dist/<target>/cube-intake/chaos-installer.bin`。尚未实机验证本次触屏滚动。
