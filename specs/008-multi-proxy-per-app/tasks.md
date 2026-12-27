---
description: "同一应用配置多个代理的实施任务与独立验收"
---

# Tasks · 同一应用配置多个代理

**功能** `008-multi-proxy-per-app` · 2026-12-27 · [规格](spec.md) · [实施计划](plan.md) · [调研](research.md) · [领域模型](data-model.md) · [桌面契约](contracts/desktop.md) · [验证指南](quickstart.md)

路径相对仓库根目录，文档链接相对本文件。所有任务沿用仓库内的 Ponytail full 模式与现有分层，不新增依赖或通用抽象。先确认规格中的独立验收场景与测试需求，再实现并补最小回归用例。保留实测记录后再勾选；本机未验证的平台与发行项如实标注。

## Phase 1: Setup（准备）

**Purpose** 确认工具链、现有测试基线与手动验收环境。

- [X] T001 [P] 在仓库根目录运行 `mise run setup`、`mise run check`、`mise run test`、`mise run test-ui` 与 `mise run test-browser`，记录工具版本、结果与未通过的前置条件（如缺少 Chromium/Edge）。不修改锁文件或跳过检查绕过失败。
- [ ] T002 [P] 按 `specs/008-multi-proxy-per-app/quickstart.md` 第 1、3 节准备两组可区分出口的测试代理（HTTP/SOCKS5，含认证配置）、可显示请求来源的测试端点和两个以上合成测试程序，记录原始出口。

---

## Phase 2: Foundational（共同基础，阻塞所有故事）

**Purpose** 建立多条目规则模型、当前规则不变量、v1→v2 迁移与可编译的既有测试夹具。所有用户故事开始前必须完成。

**⚠️ CRITICAL** T003–T007 完成前不开始界面或命令故事实现。

- [X] T003 [P] 在 `crates/proxy-core/src/model.rs` 为规则增加 `selected` 字段（对应 `data-model.md` 的 `代理条目.selected` 与 `当前规则.selected`），`Config.schemaVersion` 升为 2，并按其约束实现校验与错误码：引用 `代理.id`、`代理.name`、`代理.kind`、`代理.host`、`代理.port`、`代理.auth` 与 `应用.location`、`应用.displayName`、`应用.appKey`；按 `代理条目.id`、`代理条目.app`、`代理条目.proxyId`、`代理条目.onFailure`、`代理条目.selected` 校验规则 ID 唯一、代理存在、同一应用内不得重复同一代理（返回 `duplicateProxy` 与已有条目 ID）、每个有规则应用恰好一条 `selected`。新增 `Error::DuplicateProxy`、`Error::NotCurrent`，保留 `DuplicateApp` 用于位置重选冲突。实现 `Config::upgrade`（v1 内存迁移：每个应用首条规则设为当前，不改 id/代理/策略）与规则方法：首条自动选中、追加非当前、`selected_rule(app_key)`、`select_rule(id)`（幂等）、`remove_rule` 删除当前条目时按保存顺序提升首条剩余条目、`relocate_app` 整组替换应用位置（冲突拒绝）。完成对应任务所需的测试见 T005。
- [X] T004 [P] 更新现有规则构造与重复应用断言以适配 `selected` 字段与 `duplicateProxy` 语义，确保编译与既有行为通过：`crates/proxy-core/examples/measure.rs`、`crates/proxy-core/tests/changes.rs`、`crates/proxy-core/tests/selection.rs`、`src-tauri/src/forward_tests.rs`、`src-tauri/src/forward_tests/paths.rs`、`src-tauri/src/forward_tests/paths/resolve.rs`、`src-tauri/src/tests.rs`（仅规则夹具与 `DuplicateApp`/`duplicateApp` 断言）。原单条规则夹具设 `selected: true`，多条目夹具按语义设置。
- [X] T005 在 `crates/proxy-core/tests/selection.rs` 与 `crates/proxy-core/tests/changes.rs` 增加模型与影响计算回归：v1 迁移每个应用首条选中且字段不变；同应用重复代理返回已有条目 ID；追加保持原选中；`select_rule` 仅改本应用且幂等；删除当前条目按保存顺序提升；删除最后条目移除应用组；非法状态（无选中、两条选中、重复代理）校验失败；`relocate_app` 整组更新与冲突拒绝；切换/删除条目的影响集合包含正确实例与应用位置。依赖 T003、T004。
- [X] T006 [P] 在 `src-tauri/src/storage.rs` 的 `Store::open` 中接入 `Config::upgrade`：读取 `schemaVersion: 1` 时在内存升级后按版本 2 校验，**不因读取写盘**；当前版本 2 校验失败、未知版本、两条选中或重复代理仍返回 `Corrupt` 并保留原文件。在 `src-tauri/src/storage.rs` 或既有存储测试中补最小加载测试，覆盖旧文件读取成功且磁盘内容未被改写。依赖 T003。
- [X] T007 [P] 在 `src/lib/proxy.ts` 为 `Rule` 类型增加 `selected: boolean`，为 `Edit` 联合增加 `{ command: "select_rule"; request: { id: string; revision: number; confirmation?: string } }` 与 `save_rule` 的可选 `appKey`，并补充 `duplicateProxy`／`notCurrent`／调整后的 `duplicateApp` 错误文案查找；保持其他命令封装不变。为 `src/components/RuleList.tsx`、`RuleForm`、`ApplicationPicker` 现有夹具补 `selected`，使 TypeScript 检查可编译（业务交互在后续故事完成）。依赖无，可与 T004 并行。

