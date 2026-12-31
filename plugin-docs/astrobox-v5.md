# ChaosConnect 与 AstroBox V5

`chaos_connect_plugin` 仅为下列精确目标生成。安装对应的 Full 或 Little Core，插件 1.1.0 起可直接使用。P65 的单页手动注入版和界面预览版不含 Connect。

| 设备 | 目标 | AP SHA-256 |
|---|---|---|
| Xiaomi Smart Band 10 Pro | `p67-3.101.043` | `519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec` |
| Redmi Watch 6 | `p65-3.100.031` | `ad3701867dd2c6a74cfefd2f8506269471822a521479c92825c9d26558a13620` |
| Xiaomi Smart Band 9 Pro | `n67-3.1.190` | `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f` |

`chaos_application_service` 仍只为 P67 043 启用。其他固件须单独核验 SAR 回调、会话、MTU、调度、加密和发送完成约定。静态绑定及 ARM 模拟已通过，真实蓝牙、设备存储与 UI 待测。

## 分工与操作

插件自 1.1.0 起自动跟随 `host.device.get_connected_device_list()`，通过 `device-action` 与定时器更新。设备开启 ChaosConnect 后，在 AstroBox 连接设备即可。单设备直接使用，多设备优先保留当前设备，其次使用唯一已知的在线设备，仍不明确时在概览选择。页面操作携带当前会话标记，换机或重连后拒绝旧页面指令。资源投递校验宿主指定的地址。

在设备「插件权限」中核对插件标识后逐项授权。首次会话权限全关，敏感项需二次确认。只有设备本地首次授权才写入身份，未授权的临时连接结束时释放位置。解除配对删除凭据及权限。插件再次接入时重新协商，从零权限开始。Connect 总开关随本次启动生效，重启后需要重新开启。

AstroBox 通过 `transport.send/request` 使用 Xiaomi SARv2。P65 和 P67 的 Android 客户端保留独立 SPP，N67 则共用一个 SAR 接收入口。N67 把有效 CCN1 帧中操作码小于 `0x7f` 的请求交给 Android，其余交给插件，二者独立授权。SAR 应答省略串口的四字节长度头。适配层仅在启用期间接入系统原生接收回调，转交无关报文，关闭时仅还原仍由自己持有的回调。

`connect/plugin/carrier.rs` 用单个请求缓冲和应答缓冲交接工作。插件线程验证会话、整理参数和执行文件暂存，LVGL 线程处理设置，原 Cube 工作线程负责最终校验、部署和生命周期。插件命令不转入 Android 文件和终端路由。

身份绑定协商密钥的持有者，最多三份授权记录、一个活跃会话。新身份不能抢占已有会话。授权前应核对设备和插件概览或权限页中的标识（密钥 SHA-256 的前八位十六进制），它不能证明插件发布者身份。私有记录 `/data/chaos/connect/plugins.bin` 采用 `CAP1`、三组 16 字节密钥和 u16 授权位、SHA-256 校验。写至同目录临时记录，同步、回读后改名。损坏时拒绝授权。浏览器和 Connect 文件入口不能打开该目录。插件将位置和密钥存入以设备地址摘要命名的 `/data/*.key`，Web 快照无密钥。两端依赖各自存储访问控制。校验和不能防特权篡改，消息认证不提供额外加密，机密性依赖已建立的系统链路。不要分享密钥或安装来源不明的原生模块。

## CCN1 扩展 v1

整数均小端，文本为 NUL 结尾的 UTF-8。外层为 WearPacket OTHER，字段 1 为 0，字段 2 为非零低 16 位的 u32 ID，22 → 9 的消息含应用名 `ChaosConnect` 和 CCN1。帧头顺序为 `CCN1`、版本 1、请求 0 或响应 1、操作码、状态码、ID 低 u16、净荷长度 u16、CRC32。CRC 覆盖头部前 12 字节和净荷。单帧净荷上限 2304 字节。每次 `send` 只提交一次业务请求，随后 `request` 发送同 ID 的空 `7f`。未就绪返回 `7f` 与状态 14，只重取结果。收不到可信应答时废弃会话并重读状态，不自动重发操作。客户端轮询预算 12 秒或 80 次，单次宿主调用仍受宿主超时约束。

首次连接或已保存的身份被设备拒绝时，插件发送 `90`，正文为版本 `01` 和一次性 X25519 公钥。设备分配空位，返回位置 u8 和一次性 X25519 公钥。两端取 `SHA256("CCN1-intro" || 请求正文 || 应答正文 || X25519 共享值)` 的前 16 字节作为凭据，拒绝全零共享值。待确认记录只允许同一链路句柄在 30 秒内完成 `80` 证明，满额返回状态 4。首次交换依赖系统链路，Python 大整数运算无恒定时间保证，只使用一次性标量。已有身份直接发 `80`。

