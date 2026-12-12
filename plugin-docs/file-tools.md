# 文件查看与删除

FileManagement 0.5.6 从文件菜单提供文本、图片、HEX 与删除。图片、文本面板和删除确认统一调用
Chaos-UI-Components，业务导航与分页在独立文件管理仓库中。普通目录浏览仍兼容旧 Cube 宿主；
新操作要求 Chaos 文件工具扩展，不读取不存在的尾字段。

## 浏览与返回

CH-FILE-001 和 CH-FILE-002 使用共享标题栏。路径卡片、标题栏和侧滑都先回上一级，
从模块管理打开时也一样。目录连续滚动，接近边缘时补读 8 项。刷新或返回恢复目录和滚动位置。长文件名的列表缩写保留首尾，
详情显示原名及完整路径，所有读取和删除都使用原始字节。
双按钮可用时，根目录入口与刷新并排，文本与 HEX 预览直接从正文开始，多页时显示偏移及并排翻页按钮，切换时正文原位淡入。
退出图片查看时等绘制结束再释放，停用模块时立即撤下视图并释放图像。

## 使用与边界

- 文本：UTF-8，每页以256字节为基准，处理BOM、CRLF/CR、Tab与跨页字符；二进制/非法UTF-8提示切换HEX。
- HEX：每页32字节，显示绝对偏移、每行4字节与可打印ASCII，两种查看均最多前1MiB；末页不允许继续翻页。
- 图片：内置PNG/JPEG/BMP解码，文件最多256KiB、单边最多1024、总像素最多262144。按比例适配284×440，不放大小图。
- 删除：文件菜单进入独立确认页，展示目标路径；右上角红色按钮确认后执行。返回或取消不改文件，成功回到目录刷新，失败可重试。

仅操作 `/data` 下普通文件，不递归删除目录。路径验证拒绝空路径、绝对路径、`.`/`..`、空分段和越界。
宿主逐级以O_NOFOLLOW打开目录、复核最终目录项及文件；这不是文件系统原子openat/unlinkat事务，
外部任务并发替换父目录或同名文件的竞态仍需目标系统验证。重命名、目录删除、文本编辑尚未实现。

## SDK 可选尾表

定义见 `sdk/include/cube_plugin.h`，C ABI、ARM32 `repr(C)` 等价布局，`ui.abi=1`。
`cube_file_tools_ui_v1` 大小48字节，原Cube UI20字节、目录24字节、预览28字节前缀保持不变。
所有回调只在当前模块render调用中、匹配owner且由原生UI线程执行时有效，不能保存回调到后台调用。

| ARM偏移 | 回调 | 契约 |
|---|---|---|
| 28 | `read_at(owner,path,length,offset,out,capacity)` | 相对路径，offset≤1MiB，capacity 1..2049；返回已读字节数或负错误；关闭所有临时句柄。 |
| 32 | `show_image(owner,path,length)` | 在当前列表位置绘制共享图片面板，0成功、负错误；一页最多一张图。 |
| 36 | `confirm_delete(owner,path,length,action)` | 绘制共享确认页内容，固定准确路径和按钮事件槽。 |
| 40 | `remove_file(owner,path,length)` | 仅消费上述按钮本次点击产生的同owner/路径一次性凭证，未确认返回-13。 |
| 44 | `navigate(owner,mode)` | 1返回模块上一级，2回模块根页；render结束后宿主执行导航。 |

新增row flags：256为分组标题，512为查看文本面板，1024为与INFO组合的列表留白（action 0..64像素，不注册点击）。
文本面板限共享组件可处理的340字节UTF-8字符串；模块每页最多259字节，使用真实字宽折行，长内容与路径撑高而不裁掉。
大小、长度、类型、目标校验仍在宿主；模块不获取固件地址、解码缓存指针或原生图像描述符。

## 图像资源生命周期

Core内的stb_image采用MIT许可，版本、源摘要和本地栈优化补丁见 `third_party/stb/README.md`。
输入缓冲最多256KiB+1，解码临时分配上限2MiB，另有适配后的BGRA像素和24字节描述符；
不把所有大图常驻，不保证任意合法大图都能在设备剩余堆空间中成功打开。重入请求会被拒绝。
离开、重绘或成功停用后，先销毁图片控件，再失效本图的固件缓存，最后释放像素与描述符。
P67生成LVGL9 ARGB8888头，N67生成LVGL8 cf5头，业务无需机型判断。

## 验证

```sh
python3 build.py --all --approve-cube all
python3 tests/run_native_checks.py
python3 tests/run_file_tools_checks.py <精确AP路径> dist/<target>/cube-intake
python3 tests/verify_artifacts.py <target> --cube-intake
lua tests/loader_updates.lua dist/<target>/cube-intake
```

ARM用例执行真实Core、文件管理与解码指令；VFS、GUI绘制、分配器和调度为模型。
覆盖UTF-8边界、HEX偏移、三种图片像素和头布局、返回/停用释放、缓存失效、取消与确认删除、链接替换拒绝、
删除失败重试与目录刷新。主机解码用例覆盖透明通道、比例、非法/超限输入和各次分配失败释放。
真机显示、性能、长时间运行、并发文件变动与断电恢复仍待验收。
