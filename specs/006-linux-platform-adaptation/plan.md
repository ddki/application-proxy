# 实施计划

复用现有 `launcher::bridge` 临时回环转发。Windows 继续由 PowerShell 查询 TCP 连接归属；Linux 直接读取 `/proc/net/tcp` 与进程树 `/proc/<pid>/fd` 核对客户端套接字属于本次启动进程及其子进程，不增加依赖。启动模式解除 `LoginUnsupported` 仅限 Windows 与 Linux。

`desktop_options` 扩展到 Linux。托盘复用 Tauri 的 `tray-icon` 特性（锁文件已有 `tray-icon` 与 `libappindicator`，Linux 通过 `libloading` 运行时加载）。开机启动写入当前用户的 `${XDG_CONFIG_HOME:-~/.config}/autostart/<identifier>.desktop`，Exec 路径按 Desktop Entry 规则转义，只管理本应用专属文件；内容不一致时报告不可用而不覆盖。

前端按平台区分本机扫描预热、密码代理说明和通用设置文案。补 Linux 单元测试、容器回归与文档记录。
