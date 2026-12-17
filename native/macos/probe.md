# macOS 接入实验

在安装 Xcode 命令行工具的 macOS 主机运行 `mise run probe`。脚本用 xcrun swiftc 链接 NetworkExtension，读取本应用可见的 App Proxy 配置，超时为 10 秒。不写入偏好、不激活扩展，不输出配置明细。

当前无 macOS 主机，编译和授权均未验证。独立命令行探测即使可读取配置，也无法证明已部署可用的扩展。正式实验须使用同团队签名、含相应授权的宿主和 Network Extension，在非托管设备上按[实验矩阵](../acceptance.md)实测已运行进程、助手、高层解析、底层 DNS、拒绝授权及失联清理。
