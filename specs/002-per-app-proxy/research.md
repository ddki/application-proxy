# 技术调研 · 按应用指定代理

2026-12-15 · [规格](spec.md) · [计划](plan.md)

**结论** 先在三个系统各做一个可撤销的最小验证，证明能在联网前识别应用、执行规则、按应用处理系统代查 DNS，并在异常退出后恢复。以下是方案选择及淘汰条件。文档证据不能证明组合后已满足 FR-004、FR-009、FR-012、FR-013。[验证指南](quickstart.md)记录实测方法。

## 1. 以连接为单位决定路径

**决定** 由系统接入层提供可信的用户、程序位置及进程实例。启用前订阅进程变化，再合并当前实例快照，覆盖已运行和刚启动的进程。每次新通信按[领域模型](data-model.md)查本程序和同用户祖先。只把规则和结果摘要交给桌面端。转发组件自身建立的代理连接必须可识别，防止递归。

**依据** 同一程序可分别被 A 和 B 启动，两个实例继承不同的代理。父进程退出、程序替换、PID 复用和切换用户都能让单一 PID 表给出错误结果。系统共享解析服务的进程身份也不能代表发起查询的应用。

**取舍** 排除全局系统代理、只为本工具启动的程序写环境设置、按进程名或用户整体分流。单独使用虚拟网卡也不能证明连接与应用的对应关系。无法可靠归属时，平台验证失败，不能借用「允许恢复」把无法执行规则当作代理故障。

## 2. 三个平台的接入选择

### Windows

