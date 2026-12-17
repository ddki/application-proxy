# Application Proxy

基于 Tauri 2 的桌面应用。当前版本可以在本机保存 HTTP、SOCKS5 代理和按应用配置的规则。**规则尚不能启用，所有应用仍按原来的网络设置联网。** 故障时阻止连接的选项也尚未提供实际保护。

在桌面端添加代理后，打开「添加规则」，在自动扫描的应用列表中勾选多个程序。按名称或路径搜索时会保留其他已选项。可用「选择文件」补充未列出的应用。核对完整路径，移除不需要的项，选择代理和故障策略后保存。每个应用各有一条可独立编辑的规则。已有规则会提示并跳过，可在列表中展开「查看原规则」。如果保存前有程序失效，整批都不会写入。界面会指出失效的程序、重新扫描并保留其他勾选，请核对后再次保存。

Windows 的「添加规则」支持程序图标和「扫描目录」。搜索框会自动获得焦点，输入名称或路径即可筛选。默认扫描开始菜单和 App Paths，还可通过系统选择器添加最多 8 个本机固定磁盘上的文件夹。每个目录向下查找两层，跳过重解析点。附加目录合计最多检查 12,000 项，整个列表最多收录 1,000 个程序。移除目录不会删除已保存的规则。

首次启动会在后台读取应用列表，之后在内存中复用。Windows 将目录设置保存在 `%APPDATA%\dev.application-proxy.desktop\scan-folders.json`，程序名称、路径和图标缓存在 `%LOCALAPPDATA%\dev.application-proxy.desktop\applications-v1.json`，有效期为 24 小时。安装新应用后可点击搜索框右侧的刷新按钮。退出后可删除缓存文件，下次运行会重建。规则页支持按应用、程序路径、代理名称和地址搜索。

Windows 文件选择使用系统 Windows PowerShell 和 Windows Forms，macOS 使用系统选择面板，Linux 使用 Zenity。应用列表来自 Windows 开始菜单和 App Paths、macOS 应用目录或 Linux 桌面启动项。扫描不会启动这些应用。关闭窗口、使用退出菜单或点击右上角退出按钮都需要确认。Windows 和 Linux 还可按 Ctrl+Q。需要认证时目前只记录账号，不接收密码。浏览器预览不读写本机配置。详见[验证记录](specs/002-per-app-proxy/validation.md)。

## 支持范围和恢复

在「添加规则」中勾选程序。「全选结果」只勾选当前搜索范围内可用的应用。点击「已选」可集中核对完整路径，再次点击「显示全部」返回列表。「清空」只清除未保存的选择。选错代理时可以逐条修改，批量创建不会覆盖已有规则。

| 平台 | 当前验证 | 启用系统接管前所需条件 |
| --- | --- | --- |
| Windows | 本地扫描、配置和桌面构建 | 受限 WFP 组件、匹配的 WDK 和正常驱动签名、授权与清理验证 |
| macOS | 尚未在实机验证 | 宿主与 Network Extension 同团队签名、相应授权、系统批准、公证及非托管设备验证 |
| Linux | 容器内桌面构建、扫描多选与重启、系统解析对照和临时 cgroup 链接 | 目标桌面、cgroup v2、受限助手权限、实际解析服务及发行包签名验证 |

当前版本仅记录故障策略。启用功能通过验收后，「阻止新连接」才会在代理故障时阻止受影响的请求，「恢复原有联网方式」可能允许直接联网。选择阻止策略也无法在系统接管失效时提供保护。请勿依赖当前版本隔离流量。配置文件中含程序位置、代理地址和可选账号，备份时请妥善保管。浏览器预览不扫描、不保存、不启用规则。

