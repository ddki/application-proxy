# 桌面命令与交互契约

[计划](../plan.md) · [字段定义](../data-model.md) · [平台约束](platform.md)

## 启动模式

规则和快捷图标均由用户显式启动。没有匹配规则时不附加任何代理设置。Windows 登录代理只向应用提供回环 SOCKS5 地址，核实进程归属后与上游认证，不向目标程序传递密码。原有系统接管、规则启停和流量状态条款不适用于启动模式。

## 调用边界

保留 runtime_info 的现有返回值。新命令由 src/lib/proxy.ts 封装，编辑与启动请求使用 request 对象，快捷项使用 revision 和 change，字段使用 camelCase。仅本地 main 窗口可用。Tauri 按命令表限制范围，Rust 复核调用来源、用户、类型、长度、引用及修订号。拒绝未知字段和任意路径读写。禁止远程网页调用。预览不调用系统接口。

| 命令 | 请求字段 | 成功结果与约束 |
| --- | --- | --- |
| proxy_snapshot | 无 | Snapshot。读取不申请权限，不探测外网 |
| scan_applications | 可选操作 refresh、addFolder 或 removeFolder（仅已登记目录 ID） | 仅本机主窗口可用。返回核实的程序、会话选择标识和可用图标。Windows 支持目录设置和本机缓存，添加目录必须经原生选择器，页面不可指定文件系统路径。刷新失败保留可用内容和手动选择入口 |
| pick_application | multiple | 返回本次会话的选择数组，每项含 selectionId 和 app，取消返回空数组并保留原选择。目标由桌面端核实，不接受网页传入文件位置 |
| update_shortcuts | revision、change | add 接收多个会话 selectionIds，pin 只接收已有 ruleId，remove 使用已保存的 key。返回带 shortcuts 的新快照，移除不触碰文件和规则 |
| launch_application | revision、key | 仅按保存的程序身份匹配规则或快捷项，复核文件后启动。禁止自定义路径、参数、环境或代理。返回 direct、restored、firefox、chromium 或 environment，结果表示启动方式，不表示流量已验证 |
| save_proxy | revision、可选 id、name、kind、host、port、auth、可选 confirmation | 新建或编辑。auth 含 mode，登录时含 username、remember 和 secretAction。仅 replace 携带 password，keep 只允许绑定未改变，clear 清除现有密码。修改被引用代理须确认 |
| delete_proxy | revision、id | 有任何引用都返回 inUse 和受影响应用，否则删除并清理凭据 |
| save_rule | revision、可选 id、selectionIds、proxyId、onFailure、可选 confirmation | 新建至少选一个目标，按整批确认并原子创建下次工具内启动时使用的规则。编辑时传零或一个选择标识。拒绝未知或重复标识，重复应用返回已有规则 ID |
| check_rule | revision、id | 只读核对已保存程序的规范位置、可执行条件和代理引用。编辑时提示失效并允许重选。此检查不会申请权限、启用规则或发起联网测试 |
| set_rule_enabled | revision、id、enabled、可选 confirmation | 仅用于历史系统接管实验。指定目标状态，重复请求不翻转状态。启用前展示所需权限，首次需要监听时说明本机范围、用途与释放时机。凭据缺失时通过 save_proxy 更新本次密码再启用 |
| delete_rule | revision、id、可选 confirmation | 确认后先解除本规则，重算继承再删除。失败保留可恢复的规则 |
| retry_credentials | 无 | 只重试清除当前用户在本应用中已失效的凭据。成功返回新快照，失败保持清除提示，不用于重新认证 |
| retry_cleanup | 无 | 仅在当前会话有待核实的资源时重试释放，返回最新快照。成功清理不会自动启用任何规则 |
| request_exit | action、可选 token | request 发起确认，shown、cancel、confirm 绑定本次令牌。 与原生关窗、菜单退出走同一确认流程，取消不变，确认即解除新请求接管，最多等待已有连接 30 秒并核对资源清空。重复触发只保留一次确认 |

主窗口收到 confirm-exit 后列出 affected 中的应用，并回传本次 token。显示提示期间允许快照读取，拒绝并发编辑。2 秒内未确认显示时改用系统对话框，取消后恢复编辑。确认后 exit-progress 事件的正整数为桌面端计算的剩余秒数，0 表示未能核实清理结果。此时再次发送 request 只重试清理，不延长截止时间。无待清理资源时直接退出。

### 返回约定

