# 实施计划 · 桌面项目初始化

[规格](spec.md) · [任务](tasks.md) · [开发指南](../../README.md)

## 技术选择

- 使用 Tauri 2，前端采用 React 19、TypeScript、Vite、Tailwind CSS 4 与 shadcn/ui。组件源码随项目保存。
- Cargo workspace 包含桌面程序和无框架依赖的核心库。先通过只读命令验证通信，后续按具体功能扩展。
- mise 管理 Rust、Node.js、pnpm 和运行 Spec Kit 脚本的 Python。使用 `pnpm install --frozen-lockfile` 安装依赖，Tauri 的开发和构建钩子通过 pnpm 执行前端脚本。
- 通过 mise 的下载设置和环境变量指定国内镜像，通过工作区的 `.cargo/config.toml` 配置 Cargo 稀疏索引。验证安装包来源、依赖解析和锁文件一致性。
- 单窗口使用系统 WebView，正式构建嵌入本地资源。开发服务器只绑定回环地址，端口占用时直接报错。

## 调用关系与数据

`src/App.tsx → src/lib/runtime.ts → src-tauri/src/commands.rs → crates/proxy-core`

`runtime_info` 不接收参数，返回字符串字段 `version`、`platform` 和 `arch`。数据来自编译目标和 Cargo 包版本。前端区分加载、成功、浏览器预览及调用失败。主题只在当前窗口中切换。

## 章程检查与验证

只读操作不需要额外插件权限或持久化。先单独测试平台名称映射和未知系统回退，再对整个工作区运行类型检查、Clippy、测试及构建。桌面端验证运行信息，浏览器验证预览提示、主题及弹窗。其他目标系统需要各自的原生构建环境。