关闭所有实例后再恢复配置。默认文件为 Windows 的 `%APPDATA%\dev.application-proxy.desktop\config.json`、macOS 的 `~/Library/Application Support/dev.application-proxy.desktop/config.json` 或 Linux 的 `${XDG_CONFIG_HOME:-~/.config}/dev.application-proxy.desktop/config.json`。配置损坏时先保留原文件，再恢复此前备份或将损坏文件改名以重新开始。当前未打包版可在退出后移除可执行文件，按需另行移除该应用的配置文件。没有随本版本安装的网络驱动、扩展或常驻服务。请勿重置其他应用或系统的代理设置。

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
| `mise run test` | 执行 Rust 工作区测试，含 HTTP、SOCKS5、UDP 和 DNS 的回环路径与故障计数 |
| `mise run test-ui` | 检查预览、配置表单、状态刷新与超时 |
| `mise run test-browser` | 用隔离浏览器和合成数据验证多选、失效重选、规则切换、密码表单、清理和退出确认。可用 TEST_BROWSER 指定可执行文件。Windows 优先使用已安装的 Playwright Chromium，其次使用 Edge |
| `mise run test-windows-desktop` | 在 Windows 上用独立配置构建并运行 WebView2 测试窗口，验证真实扫描多选、保存、关窗取消、确认退出和重启读回。需要 PowerShell 7.3 以上及至少两个可扫描的应用。不会启动选中应用 |
| `mise run probe` | 编译并运行当前系统的只读接入检查，不申请系统接管权限 |
| `mise run test-windows-owners` | 对照 Windows 回环 TCP、UDP 的进程归属、父子关系及 WFP 程序标识 |
| `mise run test-windows-dns` | 使用临时 IPv6 回环解析器观察 Windows DNS Client 的发包进程，需满足 [Windows 实验条件](native/windows/probe.md) |
| `mise run measure` | 测量 1、100 和 1,000 条规则的匹配与变更影响计算耗时 |
| `mise run test-fixtures` | 在 IPv4 和 IPv6 回环地址校验测试程序及子进程的 TCP 和 UDP 收发 |
| `mise run test-linux` | 用 Podman 离线验证 Linux 核心、配置、回环收发、30 秒退出时限和系统 DNS 基线 |
| `mise run test-linux-desktop` | 在 Linux 虚拟桌面构建完整 Tauri 应用，操作实际窗口并复查批量规则保存 |
| `mise run test-linux-resolve` | 对照系统解析服务和按调用方分流的隔离实验，需单独构建测试镜像 |
| `mise run test-linux-nss` | 在自有临时容器中验证系统解析、助手继承、两条回环代理、故障恢复和缓存，检查旧解析连接导致的启用拒绝、回滚和重试，需独立镜像和 BPF、NET_ADMIN、PERFMON 权限 |
| `mise run test-linux-cgroup` | 在断网容器内检查 TCP、UDP、DNS 选路，复用已连接的解析套接字并核对 9 个 cgroup 链接和 1 个回环 TCX 链接的释放，需独立镜像和 BPF、NET_ADMIN、NET_BIND_SERVICE 权限 |
| `mise run test-linux-cgroup-users` | 对同一测试程序以两个非 root 用户复查路径隔离，仅在容器启动测试进程时额外需要 SETUID |
| `mise exec -- cargo test --locked -p application-proxy --lib real_exit_deadline -- --ignored --nocapture` | 单独实测本机回环 HTTP 隧道从确认退出到强制关闭的时间 |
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

需要进一步核对共享解析、真实进程归属和临时链接释放时，按 [Linux 实验说明](native/linux/probe.md) 构建相应测试镜像。这些实验不会随日常测试自动运行。

### Linux 桌面构建与多选回归

这一项需要 x86_64 Podman、上面的 Rust 和 Python 镜像，以及项目锁定的完整 Linux Cargo 缓存。桌面测试镜像按 [Tauri 的 Debian 构建依赖](https://v2.tauri.app/start/prerequisites/) 安装 WebKitGTK，另用 Xvfb 和 AT-SPI 操作隔离窗口。构建镜像和安装前端依赖时需要网络。

```sh
podman build --pull=never --layers -f native/linux/Containerfile.desktop -t localhost/application-proxy-desktop:bookworm native/linux
mise run test-linux-desktop
```

[测试运行器](tests/fixtures/desktop.py) 将前端安装和桌面测试分开。安装阶段仅挂载工具版本、前端清单和锁文件，按默认包龄策略运行 `mise run setup`。第二阶段断网，以普通用户编译整个工作区，启动 web 和 dev，再用未打包的发布版核对保存结果。源码副本与 Cargo 缓存只读挂载。构建目录和测试配置均与本机隔离，任务结束时移除临时卷。此项不申请系统网络接管权限。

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
