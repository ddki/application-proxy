# 实施计划

## CI 工作流

将 `release.yml` 的单个 Windows build 拆为按平台并行的构建：`windows-2025` 沿用现有 `mise run test-windows-msi` 与 `test-windows-update`；`ubuntu-latest` 先安装 Tauri 的 WebKitGTK 等构建依赖，执行 `mise run check/test/test-ui` 与 `mise run test-linux-package`，产物为 `target/linux/application-proxy_<版本>_<架构>.deb` 及摘要；`macos-latest` 执行同样的检查与测试，新增 `scripts/package-macos.sh` 生成未签名 dmg 与摘要。各平台用固定版本的 actions，分别上传命名产物。

将 `prepare-release.ps1` 的版本同步与镜像清理保留在每个构建副本中执行。发布任务下载全部平台产物，逐个核对 SHA-256 与文件存在性，用单个 `gh release create` 附带全部资产；任一产物缺失或摘要不符则不发布。

## macOS 打包

新增 `scripts/package-macos.sh`，复用 `pnpm exec tauri build --bundles dmg --no-sign`，在 `target/macos/` 产出 dmg 与 `.sha256`，并校验 dmg 存在、架构与版本字段、内置应用包与未签名状态。新增 `mise run bundle-macos` / `verify-package-macos`，与 Linux 打包任务对齐。

## 更新检查

`updates::supported` 扩展到 Windows x64、Linux x64 与 macOS（apple-darwin）。检查阶段统一从固定仓库的 `releases/latest` 读取版本与各平台资产元数据，校验标签格式、非草稿/预发布、版本递增、资产的摘要/大小/下载路径，按平台选择资产名。Windows 保持现有 PowerShell 下载与 MSI 安装流程不变；Linux/macOS 只返回版本，不下载、不安装。

为 Linux/macOS 的检查引入轻量 HTTPS 与 JSON 能力：优先复用 Tauri 依赖树中已有的 HTTP 能力；若需新增依赖，在任务中说明现有 Rust 标准库与系统命令无法满足固定仓库的 HTTPS + JSON 元数据校验。检查逻辑与安装逻辑分离，保留现有 `reserve` 互斥与失败重试语义。

## 前端文案

`RuntimeInfo` 增加按平台指示是否支持自动安装的字段。`UpdateControl.tsx` 据此在 Windows 显示"下载并安装"，在 Linux/macOS 显示"前往下载页"并打开固定仓库的 Release 页面；文案改为平台中立。预览模式与无更新路径保持现状。

## 验证

本机运行 `mise run check`、`mise run test`、`mise run test-ui`；Windows 打包与验包沿用 `test-windows-msi`。用 actionlint 校验工作流语法。Linux/macOS 的构建、打包与更新检查无法在本机执行，列入未验证项，由 CI 结果确认。
