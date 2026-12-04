# Chaos 插件开发文档

这套文档对应本仓库当前代码，而不是未来接口提案。独立插件是一个独立 Git
仓库，可以在不加入 Core Submodule 的情况下编译、打包和经批准后运行。
SDK ABI 为 **2**，组件绘制表 PluginUi ABI 为 **1**。
设备插件目录固定为 `/data/chaos/plugin/<模块文件夹>/module.elf`，同目录也可放
`module.chaos-module`；支持模拟器直接导入，进入插件管理页自动重读刷新。
列表只表示启用状态，点击打开详情，通过“开启”开关启停，再点“进入插件页面”。

## 阅读顺序

1. [快速开始](getting-started.md)：环境、独立仓库、构建 Demo 和批准安装包。
2. [SDK 与生命周期](sdk-and-lifecycle.md)：所有当前公开 API、C ABI、错误和资源所有权。
3. [组件库与页面](ui-components.md)：全部支持组件、参数、交互和关闭规则。
4. [包格式、目标与投递](packages-and-delivery.md)：CHM1、N67 载荷、请求/响应协议。
5. [测试与排障](testing.md)：实际命令、拒绝路径、验收项目和当前限制。

## 支持矩阵

| 能力 | P67 / 3.101.043 | N67 / 3.1.190 |
|---|---|---|
| 独立 ARM 编译、`.chaos-module` 包 | 支持 | 支持，载荷为 N67 descriptor bundle |
| Core 运行中接收、校验、首次加载 | 默认 Core，原厂 insmod | 默认 Core，现有 N67 materializer / MPU 后端 |
| SDK 设备信息、目录预览、文本、组件页面 | 支持 | 支持 |
| 停用 / 同版本重新投递启用 | 支持，保留驻留代码 | 支持，保留驻留代码和 MPU region |
| 不同版本机器码热替换 / 热卸载 | 尚未实现 | 尚未实现 |
| 运行时新增批准摘要 | 尚未实现，须重建 Core | 尚未实现，须重建 Core |
| 独立模块真机、蓝牙、断电恢复 | 待验收 | 待验收 |

`python3 build.py --all` 直接生成所有机型的完整 Core 安装包，自带插件管理和投递线程，
路径是 `dist/<target>/chaos-installer.bin`。不要求构建/加入 Example，不需要 `--p2-probe`。
旧 `--p2-probe` 只额外选择测试输出目录；后端仍处于主机验证、真机待验收阶段。
这不是隔离沙箱：插件是同地址空间的原生代码，构建者只应批准审查过的包。
SHA-256 固定批准内容，不是发行签名。

## 示例仓库

[Chaos-Example-Module](https://github.com/Chaos-Module/Chaos-Example-Module)
独立提供“组件测试”页面，覆盖本库全部现有控件、样式变体及更新接口。
它不是 Core 子模块。完整源码可从该仓库独立维护；本轮未推送远端。

设备差异只在 Core / firmware adapter，插件不读取私有结构、不硬编码固件地址。
组件必须调用 `Chaos-UI-Components`；缺失组件先在组件库新增、验证和提交。
