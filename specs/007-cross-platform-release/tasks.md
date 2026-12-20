# 任务

- [X] T001 重构 `release.yml` 为 Windows/Linux/macOS 三个并行构建任务，各自校验后上传产物；发布任务汇总全部资产并逐个核对摘要。
- [X] T002 新增 `scripts/package-macos.sh` 与 `mise run bundle-macos` / `verify-package-macos`，生成并校验未签名 dmg 与摘要。
- [X] T003 扩展 `updates::supported` 与检查逻辑支持 Linux/macOS，按平台校验资产元数据；Windows 安装流程保持不变。
- [X] T004 前端按平台区分"下载并安装"与"复制下载地址"，更新文案为平台中立。
- [X] T005 更新 README 发布与更新说明，记录三平台资产与手动安装边界，运行本机可用验证并记录未验证项。

## 验证记录

本机（Windows）执行：

| 检查 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过 |
| `cargo test -p application-proxy --lib updates::native_tests` | 3 项通过，覆盖合法资产、错误摘要/重复/旧版本/预发布、非稳定版本与溢出拒绝 |
| `cargo test --workspace --locked` | 68 通过、9 忽略；2 项因本机 IPv6 回环 `::1` 被系统拒绝而失败（既有环境问题，与本次改动无关） |
| `sh -n scripts/package-macos.sh` | 通过 |
| `chmod +x scripts/package-macos.sh` | 已设置可执行位 |
| 工作流 YAML 解析（PyYAML） | 通过，4 个 job、publish 依赖三平台全部构建 |
| TypeScript 类型检查 | 通过（修复本机依赖后，`tsc --noEmit` 退出码 0） |
| `test-ui` | 14 项全部通过（修复本机依赖后） |
| GitHub API 真实响应结构 | 本机 curl 拉取 `releases/latest`，确认 `tag_name`、`draft`/`prerelease`、`assets[].name/state/size/digest/browser_download_url` 字段齐全，digest 为 `sha256:` + 64 位小写 hex，与 `parse_release` 校验一致 |

本机前端依赖修复说明：原 `node_modules` 的 pnpm 符号链接在 Windows 上损坏（`os error 448`，junction 循环）。以 `node-linker=hoisted` 重新 `pnpm install --frozen-lockfile` 后恢复正常；该设置仅作用于本地安装，未写入仓库配置，锁文件与源码未受影响。`mise run` 与 `mise exec` 本机被 rust 工具链同步的 504 网络错误阻断，因此前端检查用等价的底层命令（node 直接调用 `tsc` 与 `node --test`）执行。

未验证项：

- Linux/macOS 的 runner 构建、`test-linux-package`、`bundle-macos` / `verify-package-macos`：本机无对应平台，需由 CI 确认。
- Linux/macOS 的 `curl` 检查路径：纯函数已本机测试，GitHub API 真实响应已用本机 curl 核对；`curl` 调用与 `parse_release` 在目标平台的端到端组合仍需 CI 确认。
- Windows 自动更新流程未改动，沿用既有 CI 验证。
- macOS dmg 未签名：GitHub Runner 上 `codesign --verify` 的断言行为需在 CI 确认；若 Tauri 产出 ad-hoc 签名，脚本可能误判，届时按实际产物调整。