读取和选择按表返回。修改成功返回最新 Snapshot。需确认时先返回 confirmationRequired、一次性 confirmation、受影响应用、当前与预期路径、是否可能直连及权限说明。此时没有副作用。确认后重交同一请求，桌面端核对用户、操作、非敏感参数、修订号和实际影响集，变化后须重新确认。桌面端对比当前用户的受影响实例集合和应用位置。助手新增、离开或 PID 被复用时发放新令牌并提示再次确认，枚举顺序不影响确认。取消时销毁草稿中的秘密，不能在确认对象中回显或缓存密码。

Snapshot 包含 sessionId、revision、generation、sequence、代理与规则列表、实例匹配、分类通信结果和平台可用性。仅配置模式的 generation 为 null。认证信息只暴露方式、账号和按代理 ID 索引的 credentials（remember、needsPassword）。vaultAvailable 表示可请求本机安全保存，credentialCleanupPending 表示有失效项待清除。快照不返回密码或 credentialRef。主窗口可见时通过单个定时读取刷新，操作后立即刷新，忽略同会话较旧的 sequence，关闭时停止。读取超时标记状态未知，不能继续声称规则有效。 Snapshot 须能区分 protectionLost 与 blocked。releasing 期间返回剩余等待秒数、仍受影响的应用和清理结果，计时由桌面端负责。

canEnable 表示已接入经过授权的原生组件。effective 仅包含回读确认的规则和实际代理、策略。规则行显示平台确认的代次，切换确认显示原代理和拟用代理，重选和删除时解释继承变化。清理未核实时关闭待确认表单，清理成功也不恢复该表单。failedRules 记录已确认未能启用的规则，protectionLost 包含受影响规则 ID、失效原因和清理是否待核实。缺失程序返回 missingSelection 及已发放的 selectionId，前端移除失效项并保留其余勾选。编辑后文件写入失败且旧配置已恢复时返回 rolledBack，提示切换期间建立的连接可能沿用新路径。

下面是一个生效规则的实例片段。助手继承了规则，TCP 成功，UDP 已阻止，DNS 还未验证。

```json
{
  "id": "instance-1",
  "name": "helper.exe",
  "inherited": true,
  "tcp": { "state": "proxied" },
  "udp": { "state": "blocked", "reason": "unsupported" },
  "dns": null
}
```

授权拒绝、能力不支持、临时监听失败分别返回 permissionDenied、unsupported、listenerUnavailable。只有独立回读确认旧状态完全一致时才按这些错误提示重试。回读失败或不一致时返回 applyFailed 并撤销失效的保护声明。上游协议返回的单类通信不支持仍按规则处理。

错误采用 code、可选 field、受影响规则 ID、可选已有规则 ID、恢复操作。invalidInput、duplicateApp、inUse 定位编辑项，staleRevision 刷新重审，permissionDenied、unsupported、missingApp 提示授权、能力限制或重选，credentialRequired、vaultUnavailable 提示重新输入或只使用一次，applyFailed、storageFailed、releaseFailed 提供重新核对与重试。登录失败、上游拒绝、类型不支持等流量结果遵循平台契约。不得将代理原文、异常堆栈、凭据、目标地址或内容原样写入页面错误和日志。 listenerUnavailable 对应本机监听创建失败，提示检查占用后重试。attributionUnavailable 对应归属无法证明，停止启用。componentLost 对应执行组件失联。运行中失去保护须清除旧的阻止提示，显示可能直连和恢复方法。

## 用户可见行为

- 保留主题切换、运行信息和重试。空状态引导添加代理、选择应用、保存、启用。表单使用可见标签、字段旁错误、密码遮盖、键盘可操作的确认对话框和焦点恢复。提交时防止重复操作。
- 主列表并列呈现配置和实际状态，标出助手来源及每类故障。切换共享代理前列出影响范围，恢复原路径前明确可能直连。登录时说明记住密码与网络传输保护的区别。 在选择阻止策略时提示其仅在规则生效且执行组件正常时有效。
- 关窗、菜单和 request_exit 共用确认。列出影响范围，提示新请求将立即恢复原路径、未完成的下载等在 30 秒后可能中断。取消不变，确认后显示剩余等待时间，全部结束可提前退出。重复操作不得重置时间。清理失败保留窗口并可重试。仅在释放成功后允许最终退出，WebView 无响应时仍提供原生确认与清理。
- 预览固定提示无法实际生效，禁用系统选择、保存、密码提交和启停。桌面无法读取状态时展示重试，避免沿用初始化页面的静态「尚未启用」提示。
