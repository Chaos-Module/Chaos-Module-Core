# 入口与图片 ABI 核验（2026-12-04）

适用目标仅 `p67-3.101.043`，AP SHA-256：
`519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec`。
本次实际重算摘要，读取原始 AP 并独立反汇编；未修改、打包或提交固件。

## 注册与页面

- `app_install @0x0CA6A30C` 的成功路径在 `0x0CA6A44A` 调日志后直接返回，未定义 R0 状态值；`0x0CA6A454` 的拒绝路径直接返回。接口视为 `void(app_desc, pages, count)`，成功由 `app_lookup` 确认。把残留 R0 当错误码会在实际安装后跳过 launcher 和设置入口。
- 原厂 `app_lookup` 在 `0x0CA69936` 从字面量 `0x0CA69968` 取全局槽 `0x200EB640`，槽保存主注册表头。记录的前向指针在 +4，ID 在 +16；命中返回记录，未命中返回空。P67 Mirage 通过 NSH `xd` 核对链表闭合、尾指针、49 个互异 ID 和 +8 的包名字段。实际快照 ID 为 1 至 83，49 个包名均在安装数据库中，数据库另有 1 项。加载 Core 后，注册表头指向新增的 `chaos` 记录，ID 为 `0xCD`，原第一项的反向指针同步更新。运行 `python tests/run_native_app_registry_checks.py p67-3.101.043 <AP>` 可用模拟记录验证 16 位 ID、空表与变更后的查询。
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

## 2026-12-04：原生Core页面所需最小绑定

精确AP摘要不变，独立审查只读AP及新代码，没有复制旧实现。

| 能力 | 绑定/证据 |
|---|---|
| 普通容器 | C5881E1→1C028BB5；Lua CAAEE68..6C传parent,NULL，实体使用base class2CCE0308并将options转给init。与page_content的xwin class2CDBA8B4不同，不能拿后者当Card |
| remove_style_all | C587EB9→002BDDC5；Lua名称表→CAAA079→CAC0200与此veneer同目标 |
| 字体32/40 | 2010CF10由C4C13A4..13B8按font id1/size32初始化，2010CF34由C4C135C..1370按size40初始化；id表2CD18EA0[1]指向MiSans-Medium，不按邻址猜测 |
| text_color/opa | C588A71→002BE921，字段表text_color=prop58且stock C4C83DA..8410读取/调用；C588DA1→002BE94D与style_apply透明度实参一致 |
| timer删除 | 正确C588C09→1C0600A9；原绑定C588129跳到无关ROM00298DE1，本轮已纠正以保证新页退出可回收timer |
| property_get | C3DADB1，int(key,output,default)，没有cap参数；256B输出、空default、key≤126B。环境分支最大复制255B，服务分支读最多255B后在output[n]写NUL。stock以ro.product.model / ro.build.version调用。同步IPC无已核实耗时上界 |
| label字符串寿命 | 1C06F038..F090分配并复制输入文本，页面可传栈上的属性/显式UTF8换行缓冲，不保留其Rust引用 |
| MOVW/MOVT加载 | C1E5EC0 native relocation，TBH基址C1E5ED2，47/48槽都进入C1E60CE，解码imm16加symbol，仅48右移16，再回写并返回0；modlib REL链C1E722C/C1E7952调用。新产物两项addend均为0 |

组件驱动提供真实普通容器、扁平样式、颜色与24/28/32/40字体；页面只在UI生命周期回调绘制。三个页面描述符静态存活，各自pause/destroy停clock；延迟tick需匹配本页timer。关于设备值只读一次/页实例，错误显示读取失败。十字符显式UTF8换行后按实际行数扩展卡片，保留完整长型号。型号及固件从实际属性获取，不拿设计样例或编译target当运行时读数。

新绑定和页面仍需真机验收；主机模拟检查不执行固件文字布局。正文容器分配失败时保留header直至页销毁重建；同步属性IPC、实际字体行高、长页滑动及息屏返回仍应在设备验证。本轮没有新增持久化设置或动态加载后端。

## 更新提交与开机身份探针（2026-12-04）

同一精确 AP（摘要见本文件开头）核实：

- Lua os 方法表 LMA `0x2CD47EE4/EC`：`remove` → `0x0C6E8795`、`rename` → `0x0C6E8761`。rename 包装读取两个字符串参数，调用 `0x0C1D12E8`，通过 `0x0C6CBFD0` 返回文件操作结果；不是执行 shell `mv`。安装器以 `.new` 暂存、关闭及分块回读后调用该接口；失败不删除原 KO。目标文件系统替换及断电持久性仍需设备验证，不把主机 rename 模型当作断电事务证明。
- 模块停用清理直接使用 `0x0C1D2445` 的 `unlink`，与 Lua 的文件或目录复合 `remove` 分开。AP 的 `0x0C1D24AC` 调用文件系统 unlink 槽，负值路径取当前任务的 errno。Core 仅将返回 `0` 或 errno `ENOENT` 视为目标已经不存在。
- 工作任务在空闲时通过 `0x0C1F5D0D` 休眠。AP 将微秒拆为秒与纳秒并调用 `0x0C2089DC`。目录及原厂装载测试继续使用实际 AP 指令，休眠、调度及写入后原子重命名由模拟系统服务建模。
- XIP 版本字符串含 NUL 位于 `0x0C0C0810`，完整 Build 含 NUL 位于 `0x0C0C0850`；`0x0C20ADBC` 的 Build getter 从 literal `0x0C20ADCC` 直接返回后一个地址。值与本目标 profile 的 version/Build 一致。
- `profile.toml[boot_identity]` 集中登记只读探针地址和映射边界；按2026-12-04用户后续要求，`match_build=false`，Core constructor 在调用任何固件 API、初始化模块和创建 UI 资源之前仅逐字节 volatile 比较版本（含 NUL），不读取Build字符串，不匹配只返回。历史的版本+Build策略已被覆盖，不声称计算了整个运行时 AP 的 SHA-256。
## 2026-12-06：文件图片内存与缓存

以AP SHA-256 `519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec` 独立核对。
`C1F9064`将alignment/size从R0/R1转到R1/R2，加载user heap调用`C1F8500`，失败置errno12；
`C1F8FF8`将pointer移到R1并对同一heap调用free。与原厂ELF加载器的内存model一致。
启动`C0C0AC8..B08`与字面量B20/B24/B28确认AP[4D440:CD940]映射到执行别名1C000000。
`1C0596D4`调用header失效`1C0597FC`，创建source/type key，交给global+128的cache drop；
只传本页持有的descriptor，不传null清系统缓存。AP中ARGB8888文件头与本仓已有imagegen一致，
运行时descriptor另有data_size和像素指针。先删控件，再失效，再释放。
三格式解码、两个descriptor/pixels分配的释放次序通过实际Core ARM检查；GUI/GPU缓存内部为model，真机待验。
