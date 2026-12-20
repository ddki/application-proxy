# Application Proxy

基于 Tauri 2 的桌面应用。**仅在从 Application Proxy 启动应用时传入代理设置。** 直接从开始菜单、桌面快捷方式或原程序打开，不会触发本工具的规则。不会改写系统代理、浏览器安装目录、已有快捷方式或默认浏览器配置。

默认打开「快速启动」。首次配置时切换到「应用规则」，点击「添加代理」。保存后，在「应用规则」中点击「添加规则」，或直接从「代理服务器」中的某一行添加规则，自动选中对应的代理。列表较长时按 Ctrl+F 或 ⌘F 聚焦当前列表搜索，按 Esc 清空筛选。点击规则右侧的播放图标即可按规则启动，图钉可将它固定到「快速启动」。

「快速启动」支持多选、搜索和一键启动。没有规则的图标按原方式启动。点击「编辑」再选择图标即可移除快捷项，原程序和代理规则都会保留。

### 命令和设置

- 用 Ctrl+K 或 ⌘K 打开命令面板，按名称、程序路径或代理搜索已保存的应用。用方向键选择，回车启动，Esc 关闭。也可直接搜索「添加规则」「外观与主题」「检查更新」等操作。
- 点击右上角齿轮或按 Ctrl+, 或 ⌘, 进入设置。在「外观」可选 8 套主题，支持跟随系统、浅色或深色，选择保存在本机。「关于」显示项目地址、作者与开源协议。右下角的版本徽标可直接打开「关于」。
- Windows 和 Linux「通用」提供两个独立开关，默认关闭。「开机启动」仅在当前用户登录时启动本程序。Linux 在当前用户的 `${XDG_CONFIG_HOME:-~/.config}/autostart` 下写入本应用的 `.desktop` 条目，内容被其他来源改动时显示为不可用。移动便携版或卸载前，请先关闭此选项。「后台常驻」启用后关闭窗口会隐藏到托盘，单击图标恢复，右击可退出。Linux 使用 StatusNotifierItem 托盘菜单显示主窗口和退出。两者都开启时，登录后直接进入托盘。

### 启动范围

- Firefox 和 Nightly 私密浏览使用独立配置。Windows 选择 `private_browsing.exe` 时，工具会启动同目录的 `firefox.exe` 并启用隐私模式。Chrome、Edge、Brave 和 Chromium 使用独立用户目录及代理参数。Windows 上这些配置位于 `%LOCALAPPDATA%\dev.application-proxy.desktop\launch-profiles`，Linux 位于 `${XDG_DATA_HOME:-~/.local/share}/dev.application-proxy.desktop/launch-profiles`。同一路径和代理配置会复用独立目录。
- 其他程序只收到本次启动的 HTTP_PROXY、HTTPS_PROXY、ALL_PROXY 及小写变量。忽略环境变量或复用现有进程的应用可能直接联网。该模式不保证全部 TCP、UDP 或 DNS 流量都走代理。
- 启动前检查 HTTP 端口能否连接，或检查 SOCKS5 协商与认证。检查失败时，每条规则可选「取消启动」或「常规启动」。常规启动可能直连。启动后网络故障由目标程序处理。退出本工具不会强制关闭目标程序，需彻底退出目标程序后再从外部打开，以免复用已有进程。

在应用列表中可同时勾选多个程序。按名称或路径搜索时会保留其他已选项。可用「选择文件」补充未列出的应用。核对完整路径，移除不需要的项，选择代理和故障策略后保存。每个应用各有一条可独立编辑的规则。已有规则会提示并跳过，可在列表中展开「查看原规则」。如果保存前有程序失效，整批都不会写入。界面会指出失效的程序、重新扫描并保留其他勾选，请核对后再次保存。

Windows 的「添加规则」支持程序图标和「扫描目录」。搜索框会自动获得焦点，输入名称或路径即可筛选。默认扫描开始菜单、Windows 应用文件夹和 App Paths，还可通过系统选择器添加最多 8 个本机固定磁盘上的文件夹。每个目录向下查找两层，跳过重解析点。附加目录合计最多检查 12,000 项，整个列表最多收录 1,000 个程序。移除目录不会删除已保存的规则。

在「快速启动 → 添加应用」或「应用规则 → 添加规则」中点击「商店」筛选当前用户注册的商店应用。可按名称或应用 ID 搜索。使用 Windows 应用 ID 保存入口，商店更新后无需重新指定版本目录。
- 可独立运行的 MSIX 桌面应用可以设置规则。启动时重新核对安装位置，按普通桌面程序方式传入代理。程序需要支持代理环境变量。
- 标记「仅快速启动」的应用需要 Windows 激活，当前启动方式无法向其传入代理。可以加入快速启动，不能选作代理规则，批量全选会跳过它们。

