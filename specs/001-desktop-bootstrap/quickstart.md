# 初始化验收

按照 [开发指南](../../README.md) 准备系统依赖，执行 `mise trust`、`mise install` 和 `mise run setup`。确认安装使用 `pnpm-lock.yaml` 且锁文件内容保持不变。

1. 运行 `mise run check` 和 `mise run test`，确认类型、格式、Clippy 检查与 Rust 单元测试通过。
2. 运行 `mise run dev`。查看“桌面端已就绪”，打开“运行信息”核对版本、平台和架构，按 Esc 关闭弹窗。切换明暗主题后关闭应用。
3. 运行 `mise run web`，访问 http://127.0.0.1:1420 ，确认显示浏览器预览，弹窗标明桌面端未连接。停止开发服务器。
4. 运行 `mise run build`，启动生成的可执行文件。确认不启动 Vite 也能打开窗口并查看本机信息。

异常路径可在前端测试中模拟桌面环境并让 `runtime_info` 调用失败。确认界面提供重试按钮，恢复正常响应后点击重试应进入就绪状态。