**检查点** `mise run test` 与 `mise run check` 维持通过；旧配置可加载为带当前规则的多条目模型，界面仍显示原有单条规则行为，为后续故事就绪。

---

## Phase 3: User Story 1 - 同一应用保存多个代理并按需手动切换 (Priority: P1) 🎯 MVP

**Goal** 应用 A 已有两条代理条目时，规则列表只显示一行；代理列下拉切换当前规则并持久保存；未启用时切换不要求生效确认，已启用时确认后新连接走新代理；规则行、快速启动、固定快捷方式和命令面板启动均使用当前规则。

**Independent Test** 在配置中为应用 A 预置指向甲、乙的两条条目（测试或夹具可直接构造），分别验证列表一行与下拉、切换保存与重开保持、未启用/已启用切换的确认与取消、生效集合仅一条、规则行启动出口；`tests/config-ui.test.mjs` 与桌面会话测试可独立覆盖。

### Tests for User Story 1

- [X] T015 [P] [US1] 在 `src-tauri/src/tests.rs` 增加会话与命令测试：`select_rule` 对已选中条目幂等；未启用应用切换只增 revision、不要求确认、不改变生效集合；已启用应用切换返回一次 `confirmationRequired`，取消/错误令牌/影响变化保持原状态，确认后同代次把生效条目从旧规则换为新规则并回读；缺密码返回 `credentialRequired`；写盘失败回滚返回 `rolledBack`；`launch_plan` 使用当前条目而非条目顺序；启用非当前条目返回 `notCurrent`；停用/启用当前条目行为不变。依赖 T008–T010。
- [X] T016 [P] [US1] 更新并扩展 `tests/config-ui.test.mjs` 的规则夹具与 SSR 断言：同一应用多条规则只渲染一行、下拉列出全部条目并以名称·类型·地址区分、选中项策略/状态/操作针对选中条目、`select_rule` 请求封装与确认/取消文案、`duplicateProxy`/`notCurrent` 错误文案；在 `tests/applications.browser.tsx` 与 `tests/applications.browser.mjs` 的合成 IPC 增加 `select_rule` 分支，驱动下拉切换、确认、取消、重开快照与从规则行/快速启动/命令面板启动并核对 `launch_application` 参数使用同一 key。依赖 T011–T014。

### Implementation for User Story 1

