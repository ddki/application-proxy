# Implementation Plan · 同一应用配置多个代理

**Branch** `master`（沿用当前分支，功能编号 `008-multi-proxy-per-app`） · **日期** 2026-12-27 · **规格** [spec.md](spec.md)

## Summary

在现有「应用—代理」规则模型上支持同一应用保存多条指向不同代理的条目。每条规则新增 `selected` 标记表示该应用的当前规则（默认规则）；配置版本由 1 升为 2，旧配置自动把每个应用原有唯一规则视为当前规则，不丢失。规则页每个应用仍占一行，代理列用现有下拉组件列出该应用全部条目并手动切换当前规则；切换持久保存并用于启用、规则行启动、快速启动、固定快捷方式和命令面板。每条条目独立保留现有故障策略。已启用应用切换当前规则时沿用现有影响核对与一代次切换流程，在同一代次内替换生效条目；删除当前条目时按保存顺序接替。不实现自动回退、故障转移、按目标分流或同应用多条同时生效，不新增依赖。

## Technical Context

| 项目 | 设计决定 |
| --- | --- |
| 语言与工具 | Rust 1.100.1（edition 2024）、TypeScript ~7.0.2、React 19.3.1、Vite 8.4.3、Tauri 2.13；Node 22.23.1、pnpm 12.29.0、Python 3.12.13，均由仓库配置与锁文件约束 |
| 项目形态 | Tauri 2 单窗口桌面应用与浏览器预览；沿用 `src/`、`crates/proxy-core/`、`src-tauri/src/` 分层 |
| 主要依赖 | 沿用现有 serde/serde_json、uuid、Tauri 命令与 shadcn/ui 原生组件；无新增依赖 |
| 存储 | 当前用户配置目录下的版本化 JSON，单写者与原子替换不变；`schemaVersion` 1 → 2，读取时在内存迁移（每个应用首条规则 `selected = true`），下次保存写出版本 2；凭据存储与引用清理不变 |
| 测试 | `proxy-core` 纯逻辑单测、桌面命令与会话测试、`mise run test-ui`（SSR 渲染）、`mise run test-browser`（合成 IPC 的 Chromium 夹具）、后续 `mise run check`/`mise run test`/`mise run build` 与桌面手动验证 |
| 目标平台 | Windows、macOS、Linux 桌面。改动不涉及平台原生接入；本机仅 Windows 可实测，其余记录为未验证 |
| 性能 | 规则匹配与继承算法不变；界面分组与下拉仅处理本机少量应用与条目；配置只在本机内存与原子保存，不在连接路径逐次读盘 |
| 约束 | 遵守工作区 `unsafe_code = forbid`；不改变启动方式、系统代理、凭据边界与无平台降级；保留浏览器预览；不引入新的状态管理库或后台服务 |
| 规模 | 单机当前用户、单写者、单个配置修订号；每个应用通常数条代理条目，数量不设人为上限 |

## Constitution Check

依据[项目章程 1.2.0](../../.specify/memory/constitution.md) 与 [Ponytail 核心技能](../../.agents/skills/ponytail/SKILL.md)（full 模式），检查设计而不代替实现后验收。

| 原则 | 规划前 | 设计后 |
| --- | --- | --- |
| 一 规格驱动 | 通过：已明确三条用户故事、非目标、14 项需求与 6 项成功标准 | 通过：每条 FR 在契约和验证指南中有对应验证路径；未扩大至自动回退或分流 |
| 二 职责清晰 | 通过：沿用三层结构 | 通过：模型与不变量放 `proxy-core`，命令/会话协调放 `src-tauri`，界面与交互放 `src/`；核心库不引入 Tauri |
| 三 跨平台可用性 | 通过：改动仅配置、命令与界面 | 通过：复用现有启动与平台能力，无新原生代码；验证记录实际测试平台与未验证项 |
| 四 权限与数据 | 通过：不新增系统权限、不监听端口、不改系统代理 | 通过：新增操作仅修改本机配置与现有生效集合，沿用确认、凭据与失败回退；错误与日志不含凭据/网址 |
| 五 可复现交付 | 通过：沿用 mise 与两个锁文件 | 通过：不新增依赖或工具，沿用 `mise run check/test/test-ui/test-browser`，保留 pnpm |
| 六 最小完整改动 | 通过：已核对现有模型、命令、会话与组件 | 通过：复用现有规则/确认/生效切换机制；无新依赖、无通用抽象；仅补齐必要校验、调用方、测试与迁移 |

无设计层章程豁免。当前仅完成规划，未运行 `mise run check`、`mise run test` 或任何手动验收。

## Project Structure

### Documentation (this feature)

| 文件 | 用途 |
| --- | --- |
| [spec.md](spec.md)、[checklists/requirements.md](checklists/requirements.md) | 需求、澄清与质量清单 |
| [plan.md](plan.md) | 本计划 |
| [research.md](research.md) | 设计选择、依据与淘汰替代 |
| [data-model.md](data-model.md) | 规则/当前规则模型、迁移、错误与生效集合变化 |
| [contracts/desktop.md](contracts/desktop.md) | 命令字段、错误码与界面交互契约 |
| [quickstart.md](quickstart.md) | 自动化与手动验证步骤、成功标准对应关系 |
| tasks.md | 后续 `/speckit.tasks` 生成，不在此阶段创建 |

