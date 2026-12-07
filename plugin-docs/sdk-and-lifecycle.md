# SDK、ABI 与生命周期

权威源码：`sdk/src/lib.rs`、`sdk/include/chaos_module.h`、`core/src/modules.rs`。

## ARM32 ABI 2 布局

所有模块边界使用 `extern "C"` / AAPCS、`#[repr(C)]`、固定宽度整数和显式长度。
禁止跨边界传 Rust String/Vec、Trait Object、默认布局对象或 unwind。

| 类型 | 字节 | 字段/偏移 |
|---|---:|---|
| Header | 8 | size+0，abi+4 |
| ApiTable | 16 | Header，read_identity+8，publish_text+12 |
| DirectoryApiTable | 20 | ApiTable 前缀，read_data_directory+16 |
| UiApiTable | 24 | DirectoryApiTable 前缀，register_page+20 |
| PageDirectoryApiTable | 28 | UiApiTable 前缀，read_page_directory+24 |
| ModuleDescriptor | 48 | Header，NUL/零填充 ID[32]+8，activate+40，deactivate+44 |
| DirectoryEntry | 98 | kind+0，name[97]+1 |

size 是实际可读表长度；Host::from_raw 先核对 ABI/size，按长度检查可选扩展。
ABI 2 的旧包继续读取前缀；旧宿主缺少 UI 扩展时 register_page 返回 UNAVAILABLE。
不要把 Header 当发行签名或内存沙箱。

## 描述符与启停

```rust
pub static CHAOS_MODULE_DESCRIPTOR: ModuleDescriptor =
    ModuleDescriptor::new("example_module", activate, deactivate);
```

目标构建需附 `no_mangle` 和 `.rodata.chaos_module_descriptor` 属性，参照示例。
Core 加载后验证 ABI/ID/回调；通过才由 UI owner 执行 activate。
activate 借用 ApiTable 和 context，返回 0 表示成功，负数表示失败。
**不得保存 activate 的 context 或 Host 对象**。发布文本和页面标题由 Core 拷贝。

正常停用前，Core 先关闭该模块正在显示的页面，再调用 deactivate。
成功后隐藏入口并丢弃活动输出；手环开关关闭保留已校验的投递/部署文件，只有确认删除部署
才清理这些文件，设置/用户文件始终保留。
若 deactivate 失败，不删除包，模块保持 active；它的页面入口仍可重新打开。
activate 失败也会调用 deactivate 回滚；回滚失败返回 RESTART_REQUIRED，拒绝继续启用。
同一映像的注册信息和机器码保留，重新开启复用同一批准摘要与驻留记录；部署被删除后才需要手机重投。

## Host 当前全部方法

| 方法 | 契约 |
|---|---|
| `Host::from_raw(api, context)` | unsafe；来自当前 activate 的指针；校验空指针、对齐、ABI/表长 |
| `read_identity(field, out)` | Model=1/Firmware=2；缓冲 1..192 字节；返回 UTF-8 借用，无 NUL |
| `publish_text(text)` | 1..192 UTF-8 字节、无 NUL；复制到该模块诊断文本；再次发布覆盖 |
| `read_data_directory(offset, rows)` | 可选扩展；读取 `/data` 的 1..8 项，跳过 `.`/`..`；offset 是记录数；返回 0 表示末尾 |
| `page_directory_reader()` | 可选扩展；在激活期间取得只读服务，可在本模块页面挂载期间由 UI owner 使用；不保存上下文 |
| `register_page(title, render, close)` | 可选扩展；每次激活注册一个页面；标题 1..63 UTF-8 字节，不含控制字符；复制标题，保留回调 |

DirectoryEntry.kind：0 其他、1 目录、2 文件。name 是 NUL 结尾原始文件名字节，
不保证 UTF-8；`name_bytes()` 可校验终止符。页面读目录复用相同的分页规则，只开放 `/data`。旧宿主缺少新表尾时返回 UNAVAILABLE。页面挂载期间才能调用该读取服务，停用时清除保存的服务。任意路径及文件内容读写仍待接入。

## 页面渲染回调

```rust
unsafe extern "C" fn render(ui: *const c_void, root: *mut c_void) -> i32;
unsafe extern "C" fn close();
```

render 由 UI owner 在页面打开时调用。ui 指向组件库 `PluginUi` ABI 1，
使用 `PluginUi::from_raw` 检查；root 是当前页的宿主容器。
对象、文字、回调均属于当前页面；渲染成功返回 0，失败返回负值。
渲染失败、返回插件目录、页面暂停/销毁、模块停用都会调用 close 并删除对象树。
close 必须幂等，忘记所有 LVGL/组件句柄和后端借用；不得删除固件页 root。
渲染失败时也可能调用 close，因此处理部分初始化状态。

绘制表只能在该页面存续的 UI owner 回调中使用。模块可保存绘制表指针供当前页面
点击回调使用，但 close 后立即清空。对象不能交给工作线程，不能访问关闭后的句柄。
当前没有插件通用 timer/task/event/Hook API；Demo 没有创建它们。

## 错误

| 值 | 常量 | 意义 |
|---:|---|---|
| -22 | INVALID | 参数、编码、ID或数据不合法 |
| -19 | UNAVAILABLE | 能力/模块/可选扩展不可用 |
| -28 | NO_SPACE | 容量/缓冲/资源不足 |
| -71 | ABI_MISMATCH | ABI 或表长不兼容 |
| -16 | RESTART_REQUIRED | 不可安全恢复，需重启 |
| -17 | 注册重复 | 已存在同 ID / 同次激活已注册页面 |

固件 IO 可能返回其他负错误；SDK不会把正数误当失败码。
C 模块可用 chaos_module.h 定义描述符和基础 SDK；当前组件级便捷接口是 Rust
chaos-ui crate，没有承诺另一套 C 组件函数导出。
