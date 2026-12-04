# 包、目标与投递协议

## 精确目标

| Target | AP SHA-256 | 运行映像 |
|---|---|---|
| p67-3.101.043 | 519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec | ARM32 little-endian ET_REL，原厂 insmod |
| n67-3.1.190 | 3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f | experimental N67 descriptor flatbundle |

同源码按目标分别编译打包，禁止把P67地址/私有ABI带到N67。设备启动沿用用户指定的
运行时版本检测；包构建与批准仍校验Target/AP/SDK ABI，二者职责不同。

## `.chaos-module` / CHM1

```text
4 bytes  ASCII CHM1
4 bytes  little-endian uint32 JSON长度 M
M bytes  UTF-8 JSON对象（最多4096）
剩余     目标运行载荷（1..1048576 bytes）
```

当前必需JSON字段：id、name、version、target_id、ap_sha256、sdk_abi=2、
size_bytes（载荷长度）、sha256（载荷摘要）。包名/版本限制见module_package.py。
完整包不能追加额外字节；截断、摘要或长度不符拒绝。包不是zip，不含资源目录，
当前不能把任意图片/字体资产放进去冒充已支持的插件资源安装。

P67载荷用 `validate_artifact` 验证 ELF、描述符、ID和重定位。N67构建先验证同一ELF，
再转换为 descriptor bundle；批准验证其目标、头、fixup、ABI/ID与回调。
N67 Core bootstrap和插件 descriptor entry分为mode0/1，互不接受。
N67的统一部署文件名同样为 `module.elf`，**内容是本目标 `.n67b` 载荷，不能拿审计ELF代替**。
构建器在 `plugin/<id>/module.elf` 放置正确内容；P67该文件是真正的ARM ET_REL。

SHA-256固定批准内容；Adler-32只检查bundle/安装器损坏。当前尚无发行签名、
远程信任根或运行时更新批准目录。原生代码同地址空间，只有经审查的包应获批准。

## 模拟器直接导入与进入页面刷新

设备目录固定为：

```text
/data/chaos/plugin/<模块文件夹>/
  module.elf              # 可直接加载的目标载荷
  module.chaos-module     # 可选CHM1分发包，两者可以同时存在
```

模块文件夹建议使用稳定ID（如 `example_module`），也接受 `example-module`。
目录名规则为 `[A-Za-z0-9][A-Za-z0-9_-]{0,62}`，拒绝斜杠、点、NUL和路径穿越。
目录名与SDK模块ID分开；SDK ID仍为 `[a-z][a-z0-9_]{0,30}`。
非标准目录名只按与当前Core登记载荷完全一致的长度/SHA识别身份，不把连字符机械改为下划线。
同一身份出现在多个目录时显示“重复插件”，保留一份后重新进入即可。
构建器直接输出可复制的 `dist/<target>/plugin/<id>/module.elf`。
独立插件构建还在该目录输出 `module.chaos-module`，方便模拟器直接导入任一种或两种。
`modules/<id>/<id>.elf` 是审计/链接产物，N67不要直接拿它代替部署文件。

每次进入/重新恢复插件管理页，Core后台重新遍历目录并读取文件，UI显示“正在读取插件…”，
扫描完成更新列表。读取和摘要计算在工作线程，组件绘制在UI owner，不在绘制回调读取大文件。
新增、删除、替换文件后重新进入即可刷新；不是每帧轮询。列表最多64项，超限有提示；
目录缺失显示“暂无插件”，读失败显示错误，之后重新进入可重试。离开后迟到扫描不会重建隐藏页。

同目录有两种文件时优先 `module.elf`；它损坏时显示“校验失败”，不悄悄回退到包。
只有 `module.chaos-module` 时按CHM1魔数/有界头长跳过说明部分，提取尾部目标载荷。
设备信任本次Core构建批准的模块ID、版本、载荷长度及SHA，不信任文件自报的JSON元数据。
包载荷必须与已批准内容完全一致（含EOF），损坏或尾随字节拒绝；host批准包时仍完整校验JSON目标/ABI。

所有发现的插件文件都能点击进入详情；列表显示“已启用 / 未启用”或具体文件错误。
详情使用Figma130:934布局：开启开关106高，信息112高（长副文换行扩高），进入页面106高，间距8。
信息显示宿主登记的真实名称/版本/作者；可选`author`为最多64字节无控制字符文本，未提供则显示“未提供”。
不存在当前Core校验记录的文件保持未启用，详情提示“缺少插件校验信息”，不会执行。
本次界面变化没有移除构建时固定摘要的加载限制，也不将未知文件自动视为可信包。
开启后Core复制载荷到所选目录的stage、关闭/回读核对、rename为module.elf，再执行原有目标加载器。
若只有包文件，包保留、生成的module.elf与它共存。激活后保留在详情页，点击“进入插件页面”打开模块页面；
插件页返回详情，详情返回列表；进入详情不会自动执行代码。
未开启/无页面时入口不可点；无页面模块提示“此插件没有独立页面”。
关闭开关只停用业务并清理页面，保留ELF/包，下次可以重新开启；远程`disable`仍按原投递协议清理部署件。
停用失败时开关保持开启、显示失败，可重试。已驻留版本不会因为替换文件就热更新，换新版仍需重启。
进入目录只发现文件，不批量执行代码，不自动停用已经运行但文件被删的模块。