### Source Code (repository root)

拟修改位置（本阶段不写产品代码）：

```text
crates/proxy-core/src/model.rs        规则 selected 字段、schemaVersion 2、迁移、选中/删除接替/重复代理校验、错误变体
crates/proxy-core/src/changes.rs      影响计算沿用；新增选择/删除场景断言所需测试
crates/proxy-core/tests/selection.rs  模型与匹配测试更新和新增
src-tauri/src/session.rs              select_rule、追加条目、位置整组更新、当前生效切换、删除接替、启动计划取当前规则
src-tauri/src/commands.rs             select_rule 命令、save_rule 请求 appKey、错误转换
src-tauri/src/lib.rs                  注册 select_rule
src-tauri/src/storage.rs              读取 v1 配置时内存迁移后校验（不写盘）
src-tauri/src/tests.rs               会话、存储、确认、回退与启动计划测试
src-tauri/src/forward_tests.rs        Rule 夹具补 selected 并核对生效行为
src/lib/proxy.ts                      Rule.selected、Edit.select_rule/save_rule 字段、错误文案、splitSelections、分组/搜索辅助
src/components/RuleList.tsx           按应用分组一行、代理下拉、命中代理提示、编辑对话框管理条目
src/components/Workspace.tsx          分组过滤、搜索、select_rule 确认/凭据、编辑对话框与批量提交流程
src/components/ApplicationList.tsx    批量选择器按所选代理区分重复与可追加
src/components/Launchpad.tsx、CommandPalette.tsx  路由说明与关键词只取当前规则
tests/config-ui.test.mjs              SSR 渲染与工具函数测试更新
tests/applications.browser.tsx、tests/applications.browser.mjs  合成 IPC 与交互夹具更新
```

**结构选择**：保持现有单一仓库分层（`crates/proxy-core`、`src-tauri`、`src`、`tests`），不新建 crate、服务或组件库。前端只使用 `src/components/ui/` 现有组件（如 `NativeSelect`、`Dialog`、`Alert`、`Badge`），Tauri 调用继续封装在 `src/lib/proxy.ts`。

## Phase 0 · 调研结论

详见 [research.md](research.md)。关键决定：

1. `Rule` 增持久化 `selected: bool`，`schemaVersion` 2，旧版在读取时内存迁移；不另存独立映射，不靠数组顺序。
2. 切换当前规则用独立命令 `select_rule`；未启用应用只保存选择不确认；已启用应用复用影响核对，在一次代次内替换生效条目并回退可恢复。
3. 删除当前条目时按保存顺序首条剩余条目接替；生效时同代次替换，凭据不足先拒绝。
4. 复用 `save_rule` 并为已有应用追加条目增加可选 `appKey`；后端新增独立变更路径；编辑时带一个选择会整组更新应用位置，冲突则拒绝。
5. 批量去重从「应用已有规则」改为「应用已有同一代理的规则」。
6. 前端按 `appKey` 分组渲染一行、原生下拉切换、搜索匹配任一条目并标出命中代理；编辑对话框管理条目；启动页与命令面板只用当前规则。
7. 无新依赖，无新增系统权限或平台代码。

## Phase 1 · 设计与验证顺序

详细字段、命令与界面行为见 [data-model.md](data-model.md) 与 [contracts/desktop.md](contracts/desktop.md)。

| 顺序 | 需求 | 完成证据 |
| --- | --- | --- |
| 模型与迁移 | FR-001、FR-002、FR-005、FR-006 | 核心单测覆盖 schema 1→2、不变量、重复代理、追加、选中、删除接替；非法配置校验失败且不破坏文件 |
| 会话与命令 | FR-002、FR-004、FR-006、FR-007、FR-008、FR-009、FR-011、FR-013 | 测试覆盖 save_rule 各分支与原子性、select_rule 未启用/已启用确认与回退、凭据不足、删除生效接替、位置整组更新及冲突、启动计划取当前条目、删除代理引用列出、非当前启用拒绝 |
| 界面与交互 | FR-003、FR-005、FR-010、FR-012、FR-014 | SSR 与浏览器夹具覆盖一行分组、下拉切换、确认/取消、编辑对话框条目管理、搜索命中非当前代理、批量选择器按代理去重、快捷启动/命令面板显示与启动、键盘与窄窗口、预览禁用 |
| 回归与手动验收 | SC-001 至 SC-006、FR-009、FR-013 | `mise run check`、`mise run test`、`mise run test-ui`、`mise run test-browser` 通过；在可用桌面环境按 [quickstart](quickstart.md) 完成旧配置、切换出口、删除接替、共享引用、凭据与批量验证并如实记录未验证平台 |

实施时按任务顺序先改核心模型与测试，再接入桌面命令/会话，最后改前端与夹具；每一步保持受影响的调用方与测试同步更新。窗口、构建配置或跨层调用改动后按项目约定检查 `mise run dev` 与 `mise run build`。

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
| --- | --- | --- |
| 无 | 不适用 | 无章程违规；未新增依赖、crate、服务或通用抽象 |
