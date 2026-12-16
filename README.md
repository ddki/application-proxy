# Application Proxy

基于 Tauri 2 的桌面应用。当前版本可以在本机保存 HTTP、SOCKS5 代理和按应用配置的规则。**规则尚不能启用，所有应用仍按原来的网络设置联网。** 故障时阻止连接的选项也尚未提供实际保护。

在桌面端添加代理后，打开「添加规则」，点击「选择应用」多选程序，也可以同时拖入多个程序。核对完整路径，移除不需要的项，选择代理和故障策略后保存。每个应用各有一条可独立编辑的规则。已有规则会提示并跳过，保存时有文件失效则整批不写入。

Windows 文件选择使用系统 Windows PowerShell 和 Windows Forms，macOS 使用系统选择面板，Linux 使用 Zenity。选择器不可用时可从文件管理器批量拖入。关闭窗口或点击右上角退出按钮需要确认。需要认证时目前只记录账号，不接收密码。浏览器预览不读写本机配置。详见[验证记录](specs/002-per-app-proxy/validation.md)。

## 启动

先安装 [mise](https://mise.jdx.dev/) 和 [Tauri 对应平台的构建依赖](https://v2.tauri.app/start/prerequisites/)。Windows 需要 MSVC C++ 工具链与 WebView2，macOS 需要 Xcode 命令行工具，Linux 需要 WebKitGTK 等开发包。

在仓库根目录查看 `mise.toml` 后运行以下命令。

```sh
mise trust
mise install
mise run setup
mise run dev
```

首次编译会下载 Rust 依赖。窗口打开后，点击“运行信息”核对应用版本、平台和架构。修改前端源码后，Vite 会热更新页面。开发服务器固定使用 `127.0.0.1:1420`，不要同时运行 `dev` 和 `web`。

| 命令 | 用途 |
| --- | --- |
| `mise run setup` | 使用 pnpm 按锁文件安装前端依赖 |
| `mise run dev` | 启动 Tauri 和前端开发服务器 |
| `mise run web` | 仅在浏览器预览界面，访问 http://127.0.0.1:1420 |
| `mise run fmt` | 格式化 Rust 代码 |
| `mise run check` | 检查 TypeScript、Rust 格式和 Clippy 警告 |
| `mise run test` | 执行 Rust 工作区测试 |
| `mise run test-ui` | 检查预览、配置表单、状态刷新与超时 |
| `mise run test-fixtures` | 在 IPv4 和 IPv6 回环地址校验测试程序及子进程的 TCP 和 UDP 收发 |
| `mise run test-linux` | 用 Podman 离线验证 Linux 核心、配置、回环收发和系统 DNS 基线 |
| `mise run build` | 生成当前平台的发布版可执行文件，不生成安装包 |

默认构建目录为 `target/release/`。设置了 `CARGO_TARGET_DIR` 时，使用该目录的 `release/` 子目录。分发前请确认 `src-tauri/tauri.conf.json` 中的应用标识及签名配置。

## Linux 容器测试

需要本机 Podman 正常运行，Cargo 缓存中有锁定版本的 Linux 依赖。先准备项目指定 Rust 版本与 Python 3.12 的镜像，再运行测试。

```sh
podman pull docker.io/library/rust:1.100.1-slim-bookworm
podman pull docker.io/library/python:3.12-slim-bookworm
mise run test-linux
```

测试只编译核心和不依赖 Tauri 的配置模块。临时容器禁用外网，不发布端口。仅 DNS 测试容器增加绑定低端口的权限，在自身回环地址监听 53 端口。测试临时使用独立的解析配置，不改宿主机设置。结果不覆盖桌面窗口、按应用接管或签名安装。详见[平台验收条件](native/acceptance.md)。

## 国内镜像

镜像配置仅作用于当前项目。首次使用时先执行 `mise trust`，再运行 `mise install` 和 `mise run setup`。在项目外启动的工具不会继承这里的配置。

| 下载内容 | 镜像 |
| --- | --- |
| Node.js 安装包及校验文件 | npmmirror |
| pnpm 原生安装包 | 上海交通大学镜像站 |
| pnpm 前端依赖 | npmmirror |
| Rust 工具链、rustup 和 Cargo 依赖 | RsProxy |
| Python 预编译包 | 南京大学镜像站 |
| pip 和 uv 的默认 Python 包索引 | 清华大学镜像站 |

[项目 mise 配置](mise.toml) 设置工具下载地址和运行环境。[Cargo 配置](.cargo/config.toml) 将 crates.io 替换为 RsProxy 稀疏索引。镜像可能重定向至上游，mise 也可能访问官方服务获取版本数据或进行签名验证。

运行 `mise exec -- pnpm config get registry` 应显示 `https://registry.npmmirror.com/`。已安装的工具可直接复用，无需为切换镜像重新安装。

## 前端依赖管理

前端只使用 pnpm。mise 安装项目指定的版本，`mise run setup` 执行 `pnpm install --frozen-lockfile`。已有旧版工作目录时，先移走原来的 `node_modules`，再运行 `mise install` 和 `mise run setup`。

- 新增依赖用 `mise exec -- pnpm add <包名>`，开发依赖加 `-D`。
- 移除依赖用 `mise exec -- pnpm remove <包名>`。
- 添加 shadcn/ui 组件用 `mise exec -- pnpm exec shadcn add <组件名>`。
- 修改依赖后一起提交 `package.json` 和 `pnpm-lock.yaml`。升级 pnpm 时同步修改 `mise.toml`、`packageManager` 和 `devEngines.packageManager`。

## 项目结构

```text
.
├── src/                       React + TypeScript
│   ├── App.tsx                首页、主题切换、运行信息弹窗
│   ├── components/ui/         shadcn/ui 基础组件
│   ├── lib/runtime.ts         桌面命令调用和预览模式
│   └── index.css              Tailwind CSS 4 与主题变量
├── public/                    静态资源及应用图标源文件
├── src-tauri/                 Tauri 桌面程序
│   ├── src/                   程序入口、命令注册与实现
│   ├── capabilities/          窗口权限
│   ├── icons/                 各平台桌面图标
│   └── tauri.conf.json        窗口、开发服务器与构建配置
├── crates/proxy-core/         独立 Rust 核心库与单元测试
├── Cargo.toml                 Rust 工作区
├── package.json               前端依赖及 pnpm 脚本
├── pnpm-lock.yaml             前端依赖锁文件
├── components.json            shadcn/ui 配置
├── mise.toml                  工具版本与开发任务
├── .agents/skills/            项目级 Codex 技能
├── .specify/                  Spec Kit 配置、章程、模板和脚本
└── specs/                     按功能编号组织的规格、计划和任务
```

当前可以沿着 `src/lib/runtime.ts` → `src-tauri/src/commands.rs` → `crates/proxy-core/src/lib.rs` 追踪一次只读调用。核心库可用 `mise exec -- cargo test -p proxy-core` 单独验证。

## 使用 Spec Kit 开发

仓库已通过 Spec Kit 1.5.0 初始化，包含 Codex 技能和 Python 脚本。新检出后直接打开项目即可，无需再次运行 `specify init`。项目约定见 [章程](.specify/memory/constitution.md) 和 [协作指南](AGENTS.md)。

仓库内置 [Ponytail v5.4.0](https://github.com/DietrichGebert/ponytail/tree/4b36f09c2754e7663f93afe1ee8b79b684e59356/skills/ponytail) 的[核心技能](.agents/skills/ponytail/SKILL.md)。Spec Kit 在规划、拆分任务和实现时按章程第六条默认采用 `full` 模式，优先复用现有实现并保留完整验收。也可以在 Codex 中单独输入 `$ponytail` 并附上任务。

新增功能时，在 Codex 中依次使用 `$speckit-specify`、`$speckit-plan`、`$speckit-tasks`、`$speckit-implement`。需求不清时可在规划前使用 `$speckit-clarify`。参照初始化的 [规格](specs/001-desktop-bootstrap/spec.md)、[实施计划](specs/001-desktop-bootstrap/plan.md) 和 [任务](specs/001-desktop-bootstrap/tasks.md)。

`.specify/feature.json` 是本地功能指针，由 Spec Kit 创建。如需检查已有规格，将环境变量 `SPECIFY_FEATURE_DIRECTORY` 设置为对应目录（例如 `specs/001-desktop-bootstrap`），或直接在 Spec Kit 创建功能后运行以下命令。

```sh
mise exec -- python -B .specify/scripts/python/check_prerequisites.py --require-spec --require-tasks --include-tasks
```