首次启动会在后台读取应用列表，之后在内存中复用。Windows 将目录设置保存在 `%APPDATA%\dev.application-proxy.desktop\scan-folders.json`，程序名称、路径和图标缓存在 `%LOCALAPPDATA%\dev.application-proxy.desktop\applications-v2.json`，有效期为 24 小时。安装新应用后可点击搜索框右侧的刷新按钮。退出后可删除缓存文件，下次运行会重建。规则页支持按应用、程序路径、代理名称和地址搜索。

Windows 文件选择使用系统 Windows PowerShell 和 Windows Forms，macOS 使用系统选择面板，Linux 使用 Zenity。应用列表来自 Windows 开始菜单和 App Paths、macOS 应用目录或 Linux 桌面启动项。扫描不会启动这些应用。默认关闭窗口时需要确认，也可在设置中选择「退出应用」。Windows 和 Linux 还可按 Ctrl+Q。启用账号密码后，默认只保留本次密码，可选择在系统凭据库记住。Windows 和 Linux 的认证启动会在回环地址临时开放 SOCKS5 端口，核对连接属于此次启动的进程或其子进程后，再与上游进行 SOCKS5 认证或 HTTP CONNECT Basic 认证。Windows 通过系统 TCP 连接表与进程树核对，Linux 读取 `/proc/net/tcp`、进程树和 `/proc/<pid>/fd` 中的套接字归属。HTTP 登录在首次隧道请求时完成。需要认证时请保持本工具运行，目标主进程或本工具退出后转发停止。macOS 尚未提供认证启动。浏览器预览不读写本机配置。详见[验证记录](specs/002-per-app-proxy/validation.md)。

## 发布和更新

