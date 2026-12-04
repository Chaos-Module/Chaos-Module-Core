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
N67的 `.ko` 部署路径为现有投递协议名称，**内容是 `.n67b`，不是原厂KO**。

SHA-256固定批准内容；Adler-32只检查bundle/安装器损坏。当前尚无发行签名、
远程信任根或运行时更新批准目录。原生代码同地址空间，只有经审查的包应获批准。

## 从包提取载荷

先按快速开始构建Core，需要额外插件时显式批准。`dist/<target>/build-report.json` 中
module_delivery.modules（旧p2_probe.modules字段为兼容别名） 给出 artifact、inbox、size_bytes、sha256；它们是本次投递依据。
同目录已有可直接上传的 `p2-example_module.ko`。上传这个载荷，不上传CHM1外壳。

也可以在 Core 中用实际校验器提取：

```python
from pathlib import Path
import tomllib
from toolchain.module_package import unpack_package
firmware = tomllib.loads(Path('firmwares/n67-3.1.190/profile.toml').read_text())
metadata, payload = unpack_package(Path('/path/example_module.chaos-module'), firmware)
Path('/tmp/p2-example_module.ko.incoming').write_bytes(payload)
```

把载荷通过已有文件传输通道上传到 report 指定的 inbox。N67 Android目标适配/
蓝牙联调仍待验证；不应把主机文件复制示例当作已连接手环的命令。

## 单请求邮箱

Core后台发布 `/data/chaos/p2.catalog`：

```text
chaos-core 2 n67-3.1.190 <AP SHA-256>
example_module <批准载荷SHA-256>
...
```

客户端先核对protocol2、目标、AP、模块摘要。每个请求生成全新的16位小写十六进制
token，以LF结束。先完整上传并关闭incoming，写请求临时文件，最后同目录rename为
`/data/chaos/p2.request`。不能覆盖未完成请求，须等result对应token后再发下一条。

```text
0000000000000001 enable example_module
0000000000000002 status example_module
0000000000000003 disable example_module
0000000000000004 status *
```

后台将incoming复制到自己持有的stage，关闭后回读核对完整长度/SHA，再rename部署。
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
| disabled | 功能停用，固定部署与stage/inbox已清理，机器码仍驻留 |
| delivery_required | 需要重新上传；停用后重新启用也须新投递 |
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