- [X] T008 [US1] 在 `src-tauri/src/session.rs` 增加 `Change::SelectRule { id }` 并实现其契约（见 `contracts/desktop.md` 的 `select_rule`）：幂等、未启用仅保存、已启用先校验程序/代理/凭据（`CredentialRequired`）、用 `Impact::between` 计算 `was_active` 与 `now_active` 影响、返回绑定请求与修订号的 `ConfirmationRequired`（`may_restore` 取目标条目 `onFailure`）、确认后同代次替换生效条目并原子写配置、失败保持原状。重构 `commit_active` 接收目标生效规则 ID 集合而非仅交集，保证替换与回滚/回读语义不变；`set_rule_enabled` 启用非 `selected` 条目时返回 `NotCurrent`（对应 `data-model.md` 的 `当前规则.selected`、`生效规则` 与 `启用规则` 条款）。依赖 T003、T006。
- [X] T009 [US1] 在 `src-tauri/src/session.rs` 将 `launch_plan` 改为按 `app_key` 查找该应用的 `selected` 规则（无规则时沿用快捷项常规启动），`check_rule`、快捷项固定解析仍按明确规则 ID 工作；验证固定快捷项后切换当前规则，下一次启动自然使用新条目。依赖 T008。
- [X] T010 [US1] 在 `src-tauri/src/commands.rs` 定义 `SelectRule` 请求结构并实现 `select_rule` 命令（复用 `apply` 路径处理确认与错误），在 `src-tauri/src/lib.rs` 注册命令；保持 `check_rule`、`save_rule` 现有请求兼容。依赖 T008、T009。
- [X] T011 [US1] 在 `src/components/RuleList.tsx` 将规则行改为按 `appKey` 分组、每个应用一行：每组取 `selected` 条目作为当前规则，代理列用现有 `NativeSelect` 列出该应用全部条目（名称·类型·地址），`onChange` 触发 `onSelect(ruleId)`；故障策略、状态徽标（未启用/启动时应用/已生效/启用失败/保护失效）、启用停用、启动、固定、编辑、删除及 `Communication` 仅使用选中条目；增加搜索命中非当前代理的提示显示（属性由 Workspace 传入）。在 `RuleChange` 中补充 `select_rule` 的原/新代理与连接影响说明；非当前条目不得显示为生效或提供启停。依赖 T007。
- [X] T012 [US1] 在 `src/components/Workspace.tsx` 接入 US1 交互：把规则按应用分组结果传入 `RuleList`；规则页搜索匹配应用名、程序路径及该应用任一条目的代理名称/类型/地址，命中非当前条目时仍显示一行并传入命中代理；`onSelect` 提交 `select_rule`，复用现有 `pending` 确认对话框展示受影响应用与 `RuleChange`，处理确认令牌变化重审、`credentialRequired` 打开凭据编辑入口、`staleRevision`/`rolledBack`/`applyFailed` 重载与错误提示。代理页「N 条规则」仍按条目计数。依赖 T010–T011。
- [X] T013 [P] [US1] 在 `src/components/Launchpad.tsx` 与 `src/components/CommandPalette.tsx` 将应用路由说明、搜索关键词与展示只基于各应用 `selected` 规则；切换当前规则后无需修改快捷项。依赖 T007。
- [X] T014 [US1] 更新 `src/components/Workspace.tsx` 与 `src/components/RuleList.tsx` 的预览/取消行为：确认对话框取消时恢复原下拉显示，预览环境禁用提交并提示无法实际生效，键盘可操作下拉与确认，窄窗口保持一行一应用且操作可见。依赖 T011–T012。

**检查点** 数据中已有多条条目时，可在界面一行内下拉切换当前规则并按新规则启动/生效，重开保留选择；T015/T016 通过。

---

## Phase 4: User Story 2 - 管理同一应用的多条代理条目 (Priority: P1)

**Goal** 可在编辑对话框为已有应用添加另一代理、删除条目、修改各条目独立故障策略、设为当前规则和重新选择程序；重复代理被阻止；删除当前条目时显示接替条目并正确切换生效；共享代理修改/删除列出全部引用条目。

**Independent Test** 从单条规则开始，通过编辑对话框添加第二条、修改策略、删除非当前/当前条目、尝试删除被引用的共享代理并核对提示与生效集合；会话测试可直接调用命令验证原子性与回退。

### Tests for User Story 2

- [X] T022 [P] [US2] 在 `src-tauri/src/tests.rs` 增加测试：`save_rule` 追加已有应用不同代理生成非当前条目并保持原选择/启用；同应用重复代理返回 `duplicateProxy` 与已有条目 ID；批量为新应用建当前条目、已有应用追加、含失效选择整批零写入；`delete_rule` 删除非当前不影响默认、删除当前生效条目确认后由保存顺序首条接替并替换生效集合、缺接替凭据保持原状、删除唯一/非生效条目行为；`save_rule` 带一个选择整组更新该应用全部条目位置并保持 ID/策略/选中，目标位置已有规则返回 `duplicateApp` 且双方不变；`delete_proxy` 被非当前条目引用也返回 `inUse` 并列出去重应用，解除后删除成功；修改共享代理列出全部受影响应用并覆盖同应用多条目组合。依赖 T017–T019。
- [X] T023 [P] [US2] 扩展 `tests/config-ui.test.mjs` 与 `tests/applications.browser.tsx`：渲染编辑对话框条目列表、添加条目表单（排除已关联代理）、设为当前、删除确认含接替条目说明、重新选择程序整组影响说明；验证添加/编辑/删除请求字段与 `appKey`；浏览器夹具完成添加条目后一行两组条目切换、删除当前条目确认与接替显示、重复代理错误提示、共享代理引用错误文案。依赖 T020–T021。

