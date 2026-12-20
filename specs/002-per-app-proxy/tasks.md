---
description: "按应用指定代理的实施任务与独立验收"
---

# Tasks · 按应用指定代理

**功能** `002-per-app-proxy` · 2026-12-16 · [规格](spec.md) · [实施计划](plan.md) · [调研](research.md) · [领域模型](data-model.md) · [桌面契约](contracts/desktop.md) · [平台契约](contracts/platform.md) · [验证指南](quickstart.md)

路径相对仓库根目录，文档链接相对本文件。新增源码路径是建议落点，现有同职责实现优先复用。所有任务沿用仓库内的 Ponytail full 模式。按任务号执行，只有下文列出的同组 `[P]` 任务可在前置项完成后并行。先按规格的独立验收场景确认缺失行为，再实现并复验。非平凡逻辑在对应任务中补最小回归用例。保留实测记录后再勾选，缺设备、签名或证据时保持未完成。

## 当前启动模式交付（替代任意入口接管）

- [X] T065 桌面端独立开放密码输入，验证会话密码、系统凭据库与快照保密。
- [X] T066 规则启动与快捷启动。支持多选、个人图标页、持久化、移除、未授权路径拒绝和启动前身份复核。
- [X] T067 验证通过工具启动 Nightly 隐私浏览时 HTTP 与 SOCKS5 请求实际到达指定代理，记录外部启动范围和限制。

- [X] T068 验证 Windows 认证转发、非目标客户端拒绝和退出释放，确认环境、命令行与浏览器配置不含密码。

当前任务实测见[启动模式验证](validation.md)。以下旧路线仍保留原验收状态。需要任意入口接管、驱动、签名、全协议隔离或三端发布的未勾选项不属于当前 Windows 启动模式交付。

## Phase 1 · 准备

**目标** 确认仓库基线，备齐三平台可重复的对照环境。前端依赖等待期间可先做不使用前端的原生实验，恢复后补跑检查。

- [X] T001 [P] 对照 `mise.toml`、`package.json` 和两份锁文件运行 `mise run setup`、`mise run check`、`mise run test`，在 `specs/002-per-app-proxy/validation.md` 记录版本、结果及未通过的前置条件。若依赖过新，满足发布时间策略后重试，不改锁文件绕过。
- [ ] T002 [P] 按 `specs/002-per-app-proxy/quickstart.md` 第 2 节准备甲、乙、丙三组代理条件和两条可区分 DNS 结果的代理路径、测试站点、UDP 回显、独立解析记录及 A/B/C、A→D→E 和独立 D，核实三端签名与授权条件，记录原出口、系统设置和未授权状态。

## Phase 2 · 共同基础与平台可行性

**目标** 在改造桌面程序前证明系统能区分同用户的不同应用和系统代查请求。使用受控测试数据，不把平台缺陷归为上游故障。