Core `dist/<target>/build-report.json` 的 `module_delivery.modules`（旧p2_probe别名）
给出 artifact、path、inbox、size_bytes、sha256。模拟器文件导入直接放到 `path`，
无需另写p2.request；批准额外第三方包的 `--approve-module` 规则不变。
Android客户端投递路径需同步采用新目录；本次未修改Android仓库或宣称蓝牙联调通过。

## 分发包的用途

`.chaos-module` 是载荷加模块说明，方便分发、host校验、批准和客户端导入。
`.elf` 是设备加载文件。开发者无需手工解析包，可以直接使用构建器输出的部署树。
也可用host验证器提取：

```python
from pathlib import Path
import tomllib
from toolchain.module_package import unpack_package
firmware = tomllib.loads(Path('firmwares/n67-3.1.190/profile.toml').read_text())
metadata, payload = unpack_package(Path('/path/example_module.chaos-module'), firmware)
Path('/tmp/module.elf').write_bytes(payload)
```

## 单请求邮箱

Core后台发布 `/data/chaos/p2.catalog`：

```text
chaos-core 2 n67-3.1.190 <AP SHA-256>
example_module <批准载荷SHA-256>
...
```

客户端先核对protocol2、目标、AP、模块摘要。每个请求生成全新的16位小写十六进制
token，以LF结束。先创建 `/data/chaos/plugin/<id>/`，完整上传并关闭 `module.elf.incoming`，写请求临时文件，最后同目录rename为
`/data/chaos/p2.request`。不能覆盖未完成请求，须等result对应token后再发下一条。

```text
0000000000000001 enable example_module
0000000000000002 status example_module
0000000000000003 disable example_module
0000000000000004 status *
```

enable优先消费incoming；没有incoming时可读取直接导入的module.elf或module.chaos-module。
后台将载荷复制到自己持有的stage，关闭后回读核对完整长度/SHA，再rename部署。
由UI owner执行注册/激活，不在传输线程操作UI。结果写临时文件后rename为
`/data/chaos/p2.result`，形式为：

```text
0000000000000001 example_module active
Chaos UI component gallery
```

status * 首行为 `token * statuses`，后续每行 `id status`。发布结果后客户端
再发下一请求；超时后先查询，不能据超时推断载入成功或任意重复加载Core。

## 响应状态

| 状态 | 含义 / 处理 |
|---|---|
| active / already_active | 已启用；可能附诊断文本 |
| disabled | 功能停用，module.elf与stage/inbox已清理，分发包/用户文件保留，机器码仍驻留 |
| delivery_required | 没有incoming/module.elf/module.chaos-module，需要导入文件 |
| unverified | 长度/SHA不符；拒绝入口，重新核对批准包 |
| inactive_with_files | 重启或前次中断留下文件，功能未启用；可停用清理或重新投递 |
| stop_failed | 停用失败，保留包及活动状态，不能删除仍使用的资源 |
| cleanup_pending | 已停用但文件清理失败，可重试disable |
| active_cleanup_pending | 模块已活动，但重复投递inbox清理失败 |
| delivery_failed / deployment_failed | 文件复制、回读或rename失败 |
| load_failed / activation_failed | 后端拒绝/资源不足，或SDK activate失败 |
| restart_required | 描述符异常或回滚不安全，重启后处理 |

非法请求被丢弃，客户端超时恢复。不存在独立update请求。
换新版必须重新构建包、更新Core批准摘要、重建实验Core并重启。

## N67特有限制

没有原厂insmod。Core使用已有materializer，每次首次载入拥有32字节对齐用户堆映像
和独立MPU region。先验证完整fixup，再配置/发布cache，最后返回描述符。
临时输入在返回前释放，成功驻留映像直到重启；停用不会rmmod或释放其机器码。
MPU最多8个区域且固件/Core也会占用，剩余不足时load_failed，不承诺64个并发映像。
代码/数据统一映像为RWX，不是隔离保护。缓存、功耗、调度及与其他加载器并发仍需真机验收。
N67没有自启动页面或注册入口；本次没有改变该用户规则。
