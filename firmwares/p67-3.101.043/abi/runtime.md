# 入口与图片 ABI 核验（2026-12-04）

适用目标仅 `p67-3.101.043`，AP SHA-256：
`519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec`。
本次实际重算摘要，读取原始 AP 并独立反汇编；未修改、打包或提交固件。

## 注册与页面

- `app_install @0x0CA6A30C` 的成功路径在 `0x0CA6A44A` 调日志后直接返回，未定义 R0 状态值；`0x0CA6A454` 的拒绝路径直接返回。接口视为 `void(app_desc, pages, count)`，成功由 `app_lookup` 确认。把残留 R0 当错误码会在实际安装后跳过 launcher 和设置入口。
- `0x0CA6A3F4..0x0CA6A406` 从输入数组读取页面描述符指针并存进分配的注册数组；不保留输入数组。页面描述符必须静态存活，局部指针数组可在调用结束后释放。
- `0x0CA6AF60..0x0CA6AF68` 调用 create，参数为 `(page, page.root_object, start_data)`；root 在 `page+48`，create 在 `+76`。
- `0x0CA6A962..0x0CA6A96A` 调用 resume `+80`。
- `0x0CA6ABDE` 调用 UI destroy `+100`，随后在 `0x0CA6ABEE` 删除 root，`0x0CA6ABFE` 清零 root。`+96` 属另一生命周期槽，不能当 UI destroy。

Core 保留 create 记实例、resume 挂载一次、UI destroy 取消 timer 的策略。主机测试验证拒绝安装、成功确认、已占 ID 跳过、幂等注册、重复 resume、销毁后不挂载及新实例重建；32 位真实描述符尺寸/偏移仍由交叉编译的 const 断言检查。

## 图片

固件调用点 `0x0C4C8280..0x0C4C828C`、`0x0C4CA0F6..0x0C4CA104` 均先清 R1 再创建图片，随后调用 setter 设置资源。create veneer `0x0C588D58` 跳到 `0x1C06CAC1`；setter veneer `0x0C587FA0` 跳到 `0x1C06CEB5`。

因此图片源应在创建成功后设置。create 的第二参数不是资源路径；Canopus 的符号事实记录进一步将其标为同步借用的初始化选项。AP 调用点足以证明本次修复所用的 `NULL` + setter 契约，未将 ROM 函数体称为本次已独立恢复。

## 设置表

启动 `0x0C0C0034..0x0C0C004C` 将 LMA `0x2CDC40E8` 拷到 RAM `0x200C7A70..0x200EB9AC`；AP 文件偏移 `0xD0FB8C` 对应设置表 `0x200D3514`。实际比较十字数据与 [settings.toml](settings.toml) 一致。槽 1/2/3/5 分别为 kind/create/bind/count，实例镜像偏移 `0x5C`。count `0x0C5663A8` 返回 10 减一个布尔值，因此接受 9–10 行。

新预检先检查全局表，再检查稳定 live 表，全部通过后才写入四个槽。原始值与 RAM 范围集中在目标 ABI 配置，构建阶段拒绝缺失、目标错误、类型错误、未对齐和越界配置。外来全局 Hook 返回 `-301`，临时 live 不匹配返回 `-303`；只对后者持续等待，状态相同不重复写闪存。

## 审查与验收边界

研究 Agent 阅读旧 Chaos 的行为及局部源码、Canopus 两份图片符号事实记录，没有导入其实现。独立审查 Agent 只读取本项目及精确 AP，确认上述接口和修改，未读取旧实现。整个项目不宣称严格净室；来源接触记录见根 PROVENANCE。

主机/静态通过不等于设备通过。尚需在重启清除旧驻留模块后验证：手动注入、设置列表底部 Chaos 行、两种入口打开主页、上下滚动、退出重进、息屏唤醒及销毁后的 timer 回收。不能热卸载旧代码或覆盖未知 Hook 以绕过这些门禁。
