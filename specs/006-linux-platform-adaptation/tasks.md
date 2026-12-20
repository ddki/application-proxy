# 任务与验证

- [x] 在 `launcher` 与 `bridge` 开放 Linux 认证启动，使用 `/proc` 校验连接属于启动树，拒绝其他进程。
- [x] 在 `desktop_options` 实现 Linux XDG 自启动与托盘常驻，复用 Windows 选项命令。
- [x] 调整前端平台说明与通用设置，补充界面和 Linux 回归测试。
- [x] 更新 README 与相关规格，记录实际验证结果。

## 验证结果

在 Debian Bookworm 容器内使用固定版本工具链、WebKitGTK、Xvfb 与 AT-SPI 验证，Podman 镜像使用 `python:3.12.13-slim-bookworm` 与 `rust:1.100.1-slim-bookworm`，未改动宿主网络或桌面设置。

| 检查 | 实际结果 |
| --- | --- |
| `mise run test-linux` | 62 项可移植 Rust 测试通过，含新增的 `/proc` 归属校验与回环 SOCKS5 认证转发；5 项默认跳过。30 秒退出计时、扫描、双栈回环与 DNS 基线通过 |
| `mise run test-linux-desktop` | 类型、格式、Clippy 通过。67 项 Rust 测试通过，5 项默认跳过；界面测试 14 项通过，含新增的 Linux 认证启动说明与设置开关用例 |
| Linux 窗口交互 | 开发窗口通过真实 AT-SPI 打开设置，切换「开机启动」后在 `${XDG_CONFIG_HOME}/autostart/dev.application-proxy.desktop` 写入含 `Exec="…" --login` 的条目，关闭后移除；切换「后台常驻」创建并移除托盘标记，随后完成扫描多选保存、取消与确认退出 |
| 发布版窗口 | 重启后规则配置保留，退出确认正常 |
| 浏览器界面 | 960×640 与 540×420 均通过 |

自定义 `/tmp` 调试环境确认设置开关的 AT-SPI 角色为可切换按钮，点击后条目与标记状态立即更新。未在 macOS 或 Windows 实机复验本次改动；macOS 仍不提供认证启动与托盘设置。


## 本机 Linux 实机验证

在宿主 Deepin Linux（内核 `6.6.159-amd64-desktop-hwe`，x86_64）安装 Tauri 构建所需开发包后直接验证，不经过容器或虚拟显示。测试使用隔离的 `XDG_CONFIG_HOME`、`XDG_DATA_HOME` 和 `XDG_CACHE_HOME`，未修改宿主的应用配置、系统代理或网络设置。

| 检查 | 实际结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo test --workspace --locked --offline` | 67 项通过，5 项默认忽略；含新增的 Linux `/proc` 归属校验、回环 SOCKS5 认证转发桥接和 XDG 自启动条目测试 |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | 通过 |
| `pnpm run check`、`pnpm exec node --test tests/config-ui.test.mjs` | 类型检查通过，14 项界面测试通过 |
| `TEST_BROWSER=<playwright chrome> pnpm exec node tests/applications.browser.mjs` | 960×640 与 540×420 均通过 |
| `python3 -B tests/fixtures/baseline.py` | 本机 IPv4/IPv6 回环 TCP/UDP 各 6 次通过 |
| `pnpm run tauri build --no-bundle -- --offline` | 构建 `target/release/application-proxy` 通过 |
| 发布版窗口交互（AT-SPI + xdotool） | 设置页切换「开机启动」在 `${XDG_CONFIG_HOME}/autostart/dev.application-proxy.desktop` 写入带 `--login` 的条目并移除；切换「后台常驻」创建并移除托盘标记；关于对话框、添加代理、扫描勾选两个桌面启动项、保存两条规则、取消退出与确认退出均通过；重启后规则读回一致 |
| 后台常驻关窗 | 启用后台常驻后关闭主窗口，窗口隐藏且进程仍在运行；确认未改动宿主真实配置 |


## Linux 打包与验包

- [x] 新增 `scripts/package-linux.sh`、`tests/fixtures/linux_package.py` 和 `mise run bundle-linux`、`verify-package-linux`、`test-linux-package`：生成未签名 deb 并独立核对版本、依赖、组件清单与内置程序摘要，拒绝摘要不符、程序被替换、缺失桌面入口和含异常签名成员的测试副本。

本机验证结果：

| 检查 | 实际结果 |
| --- | --- |
| `mise run bundle-linux` | 生成 `target/linux/application-proxy_0.1.0_amd64.deb`（未签名）及 `.sha256` |
| `mise run verify-package-linux` | 通过 |
| `mise run test-linux-package` | 通过，四类篡改副本均被拒绝 |

未实现 Linux 包签名与受限助手（缺少签名凭据和原生助手组件），仍不能作为正式发行件。
