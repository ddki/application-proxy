# 技术选型记录

| 决策 | 依据 | 需要关注 |
| --- | --- | --- |
| Tauri 2 | 用户选定的桌面框架，Rust 可通过命令向 WebView 提供数据 | 各平台 WebView 有差异，需要原生环境验证 |
| React + TypeScript + shadcn/ui | 用户指定 shadcn/ui，选择 Base Nova 预设，组件源码可在项目内直接调整 | 使用生成的组件前核对 Base UI 的属性和交互方式 |
| Vite + pnpm | Vite 负责本地开发与静态资源构建。按项目要求统一使用 pnpm，避免混用包管理器导致依赖差异 | mise 和 package.json 中的 pnpm 版本须一致 |
| Cargo workspace | 核心库可以脱离窗口独立测试，桌面包集中处理平台依赖 | 增加新 crate 前先确认存在独立职责 |
| mise + Spec Kit | 统一工具版本、任务和规格流程，采用 Python 脚本减少平台差异 | 本地系统构建依赖需要单独安装 |

本次仅在 Windows x86_64 验证。macOS 与 Linux 的打包、签名和兼容性测试留待对应平台执行。