Windows x64、Linux x64 和 macOS（Apple Silicon 与 Intel）桌面版在启动时异步检查 [GitHub 最新稳定版](https://github.com/ddki/application-proxy/releases/latest)。点击右下角刷新图标或设置中的「检查更新」可手动检查。有可用更新时，刷新图标变为下载图标，悬停可查看目标版本。选择「稍后」可继续使用。

Windows x64 选择「下载并安装」会重新检查版本，下载并验证 MSI，随后退出并启动 Windows Installer。需要密码的转发会停止，请先保存工作。安装完成后重新打开应用。便携版也会走 MSI 安装，原来的 EXE 不会被替换。Linux 和 macOS 不提供自动安装：确认新版本后复制下载地址，在浏览器中下载对应平台的 deb 或 dmg 并手动安装。安装包未签名，请按系统提示完成安装；这些平台不会获取 root 或绕过 Gatekeeper。旧的、不含更新功能的版本需手动安装一次。浏览器预览不执行更新。

安装包按项目要求不签名。更新程序只接受固定仓库的发布资产，核对 GitHub API 提供的 SHA-256、大小、标签格式、非预发布状态及版本递增；Windows 另外核对 MSI 的产品名、UpgradeCode 和版本号。校验失败时不进入安装或提示，保持当前应用运行。更新依赖 GitHub 仓库权限和 HTTPS，无法独立验证发布者身份。请保护拥有发布权限的账号和版本标签。

### 维护者发布

在 [Desktop release 工作流](https://github.com/ddki/application-proxy/actions/workflows/release.yml) 中选择 Run workflow 并填写测试标签可以只构建和验包，结果保存在该次运行的各平台产物内（windows-x64、linux-x64、macos-dmg）。正式发布时，在目标提交上创建并推送更高的稳定版本标签。例如发布 0.2.0 可使用以下命令。

```sh
git tag v0.2.0
git push origin v0.2.0
```

推送 `vX.Y.Z` 标签后，工作流在 Windows、Linux 和 macOS 各自的 runner 上同步 Cargo、锁文件工作区版本和 package.json，使用官方源及项目固定的工具版本，执行静态检查、测试、未签名构建和各自平台的验包。Windows 产出 EXE、MSI 与 MSI 摘要，Linux 产出 deb 与摘要，macOS 产出 dmg 与摘要。任一平台构建或验包失败都不会发布。成功后由独立发布任务使用仓库的 GITHUB_TOKEN 把全部产物发布到同一个 Release，不需要额外的个人令牌。只有发布任务申请 contents: write。普通分支推送不发布，重复标签不会覆盖已有 Release。请勿修改已发布的资产名。macOS dmg 与 Linux deb 未签名，且不打包任何系统级网络驱动或常驻服务。

## 支持范围和恢复

在「添加规则」中勾选程序。「全选结果」只勾选当前搜索范围内可用的应用。点击「已选」可集中核对完整路径，再次点击「显示全部」返回列表。「清空」只清除未保存的选择。选错代理时可以逐条修改，批量创建不会覆盖已有规则。

| 平台 | 当前验证 | 早期系统接管研究条件（启动模式无需） |
| --- | --- | --- |
| Windows | 程序扫描、桌面操作、Nightly 启动和未签名构建 | 受限网络组件、必要驱动可正常加载、逐应用 DNS 归属、授权与清理验证 |
| macOS | 尚未在实机验证 | 宿主与 Network Extension 同团队签名、相应授权、系统批准、公证及非托管设备验证 |
| Linux | 本机 Deepin 桌面构建、窗口设置与扫描多选保存、后台常驻关窗、回环认证转发与核心测试，另有容器内桌面与系统解析对照实验 | 目标发行版实机验证、cgroup v2、受限助手权限、实际解析服务及发行包签名验证 |

请勿依赖当前版本隔离流量。配置文件中含程序位置、代理地址和可选账号，备份时请妥善保管。浏览器预览不扫描、不保存、不启用规则。

关闭所有实例后再恢复配置。默认文件为 Windows 的 `%APPDATA%\dev.application-proxy.desktop\config.json`、macOS 的 `~/Library/Application Support/dev.application-proxy.desktop/config.json` 或 Linux 的 `${XDG_CONFIG_HOME:-~/.config}/dev.application-proxy.desktop/config.json`。配置损坏时先保留原文件，再恢复此前备份或将损坏文件改名以重新开始。当前未打包版可在退出后移除可执行文件，按需另行移除该应用的配置文件。没有随本版本安装的网络驱动、扩展或常驻服务。请勿重置其他应用或系统的代理设置。

## 启动

先安装 [mise](https://mise.jdx.dev/) 和 [Tauri 对应平台的构建依赖](https://v2.tauri.app/start/prerequisites/)。Windows 需要 MSVC C++ 工具链与 WebView2，macOS 需要 Xcode 命令行工具，Linux 需要 WebKitGTK 等开发包。

Windows 桌面开发、运行、打包及本仓库的用户态实验均无需 WDK。实验需要 Visual Studio C++ Build Tools 和 Windows SDK。若自行编译 WFP 内核驱动，在驱动构建环境准备匹配的 WDK 即可。使用已有签名驱动时，仍须验证其是否满足[按应用接管要求](native/windows/probe.md)。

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
| `mise run test-windows-nightly` | 使用 Windows 本机 Playwright Firefox、临时独立配置和回环 HTTP、SOCKS5 代理验证实际请求，需要已安装该浏览器 |
| `mise run test-windows-desktop` | 在 Windows 上用独立配置构建并运行 WebView2 测试窗口，验证真实扫描多选、保存、关窗取消、确认退出和重启读回。需要 PowerShell 7.3 以上及至少两个可扫描的应用。不会启动选中应用 |
| `mise run bundle` | 在 Windows 下生成未签名的 `target/windows/application-proxy.exe`、`application-proxy.msi` 和安装包 SHA-256 文件。无需证书。当前仅含桌面配置功能 |
| `mise run bundle-linux` | 在 Linux 下生成未签名的 `target/linux/application-proxy_<版本>_<架构>.deb` 和安装包 SHA-256 文件，并核对包内容与内置程序。无需证书 |
| `mise run verify-package-linux` | 独立核对已有的 Linux deb 安装包摘要、版本、依赖、内容与内置程序摘要，不重新构建 |
| `mise run test-linux-package` | 构建并独立校验 Linux deb 安装包，确认修改摘要、修改内置程序、缺失组件及异常签名成员的测试副本会被拒绝 |
| `mise run verify-package` | 独立核对 Windows 安装包摘要、版本、内嵌程序和两份文件的未签名状态，不重新构建或安装 |
| `mise run test-windows-update` | 在打包后验证升级版本、资产来源、摘要与 MSI 产品信息，不执行安装 |
| `mise run test-windows-msi` | 执行 Windows 打包和验包，确认修改过的 MSI 副本会被拒绝 |
| `mise run probe` | 编译并运行当前系统的只读接入检查，不申请系统接管权限 |
| `mise run test-windows-owners` | 对照 Windows 回环 TCP、UDP 的进程归属、父子关系及 WFP 程序标识 |
| `mise run test-windows-dns` | 使用临时 IPv6 回环解析器观察 Windows DNS Client 的发包进程，需满足 [Windows 实验条件](native/windows/probe.md) |
| `mise run test-windows-dns-paths` | 三个协作进程通过 Windows 系统解析接口查询，核对 HTTP、SOCKS5 与对照路径的结果及切换时的缓存行为 |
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

默认构建目录为 `target/release/`。设置了 `CARGO_TARGET_DIR` 时，使用该目录的 `release/` 子目录。Windows 桌面包不签名，安装时可能显示未知发布者。随包摘要用于检测文件变化，无法证明发布者身份。

## Linux 容器测试

需要本机 Podman 正常运行，Cargo 缓存中有锁定版本的 Linux 依赖。先准备项目指定 Rust 版本与 Python 3.12 的镜像，再运行测试。

```sh
podman pull docker.io/library/rust:1.100.1-slim-bookworm
podman pull docker.io/library/python:3.12.13-slim-bookworm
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

## 开源协议

本项目采用 [MIT License](LICENSE)。仓库内附带的第三方组件和工具保留各自的许可声明。
