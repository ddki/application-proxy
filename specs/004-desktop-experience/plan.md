# 实施计划

沿用 base-nova 的 Tabs、Dialog、Switch、Button、Checkbox 和表单组件，按官方注册表加入 Command、Toast、Kbd、Tooltip、Separator 等组件。Command 依赖 cmdk，提供键盘选择和过滤。外观偏好仅存在 WebView 本地，不包含代理配置和密码。

Windows 使用 Tauri 已有托盘和 Cargo.lock 中的 winreg，限定当前用户 Run 键与本应用专属项。只有创建托盘成功才允许隐藏。设置仅通过受限的 Tauri 命令读写，浏览器预览与其他系统不修改 Windows。测试使用独立标识和测试目录。

统一在 Toaster 配置 5 秒计时。版本使用 Badge，更新按钮提供 Tooltip 与无障碍标签。关于页面从项目元数据读取 GitHub 地址、作者及协议。仓库根目录附带 MIT 正文，前端和两个 Rust 包声明 MIT。
