# 验证记录 · 同一应用配置多个代理

2026-12-27 · [规格](spec.md) · [计划](plan.md) · [验证指南](quickstart.md)

## 环境

- Windows 11，仓库工作区；Rust `1.100.1-x86_64-pc-windows-msvc`、Node 22.23.1、pnpm 12.29.0（由 mise 固定）。
- 本机仅 Windows 可运行桌面程序；macOS、Linux 未实测。

## 已执行的自动化检查

| 命令 | 结果 |
| --- | --- |
| `mise run setup`（`pnpm install --frozen-lockfile`） | 通过：按锁文件安装 298 个依赖，未改写 `pnpm-lock.yaml` |
| `mise run check`（`pnpm run check`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`） | 通过 |
| `cargo test --workspace --locked` | 通过：`application-proxy` 库测试 83 通过、9 忽略；`proxy-core` 单元 2、changes 1、selection 10、upstream 9 全部通过；文档测试 0 |
| `pnpm exec node --test tests/config-ui.test.mjs` | 19 项通过 |
| `mise run build` | 通过：生成未打包 release 可执行文件 `E:\development-data\rust\target\release\application-proxy.exe` |
| `pnpm exec node tests/applications.browser.mjs` | 通过：`960,640 PASS`、`540,420 PASS`（使用 Playwright Chromium，隔离无头模式） |

浏览器夹具问题记录：本机受限环境无法启动 Chromium 自带沙箱（`拒绝访问 (0x5)`），在 `tests/applications.browser.mjs` 启动参数补充 `--no-sandbox --disable-gpu` 后可用；夹具 `runtime_info` 补充 `install_supported: true`，修复此前更新提示用例未进入「下载并安装」分支的问题（与本次多代理功能无关）。

## 追加修复与回归（2026-12-27）

- **切换代理报「操作未完成，请重试」**：根因是新增 `select_rule` 命令未加入 `src-tauri/build.rs` 的命令清单和 `src-tauri/capabilities/main.json` 权限列表，Tauri ACL 拒绝调用并返回字符串错误，前端 `problem()` 回退到通用文案。已在两处补齐 `select_rule` / `allow-select-rule`；`mise run check`、`mise run build` 重新生成权限并通过。
- **同应用多条代理难以从快速启动选择**：快速启动与命令面板点击多条目应用时先打开代理选择对话框（列出全部条目并标记默认），本次启动使用所选条目的代理与故障策略且不改变默认规则；取消则不启动；单条目或无代理保持直接启动。`launch_application` 请求新增可选 `ruleId`，后端 `launch_plan_for` 校验该规则属于目标应用。新增 SSR 用例 `quick launch chooser lists every proxy entry and marks the default` 与启动计划可选条目的 Rust 回归。
- **应用规则与快速启动的固定状态联动**：规则行图钉改为可切换的「固定到快速启动／取消固定」按钮（`aria-pressed` 表示已固定），与快速启动页「添加应用／移除」共用同一 `shortcuts` 状态，任何一侧操作后另一侧即时更新；后端补充固定后快照包含应用、移除后清空的回归断言。新增 SSR 用例验证图钉文案、填充与按下状态。
- **按代理条目分别固定到快速启动**：快捷项新增可选 `ruleId`，规则行图钉固定当前选中条目，同一应用的不同代理可分别固定为独立图标；点击绑定图标直接按该条目代理启动，规则行与快速启动两侧的固定状态按条目联动切换；删除条目自动移除对应图标、位置重选同步更新，旧版无 `ruleId` 的快捷项读取时绑定到当前规则。更新了规格、契约、数据模型与 README；补充 Rust 回归（多条目分别固定/去重/按 key 移除/重开保持/删除清理/旧快捷项迁移）与 SSR 用例（图钉按条目状态、快速启动分别渲染两个代理图标）。

新增回归用例（`src-tauri/src/tests.rs` 的 `tests::multi_proxy_tests`、`src-tauri/src/launcher/tests.rs`、`crates/proxy-core/tests/selection.rs`）覆盖：

- schema 1 迁移、不写盘读取、版本 2 保存与非法双选中/缺失选中/重复代理校验。
- 多条目追加、同应用重复代理、切换当前规则（未启用直接保存、已启用确认、取消、错误令牌、回退、缺密码）、启用非当前规则返回 `notCurrent`。
- 删除非当前/当前条目与接替、接替缺密码保持原状、`delete_proxy` 引用阻断。
- 位置重选整组更新与目标位置冲突拒绝、批量追加与整批原子失败。
- 启动计划使用当前条目，固定快捷项后切换当前规则仍按新条目启动。

## 未验证项

- `mise run dev` 桌面端手动交互未执行（本环境无可交互桌面会话）。
- `quickstart.md` 第 3 节真实代理出口、旧版本配置跨版本升级、删除接替提示、键盘与窄窗口布局、凭据输入等手动验收场景未实测。
- `tests/applications.browser.mjs` 在补充 `--no-sandbox --disable-gpu` 后仅在本机受限环境验证通过，未在 CI 的其他平台复核该参数组合。
- macOS、Linux 桌面与打包发行未验证。