- [X] T003 按 `specs/002-per-app-proxy/contracts/platform.md` 和验证指南第 3 节在 `native/acceptance.md` 固定最小实验输入与证据格式，覆盖 IPv4/IPv6、两类 UDP、首条新连接、SC-007 同名及异名并发、缓存与归属失败、助手来源、其他用户、拒绝授权及异常退出。在 `mise.toml` 声明分平台最小实验构建入口，记录独立复现命令和签名依赖。
- [ ] T004 [P] 在 `native/windows/probe.cpp` 和 `native/windows/probe.md` 完成 Windows 最小实验，记录 WFP 接入和 DNS Client 汇合前可否执行逐应用决策、动态会话回收与正常签名策略下的结果。
  - [x] Windows 用户态对照。用三个协作程序分别选择独占回环解析器。并发解析相同和不同名称，交换 A、B 的解析器后复查热缓存和新名称，C 保持原路径。记录各路径真实返回值，单独判断能否覆盖不配合的程序。 [实测 180 次](../../native/windows/probe.md#协作程序的解析路径和缓存)，仅协作调用方通过。
- [ ] T005 [P] 在 `native/macos/Probe.swift` 和 `native/macos/probe.md` 用签名的 Network Extension 验证非托管设备、已运行程序、助手匹配、低层 DNS 与高层主机名解析，核对扩展失联清理。
- [ ] T006 [P] 在 `native/linux/probe.c` 和 `native/linux/probe.md` 验证 cgroup v2 与 eBPF 的应用归属、无连接 UDP 回程、直接 DNS、本机存根及系统代查，核对最小权限和临时资源释放。
- [ ] T007 汇总 T004–T006 的构建入口、限制和脱敏出口证据到 `specs/002-per-app-proxy/validation.md`。任一平台未证明系统代查归属、缓存隔离、首包决策或失联清理，回到 `specs/002-per-app-proxy/research.md` 修订该平台方案并重验，不能以全局改道通过。
- [ ] T008 在 `src-tauri/Cargo.toml` 和 `Cargo.lock` 声明 JSON 读写、原生选择器及已验证的必要依赖，在 `mise.toml` 纳入原生构件的分平台构建入口。保留 `Cargo.toml` 的 unsafe 限制，GUI 不提权。
- [X] T009 [P] 在 `crates/proxy-core/src/model.rs` 定义并校验代理、认证及规则标识，按 [`代理.id`](data-model.md#本机配置)、[`代理.name`](data-model.md#本机配置)、[`代理.kind`](data-model.md#本机配置)、[`代理.host`](data-model.md#本机配置)、[`代理.port`](data-model.md#本机配置)、[`代理.auth`](data-model.md#本机配置)、[`认证.mode`](data-model.md#本机配置)、[`认证.username`](data-model.md#本机配置)、[`独立规则.id`](data-model.md#本机配置)、[`独立规则.app`](data-model.md#本机配置)、[`独立规则.proxyId`](data-model.md#本机配置)、[`独立规则.onFailure`](data-model.md#本机配置) 实现创建、引用检查与重复项定位。
- [X] T010 [P] 在 `crates/proxy-core/src/identity.rs` 定义程序身份和启动链，按 [`应用.location`](data-model.md#本机配置)、[`应用.displayName`](data-model.md#本机配置)、[`应用.appKey`](data-model.md#本机配置)、[`程序实例.用户`](data-model.md#仅在运行期存在的对象)、[`程序实例.启动周期`](data-model.md#仅在运行期存在的对象)、[`程序实例.PID`](data-model.md#仅在运行期存在的对象)、[`程序实例.创建标识`](data-model.md#仅在运行期存在的对象)、[`程序实例.appKey`](data-model.md#仅在运行期存在的对象)、[`程序实例.可信父实例引用`](data-model.md#仅在运行期存在的对象) 处理路径别名、同名异址、父进程提前结束和 PID 复用。
- [X] T011 在 `crates/proxy-core/src/lib.rs` 导出模型和身份类型，在 `src-tauri/src/session.rs` 建立单写者与快照版本检查，依据 [`会话.当前用户`](data-model.md#仅在运行期存在的对象)、[`会话.会话标识`](data-model.md#仅在运行期存在的对象)、[`会话.配置修订号`](data-model.md#仅在运行期存在的对象)、[`会话.generation`](data-model.md#仅在运行期存在的对象)、[`会话.sequence`](data-model.md#仅在运行期存在的对象) 和 [`生效规则.规则 ID`](data-model.md#仅在运行期存在的对象)、[`生效规则.已应用的代理与策略快照`](data-model.md#仅在运行期存在的对象)、[`生效规则.代次`](data-model.md#仅在运行期存在的对象) 区分草稿、平台回读和过期结果。
- [ ] T012 在 `src-tauri/src/platform.rs` 实现 inspect、apply、observe、release 的受限调用边界，校验系统调用方和会话，处理重复释放、冲突代次、撤销失败及失联。禁止全局代替和任意系统操作。

**检查点** T007 的三端证据仍是启用真实代理及发布的必要条件。独立核心、配置与界面按下方并行路线推进，不得用本机单测替代真实流量验收。

## Phase 3 · US1 为不同应用指定不同代理（P1，MVP）

**目标** A、B 分别通过 HTTP、SOCKS5 访问同一目标，C 保持原路径。覆盖 FR-001 至 FR-005、FR-010、FR-012、FR-013、FR-015。

**独立验收** 让 A 先运行，从不同入口启动并重启 B。保存时不变，启用后每个应用各发起 20 次 TCP 新连接，验证 60 次出口及原连接。额外核对 D、E 的继承、独立规则覆盖、停用后重新继承和独立启动的 D。另验 DNS 并发归属和本机临时监听的生命周期。

- [X] T013 [P] [US1] 在 `crates/proxy-core/src/matching.rs` 按 [`实例匹配.实例`](data-model.md#仅在运行期存在的对象)、[`实例匹配.来源规则 ID`](data-model.md#仅在运行期存在的对象)、[`实例匹配.来源应用`](data-model.md#仅在运行期存在的对象)、[`实例匹配.匹配方式`](data-model.md#仅在运行期存在的对象) 实现同用户、最近生效规则优先的逐实例匹配，区分未知来源与确定无匹配，覆盖 D 的独立启停与多级继承。
- [X] T014 [P] [US1] 在 `src-tauri/src/storage.rs` 按 [`本机配置.schemaVersion`](data-model.md#本机配置)、[`本机配置.revision`](data-model.md#本机配置)、[`本机配置.proxies`](data-model.md#本机配置)、[`本机配置.rules`](data-model.md#本机配置) 实现当前用户配置读取、稳定 ID 分配、引用校验、同目录原子保存、损坏或未知版本保护，拒绝过期写入，启动不自动启用。
- [X] T015 [P] [US1] 在 `src-tauri/src/selection.rs` 接入原生程序多选器与应用扫描，解析 macOS 应用包与路径别名，生成会话内 selectionId，处理取消、位置失效及启用前复核，拒绝前端伪造目标。
- [X] T060 [US1] 在独立路线完成多选建规则。原生文件多选与批量保存共用校验，界面支持核对、移除与已有规则提示。验证取消、重复、伪造、失效、整批确认、原子保存与独立编辑。
- [X] T061 [US1] 打开添加规则时自动扫描本机应用。支持按名称和位置筛选、跨筛选勾选多项、去重、排除已有规则、手动补充、失败重试和预览隔离。清理旧文件交互和文案。
- [X] T062 [US1] 优化 Windows 规则列表与应用选择，显示程序图标、紧凑路径和搜索结果，验证无图标回退、多选、窄窗口与深浅主题。
- [X] T063 [US1] Windows 支持附加本地扫描目录、移除与取消，限制扫描范围，去重且不执行程序，验证设置持久化和已保存规则不受影响。
- [X] T064 [US1] 复用扫描结果与图标，支持跨启动缓存、手动刷新和失效恢复。在 Windows 实测重复打开、重启、过期与损坏缓存，保持会话标识和保存校验。
- [X] T016 [US1] 在 `crates/proxy-core/src/lib.rs` 导出匹配入口，在 `src-tauri/src/forward.rs` 调用核心库的新连接决策并实现上游通道和脱敏的转发结果，支持 HTTP CONNECT、SOCKS5 CONNECT 和 UDP ASSOCIATE，隔离原目标、代理自身连接与存量流。先按默认阻止策略处理已确认的代理故障。
- [ ] T017 [US1] 在 `src-tauri/src/dns.rs` 实现独立查询和代理端主机名解析的分类，保留查询语义与原目标，系统合并前确定调用方，验证缓存来源、有效期和当前路径，切换后不得复用旧路径结果。无法证明请求归属时拒绝启用并说明原因。
- [ ] T018 [P] [US1] 将通过实验的 Windows 能力接入 `native/windows/session.cpp` 与 `src-tauri/src/platform/windows.rs`，覆盖已有进程与新增实例、按需本机接收及未授权本地连接拒绝、TCP/UDP/DNS 归属及进程失联释放。
- [ ] T019 [P] [US1] 将 macOS 流接入 `native/macos/AppProxyProvider.swift` 与 `src-tauri/src/platform/macos.rs`，按用户隔离扩展会话，接入两种解析路径、规则切换和控制通道断开清理。
- [ ] T020 [P] [US1] 在 `native/linux/session.c` 与 `src-tauri/src/platform/linux.rs` 接入受限助手，覆盖已存在的后代、不同 UDP 目标与回程、系统代查和临时链接释放。
- [ ] T021 [US1] 在 `src-tauri/src/platform.rs` 及 `src-tauri/src/platform/windows.rs` 实施 FR-015。按需创建本机临时监听，校验授权流，拒绝无关访问。授权拒绝、端口占用与初始化失败回收新增资源，最后一条规则解除时停止接收新连接，已有流结束后释放。
- [ ] T022 [US1] 在 `src-tauri/src/session.rs` 与 `src-tauri/src/platform.rs` 组装 T016–T021，启动先检查残留，启用前申请所需权限，核对实际代次后更新状态。停用重算继承，失败保留已知旧版本或报告未知，切换或停用不主动断开存量连接，GUI 崩溃时立即自动清理会话与监听。
- [X] T023 [US1] 在 `src-tauri/src/commands.rs` 实现 proxy_snapshot、pick_application、save_proxy、save_rule 和 set_rule_enabled 的创建、读取及启停路径。校验请求、一次性确认及实际影响范围，返回字段错误、重复规则 ID 和安全的恢复操作。
- [ ] T024 [US1] 在 `src-tauri/src/lib.rs` 注册状态与命令，保留 runtime_info。在 `src-tauri/build.rs`、`src-tauri/capabilities/main.json` 和 `src-tauri/tauri.conf.json` 限制本地 main 调用，接入必要的原生构件，拒绝远程来源。
- [X] T025 [US1] 在 `src/lib/proxy.ts` 封装桌面接口、预览分支和可见窗口单次轮询，刷新时丢弃旧状态，读取超时显示未知并允许重试。预览禁止真实写入。
- [X] T026 [P] [US1] 在 `src/components/ProxyForm.tsx` 用现有控件实现具名代理录入、类型和地址区分、字段校验、取消与防重复提交。
- [X] T027 [P] [US1] 在 `src/components/RuleList.tsx` 实现选择程序、关联代理、显示完整位置及继承来源、启停确认、首次监听说明和创建失败后的重试、默认策略和未验证状态。重复目标定位原规则，新建时程序缺失则返回选择器。
- [X] T028 [US1] 在 `src/App.tsx`、`src/index.css` 集成首屏、空列表、表单与实际快照，替换静态未启用提示，保留预览、主题、运行信息和错误重试。
- [ ] T029 [US1] 在 `crates/proxy-core/tests/selection.rs` 覆盖多实例继承、旧代次和来源不明，在 `src-tauri/src/dns.rs` 增加规则切换及缓存隔离回归用例。按 `specs/002-per-app-proxy/quickstart.md` 执行 SC-007 两组各 10 轮、缓存切换与启用前来源不明验证，保存 60 次查询的逐平台脱敏结果。运行中失去归属的复验见 T037。
- [ ] T030 [US1] 按 `specs/002-per-app-proxy/quickstart.md` 第 3 节的 TCP 归属、乙的 UDP 成功路径、FR-015 监听边界与 SC-002 复验正式界面、授权拒绝、实例继承及未匹配用户隔离，在 `specs/002-per-app-proxy/validation.md` 记录逐平台结果。

**检查点** 可独立演示不同应用经不同代理的实际出口。此增量仅验证基础配置和默认阻止，完整发布仍需 US2、US3 和第六阶段。

## Phase 4 · US2 按应用决定代理故障时的行为（P1）

**目标** 共享同一代理的应用能独立选择阻止或恢复原有联网方式。覆盖 FR-006、FR-007、FR-011、FR-013、FR-016。

**独立验收** 准备 A、B 共用的可控代理，分别选择阻止和恢复。中断并恢复 5 轮，核对各自出口、提示及恢复后的首条新连接。另测单类不可用、目标拒绝和未收到 UDP 回复。 另行中断本机执行组件，核对实际接管已解除且界面不再声称已阻止。

- [X] T031 [P] [US2] 在 `crates/proxy-core/src/failure.rs` 建立按 [`独立规则.onFailure`](data-model.md#本机配置) 决策的故障分类，区分授权失败、上游不可用、认证拒绝、类型不支持、目标错误及数据已发出的中断，覆盖禁止重放及不得回退父规则。
- [X] T032 [P] [US2] 在 `crates/proxy-core/src/outcome.rs` 按 [`通信结果.代次`](data-model.md#仅在运行期存在的对象)、[`通信结果.来源规则`](data-model.md#仅在运行期存在的对象)、[`通信结果.实例`](data-model.md#仅在运行期存在的对象)、[`通信结果.类别`](data-model.md#仅在运行期存在的对象)、[`通信结果.结果`](data-model.md#仅在运行期存在的对象)、[`通信结果.受控原因码`](data-model.md#仅在运行期存在的对象)、[`通信结果.序号`](data-model.md#仅在运行期存在的对象) 汇总每个实例与类别的最新结果，隔离旧代次、并发故障与局部恢复。
- [X] T033 [US2] 从 `crates/proxy-core/src/lib.rs` 导出决策与结果，在 `src-tauri/src/forward.rs`、`src-tauri/src/dns.rs` 接入两种策略。恢复时沿原路径仅尝试一次，新通信重试指定代理，不重放已发送的数据。
- [X] T034 [US2] 在 `src-tauri/src/session.rs`、`src-tauri/src/commands.rs` 实现故障策略修改、直连风险确认及分类结果回读，过滤上游原文和敏感信息，区分未生效与实际已阻止。
- [ ] T035 [US2] 在 `src-tauri/src/platform.rs`、`src-tauri/src/session.rs` 落实 FR-016，区分上游故障、未能启用、执行组件失联与运行中归属能力丢失。后两者撤销受影响的接管和监听，回读清理结果，报告 protectionLost 与残留风险，拒绝旧快照覆盖。
- [X] T036 [US2] 在 `src/lib/proxy.ts`、`src/components/RuleList.tsx` 增加逐规则策略编辑、回退前提示、受影响应用与通信类别、原因及恢复操作、阻止策略的保护边界和可能直连警告，成功后只清除相应故障。
- [ ] T037 [US2] 按 `specs/002-per-app-proxy/quickstart.md` 的 SC-003、SC-006 分类别验证成功与失败计数，乙验证 UDP 成功、甲验证 UDP 不支持、丙验证受控故障，核对网站拒绝、原有代理路径以及执行组件失联和 SC-007 运行中丧失归属时的保护失效提示。在 `specs/002-per-app-proxy/validation.md` 记录代理与站点两侧的脱敏计数。

**检查点** 故障和恢复均按实例、规则及通信类别独立可见，平台接管失效不会被误报成已阻止。

## Phase 5 · US3 调整、停用和恢复规则（P2）

**目标** 可靠保存和撤销配置，支持代理认证，并在退出时恢复原有联网方式。覆盖 FR-001、FR-008、FR-009、FR-011、FR-014、FR-015、FR-016。

**独立验收** A、B 共用甲，切换 A 到乙并撤销，取消和确认共享变更，检查被引用代理的删除保护。分别关窗及菜单退出，重开后核对配置、密码和停用状态。另测提前结束、30 秒到期关闭、清理失败与异常退出。密码绑定和持久化依据 FR-014。

- [X] T038 [P] [US3] 在 `crates/proxy-core/src/changes.rs` 计算单条切换、共享代理编辑、删除及停用的完整影响集，列出引用和继承变化，识别失效确认与凭据换绑。
- [ ] T039 [P] [US3] 在 `src-tauri/Cargo.toml`、`Cargo.lock` 和 `src-tauri/src/vault.rs` 接入三平台本机凭据库，按 [`认证.remember`](data-model.md#本机配置)、[`认证.credentialRef`](data-model.md#本机配置)、[`会话密码.用户`](data-model.md#仅在运行期存在的对象)、[`会话密码.代理 ID`](data-model.md#仅在运行期存在的对象)、[`会话密码.类型`](data-model.md#仅在运行期存在的对象)、[`会话密码.地址`](data-model.md#仅在运行期存在的对象)、[`会话密码.端口`](data-model.md#仅在运行期存在的对象)、[`会话密码.账号`](data-model.md#仅在运行期存在的对象) 实现会话使用、安全记住、取消、清除与不可用提示。
- [X] T040 [US3] 在 `src-tauri/src/forward.rs` 接入 HTTP Basic 和 SOCKS5 账号密码认证，防止认证字段流向目标站，拒绝不支持的挑战，将登录失败交给已有故障策略，并在新凭据生效后重试新连接。
- [X] T041 [US3] 在 `crates/proxy-core/src/lib.rs` 导出变更计算，在 `src-tauri/src/storage.rs` 与 `src-tauri/src/session.rs` 串联凭据准备、规则整批切换、代次核对和原子提交。注入写入与回读失败，验证回滚、未知状态、旧凭据清除重试及重启恢复。 核对提交失败前后分别建立的连接所用代次，确认旧连接未被重放。
- [X] T042 [US3] 在 `src-tauri/src/commands.rs` 扩展 save_proxy、save_rule 的编辑与密码处理，加入 delete_rule、delete_proxy、request_exit。复核一次性确认，拒绝在用代理删除，清除失效凭据，绝不回传秘密。
- [X] T043 [US3] 在 `src-tauri/src/session.rs` 和 `src-tauri/src/platform.rs` 实现 FR-009 的主动退出。确认即停止新接管与监听接入，以同一截止时间等待最多 30 秒，提前结束则立即清理，到期关闭剩余转发。清理失败保留重试，异常退出不等待。
- [X] T044 [US3] 在 `src-tauri/src/lib.rs`、`src-tauri/build.rs`、`src-tauri/capabilities/main.json` 注册并限制新增命令，统一关窗、菜单及命令退出，拦截重复请求，取消不变，确认后向平台传递同一截止时间并核对清理结果，失败保留重试入口，页面无响应时提供原生确认。
- [X] T045 [US3] 在 `src/lib/proxy.ts` 增加编辑、删除、确认重交与退出请求，处理版本冲突、密码缺失及撤销失败。将前端原始异常输出改为受控错误，包括 `src/lib/runtime.ts` 的错误分支。
- [X] T046 [P] [US3] 在 `src/components/ProxyForm.tsx` 增加登录方式、密码遮盖、记住与清除、传输风险提示、共享变更确认、删除保护和密钥库不可用时的会话选项。
- [X] T047 [P] [US3] 在 `src/components/RuleList.tsx` 接入切换、取消、删除和重选，展示实际仍生效的旧版本、来源变化以及残留影响，未知状态仅允许安全的恢复操作。
- [X] T048 [US3] 在 `src-tauri/src/session.rs` 和 `src-tauri/src/commands.rs` 补可控时钟与命令回归用例，验证取消、提前退出、30 秒边界、重复确认、清理失败重试、组件失联和 GUI 崩溃，断言重试不重置等待期限。
- [ ] T049 [US3] 在 `src/App.tsx` 接入受影响应用确认、即时停止保护、下载可能中断的提示、剩余时间和解除重试。按 `specs/002-per-app-proxy/quickstart.md` 的 SC-004 与第 5 节复验 10 轮切换、退出、两类代理的密码生命周期及重启，结果写入 `specs/002-per-app-proxy/validation.md`。

**检查点** 编辑失败不会伪报成功。正常、异常退出均不再接管新通信，重新打开时不自动启用。

## Phase 6 · 跨故事验证与交付

- [X] T050 [P] 在 `README.md` 更新三平台准备条件、授权与签名、故障策略、凭据保护范围、恢复和卸载说明，列出实际支持条件与预览限制。
- [ ] T051 [P] 按 `specs/002-per-app-proxy/quickstart.md` 第 5 节在隔离环境复查越权请求、密码、网址与通信内容泄露，按 `specs/002-per-app-proxy/plan.md` 记录 1、100、1000 条规则的实测延迟和资源占用到 `specs/002-per-app-proxy/validation.md`。
- [ ] T052 在 `src/App.tsx` 和 `src/index.css` 复核并修正窄窗口、键盘焦点、错误提示、深浅主题与预览交互。按 `specs/002-per-app-proxy/quickstart.md` 的 SC-001、SC-005 分平台记录首次配置耗时与用户识别故障的结果。
  - [x] 界面重排。复验空状态、规则和代理列表、指定代理预选、搜索快捷键、多选和密码表单。用 960 × 640 和 540 × 420 两档宽度检查明暗主题、键盘焦点和实际配置状态。
- [ ] T053 对照 `mise.toml`、`package.json`、`Cargo.lock` 和 `pnpm-lock.yaml` 在三端执行 setup、check、test、build，分别启动 web 与 dev，记录 `specs/002-per-app-proxy/validation.md` 中的实际版本、通过项、失败项和未测项。
- [ ] T054 在 `mise.toml` 新增计划中的 `mise run bundle` 和 `mise run verify-package`，按当前系统调度下面三份脚本。保留 build 的未打包用途。需要签名的平台，其凭据仅由外部安全环境提供，禁止写入 Git、参数、输出及验证记录，缺失时报告阻塞。
- [ ] T055 [P] 在 `scripts/package-windows.ps1` 实现 Windows 未签名桌面程序打包与验包。核对应用与安装包均未签名、版本和内容一致，输出摘要。正式接入后另验必要原生组件完整性与驱动正常加载。
  - [x] Windows 桌面打包与独立验包入口已通过，EXE 与 MSI 均未签名，内嵌程序比对通过，摘要不符的 MSI 副本被拒绝。原生接管组件仍待验证。
- [ ] T056 [P] 在 `scripts/package-macos.sh` 实现 macOS 打包与验包，核对宿主和扩展的团队与授权，完成签名、公证、发行包生成和公证结果校验。
- [ ] T057 [P] 在 `scripts/package-linux.sh` 实现目标发行版的 Linux 打包与验包，生成签名包，核对包签名、组件清单、受限助手权限和卸载清理声明。
  - 已完成未签名 deb 的打包与独立验包入口，核对版本、依赖、组件清单、程序摘要与异常签名成员。缺少 Linux 包签名凭据与受限助手，签名发行与卸载清理声明仍待完成。
- [ ] T058 在三端按 `specs/002-per-app-proxy/quickstart.md` 第 6 节依次执行 bundle 和 verify-package，验证摘要不符、缺失必要组件或不符合平台签名要求的测试副本不能通过，记录同一构件的版本、摘要与验包结果到 `specs/002-per-app-proxy/validation.md`。
- [ ] T059 在三端干净环境安装验包通过的同一发行构件，按 `specs/002-per-app-proxy/quickstart.md` 逐项复核 SC-001 至 SC-007、授权与卸载恢复，在 `specs/002-per-app-proxy/validation.md` 给出逐平台结论。任一缺证据或未达标均不可标记首版完成。

## 依赖与执行顺序

```text
平台路线 T002
  → T003 → (T004 ∥ T005 ∥ T006) → T007
  → T008 原生部分 → T012
独立路线 T001 记录基线 → T008 缓存内依赖 → (T009 ∥ T010) → T011 离线会话
  → T013–T015、T031–T032、T038、T060–T064 及配置命令与界面
两条路线汇合后完成实际接入与余下验收
  → US1 T013–T030 → US2 T031–T037 → US3 T038–T049
  → (T050 ∥ T051) → T052 → T053 → T054 → (T055 ∥ T056 ∥ T057) → T058 → T059
```

- 2026-12-16 用户确认独立路线可先行。T001 前端等待期内只用已有工具和缓存，不降低依赖策略。T023–T028、T034、T036、T041–T049 中与系统接管无关的配置读写、编辑及展示可提前实现，合并后再验证依赖平台能力的部分。跨路线任务未全部验收不勾选。
- US1 提供创建、启停、继承和可观察的代理路径。US2 使用这条路径，故障用例可直接从两条已启用的共享规则开始。
- US3 复用 US1 的配置和启停操作，以及 US2 的认证失败策略。可用预置的共享代理和凭据独立验收，无须重跑其他故事才能准备数据。
- 准备阶段 T001 与 T002 可并行。T003 之后 T004、T005、T006 按系统并行。T008 之后 T009 与 T010 可并行。交付阶段 T050 与 T051 可并行。T054 后 T055、T056、T057 可按平台并行，全部通过后汇入 T058。
- 各阶段先核对验收输入，再完成模型、服务、命令及界面。标记并行的文件由各自任务独占，公共模块导出、构建清单和注册由后续串行任务统一处理。

## 各故事并行示例

| 故事 | 前置完成后 | 可同时进行 | 汇合点 |
| --- | --- | --- | --- |
| US1 | T012 | T013 匹配、T014 存储、T015 选择器 | T016 |
| US1 | T017 | T018 Windows、T019 macOS、T020 Linux | T021 |
| US1 | T025 | T026 代理表单、T027 规则列表 | T028 |
| US2 | T030 | T031 故障分类、T032 结果汇总 | T033 |
| US3 | T037 | T038 影响集、T039 凭据库 | T040、T041 |
| US3 | T045 | T046 代理编辑、T047 规则编辑 | T048 |

## 历史接管方案

先用三端最小实验排除无法满足系统代查和隔离要求的方案。完成 US1 后，用实际出口演示最小可用流程。US2 交付可选择的故障策略，US3 补齐日常管理与退出恢复。每次合入重跑受影响的验收场景。演示通过、未打包构建成功或单平台通过均不能替代最终发布验收。
