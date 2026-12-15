# Application Proxy 协作指南

- 使用中文描述需求、计划与验证结果。先读 [项目章程](.specify/memory/constitution.md) 和对应的 `specs/<编号>-<主题>/`。
- 新功能使用仓库内的 Spec Kit 工作流。先确定验收场景，再编写计划和任务，按实际验证结果更新任务状态。
- 使用 `mise run` 执行 [README](README.md) 中的任务。前端只使用 pnpm。用 `mise run setup` 按锁文件安装，执行前端工具用 `mise exec -- pnpm exec <工具>`。保持 `mise.toml` 和 `package.json` 中的 pnpm 版本一致。保留 `Cargo.lock` 和 `pnpm-lock.yaml`。
- 界面代码放在 `src/`。优先复用 `src/components/ui/` 的 shadcn/ui 组件。通过 `src/lib/` 封装 Tauri 调用，保留浏览器预览路径。
- 在 `src-tauri/src/commands.rs` 实现命令，在 `src-tauri/src/lib.rs` 注册。可独立测试的业务逻辑放入 `crates/proxy-core/`，避免引入 Tauri 依赖。
- 验证时运行 `mise run check` 和 `mise run test`。改动窗口、构建配置或跨层调用时，再检查 `mise run dev` 与 `mise run build`。报告实际测试过的平台与未验证项。
