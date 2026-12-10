# 快速开始

## 环境

- Python 3.11+，Rust 1.99.0，target `thumbv8m.main-none-eabi`。
- LLVM clang 和 ld.lld（本仓构建实测版本以 build-report 为准）。
- Core checkout，以及已初始化的官方/UI 子模块：

```sh
git submodule update --init --recursive
rustup target add thumbv8m.main-none-eabi --toolchain 1.99.0
```

Core SDK/UI 当前由构建器通过 Cargo patch 注入，第三方仓库无需嵌套 Core。
已提交的 Cargo.lock 必须与依赖兼容，构建使用 `--offline --locked`。
示例已提供锁文件。新项目首次可使用相同 SDK/UI patch 执行
`cargo generate-lockfile --offline`，核对后提交；正式构建不自动改锁。

## 构建示例

在 Core 目录执行（路径按本地 checkout 调整）：

```sh
python3 build.py --target n67-3.1.190 --module-path ../Chaos-Example-Module
python3 build.py --target p67-3.101.043 --module-path ../Chaos-Example-Module
```

也可以在 Example 目录运行：

```sh
python3 build.py --core ../Chaos-Module2 --target n67-3.1.190
```

输出在 Example 自己的 `dist/<target>/modules/example_module/`，不会登记 gitlink。
包括 ELF、目标运行载荷、`.chaos-module`、`package-source.json` 和
`build-report.json`。N67 使用 `.n67b`；P67 的运行载荷就是 `.elf`。
report 记录模块源码 Commit/dirty、SDK/UI Commit、Rust 工具链、精确 AP、
目标和载荷摘要。修改源码后先提交，再重建，便于核对源码版本。

## 旧版探针与可选的第三方包批准

选择目标并启用旧版探针：

```sh
python3 build.py --target n67-3.1.190 --p2-probe
```

需要批准额外插件时，再按单个目标构建：

```sh
python3 build.py --target n67-3.1.190 --p2-probe \
  --approve-module ../Chaos-Example-Module/dist/n67-3.1.190/modules/example_module/example_module.chaos-module
```

每个额外包重复一次 `--approve-module`；最多 64 个批准模块（含官方模块）。
未知目标、重复 ID、错 ABI、包不完整或不支持的 ELF/载荷格式会失败。
当前已登记的官方子模块必须清洁且精确匹配主仓 gitlink。默认发现并批准当前目标的官方模块，但不自动加载或启用它们。

实验安装包输出到 `dist/n67-3.1.190/p2-probe/chaos-installer.bin`。
**重启清除旧 Core 驻留后**手动注入该实验包。已有驻留 Core 时，表盘更新只写盘，
不会热替换正在运行的 Core，必须重启切换。

## 投递并打开

用 [投递协议](packages-and-delivery.md) 上传包内的运行载荷，提交 enable 请求，
等待相同 token 的 `active`，或将构建输出的 `plugin/example_module/module.elf`
或 `module.chaos-module` 导入模拟器 `/data/chaos/plugin/example_module/`。随后打开：

`Chaos 主页右上角 ⋯ → 更多 → 插件管理 → 插件详情 → 开启 → 进入插件页面`

Core 的“工具更多”页面仍是顶部“更多”、内容“工具”；原有文件管理卡片继续仅展示。
“插件管理”属于Core，放在主页右上角打开的“更多”中、“关于”之前；副标题为
“管理第三方chaos插件”。管理页双行卡片显示注册页标题和批准包的真实版本，
未登记的作者不会使用设计样例代替。
进入插件管理会重新读取目录，显示未启用、已启用或具体文件错误。
点击模块进入详情，用“开启”开关启停；停用会保留文件。部分插件没有独立UI，入口会提示不可用。
独立构建的 `dist/<target>/plugin/example_module/` 已包含两种可直接导入的文件。
新版 Android 同步器是否接受 N67 目标需单独联调，本项目未修改 Android 仓库。

## 从示例创建自己的插件

- 建立真正的独立 Git 仓库，按项目要求使用 Apache-2.0；配置自己的 remote。
- 修改 Cargo 包名、module.toml 的 id/name/version、描述符 ID，保持一致。
- `id` 格式 `[a-z][a-z0-9_]{0,30}`，版本 `x.y.z` 或有限的 `-suffix`。
- Manifest 保留 `entry = "CHAOS_MODULE_DESCRIPTOR"`、`sdk_abi = 2`。
  仅声明经过适配的 targets。当前 capability 名称是声明，不能冒充隔离权限。
- 用 `ModuleDescriptor::new(id, activate, deactivate)` 导出描述符到
  `.rodata.chaos_module_descriptor`，目标构建 `no_std`、abort panic、staticlib。
- 通过 Host API 使用能力；通过 `PluginUi` 和组件库渲染，关闭时清空句柄。
- 不应导出 init_array，或依赖动态解析固件符号；校验要求未定义符号为零。
- 构建、测试、提交模块，批准包，重建实验 Core 并重启进行真机验收。

## 子模块工作区位置

业务子仓库只在当前Core项目的 `modules/Chaos-Module-<FeatureName>/` 中建立、开发和维护，
不得在Projects根目录或其他项目外位置另建源码副本。真实远端直接克隆到modules目标位置；
没有远端时在该位置初始化真实Git仓库并以同一路径登记本地Submodule，正式发布前再配置远端。
`.git/modules/` 是Git元数据，不是重复源码。不要重新创建用户已删除的外层副本。