**决定** 先验证 [WFP ALE 连接重定向](https://learn.microsoft.com/en-us/windows-hardware/drivers/network/using-bind-or-connect-redirection)，由受限的用户态组件处理代理会话。验证 IPv4、IPv6、TCP、已连接及无连接 UDP 的原目标和回复。仅在启用后按需使用限本机的临时接收端，必须关联到已批准的流，拒绝其他本地连接。退出清除[动态会话对象](https://learn.microsoft.com/en-us/windows/win32/fwp/object-management)，另验驱动与转发组件失联时无残留影响。发行验收使用符合[内核签名要求](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/kernel-mode-code-signing-policy--windows-vista-and-later-)的构件。

**依据与替代** [进程信息](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process)中的父 PID 会过期。只在发送时查父进程不足以还原启动链。[DNS Client](https://learn.microsoft.com/en-us/windows-server/networking/dns/queries-lookups)提供共享解析及缓存。WFP 出站事件本身不足以证明原请求者。首项实验要求在系统合并查询前取得可执行决策的请求归属。仅有事后日志、只有服务身份或无法处理无连接 UDP 均判失败。

### macOS

**决定** 选用签名的 Network Extension 系统扩展，优先实测 [NEAppProxyProvider](https://developer.apple.com/documentation/networkextension/neappproxyprovider) 与 [NEAppRule](https://developer.apple.com/documentation/networkextension/neapprule)。先在普通非托管设备验证按路径动态配置、不同来源的助手和应用已启动后改规则。区分低层 DNS 流与高层只提供目标主机名的连接，后者须证明通过指定代理解析。采用 [TN3134 部署条件](https://developer.apple.com/documentation/technotes/tn3134-network-extension-provider-deployment)及[系统扩展分发要求](https://developer.apple.com/documentation/systemextensions)，核对授权项、团队签名、用户批准及独立分发公证。

**依据与替代** 系统扩展的存活期可能超过窗口和用户会话，须独立验证退出清理。仅凭签名身份无法区分同一个助手由谁启动。单独采用[透明代理](https://developer.apple.com/documentation/networkextension/netransparentproxyprovider)不能保证系统代查路径。若只能管理预置应用、依赖设备管理或无法保护第一条查询，不计通过。

### Linux

**决定** 在 [cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html) 环境先试验 [eBPF 的连接与 UDP 接入点](https://docs.kernel.org/bpf/libbpf/program_types.html)，将规则限定在当前用户下的匹配实例。验证未连接 UDP 每次发送的目标、返回的源地址和首包。授权助手持有[临时链接](https://docs.kernel.org/userspace-api/ebpf/syscall.html)，不持久挂载，逐项核实[内核能力](https://github.com/torvalds/linux/blob/master/include/uapi/linux/capability.h)及发行版限制。桌面端保持普通用户权限。

**依据与替代** 单靠迁移父进程不能覆盖已存在的后代。直接 DNS、本地存根和 [nss-resolve](https://www.freedesktop.org/software/systemd/man/258/nss-resolve.html) 均需验证，后者可通过本机 Unix 套接字交给共享服务。只处理外部端口 53 会遗漏这条路径。若无法按原用户和应用在共享前做决定，或必须更改整机解析设置，方案淘汰。

## 3. 上游能力与失败边界

**决定** 普通 HTTP 用 CONNECT 承载 TCP，SOCKS5 分别使用 CONNECT 和 UDP ASSOCIATE。按实际响应判定，不根据名称猜测。现有 HTTP 地址和端口不包含 [RFC 9298](https://www.rfc-editor.org/rfc/rfc9298.html) 所需的 UDP 代理资源模板，不臆造扩展端点。普通 HTTP 下 UDP 按不支持处理。必须以支持 UDP 的代理另验成功路径。[SOCKS5](https://www.rfc-editor.org/rfc/rfc1928.html) 的 UDP 控制连接与关联一起管理，不能用 TCP 成功代替 UDP 验收。

**依据与替代** DNS 有独立语义。优先交给代理解析代理协议可表达的目标主机名。独立查询保留问题类型、原有解析目标和响应语义，经代理访问可达的上游，能保留语义时可验证 [DNS over TCP](https://www.rfc-editor.org/rfc/rfc7766.html)。不得把本机存根地址当远端上游、指定公共解析器或混用不同规则的结果。应用自己加密的通信依所用 TCP 或 UDP 流路由，不解密。无法识别原调用者属于平台缺口。已归属但代理拒绝隧道才进入相应请求类型的故障分支。

代理建连失败、拒绝认证或明确不支持时依规则阻止或恢复。已有目标应答、隧道已发送业务数据后中断或 UDP 缺少应答时不自动重放，避免重复提交或泄露数据。每次新通信重新尝试代理。详见[平台代理契约](contracts/platform.md)。

## 4. 配置与凭据

**决定** 少量本机配置沿用 Serde，把锁文件已有的 serde_json 声明为桌面端直接依赖。单写者、同目录原子替换、版本校验。无需数据库或同步服务。密码只经专用输入进入会话内存。选择记住时使用 [keyring-core](https://docs.rs/keyring-core/latest/keyring_core/) 配合目标平台的 [Windows Credential Manager](https://docs.rs/windows-native-keyring-store/latest/windows_native_keyring_store/)、[macOS Keychain](https://docs.rs/apple-native-keyring-store/latest/apple_native_keyring_store/) 或 [Linux Secret Service](https://docs.rs/zbus-secret-service-keyring-store/latest/zbus_secret_service_keyring_store/)。明确选用本机非同步存储，无安全后端就提示仅本次可用。现有 Serde 无密钥保管能力。

**依据与替代** 不将密码混入 JSON、前端缓存、命令行或错误。存储安全与传输安全分别说明。[HTTP Basic](https://www.rfc-editor.org/rfc/rfc7617.html) 与 [SOCKS5 用户名密码认证](https://www.rfc-editor.org/rfc/rfc1929.html) 本身不保护密码，连接前提示用户仅使用可信、受保护的代理链路。首版按这两种账号密码方式互测，遇到不支持的挑战明确报错，不向目标站发送代理认证字段。

## 5. 桌面与权限

**决定** 复用现有 React、对话框和 Tauri 调用。本机未缓存 dialog 插件。Rust 侧使用系统原生选择器（Windows Forms、macOS 系统选择面板、Linux Zenity）与 Tauri 拖放取得真实程序位置，命令固定且不拼接用户输入。系统选择器不可用时仍可批量拖入。浏览器文件输入无法可靠提供本机身份。只允许本地 main 窗口发起受控命令，按照 [Tauri 能力说明](https://v2.tauri.app/security/capabilities/)显式约束应用命令，不能凭空权限列表推断命令受限。[关窗](https://docs.rs/tauri/latest/tauri/enum.WindowEvent.html)和[退出](https://docs.rs/tauri/latest/tauri/enum.RunEvent.html)统一由桌面端协调，异常退出依靠系统会话释放和助手独立清理。

**取舍** 不给 WebView 文件系统或任意执行能力，不让整个 GUI 提权。优先安全接口，保留工作区禁止 unsafe 的约束。驱动、系统扩展及特权助手须与 UI 分离，先验证签名与最小授权再决定引入的原生构建依赖。无需常驻全局代理、托盘或后台启动服务来延长规则寿命。
