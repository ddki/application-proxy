# Linux 接入实验

运行 `mise run probe` 在本机用 C11 编译器和 Linux UAPI 头文件构建 probe.c。Windows 可用 `mise run test-linux` 在 Podman 中复现相同探测。程序读取 cgroup 文件系统类型，在当前命名空间的 cgroup 根上查询 IPv4、IPv6 的 connect、UDP sendmsg、recvmsg、getpeername 及 Unix connect 接入点，另查询本命名空间回环接口的 TCX 出站接入点。编译头文件早于 [6.6 版 UAPI](https://github.com/torvalds/linux/blob/v6.6/include/uapi/linux/bpf.h) 时，`loopbackTcxEgress` 为 null。0 表示查询成功，其他数值是 errno。低于 [6.7 版 UAPI](https://github.com/torvalds/linux/blob/v6.7/include/uapi/linux/bpf.h) 的编译头文件没有 Unix connect 常量，此项为 null。不会加载或挂接程序。

2026-12-16 在 WSL2 容器内发现 cgroup v2。六项查询均为 1（EPERM），未发现 systemd-resolved 服务套接字。不同目标 UDP 归属、系统代查与失联回收仍须在受限助手获得授权的真实桌面会话中复验。应用层解析基线只验证测试输入。

## 容器内单独验证

这些实验均使用本地 Podman。先按 [README](../../README.md) 准备基础镜像和 Rust 缓存。镜像构建需要访问 Debian 软件源。每个命令仅在用户主动执行时运行，桌面应用不启动实验。只使用自己按下述文件构建的镜像。临时测试不对宿主机发布端口，不修改其 DNS、系统代理或防火墙。

### 共享解析与调用方识别

```sh
podman build --pull=never -f native/linux/Containerfile -t localhost/application-proxy-resolver:bookworm native/linux
mise run test-linux-resolve
```

先在内部网桥上运行真实 systemd-resolved，观察三个程序的合并请求和缓存命中。网桥禁用默认路由与容器 DNS，结束后移除。第二个容器没有网桥，单独运行 [测试端点](../../src-tauri/src/forward_tests/paths/resolve.rs)。两边均通过 glibc 与真实 libnss-resolve 查询。第二组通过 [Unix 套接字对端凭据](https://man7.org/linux/man-pages/man7/unix.7.html) 校验调用者，用项目规则选择回环 HTTP、SOCKS5 或对照路径。只处理受控的 ResolveHostname 请求，按轮次输出匿名结果。

### 内核接入点、首次到站与回程

仅在允许 BPF、NET_ADMIN 和 NET_BIND_SERVICE 的专用 Podman 测试环境执行。需要 cgroup v2、支持 [cgroup 地址接入点](https://docs.kernel.org/bpf/libbpf/program_types.html)、[TCX 出站接入点及进程和用户身份查询](https://docs.ebpf.io/linux/program-type/BPF_PROG_TYPE_SCHED_CLS/)的 Linux 内核。已验证版本见[验收记录](../../specs/002-per-app-proxy/validation.md)。

```sh
podman build --pull=missing -f native/linux/Containerfile.cgroup -t localhost/application-proxy-cgroup:trixie native/linux
mise run test-linux-cgroup
```

[运行器](../cgroup_lab.py) 先在无额外能力的容器编译，再用独立的断网容器运行，只读挂载实验副本。仅第二个容器增加上述三项能力，并从临时副本只读挂载只含回环解析器的 resolv.conf。[控制程序](lab.c) 先确认自己是 PID 1、cgroup 中没有其他进程、各接入点没有已有链接。两个应用实例先启动，清空能力后等待。控制程序在回环地址绑定测试解析器后立即放弃 NET_BIND_SERVICE。控制程序还要求容器内只有 lo 一个网络接口。9 个临时链接挂接到本容器的 cgroup，另一个 TCX 出站链接仅挂接到本容器的 lo。每次持有进程退出后复查全部 10 个接入点。若权限不足或已有链接，保留失败结果，不改用特权容器。

[内核实验](lab.bpf.c) 只为指定进程在回环测试端口间选择路径。匹配进程的首个 TCP 连接和 UDP 数据报只能到达对应的测试端点，应用看到的对端必须仍为请求目标。停用后，同一套接字上已经通信的目标保持路径，新目标与新套接字走原端点。未匹配实例和链接释放后均只访问原端点。

DNS 对照使用相同的测试名称和 60 秒 TTL。glibc 的 getaddrinfo 通过 IPv4 查询容器的回环存根。直接查询复用链接创建前就已打开的 IPv6 无连接 UDP 套接字。两条路径都发送 A 问题。原端点返回 127.0.0.7，对照端点返回 127.0.0.8。分别核对启用前、无关实例、启用、停用、重新启用和链接释放后两个实例的答案。另在 IPv4、IPv6 各用一个已打开的套接字，按启用、停用、重新启用依次发送三次同名查询。三个问题全部到站后反向回复，核对事务标识、问题、来源地址、端口和答案。回程映射限于本实验独占的回环端点。

应用通过已连接的 UDP 套接字调用 send 时不会再次指定目标。实验在回环接口发送前核对固定的问题、实际发送实例、用户和套接字所有者，再逐次读取测试规则。不改变应用的连接目标。测试程序用地址族、源端口与事务标识关联回复，限定由独占对照端点的控制进程回复。正常回复后移除对应项，结束时检查待回复表为空。此表只用于无丢包的合成测试。

在挂接前新建连接，挂接后复用并另建连接，再连续停用和启用 10 轮。每次切换后目标实例与无关实例分别经 IPv4 和 IPv6 查询同一名称。程序用两个接收端核对实际到站情况，应用核对返回来源及答案。某次查询偏离预期即失败。

控制程序第一次关闭控制通道，持有者收到 EOF 后退出。确认链接归零和原路径恢复，再重新挂接并核对选路。第二次由持有者在自己的子进程内对自身触发 SIGKILL，控制程序核对终止原因、全部接入点归零和两个实例的原路径。

#### 两个测试用户

```sh
mise run test-linux-cgroup-users
```

此项要求容器中的 UID 10001、10002 可用，且内核读取到的用户编号与实验使用的编号一致。沿用上述断网环境和固定镜像，仅本项在创建两个实例时额外使用 SETUID。两个子进程使用相同的程序文件，各自切换到指定的非 root 用户，关闭继承的无关描述符，清空能力后才开始测试。控制程序在加载前放弃 SETUID 并读回核实。刻意把第二个用户的 PID 与第一个用户的 UID 组合，验证该实例的所有流量和计数保持原状。随后恢复正确身份并完成全部路径和释放实验。

#### 逐项撤销容器权限

在相应正常实验通过后，分别运行下列对照。每次从运行容器移除一项能力。只有对应的系统调用明确拒绝才通过，其他异常、构建失败或原实验意外成功均报错。低端口绑定权限取决于测试容器的非特权端口起点，本次为 1024。

```sh
mise run test-linux-cgroup -- --without BPF
mise run test-linux-cgroup -- --without NET_ADMIN
mise run test-linux-cgroup -- --without NET_BIND_SERVICE
mise run test-linux-cgroup-users -- --without SETUID
```

这些实验没有将桌面应用接入真实代理。尚须验证实际桌面会话授权、共享服务与长连接 DNS、缓存隔离、代理端到站和失联时的保护提示。

### 同一容器内的共享解析和两条代理路径

先按上一节构建 cgroup 测试镜像。再在此基础上安装与共享解析实验相同的服务和 NSS 模块。

```sh
podman build --pull=never --build-arg BASE=localhost/application-proxy-cgroup:trixie -f native/linux/Containerfile -t localhost/application-proxy-nss:trixie native/linux
mise run test-linux-nss
```

要求专用测试主机支持 BTF、Unix connect 和设置 Unix 目标路径的内核接口。运行器创建没有默认路由、关闭容器 DNS 的临时内部网桥。编译在无额外能力的断网容器中进行。运行时只读挂载项目副本，由非 root [控制进程](nss.c) 使用 BPF 和 NET_ADMIN，在加载期间还需要 PERFMON 以便内核核验对 Unix 目标地址的访问。加载后放弃 PERFMON。测试应用及解析服务启动前清空全部能力，未启用性能追踪。

1. 先用独立名称验证解析服务已能命中缓存。正式阶段由 A 经真实 systemd-resolved 查询一次，为系统缓存预热。三份临时测试程序每轮启动后等待。控制进程在自己独占的容器 cgroup 中核对 A、B 的进程号和可执行路径，登记完毕才允许查询。
2. 在 A、B、C 的对照中，[实验接入点](nss.bpf.c) 只为 A、B 选择测试解析端点。该端点通过内核对端凭据复核调用方，使用项目规则和转发逻辑分别走回环 HTTP、SOCKS5。C 沿用真实服务。三条路径各自提供不同的 IPv4 和 IPv6 答案。控制进程复查 A、B 每轮的命中数。
3. 同名、异名各并发 10 轮，再交换两条规则的代理并查询预热名称。再启动 A→D、A→D→E 和独立 D。每次由实际发起查询的程序报告就绪，按系统中的程序位置、进程启动时间、用户和父子关系核实调用链，经项目规则选出需要独立解析的实例。先让助手沿用 A 的规则，再给 D 指定另一代理，最后删除 D 的规则。核对独立 D 与助手的路径及系统缓存，确认独立 D 只在有自身规则时走代理。
4. 另开一轮，在确认 A→D 的原始启动链并取得 D 的[进程句柄](https://man7.org/linux/man-pages/man2/pidfd_open.2.html)后，结束本实验启动的这一个 A，待它退出才允许 D 查询。测试程序临时作为[子进程收养者](https://man7.org/linux/man-pages/man2/PR_SET_CHILD_SUBREAPER.2const.html)，在选路前和收到查询时分别核实 D 的用户、创建时间、程序路径、当前父进程及原句柄存活状态。D 继续使用已记录的 A 规则。独立 D 保持系统解析。按句柄回收助手，复查同一句柄不能再次等待。
5. 用同一 SOCKS5 代理为 A、B 设置阻止和恢复原路径。重复 10 次 DNS 隧道拒绝与恢复。首次协商被拒时，A 收到拒绝，B 只把完整的原始 ResolveHostname 请求交给容器内系统服务一次。代理恢复后立刻查询同名，确认两者都使用代理返回的双栈结果。每轮对照无匹配的 C。检查代理尝试次数、解析端到站次数、原服务的查询集合与应用收到的实际结果。
6. 关闭链接后，A、B、C 分别查询预热名称和一个新名称。检查两代理的尝试数、实际到站数、原解析器记录、缓存命中和应用返回值。退出时移除临时网桥。

### 已有系统解析连接的反例

前一次对照中，启用前已经建立的 Varlink 连接在启用后仍能把新查询送往共享服务，同一应用新建的连接则走指定代理。旧连接的反例见[验证记录](../../specs/002-per-app-proxy/validation.md)。本次 `mise run test-linux-nss` 在同一 A、B、C 实例上复验拒绝、撤销与重试。控制进程用 [sock_diag](https://man7.org/linux/man-pages/man7/sock_diag.7.html) 读取隔离网络命名空间内系统解析服务的 Unix 对端套接字编号，与两个候选进程持有的[文件描述符](https://man7.org/linux/man-pages/man5/proc_pid_fd.5.html)比对。测试程序按下列顺序执行。

1. A 持有系统解析连接，B 没有。第一次检查拒绝整批启用，核实链接为零。A 在原连接再次取得双栈答案，随后自行关闭连接。
2. 第二次检查时两个实例均无存量通道。让 A 在检测完成到挂接之间新建系统解析连接并查询。挂接后、报告成功前再次检查，发现 A 的新通道，解除临时链接、清空选择表并回读。A 继续在同一连接查询，确认原服务仍可用，再自行关闭。
3. 核实 A 和 B 的进程身份，重试同一批规则。前后两次检查均通过后才让 A、B、C 开始正式并发查询。A、B 分别使用 HTTP 和 SOCKS5，C 始终走原路径。

所有控制信号仅限测试进程及其私有管道。控制进程不关闭应用的已有连接。该实验覆盖一个可重复的并发时序，依赖测试进程在指定位置等待，无法保证任意桌面应用在检查期间不会发送请求或共享连接。未解决存量通道上的逐次分流，也未验证其他解析接口。

### 已接管的解析连接复用与发送者变化

`mise run test-linux-nss` 在上述实验末尾再启动 A、B 各一个实例。继续复用已挂接的私有入口。控制进程以连接次数回读检查两者各自只建立一次连接。

1. 先用原解析服务预热同一个名称。A 和 B 通过测试会话启用两条规则，分别使用 SOCKS5 和 HTTP。第一次回答后通过会话确认流程更改规则，两者交换代理，在同一连接上再次查询该名称。逐一检查 IPv4、IPv6 答案与客户端实际收到的帧，以及两条代理路径的尝试数和到站数。
2. A 启动 D 并把已建立的套接字交给 D。用 [Unix 套接字凭据](https://man7.org/linux/man-pages/man7/unix.7.html)分别核对连接对端与每次接收的数据发送者。测试端只接受逐次发送的有限长度请求，每次接收都要求完整凭据。连接对端仍为 A，实际发送者是 D，原授权不能直接复用。核对 D 的存活身份与父子关系后拒绝该请求。
3. 以当前会话和代次报告归属能力丢失，停止监听。由会话的清理回调要求控制进程解除挂接，清空选择表并核对。检查配置保留、两条规则均报告保护失效、清理完成。B 沿用现有通道发出新查询，由未接管的测试程序交回真实系统服务。两条代理的计数都不得增加。
4. 再用 A、B、C 分别查询预热和新名称，核对原解析服务缓存与上游请求，确认私有入口已移除。

本实验只覆盖经测试端接收的串行 ResolveHostname 请求。规则安装回读由测试程序提供。既有的系统服务直连通道、任意进程间共享、其他系统解析接口及实际桌面授权仍需独立验证。