`MAC(K,D,B)` 表示 HMAC-SHA256，输入依次为 ASCII 域 D、外层 ID 的 u32、操作码 u8、状态 u8 和 B。请求状态固定 0。`80` 发送 Q 与 `MAC(secret,pair,Q)`，Q 依次为协议版本 1、位置 0–2、客户端 16 字节随机数。设备返回版本、16 字节随机数 N 和响应 MAC。会话密钥为 `MAC(secret,session,Q || N)`。握手响应序号为 0。之后每个请求含递增 u32 序号、正文、`MAC(key,request,序号 || 正文)`，应答含正文和 `MAC(key,response,请求序号 || 正文)`。拒绝失序、链路句柄不符、重复活动握手和错误标签。认证前拒绝可无签名，客户端将不可认证的业务应答视为会话失效。空闲 30 秒失效。设备事件和定时器触发重连，失败退避上限 30 秒。

| 操作码 | 请求正文 → 应答正文 | 必须具备的权限位值 |
|---|---|---|
| `81` | 空 → u16 授权、u16 块长、u8 位置、u8 权限数、u8 设置数、u32 设置修订、u32 目录修订。单个 u8 索引 → u16 权限位、u8 敏感标记、名称、描述 | 已认证 |
| `82` | 空 → 关闭会话，清理暂存与待处理设置 | 已认证 |
| `83` | 空 → Core 版本、设备、固件、Target、Cube 目标、AP 摘要 | 1 设备信息 |
| `84` | u8 目录序号 → 两个 u8 标志（签名扩展、已部署）、u32 批准长度、32 字节摘要、签名项另含 u32 基线版本和 u32 宿主表大小，随后为 ID、名称、批准版本、当前版本。状态 2 标记目录末尾 | 2 模块目录 |
| `85` | 空 → 按目录序号排列的状态字节 | 4 运行状态 |
| `86` | u8 序号、u8 模式（0 安装、1 更新）、u32 总长、32 字节归档 SHA-256 → 接受暂存 | 1、2、4 和 8 安装或 16 更新 |
| `87`、`88` | u32 偏移和一块数据 → 已接收字节数 u32。空提交 → 校验后入队 | 同 `86`，逐次检查并在部署前再检查 |
| `89`、`8f` | 空取消未交付暂存。空查进度 → 0 等待、1 已部署、2 需重启，其他为错误 | 取消只需本会话，查询需要 1、2、4 |
| `8a`、`8b` | u8 序号卸载，或 u8 序号和 u8 目标开关 → 已受理。以 `85` 核对最终状态 | 2、4 和 32 卸载或 64 启停 |
| `8c` | u8 设置索引 → i32 当前值、u32 最小/最大值、u16 写权限或 0、类型与名称。负值为不可读 | 128 读取设置 |
| `8d`、`8e` | u8 索引和 u32 值 → 已排队。空查结果 → i32 原生返回码，忙时继续查询 | 写需要 128 和 256 修改设置或 512 调整时钟，查结果需要 128 |

状态 0–8 分别为启动中、不可用、无部署、已部署未启用、处理中、运行中、等待清理、重启生效、停止失败。错误码 1 参数、2 无记录、3 拒绝、4 重复或版本冲突、8 忙、9 IO、10 校验或签名拒绝、11 序号或偏移、12 不支持、13 过大。未知命令和未登记授权位默认拒绝。撤销后停止未提交上传、未执行设置和未被领取的部署。已由工作线程领取并执行的副作用不能追溯撤回。断线后核对设备状态再决定是否重新提交。

## 能力清单和边界

| 来源 | 可用能力及边界 |
|---|---|
| `brightness` | 亮度 1–1200 尼特，自动亮度 0/1，通过原生服务修改。自动策略可能改变实际值 |
| `screen_timeout`、`touch_palm` | 熄屏 1–2147483 整秒，关闭遮盖熄屏 0/1。沿用原设置写入与延迟持久化，不修改常亮租约 |
| `platform/calendar` | 当前年份的月日 MMDD，时分 HHMM。原生日历再次校验实际天数、时分和 RTC 结果。单独敏感授权和插件确认 |
| `cube_runtime`、`rotation`、`log_mask` | 屏幕翻转、省电轮询只读布尔，系统日志掩码只读 0–255。翻转有原值恢复与独占所有者，轮询跟随模块释放，日志写入要求服务角色 7 及指定回调上下文 |
| `cube_intake`、`cube_updates` | 全部目录的安装、启停、保留数据卸载及签名扩展更新。普通包精确匹配同批批准摘要。扩展要求 Ed25519、版本下限、宿主表大小及目标校验。同版本不同内容和降级由设备拒绝。等待重启、试运行和回退沿用现有双区状态机 |
| `settings_entry`、`agreement`、`connect_ui` | 用户协议、连接总开关、发现、Android 会话授权和插件授权只能由设备管理。V5 只显示自己的授权 |
| `local_name`、`platform/about`、`cube_runtime` 服务表 | 蓝牙名称、关于页覆盖、快速应用动画、应用管理、缓存、终端、文件管理、键盘及资源监测由各自模块或设备服务管理。未开放跨所有者写入、脚本执行或通用文件访问 |
| `legacy-settings.toml`、`service-roles.toml`、各 Cube 私有配置 | 指针、悬浮球、截屏录屏、美化与模糊、图标及分区、扩展包业务数据等沿用模块设置页。迁移槽只读，不能当作远程写接口 |

