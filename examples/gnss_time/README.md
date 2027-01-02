# 卫星授时 · P67 3.101.043

本分支的 Full 66092 使用此独立 Cube（0.1.2），由 Core 提供原生界面与 GNSS 服务。仅在用户确认后校准，搜星、取消和超时不会设置系统时间。不要用于其他机型或固件。

按仓库说明安装工具链、递归检出锁定的子模块后，在 Core 根目录执行：

```sh
python -m examples.gnss_time.package
python build.py --target p67-3.101.043 --approve-cube all --approve-cube build/gnss_time.cube
rustc --edition=2021 --test examples/gnss_time/tests/model.rs -o build/gnss-tests
```

运行生成的测试程序。已有对应固件镜像和 Unicorn 环境时，可选运行：
`python examples/gnss_time/tests/arm.py <vela_ap.bin> dist/p67-3.101.043/cube-intake`。
模拟数据仅验证流程，不能替代真实搜星。系统美化按 Core 的 gitlink 检出，不要改为跟踪子仓 main。
