# Chaos

面向 Xiaomi Vela / NuttX 穿戴设备的原生框架与模块体系全量重写。首发研究目标为 Xiaomi Smart Band 10 Pro，固件 **3.101.043**，初始 Target ID **`p67-3.101.043`**。设备侧以 Rust 为主，必要时 C / ASM / Lua；主机构建优先 Python，具体工具链以实测为准。

本仓库已完成 **P0 文档、资料治理与静态功能盘点**，P1未开始。没有运行时代码、业务模块、构建入口或可安装产物。动态加载是优先验证方向，加载后端尚未选择；不能用本文或旧项目结果认定设备可用。本次工作已停在P0，P1另行开始。

## 目标与边界

通过新SDK与适配层逐项独立实现旧Chaos的实际用户行为、系统效果、配置与资源生命周期；每个独立业务功能采用真实独立Git仓库，以固定Commit的Submodule集成。Core不含具体业务逻辑，设备/固件差异集中于Adapter，Presentation适配屏幕与输入。

新项目及官方业务仓库使用 [Apache-2.0](LICENSE)。研究资料包括AGPL项目、专有固件与未确认许可资源，仅供研究，不属于本项目许可范围；不复制、翻译或机械改写其实现。研究接触与未来独立实现要求见来源记录。

## 当前资料

| 文件 | 内容 |
|---|---|
| [AGENTS.md](AGENTS.md) | 完整开发规范、阶段与提交要求 |
| [REFERENCES.md](REFERENCES.md) | 固定旧版/Canopus/Minecraft提交、固件与文档指纹、资料缺口 |
| [PROVENANCE.md](PROVENANCE.md) | 逐组件许可边界、实际接触范围与独立实现约束 |
| [ARCHITECTURE.md](ARCHITECTURE.md) | 已确定的职责/依赖规则和未验证的加载/ABI决策 |
| [FEATURE-PARITY.md](FEATURE-PARITY.md) | 109项功能与边界，64个p67页面、122个固定控制项、36个协议码及14个RW6页面映射 |
| [ROADMAP.md](ROADMAP.md) | P0验收、P1最小任务及后续阶段门禁 |

旧版功能基线固定为 [b2dcd6b9315552d5becce52a2181cc322f8f9a51](https://github.com/WenHuaYiYang/Chaos-Module/tree/b2dcd6b9315552d5becce52a2181cc322f8f9a51)。台账区分静态源码存在、实验、历史移除与未确认；所有新版功能仍未实现，所有真机行为仍未由本次复测。

## 项目目录与本地资料

当前只创建P0必需的九个根文件（含隐藏的 `.gitignore`）；不预建Cargo workspace、空crate、模块仓库、Target绑定或发行目录。长期目录按AGENTS与实际纵向需求增长。

- `Research/`：已有参考Git仓库、固件及本地文档，默认只读、忽略、不参与正式构建。保留现有本地改动，不重写历史。
- `Chaos-Module/`：用户现有本地图稿目录，已忽略且保持原位置；不是新项目源码目录，也不是业务Submodule。P0没有开展UI实现；UI前应通过Figma+EX查看最新设计。
- `.local/`：忽略的私人资料定位与核验记录，包含原始REFERENCES清单备份；不进入公开Git。公开文档只给相对位置/来源与摘要。
- `.git/`：本次建立的主仓库，`main`分支；无远端、无推送，无业务子仓库或gitlink。

## 验证与下一步

P0只执行资料/提交身份、AP与文档摘要、功能入口映射、文档链接、Git与忽略规则检查；不运行旧安装器或有副作用固件代码。具体命令与结果见ROADMAP。当前无构建命令可运行，`python3 build.py`等是P1以后待实现接口，不是现有能力。

P1先确认精确镜像/运行时身份及最小ABI，固定实测工具链，独立建立ELF/KO构建与校验、非持久化手动Loader、Core原生入口及HelloWorld UI；须在界面实现前研究设计稿。两个独立模块、API Table调用及加载后端选择由P2门禁控制，不能提前宣布成功。
