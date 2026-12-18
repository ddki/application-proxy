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

**实验边界** 只读实验使用 [TCP 连接表](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable)、[UDP 端点表](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedudptable) 与 [WFP 程序标识](https://learn.microsoft.com/en-us/windows/win32/api/fwpmu/nf-fwpmu-fwpmgetappidfromfilename0)交叉核对临时程序。UDP 表没有远端元组，出现多个符合条件的端点就终止实验。系统查询用 [DNS_QUERY_REQUEST3](https://learn.microsoft.com/en-us/windows/win32/api/windns/ns-windns-dns_query_request3) 指定独立回环服务器。生效的名称解析策略可能覆盖自定义服务器，因此发现策略时停止。观测结果见 [Windows 实验记录](../../native/windows/probe.md)。

**构建边界** [Tauri 桌面前置条件](https://v2.tauri.app/start/prerequisites/)不含 [WDK](https://learn.microsoft.com/en-us/windows-hardware/drivers/download-the-wdk)。用户态实验只用 Windows SDK。若采用自编 WFP callout 驱动，只在驱动构建机需要 WDK。另一候选是 [WinDivert 预签名发行件](https://reqrypt.org/windivert-doc.html)。其进程号来自流和套接字事件，网络层数据包没有原始调用进程号。没有验证首包关联、服务代查前归属和失联回收前，不把已有签名视为满足接入条件。

**系统解析候选** [DnsSetApplicationSettings](https://learn.microsoft.com/en-us/windows/win32/api/windns/nf-windns-dnssetapplicationsettings) 支持进程级独占服务器。实验让受控进程在 getaddrinfo 前选择端点，以不同地址区分解析路径和配置代次。该接口没有指定其他目标 PID 的参数。此方法可作为协作调用方对照，无法直接为从任意入口启动的未修改应用下发设置。

### macOS

**决定** 选用签名的 Network Extension 系统扩展，优先实测 [NEAppProxyProvider](https://developer.apple.com/documentation/networkextension/neappproxyprovider) 与 [NEAppRule](https://developer.apple.com/documentation/networkextension/neapprule)。先在普通非托管设备验证按路径动态配置、不同来源的助手和应用已启动后改规则。区分低层 DNS 流与高层只提供目标主机名的连接，后者须证明通过指定代理解析。采用 [TN3134 部署条件](https://developer.apple.com/documentation/technotes/tn3134-network-extension-provider-deployment)及[系统扩展分发要求](https://developer.apple.com/documentation/systemextensions)，核对授权项、团队签名、用户批准及独立分发公证。

**依据与替代** 系统扩展的存活期可能超过窗口和用户会话，须独立验证退出清理。仅凭签名身份无法区分同一个助手由谁启动。单独采用[透明代理](https://developer.apple.com/documentation/networkextension/netransparentproxyprovider)不能保证系统代查路径。若只能管理预置应用、依赖设备管理或无法保护第一条查询，不计通过。

### Linux

**决定** 在 [cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html) 环境先试验 [eBPF 的连接与 UDP 接入点](https://docs.kernel.org/bpf/libbpf/program_types.html)，将规则限定在当前用户下的匹配实例。验证未连接 UDP 每次发送的目标、返回的源地址和首包。授权助手持有[临时链接](https://docs.kernel.org/userspace-api/ebpf/syscall.html)，不持久挂载，逐项核实[内核能力](https://github.com/torvalds/linux/blob/master/include/uapi/linux/capability.h)及发行版限制。桌面端保持普通用户权限。

**依据与替代** 单靠迁移父进程不能覆盖已存在的后代。直接 DNS、本地存根和 [nss-resolve](https://www.freedesktop.org/software/systemd/man/258/nss-resolve.html) 均需验证，后者可通过本机 Unix 套接字交给共享服务。只处理外部端口 53 会遗漏这条路径。若无法按原用户和应用在共享前做决定，或必须更改整机解析设置，方案淘汰。

**2026-12-17 实验修订** [隔离实验](../../native/linux/probe.md) 表明仅按共享服务出站数据分流会丢失调用方。三个进程的 30 次同名查询只产生了 11 个 A 和 11 个 AAAA 上游问题，再次查询甚至没有上游请求。后续 Linux 实验必须在合并之前识别原调用者。已单独验证 [nss-resolve 的本机接口](https://www.freedesktop.org/software/systemd/man/latest/nss-resolve.html) 可以通过对端身份区分并发调用，内核实验也能独立识别 Unix connect。随后在同一隔离容器内保留真实共享服务，两个选中程序在进入共享缓存前走各自测试代理，未匹配应用仍从原服务命中缓存，详见[同场验证](validation.md)。这一结果限于受控的 NSS 入口。仍需核实真实桌面授权和其他解析通道。保留平台不可用状态，不能把测试端点安装成整机解析器。

**已有解析连接** 在同一容器完成启用前后的[对照实验](../../native/linux/probe.md#已有系统解析连接的反例)。仅按 Unix connect 选择路径的方案不能用于正式接管。已有连接上提交的新问题仍能进入共享缓存。即使能用对端编号识别等待中的测试进程，也无法证明整个切换窗口都没有漏查。后续方案须能在系统合并前逐次核对请求者与当前规则，或由支持该能力的解析服务提供等效保证。已有通道无法纳入时拒绝启用，运行中失去保证按 FR-016 处理。不得强断其他应用的存量连接、替换整机解析服务或降级为只支持启用后启动的程序。

**启用与重试** [系统服务的 D-Bus 接口](https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.resolve1.html)提供按网络接口配置 DNS 的方法。更改接口配置可能影响 C，不能为 A、B 分别选择独立解析路径。本次在[容器实验](../../native/linux/probe.md#已有系统解析连接的反例)中改为在挂接前后检查存量系统解析连接。任一检查发现风险均不确认启用，已挂接的临时资源必须撤销并回读。受控的检测与回滚能覆盖已知时序，不能代替真实桌面上对每次系统代查的归属保证。

**连接复用** 对已进入受控端点的解析请求，在每次读取时检查[发送者凭据](https://man7.org/linux/man-pages/man7/unix.7.html)，逐次按当前生效规则选路。仅以建立连接的对端身份决定后续全部请求，会把其他进程通过共享套接字发送的请求归给原进程。[容器对照](../../native/linux/probe.md#已接管的解析连接复用与发送者变化)中，A 启动的助手 D 可以通过 A 已建立的连接发出新请求。此时该通道的授权不能证明 D 的请求应使用哪条规则。按归属失效处理，核对撤销结果。无法在直连系统服务的已有通道上进行这一检查时，仍须拒绝启用。

**共享服务并存实验** 在隔离网桥内先由真实解析服务缓存测试答案，再让已启动的 A、B 经独立测试端点向两个不同的代理查询，保留 C 的系统解析入口。用 [Unix 地址接入点](https://github.com/torvalds/linux/blob/master/tools/testing/selftests/bpf/progs/connect_unix_prog.c) 和 Unix 对端身份交叉核实调用方。只允许自有临时程序和固定测试端点。比较三处实际收到的 A、AAAA 问题以及切换和释放后的答案。

**首包与回程验证** 在隔离容器内为每个回环测试目标分别准备原端点和对照端点。用 [套接字本地存储](https://docs.ebpf.io/linux/map-type/BPF_MAP_TYPE_SK_STORAGE/) 记录各目标在首次发送时的选择。用 recvmsg 检查 UDP 来源，用 getpeername 检查已连接对端。分别检查已有流、停用后新目标、新建套接字、未匹配实例及链接释放后的到站与应用可见地址。只允许指定进程访问实验端口时使用对照端点，真实平台授权和代理握手须另行验收。

**DNS 例外** 复用同一无连接 UDP 套接字向同一解析器发起新查询时，沿用普通 UDP 的首次选择会导致停用后的新查询仍走旧路径。实验按每次直接查询重新选择。旧的待回复标志在第一条回复时清零，导致逆序返回的早期请求暴露测试端口。成对实验为解析器独占一个回环端口，按套接字保留回程映射，应用端按事务标识、问题和答案逐一核对。这个办法依赖测试端点独占，实际组件仍须校验授权来源、并发查询、持久连接与共享缓存。不能仅凭端口或套接字身份宣告支持 DNS。

**已连接 UDP 的反例** 在同一实验中，直接对已连接套接字调用 send 时，切换后的新问题仍去往建立连接时的端点。两次运行各有 4 次复用，均与当前策略不符，见[验证记录](validation.md)。否决仅靠 connect 和携带目标的 sendmsg 完成 DNS 接入的方案。后续实验需对已经连接的套接字逐个数据报核验实际发送路径。在原端点收到数据前必须能识别应用和规则代次，返回时也要核验问题与来源。只接管新建的解析通道会漏掉启用前已连接的应用。无法覆盖时继续拒绝启用，不能靠清空系统缓存、强制应用重启或改变其他用户的网络路径规避。

**回环复测** 在断网容器内使用 [TCX 出站接入点](https://docs.ebpf.io/linux/program-type/BPF_PROG_TYPE_SCHED_CLS/)核对已连接和无连接 UDP 中固定的合成 DNS 问题，保留原套接字的对端信息。用户、发送实例和端点均受控，回复按问题和待回复项核对。只在此范围内解决了上述反例。未证明异步发送、共享套接字、问题重试与超时、分片、非回环解析及持久 TCP 通道的归属，不能直接用于真实流量。

## 3. 上游能力与失败边界

**决定** 普通 HTTP 用 CONNECT 承载 TCP，SOCKS5 分别使用 CONNECT 和 UDP ASSOCIATE。按实际响应判定，不根据名称猜测。现有 HTTP 地址和端口不包含 [RFC 9298](https://www.rfc-editor.org/rfc/rfc9298.html) 所需的 UDP 代理资源模板，不臆造扩展端点。普通 HTTP 下 UDP 按不支持处理。必须以支持 UDP 的代理另验成功路径。[SOCKS5](https://www.rfc-editor.org/rfc/rfc1928.html) 的 UDP 控制连接与关联一起管理，不能用 TCP 成功代替 UDP 验收。

**依据与替代** DNS 有独立语义。优先交给代理解析代理协议可表达的目标主机名。独立查询保留问题类型、原有解析目标和响应语义，经代理访问可达的上游，能保留语义时可验证 [DNS over TCP](https://www.rfc-editor.org/rfc/rfc7766.html)。不得把本机存根地址当远端上游、指定公共解析器或混用不同规则的结果。应用自己加密的通信依所用 TCP 或 UDP 流路由，不解密。无法识别原调用者属于平台缺口。已归属但代理拒绝隧道才进入相应请求类型的故障分支。

代理建连失败、拒绝认证或明确不支持时依规则阻止或恢复。已有目标应答、隧道已发送业务数据后中断或 UDP 缺少应答时不自动重放，避免重复提交或泄露数据。每次新通信重新尝试代理。详见[平台代理契约](contracts/platform.md)。

## 4. 配置与凭据

**决定** 少量本机配置沿用 Serde，把锁文件已有的 serde_json 声明为桌面端直接依赖。单写者、同目录原子替换、版本校验。无需数据库或同步服务。密码只经专用输入进入会话内存。选择记住时使用 [keyring-core](https://docs.rs/keyring-core/latest/keyring_core/) 配合目标平台的 [Windows Credential Manager](https://docs.rs/windows-native-keyring-store/latest/windows_native_keyring_store/)、[macOS Keychain](https://docs.rs/apple-native-keyring-store/latest/apple_native_keyring_store/) 或 [Linux Secret Service](https://docs.rs/zbus-secret-service-keyring-store/latest/zbus_secret_service_keyring_store/)。明确选用本机非同步存储，无安全后端就提示仅本次可用。现有 Serde 无密钥保管能力。

**依据与替代** 不将密码混入 JSON、前端缓存、命令行或错误。存储安全与传输安全分别说明。[HTTP Basic](https://www.rfc-editor.org/rfc/rfc7617.html) 与 [SOCKS5 用户名密码认证](https://www.rfc-editor.org/rfc/rfc1929.html) 本身不保护密码，连接前提示用户仅使用可信、受保护的代理链路。首版按这两种账号密码方式互测，遇到不支持的挑战明确报错，不向目标站发送代理认证字段。

## 5. 桌面与权限

**决定** 复用现有 React、对话框和 Tauri 调用。本机未缓存 dialog 插件。Rust 侧使用系统原生选择器（Windows Forms、macOS 系统选择面板、Linux Zenity）与本机应用扫描取得真实程序位置，命令固定且不拼接用户输入。系统选择器不可用时仍可从扫描列表多选。浏览器文件输入无法可靠提供本机身份。只允许本地 main 窗口发起受控命令，按照 [Tauri 能力说明](https://v2.tauri.app/security/capabilities/)显式约束应用命令，不能凭空权限列表推断命令受限。[关窗](https://docs.rs/tauri/latest/tauri/enum.WindowEvent.html)和[退出](https://docs.rs/tauri/latest/tauri/enum.RunEvent.html)统一由桌面端协调，异常退出依靠系统会话释放和助手独立清理。

**取舍** 不给 WebView 文件系统或任意执行能力，不让整个 GUI 提权。优先安全接口，保留工作区禁止 unsafe 的约束。驱动、系统扩展及特权助手须与 UI 分离，先验证签名与最小授权再决定引入的原生构建依赖。无需常驻全局代理、托盘或后台启动服务来延长规则寿命。