### Implementation for User Story 2

- [X] T017 [US2] 在 `src-tauri/src/session.rs` 实现条目新增与编辑分支（对应 [`save_rule`](contracts/desktop.md#save_rule) 与 `data-model.md` 的 `代理条目.id`、`代理条目.app`、`代理条目.proxyId`、`代理条目.onFailure`、`代理条目.selected` 约束）：`Change::Rule` 批量新建允许已有其它代理的应用追加非当前条目、拒绝同应用重复代理；有 `id` 无选择时编辑该条目代理/策略并保持 `selected`、校验重复；有 `id` 且一个选择时用 `relocate_app` 整组更新应用位置并应用本次代理/策略到该条目，冲突返回 `DuplicateApp`；新增 `Change::AddEntry { app_key, proxy_id, on_failure }`，解析配置中已保存应用并复核程序（`Selection::program` 与 Windows 商店限制一致），拒绝重复代理。确认、凭据与回退沿用现有流程。依赖 T003、T008。
- [X] T018 [US2] 在 `src-tauri/src/session.rs` 实现删除接替与共享引用（对应 [`delete_rule`](contracts/desktop.md#delete_rule) 与 `data-model.md` 的 `删除条目`、`切换生效规则` 条款）：删除 `selected` 条目且有其它条目时提升保存顺序首条；若原条目生效，先校验接替条目程序/代理/凭据（缺失返回 `CredentialRequired` 保持原状），按影响确认后用接替条目替换目标生效集合并原子保存；删除非当前/最后一条及 `failed_rules`/`loss` 清理保持现有逻辑；`Change::DeleteProxy` 的 `affected` 按应用位置去重，引用检查覆盖全部条目。依赖 T017。
- [X] T019 [US2] 在 `src-tauri/src/commands.rs` 为 `SaveRule` 增加可选 `app_key` 字段并按请求形态路由到 `Change::Rule` 或 `Change::AddEntry`（无 id 且无 selectionIds 时需 appKey）；保持 `delete_rule`、`delete_proxy` 请求结构不变并校验未知字段。依赖 T017、T018。
- [X] T020 [US2] 在 `src/components/RuleList.tsx` 将已有应用的编辑对话框改为条目管理界面：展示该应用全部条目的代理、故障策略、当前标记与操作；支持修改条目、设为当前（触发 `select_rule`）、删除条目（确认文案在删除当前且有剩余条目时显示剩余顺序第一条接替）、添加代理条目（选择代理与故障策略，选项排除该应用已关联代理，提交 `save_rule` 带 `appKey`）、重新选择程序（更新整组位置并说明影响）；每次成功刷新快照并保持对话框，错误（`duplicateProxy`、`duplicateApp`、`credentialRequired`、`staleRevision`）沿用现有展示；保留批量新建表单行为。依赖 T011。
- [X] T021 [US2] 在 `src/components/Workspace.tsx` 接入条目管理对话框的编辑状态与提交流程：扩展 `Editor`/`RuleForm` 接口传递应用分组条目、应用代理选项和重新选择回调；处理 `save_rule` 追加/编辑/整组重选、`select_rule` 设为当前、`delete_rule` 接替确认与错误重载；更新确认对话框 `RuleChange` 对添加/删除/重选/共享代理变更的影响说明与风险提示；保持预览禁用提交与密码不进入前端状态。依赖 T012、T020。

**检查点** 可在界面完整建立、修改、切换、删除同一应用的多条代理条目；当前生效条目删除与共享引用行为符合规格 FR-005、FR-006、FR-008、FR-011。

---

## Phase 5: User Story 3 - 兼容已有单代理配置与批量添加 (Priority: P2)

**Goal** 旧配置无损升级并保持原有行为；批量添加时为已有其它代理的应用追加条目，重复同代理时提示跳过，批次仍保持整批原子性。

**Independent Test** 读取旧版 JSON 配置核对每条规则为当前规则、读取不改文件、保存写出 v2 且内容完整；混合批次（新应用、已有应用不同代理、已有应用同代理、含失效程序）核对写入与提示。

### Tests for User Story 3

- [X] T026 [P] [US3] 在 `src-tauri/src/tests.rs` 增加旧配置兼容集成测试：写入 `schemaVersion: 1` 且每应用一条规则的配置文件，打开会话核对快照每条 `selected: true`、文件字节未被读取修改；执行一次保存后磁盘为版本 2、规则/代理/策略/快捷项/凭据引用保持；旧规则启动与启用行为不变；版本 2 下人为构造无选中/双选中/重复代理文件返回 `Corrupt` 且原文件保留；批量追加后再读取一致。依赖 T006（若与 T022 同文件需顺序执行）。
- [X] T027 [P] [US3] 扩展 `tests/config-ui.test.mjs` 的 `splitSelections`/`ApplicationPicker` 断言：按所选 `proxyId` 区分重复同代理与可追加其它代理；已有同代理显示「已有此代理规则」并禁用，已有其它代理可选并显示已有条目信息；批量新建文案与跳过提示；在 `tests/applications.browser.tsx` 增加混合批次场景（新应用、已有应用追加乙、已有应用已关联乙被跳过、失效程序整批不写入）。依赖 T024–T025。

### Implementation for User Story 3

- [X] T024 [US3] 在 `src/lib/proxy.ts` 与 `src/components/ApplicationList.tsx` 将批量重复判断改为按当前所选代理：`splitSelections(items, rules, proxyId)` 返回同代理重复项与可新建/追加项；`ApplicationList`/`ApplicationPicker` 对已有同代理的应用禁用勾选并提示「已有此代理规则」，对已有其它代理的应用允许勾选并展示原条目（可展开查看全部条目）；已有规则的快捷项选择逻辑不受影响。依赖 T007、T011。
- [X] T025 [US3] 在 `src/components/Workspace.tsx` 与 `src/components/RuleList.tsx` 的批量新建表单中传入当前选中的代理给选择器，使选择其他代理时允许勾选已有应用、切换代理时重新计算可选项与跳过提示；保存后提示追加/新建结果，保持整批失败零写入与失效选择保留勾选；从代理页「添加规则」预填代理的流程一致。依赖 T024、T012。

**检查点** 旧配置直接可用；批量添加可追加新代理并跳过同代理重复，失败批次不改变配置；T026/T027 通过。

---

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T028 [P] 更新 `README.md` 规则与代理说明：删除「每个应用各有一条规则，不会出现一对多冲突」等旧表述，说明应用一行、代理下拉切换当前/默认规则、编辑对话框管理多条条目、批量添加在同一代理重复时跳过并可为已有应用追加其它代理、旧配置自动兼容。检查 `README.md` 是否仍有其他单规则假设需同步（如代理关联规则数说明）。
- [ ] T029 按 `specs/008-multi-proxy-per-app/quickstart.md` 第 3 节在可用的 Windows 桌面环境完成手动端到端验证（旧配置兼容、添加第二条、切换确认/取消与出口、10 轮持久化、启动入口一致、删除接替、共享引用、位置重选、搜索与键盘/窄窗口、凭据、混合批量、预览与降级），在 `specs/008-multi-proxy-per-app/validation.md` 记录环境、命令、结果与失败原因；macOS、Linux 与打包发行未实测项标注未验证。依赖全部实现任务。
- [ ] T030 运行 `mise run check`、`mise run test`、`mise run test-ui`、`mise run test-browser`，修复引入的类型、格式、Clippy 或测试问题；因改动跨层命令与界面，再运行 `mise run dev` 核对桌面运行与 `mise run build` 核对构建，必要时按 `quickstart.md` 复验。记录最终通过命令与未验证项。依赖 T028、T029。

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**：无依赖，可立即开始；T001 与 T002 并行。
- **Foundational (Phase 2)**：依赖 Setup，阻塞所有用户故事。T003 为模型基础；T004 与 T006 依赖 T003；T005 依赖 T003/T004；T007 可与 T004 并行。完成后所有故事可开始实现。
- **User Story 1 (Phase 3)**：依赖 Phase 2。内部顺序：T008 → T009 → T010 → T011 → T012 → T014；T013 可在 T011 后与 T012 并行；T015 依赖 T008–T010；T016 依赖 T011–T014。
- **User Story 2 (Phase 4)**：依赖 US1 的模型、命令注册、`src/lib/proxy.ts` 与 `RuleList`/`Workspace` 改动（特别是 T010–T012）。内部顺序：T017 → T018 → T019 → T020 → T021；测试 T022/T023 依赖对应实现；T022 与 T023 可并行（不同文件）。
- **User Story 3 (Phase 5)**：依赖 Phase 2 与 US1 的 `src/lib/proxy.ts`、`RuleList`/`Workspace` 基础（T007、T011、T012）。T024 → T025；T026 与 T027 依赖实现，可分别与另一故事测试并行（同文件任务顺序执行）。
- **Polish (Phase 6)**：T028 可与实现同步进行；T029 依赖全部实现；T030 依赖 T029 的记录与修复。

### User Story Dependencies

- **US1 (P1)**：完成后可独立演示同一应用一行内手动切换当前代理与启动/生效确认（需预置多条条目数据或测试夹具）。
- **US2 (P1)**：依赖 US1 的行/下拉与命令基础，但可在 US1 完成后独立测试条目增删改、接替与共享引用；与 US1 共同构成界面可用的首个增量。
- **US3 (P2)**：依赖模型迁移与 US1 基础，独立验证旧配置加载与批量追加；可与 US2 的测试阶段交错，但共享 `RuleForm`/选择器文件任务须按顺序执行。

### Parallel Opportunities

- Setup：T001、T002。
- Foundational：T003 完成后，T004 与 T006 并行；T007 可与它们并行（不同文件）。
- US1：T013 可在 T011 后与 T012 并行；T015 与 T016 完成后并行运行（不同文件）。
- US2：T022 与 T023 并行（不同文件，需各自实现完成）。
- US3：T026 可与 T024/T025 并行（不同文件）。

### Parallel Example: Foundational

```bash
Task: "T004 更新现有 Rule 夹具与重复错误断言"
Task: "T006 在 storage.rs 接入 Config::upgrade 读取迁移"
Task: "T007 在 src/lib/proxy.ts 增加 selected 类型与命令封装"
```

### Parallel Example: US1

```bash
Task: "T013 启动页与命令面板只使用当前规则"
Task: "T015 桌面会话与命令测试"
Task: "T016 SSR 与浏览器夹具测试"
```

---

## Implementation Strategy

### MVP First (US1 优先)

1. 完成 Phase 1 Setup 与 Phase 2 Foundational（模型、迁移、可编译夹具）。
2. 完成 Phase 3 US1：行内下拉切换、持久化、启动/生效确认与当前规则入口。
3. **STOP and VALIDATE**：用测试与预置多条条目配置验证 SC-002/SC-003 的切换、取消、回退、出口一致性。
4. 由于界面中创建第二条代理条目依赖 US2 的编辑对话框（及 US3 的批量追加），建议在完成 US1 后立即完成 Phase 4 US2 后再进行真实桌面出口验收；US1 与 US2 共同构成首个可用增量。

### Incremental Delivery

1. Setup + Foundational → 旧配置兼容可加载，现有行为保持通过。
2. 完成 US1 → 在已有多条目数据下切换当前规则可独立测试。
3. 完成 US2 → 界面完整管理条目、删除接替与共享引用正确，可进行端到端手动验收。
4. 完成 US3 → 批量追加入口与旧配置兼容回归通过。
5. Polish → README 更新、`mise run check/test/test-ui/test-browser` 通过、Windows 手动验证记录与未验证项说明。

## Notes

- `[P]` 仅用于不同文件、无未完成前置依赖的任务；同一文件（如 `src-tauri/src/session.rs`、`tests.rs`、`RuleList.tsx`、`Workspace.tsx`）的任务按任务号顺序执行。
- 测试任务写在对应实现任务之后（除模型测试按 T003–T005 顺序），目的是先确认缺失行为再补回归；项目规则要求非平凡改动补最小测试，但不能只凭测试通过代替 `quickstart.md` 的桌面出口核对。
- 所有修改须保持工作区 `unsafe_code = forbid`、现有凭据与日志脱敏边界、预览路径与两个锁文件；不新增依赖。
- 完成每个任务或逻辑组后提交；不要将未验证的 macOS/Linux 或打包项标为已通过。
