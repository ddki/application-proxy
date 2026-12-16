# 桌面命令与交互契约

[计划](../plan.md) · [字段定义](../data-model.md) · [平台约束](platform.md)

## 调用边界

保留 runtime_info 的现有返回值。新命令由 src/lib/proxy.ts 封装，参数统一为一个 request 对象，字段使用 camelCase。仅本地 main 窗口可用。Tauri 按命令表限制范围，Rust 复核调用来源、用户、类型、长度、引用及修订号。拒绝未知字段和任意路径读写。禁止远程网页调用。预览不调用系统接口。

| 命令 | 请求字段 | 成功结果与约束 |
| --- | --- | --- |
| proxy_snapshot | 无 | Snapshot。读取不申请权限，不探测外网 |
| pick_application | multiple | 返回本次会话的选择数组，每项含 selectionId 和 app，取消返回空数组并保留原选择。拖入同样由桌面端核实，不接受网页传入文件位置 |
| save_proxy | revision、可选 id、name、kind、host、port、auth、可选 confirmation | 新建或编辑。auth 含 mode，登录时含 username、remember 和 secretAction。仅 replace 携带 password，keep 只允许绑定未改变，clear 清除现有密码。修改被引用代理须确认 |
| delete_proxy | revision、id | 有任何引用都返回 inUse 和受影响应用，否则删除并清理凭据 |
| save_rule | revision、可选 id、selectionIds、proxyId、onFailure、可选 confirmation | 新建至少选一个目标，按整批确认并原子创建各自停用的规则。编辑时传零或一个选择标识。拒绝未知或重复标识，重复应用返回已有规则 ID |
| set_rule_enabled | revision、id、enabled、可选 confirmation | 指定目标状态，重复请求不翻转状态。启用前展示所需权限，首次需要监听时说明本机范围、用途与释放时机。凭据缺失时通过 save_proxy 更新本次密码再启用 |
| delete_rule | revision、id、可选 confirmation | 确认后先解除本规则，重算继承再删除。失败保留可恢复的规则 |
| request_exit | action、可选 token | request 发起确认，shown、cancel、confirm 绑定本次令牌。 与原生关窗、菜单退出走同一确认流程，取消不变，确认即解除新请求接管，最多等待已有连接 30 秒并核对资源清空。重复触发只保留一次确认 |

### 返回约定

读取和选择按表返回。修改成功返回最新 Snapshot。需确认时先返回 confirmationRequired、一次性 confirmation、受影响应用、当前与预期路径、是否可能直连及权限说明。此时没有副作用。确认后重交同一请求，桌面端核对用户、操作、非敏感参数、修订号和实际影响集，变化后须重新确认。取消时销毁草稿中的秘密，不能在确认对象中回显或缓存密码。

Snapshot 包含 revision、generation、sequence、代理与规则列表、实例匹配、分类通信结果和平台可用性。只暴露认证方式、账号、是否记住和是否需要输入，不返回密码或 credentialRef。主窗口可见时通过单个定时读取刷新，操作后立即刷新，忽略同会话较旧的 sequence，关闭时停止。读取超时标记状态未知，不能继续声称规则有效。 Snapshot 须能区分 protectionLost 与 blocked。releasing 期间返回剩余等待秒数、仍受影响的应用和清理结果，计时由桌面端负责。

示例为 A 的助手继承 r1 后的状态片段，表明 TCP 成功并不表示 UDP 或 DNS 已通过。

```json
{
  "generation": 7,
  "sequence": 32,
  "ruleId": "r1",
  "state": "active",
  "match": { "kind": "inherited", "source": "A" },
  "outcomes": { "tcp": "proxied", "udp": "blocked", "dns": "unverified" }
}
```

错误采用 code、可选 field、受影响规则 ID、可选已有规则 ID、恢复操作。invalidInput、duplicateApp、inUse 定位编辑项，staleRevision 刷新重审，permissionDenied、unsupported、missingApp 提示授权、能力限制或重选，credentialRequired、vaultUnavailable 提示重新输入或只使用一次，applyFailed、storageFailed、releaseFailed 提供重新核对与重试。登录失败、上游拒绝、类型不支持等流量结果遵循平台契约。不得将代理原文、异常堆栈、凭据、目标地址或内容原样写入页面错误和日志。 listenerUnavailable 对应本机监听创建失败，提示检查占用后重试。attributionUnavailable 对应归属无法证明，停止启用。componentLost 对应执行组件失联。运行中失去保护须清除旧的阻止提示，显示可能直连和恢复方法。

## 用户可见行为

- 保留主题切换、运行信息和重试。空状态引导添加代理、选择应用、保存、启用。表单使用可见标签、字段旁错误、密码遮盖、键盘可操作的确认对话框和焦点恢复。提交时防止重复操作。
- 主列表并列呈现配置和实际状态，标出助手来源及每类故障。切换共享代理前列出影响范围，恢复原路径前明确可能直连。登录时说明记住密码与网络传输保护的区别。 在选择阻止策略时提示其仅在规则生效且执行组件正常时有效。
- 关窗、菜单和 request_exit 共用确认。列出影响范围，提示新请求将立即恢复原路径、未完成的下载等在 30 秒后可能中断。取消不变，确认后显示剩余等待时间，全部结束可提前退出。重复操作不得重置时间。清理失败保留窗口并可重试。仅在释放成功后允许最终退出，WebView 无响应时仍提供原生确认与清理。
- 预览固定提示无法实际生效，禁用系统选择、保存、密码提交和启停。桌面无法读取状态时展示重试，避免沿用初始化页面的静态「尚未启用」提示。