注册表在 `connect/plugin/{protocol,settings}.rs`。UI 线程约每秒采样，插件空闲时每 2.5 秒核对授权、运行态与修订号，更新时推送 `state`。当前公开设置没有统一出厂值或重置原语。仅提供有效类型、范围和布尔选项。CBM1 没有独立模块依赖图，验证现有 ABI、审批和资源约束。仅传输 `.cube` 文件及其内嵌资源。设备不执行插件传入的路径或固件地址。

## 验证与来源

在 Core 根目录执行，`V5` 指向插件仓库根目录 `../chaos-astrobox-plugin`。`P65_AP`、`N67_AP` 和 `AP` 分别指向 031、190 和 043 的原始 AP 文件。

### P65 和 N67

```sh
python3 build.py --target p65-3.100.031 release
python3 build.py --target n67-3.1.190 release
python3 tests/verify_release.py p65-3.100.031 n67-3.1.190
for variant in full core; do
  python3 tests/run_connect_targets.py "$P65_AP" "build/p65-3.100.031/release/$variant" "$V5"
  python3 tests/run_connect_targets.py "$N67_AP" "build/n67-3.1.190/release/$variant" "$V5"
done
```

`full` 对应 Full，`core` 对应 Little。用 `ld.lld` 重定位发布构建的 ARM ELF，运行 Connect 页面开关、工作线程、AP 的会话查找和插件 Python 后端。覆盖错误 Build 拒绝、多节点回调及恢复、首次自动握手、零权限、授权和重连、设置读写、目录、分块暂存及撤权清理，另验 N67 Android 握手。模拟绘制、点击、授权提交、调度、随机源、文件系统、帧加解密和无线收发。部署任务在领取前撤权，未覆盖这两款设备的最终安装和激活。

### P67

```sh
python3 build.py --target p67-3.101.043 --approve-cube all
D=dist/p67-3.101.043/cube-intake
python3 tests/run_astrobox_v5.py "$AP" "$D" "$V5"
python3 tests/run_astrobox_signed.py "$AP" "$D" "$V5"
python3 tests/run_p67_connect_worker.py "$AP"
python3 tests/run_official_cube_checks.py "$AP" "$D"
cargo test -p chaos_core --features signed-updates --test plugin_session --test cube_signature
cargo test -p chaos-ui
python3 tests/run_native_checks.py
python3 build.py --target p67-3.101.043 release
python3 tests/verify_release.py p67-3.101.043
```

ARM 测试使用真实 Core KO、固件加载器、权限页及 Python 客户端，模拟蓝牙传送、随机源、时钟、UI 和文件系统。签名测试只在临时目录用测试密钥编译独立 Core，部署停用的样本，覆盖升级、降级和坏签名。没有更改正式公钥，没有验证生产扩展重启激活。真机需回归非插件蓝牙消息、连接句柄更替、并发 Android 请求、MTU、发送完成回调、休眠恢复、写盘失败、掉电重启和真实签名升级回退。未完成这些步骤前保持实验状态。

只读核对 [AstroBox V5 文档](https://abox.run/docs/plugin-development/v5)、[PluginSystem 6910c2b](https://github.com/AstralSightStudios/AstroBox-NG-Module-PluginSystem/tree/6910c2b12bc384f6603ac4b3f856460ec70859d6)、[WIT 5711236](https://github.com/AstralSightStudios/AstroBox-Plugin-WIT/tree/571123672aa40ac2e22202872b7f191dd94c6675)。核对旧 Chaos `b2dcd6b` 的 `docs/24-FILE-BRIDGE.md` 及旧插件当前设备选择行为。接触旧插件 `11f62d5` 及本地修改、课程表 `2ac11c8851337f8bdd36abfea39ca7d87c2fd586` 地址记录与验证说明、Figma 2:242 等节点。参考包含 AGPL 来源，不声称严格净室。独立实现协议与页面，未将这些实现或原始 AP 纳入交付。各目标证据见 `firmwares/<target>/{symbols,abi}/connect.toml` 和 N67 的 `symbols/connect-storage.toml`。
