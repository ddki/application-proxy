<div align="center">

# Application Proxy

**只在从本工具启动应用时传入代理** —— 不改系统代理、不动浏览器安装目录、不改已有快捷方式和默认浏览器。

[![Version](https://img.shields.io/badge/version-0.1.0-blue.svg)](https://github.com/ddki/application-proxy/releases)
[![License](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB.svg)](https://v2.tauri.app/)
[![React](https://img.shields.io/badge/React-19-61DAFB.svg)](https://react.dev/)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey.svg)](#平台支持与验证状态)

<img src="docs/screenshots/01-launchpad.png" alt="Application Proxy 快速启动页" width="860">

<sub>快速启动页：点击图标即按规则启动，底部提示「仅通过本工具启动时传入代理」。</sub>

</div>

---

## 目录

- [为什么选择 Application Proxy](#为什么选择-application-proxy)
- [界面预览](#界面预览)
- [核心特性](#核心特性)
- [安装与下载](#安装与下载)
- [快速上手](#快速上手)
- [功能详解](#功能详解)
  - [快速启动](#快速启动)
  - [应用规则](#应用规则)
  - [代理服务器](#代理服务器)
  - [命令面板与快捷键](#命令面板与快捷键)
  - [外观与设置](#外观与设置)
  - [浏览器与其他程序的启动方式](#浏览器与其他程序的启动方式)
  - [Windows 应用发现](#windows-应用发现)
- [启动范围与安全边界](#启动范围与安全边界)
- [版本更新](#版本更新)
- [维护者发布](#维护者发布)
- [平台支持与验证状态](#平台支持与验证状态)
- [配置、备份与恢复](#配置备份与恢复)
- [开发](#开发)
- [项目结构](#项目结构)
- [Spec Kit 工作流](#spec-kit-工作流)
- [开源协议](#开源协议)

---

## 为什么选择 Application Proxy

大多数场景下，我们只想让**某一个**程序走代理：例如只让 Chrome 访问公司内网，或者只让某个开发工具走本地 SOCKS5。系统代理会影响到所有程序，浏览器扩展又受限于浏览器本身，还可能污染全局网络设置。

Application Proxy 的思路很简单：

| | 传统系统代理 | Application Proxy |
| --- | --- | --- |
| 影响范围 | 整台机器的程序 | 仅通过本工具启动的应用 |
| 系统设置 | 改写系统 / 浏览器代理 | **完全不修改** |
| 退出工具后 | 可能需要手动恢复网络 | 原程序照常启动，不受影响 |
| 直接从开始菜单打开 | 仍然走代理 | 不触发规则，按原方式联网 |
| 配置粒度 | 全局一份 | 每个应用一条独立规则，可配不同代理与故障策略 |

> 一句话：**本工具是一个「带代理的启动器」**。直接从开始菜单、桌面快捷方式或原程序打开，不会触发这里的任何规则。

---

## 界面预览

> 以下截图使用演示数据，展示同一界面在浅色与深色模式下的实际效果。

<table>
<tr>
<td width="50%"><img src="docs/screenshots/02-rules.png" alt="应用规则页"><br><sub><b>应用规则</b>：为每个程序指定代理、故障策略，状态徽标显示「启动时应用」。</sub></td>
<td width="50%"><img src="docs/screenshots/03-proxies.png" alt="代理服务器页"><br><sub><b>代理服务器</b>：集中管理 HTTP / SOCKS5 代理，每行可直接「添加规则」。</sub></td>
</tr>
<tr>
<td><img src="docs/screenshots/04-command.png" alt="命令面板"><br><sub><b>命令面板（Ctrl/⌘+K）</b>：按名称、路径或代理搜索应用与操作，回车即启动。</sub></td>
<td><img src="docs/screenshots/05-add-rule.png" alt="添加规则对话框"><br><sub><b>添加规则</b>：多选应用、搜索筛选、按完整路径核对后批量保存。</sub></td>
</tr>
<tr>
<td><img src="docs/screenshots/06-appearance.png" alt="外观设置"><br><sub><b>外观与主题</b>：跟随系统 / 浅色 / 深色，内置 8 套主题。</sub></td>
<td><img src="docs/screenshots/07-add-proxy.png" alt="添加代理对话框"><br><sub><b>添加代理</b>：HTTP 或 SOCKS5，支持账号密码认证。</sub></td>
</tr>
</table>

<div align="center">
<img src="docs/screenshots/08-dark.png" alt="深色模式下的应用规则页" width="820">
<br>
<sub><b>深色模式</b>：应用规则页在深色主题下的效果。</sub>
</div>

---

## 核心特性

- **启动时注入代理**：仅在从本工具启动时向目标程序传入代理设置，不劫持系统流量。
- **按应用独立规则**：每个应用一条可编辑的规则，可指向不同代理，互不影响。
- **HTTP 与 SOCKS5**：支持免认证，或账号密码认证；密码默认仅本次运行保留，可选保存在系统凭据库。
- **启动前可达性检查**：HTTP 检查端口连接，SOCKS5 检查协商与认证；失败时按规则「取消启动」或「常规启动」。
- **浏览器开箱即用**：Chrome / Edge / Brave / Chromium 使用独立用户目录与代理参数；Firefox 使用独立 profile 的 `user.js` 配置。
- **快速启动面板**：图标网格、多选、一键启动，支持搜索与图钉固定。
- **命令面板**：`Ctrl/⌘+K` 搜应用、搜操作，键盘即可完成一切。
- **8 套主题**：海湾、紫藤、樱花、琥珀、薄荷、松林、星河、石墨，支持浅色 / 深色 / 跟随系统。
- **Windows 应用发现**：开始菜单、App Paths、自定义扫描目录，甚至 Microsoft Store 应用。
- **开机启动与后台常驻**（Windows / Linux）：登录时启动、关闭窗口隐藏到托盘。
- **内置更新检查**：启动时异步检查 GitHub 最新稳定版；Windows 支持校验后自动安装 MSI。

---

## 安装与下载

前往 [Releases](https://github.com/ddki/application-proxy/releases/latest) 下载对应平台的安装包：

| 平台 | 架构 | 安装包 |
| --- | --- | --- |
| Windows | x64 | `application-proxy_<版本>_x64.msi`（便携版为 `application-proxy_<版本>_x64.exe`） |
| Linux | x64 | `application-proxy_<版本>_<架构>.deb` |
| macOS | Apple Silicon / Intel | `application-proxy_<版本>_<架构>.dmg` |

每个安装包都附带对应的 `.sha256` 摘要文件，可用于核对下载完整性。

> **关于签名**：所有安装包均**未签名**。Windows 安装时可能提示未知发布者，macOS 可能触发 Gatekeeper 提示，请按系统提示完成安装。随包摘要仅用于检测文件变化，无法证明发布者身份。

---

## 快速上手

首次打开默认进入「快速启动」页。三步即可完成配置：

1. **添加代理**：切换到「应用规则」页（或在「代理服务器」页），点击「添加代理」，填写名称、类型（HTTP / SOCKS5）、主机地址和端口。需要认证时打开「需要账号密码」。
2. **添加规则**：点击「添加规则」，搜索并勾选要代理的程序（可多选），选择使用的代理，以及「启动前检查失败时」的处理方式——「取消启动」或「常规启动」。保存后应用获得该代理条目；已有其它代理的应用可选择新代理再保存，追加为候选条目。
3. **启动应用**：在「应用规则」点击某行的启动图标，或把规则图钉到「快速启动」，之后在快速启动页点击图标即可按规则启动。

启动后，规则状态徽标会显示 **「启动时应用」**，表示该规则仅在由本工具启动时生效。

---

## 功能详解

### 快速启动

- 默认首页，以图标网格展示已固定的应用，顶部三个标签可快速切换「快速启动 / 应用规则 / 代理服务器」（带数量角标）。
- **点击图标启动**，已有规则会自动应用；没有规则的图标按原方式启动。同一应用的不同代理条目可分别固定为快速启动中的独立图标，每个图标显示对应代理名称并直接按该代理启动；未绑定条目的入口（如命令面板）遇到多条代理时会先列出全部条目供选择本次使用的代理（不改变默认规则）。
- 支持**多选、搜索和一键启动**。
- 点击「编辑」后可选择要移除的快捷项；移除不会删除原程序，也不会删除它的代理规则。
- 点击「添加应用」可将任意已扫描或手动选择的程序加入快速启动。

### 应用规则

规则列表展示每个应用的：**应用程序、代理服务器、检查失败时、状态、操作**。同一应用始终只占一行，代理列是下拉选择器，可列出该应用已配置的全部代理条目并手动切换当前使用的代理（默认规则）。切换后会持久保存；若应用已启用，确认后新连接改用所选代理，已有连接不被强制断开。规则行、快速启动和命令面板的启动都使用当前选中的代理。

- **故障策略**：每条代理条目独立设置。
  - `取消启动`：启动前检查代理不可达时，直接取消本次启动。
  - `常规启动`：检查失败仍照常启动，此时可能直连。
- **状态徽标**：显示「启动时应用」（当前版本的启动模式）；未启用的规则显示「未启用」。
- **行内操作**：启用/停用、启动（播放图标）、固定/取消固定到快速启动（图钉，与快速启动页实时联动；固定的是下拉当前选中的代理条目，同一应用的不同代理可分别固定为独立图标）、编辑、删除；均针对当前选中的条目。
- **编辑条目**：点击「编辑」打开该应用的规则对话框，可逐条修改代理与故障策略、保存条目、设为当前、删除条目、添加代理条目或重新选择程序（整组更新该应用全部条目）。删除当前条目时会按保存顺序由剩余第一条接替。
- **批量添加**：在「添加规则」对话框中可同时勾选多个程序。
  - 按名称或路径搜索时会保留其他已选项。
  - 可用「选择文件」补充未列出的应用。
  - 「全选结果」只勾选当前搜索范围内可用的应用；「已选」可集中核对完整路径，再点「显示全部」返回列表；「清空」只清除未保存的选择。
  - 应用已关联所选代理时会提示「已有此代理规则」并跳过，可展开「查看原规则」；应用已有其它代理时可继续勾选，保存为追加条目且不改变原当前规则。
  - 保存前若有程序失效，整批都不会写入；界面会指出失效程序，重新扫描并保留其他勾选，核对后再次保存即可。
  - 批量创建不会覆盖已有条目；选错代理时可逐条修改。
- **搜索**：规则页支持按应用、程序路径以及该应用任一已配置代理的名称和地址搜索；命中非当前代理时仍显示该应用一行并标出命中代理。
- **默认规则**：每个应用恰好有一条当前（默认）规则；同一应用不能重复关联同一代理。旧版本单代理配置自动作为该应用的当前规则，无需重新配置。

### 代理服务器

- 集中管理多个代理，每个代理显示类型与关联的规则数量。
- 每行提供「添加规则」快捷入口，创建规则时自动选中对应代理。
- 支持类型：**HTTP** 与 **SOCKS5**。
- **认证**：
  - 关闭「需要账号密码」时为免认证代理。
  - 开启后可填写账号密码；密码默认**仅本次运行保留**，也可选择在本机安全记住（系统凭据库）。
  - 需要登录的代理在列表中显示钥匙标记，并标注「仅本次」「已记住」或「缺少密码」。
- **启动前检查**：HTTP 检查端口能否连接；SOCKS5 检查协商与认证是否成功。
- **认证启动的转发机制**（Windows / Linux）：
  - 启动时在回环地址临时开放一个 SOCKS5 端口，核对连接确实属于此次启动的进程或其子进程后，再与上游进行 SOCKS5 认证或 HTTP CONNECT Basic 认证（HTTP 登录在首次隧道请求时完成）。
  - Windows 通过系统 TCP 连接表与进程树核对归属；Linux 读取 `/proc/net/tcp`、进程树以及 `/proc/<pid>/fd` 中的套接字归属。
  - **使用认证代理时需要保持本工具运行**；目标主进程或本工具退出后转发即停止。
  - macOS 暂未提供认证启动。

### 命令面板与快捷键

按 `Ctrl+K`（macOS 为 `⌘K`）打开命令面板，可按名称、程序路径或代理搜索已保存的应用，方向键选择、回车启动、`Esc` 关闭；也可以直接搜索操作，例如「添加规则」「外观与主题」「检查更新」。命令面板中还包含页面切换与快速入口：快速启动、应用规则、代理服务器、添加到快速启动、添加规则、添加代理、设置、检查更新、关于应用等。

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl/⌘ + K` | 打开命令面板 |
| `Ctrl/⌘ + F` | 聚焦当前列表搜索框 |
| `Esc` | 清空当前筛选 |
| `Ctrl/⌘ + ,` | 打开设置 |
| `Ctrl + Q` | 退出应用（Windows / Linux） |

### 外观与设置

**外观**（保存在本机 `localStorage` 的 `appearance.v1` 中）：

- 模式：跟随系统 / 浅色 / 深色。
- 8 套主题：

| 主题 | 标识 | 主题 | 标识 |
| --- | --- | --- | --- |
| 海湾 | `ocean` | 紫藤 | `violet` |
| 樱花 | `rose` | 琥珀 | `amber` |
| 薄荷 | `mint` | 松林 | `forest` |
| 星河 | `indigo` | 石墨 | `slate` |

**通用**（Windows 与 Linux 提供两个独立开关，默认均关闭）：

- **开机启动**：仅在当前用户登录时自动启动本程序。Linux 会在当前用户的 `${XDG_CONFIG_HOME:-~/.config}/autostart` 下写入本应用的 `.desktop` 条目；若该条目被其他来源改动，会显示为不可用。移动便携版或卸载前，请先关闭此选项。
- **后台常驻**：启用后关闭窗口会隐藏到托盘，单击托盘图标恢复窗口，右击菜单可退出。Linux 使用 StatusNotifierItem 托盘菜单显示主窗口与退出。两者同时开启时，登录后直接进入托盘。

**关于**：显示项目地址、作者与开源协议。右下角的版本徽标可直接打开「关于」；旁边的更新按钮用于检查更新。设置中另有「退出应用」。

关闭窗口或退出时，会弹出确认对话框「退出 Application Proxy？」；确认后会停止接管新连接，已有连接将在 30 秒内关闭（认证转发随之停止）。

### 浏览器与其他程序的启动方式

不同程序采用不同的代理传入方式：

- **Chrome / Edge / Brave / Chromium**：使用独立的用户数据目录并附加 `--proxy-server`、`--no-first-run`、`--no-default-browser-check`、`--disable-quic` 参数。
- **Firefox / Nightly**：使用独立 profile，通过 `user.js` 写入代理首选项。Windows 上选择 `private_browsing.exe` 时，工具会启动同目录的 `firefox.exe` 并启用隐私模式。
- **其他程序**：为本次启动注入 `HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY` 及其小写变量，并移除 `no_proxy` / `NO_PROXY`。

> 浏览器与独立 profile 说明：同一路径和代理配置会复用独立目录。Windows 位于 `%LOCALAPPDATA%\dev.application-proxy.desktop\launch-profiles`，Linux 位于 `${XDG_DATA_HOME:-~/.local/share}/dev.application-proxy.desktop/launch-profiles`。

### Windows 应用发现

Windows 的「添加规则」支持程序图标与「扫描目录」，搜索框自动获得焦点：

- 默认扫描**开始菜单**、Windows 应用文件夹和 **App Paths**，还可通过系统选择器添加最多 **8 个**本机固定磁盘上的文件夹作为附加扫描目录。
- 每个附加目录向下查找**两层**，跳过重解析点；附加目录合计最多检查 **12,000 项**，整个列表最多收录 **1,000 个程序**。
- 移除扫描目录不会删除已保存的规则。目录设置保存在 `%APPDATA%\dev.application-proxy.desktop\scan-folders.json`。
- 首次启动会在后台读取应用列表并在内存中复用；程序名称、路径和图标缓存在 `%LOCALAPPDATA%\dev.application-proxy.desktop\applications-v2.json`，有效期 **24 小时**。安装新应用后可点击搜索框右侧的刷新按钮；退出后可删除缓存文件，下次运行会重建。
- **商店应用**：在「快速启动 → 添加应用」或「应用规则 → 添加规则」中点击「商店」筛选当前用户注册的商店应用（可按名称或应用 ID 搜索），使用 Windows 应用 ID 保存入口，商店更新后无需重新指定版本目录。
  - 可独立运行的 MSIX 桌面应用可设置规则，启动时会重新核对安装位置并按普通桌面程序方式传入代理（程序需支持代理环境变量）。
  - 标记为「仅快速启动」的系统应用需要被 Windows 激活，当前启动方式无法传入代理，可加入快速启动但不能作为代理规则，批量全选会跳过它们。
- **文件选择**：Windows 使用系统 Windows PowerShell 与 Windows Forms，macOS 使用系统选择面板，Linux 使用 Zenity。
- 应用列表来源：Windows 开始菜单与 App Paths、macOS 应用目录、Linux 桌面启动项。**扫描不会启动这些应用。**

---

## 启动范围与安全边界

- **仅启动时生效**：直接从开始菜单、桌面快捷方式或原程序打开，不会触发规则，也不会修改系统代理、浏览器安装目录、已有快捷方式或默认浏览器配置。
- **环境变量模式的局限**：除浏览器外的程序只收到本次启动的 `HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY` 及小写变量。忽略环境变量或复用已有进程的应用可能直接联网；该模式**不保证**全部 TCP、UDP 或 DNS 流量都走代理。
- **启动后网络故障**由目标程序自行处理；退出本工具不会强制关闭目标程序。需要让规则重新生效时，请先彻底退出目标程序，再通过本工具或外部重新打开，避免复用已有进程。
- **认证启动依赖本工具保持运行**：目标主进程或本工具退出后，回环转发即停止。
- **请勿依赖当前版本隔离流量**：它提供的是「按启动注入代理」的便利，而不是强制流量隔离。
- 浏览器预览模式（`mise run web`）不扫描应用、不保存配置、不启用规则、不执行更新。

---

## 版本更新

Windows x64、Linux x64 与 macOS（Apple Silicon / Intel）桌面版会在启动时异步检查 [GitHub 最新稳定版](https://github.com/ddki/application-proxy/releases/latest)。也可以点击右下角的更新按钮或设置中的「检查更新」手动检查：

- 有可用更新时，按钮变为下载图标，悬停可查看目标版本；可选择「稍后」继续使用当前版本。
- **Windows x64**：选择「下载并安装」会重新检查版本，下载并验证 MSI，随后退出并启动 Windows Installer。需要密码的转发会停止，请先保存工作；安装完成后重新打开应用。便携版也会走 MSI 安装，原 EXE 不会被替换。
- **Linux 与 macOS**：不提供自动安装。确认新版本后复制下载地址，在浏览器中下载对应平台的 `.deb` 或 `.dmg` 并手动安装。这些平台不会获取 root 权限或绕过 Gatekeeper。
- 旧的、不含更新功能的版本需手动安装一次；浏览器预览不执行更新。Windows 安装包文件名包含版本号，`v0.2.0` 及更早版本内置的更新检查使用旧资产名 `application-proxy.msi`，首次升级到新命名版本时请手动下载安装一次，之后可继续自动更新。

**安全校验**：更新程序只接受固定仓库的发布资产，并核对 GitHub API 提供的 SHA-256、大小、标签格式、非预发布状态及版本递增；Windows 还会核对 MSI 的产品名、UpgradeCode 和版本号。校验失败时不会进入安装或提示，保持当前应用运行。更新依赖 GitHub 仓库权限与 HTTPS，**无法独立验证发布者身份**，请保护好拥有发布权限的账号和版本标签。

---

## 维护者发布

发布由 [Desktop release 工作流](https://github.com/ddki/application-proxy/actions/workflows/release.yml) 自动完成。在 Actions 页面选择 **Run workflow** 并填写测试标签，可以只构建和验包而不发布，产物保存在该次运行的 `windows-x64`、`linux-x64`、`macos-dmg` 各平台上。

正式发布时，在目标提交上创建并推送更高的稳定版本标签。例如发布 0.2.0：

```sh
git tag v0.2.0
git push origin v0.2.0
```

推送 `vX.Y.Z` 标签后：

1. 工作流在 Windows、Linux、macOS 各自的 runner 上同步 Cargo、锁文件工作区版本和 `package.json`，使用官方源及项目固定工具版本。
2. 执行静态检查、测试、未签名构建以及各自平台的验包。
3. 产出：Windows 的 `application-proxy_<版本>_x64.exe`、`application-proxy_<版本>_x64.msi` 与 MSI 摘要；Linux 的 `.deb` 与摘要；macOS 的 `.dmg` 与摘要。
4. 任一平台构建或验包失败都不会发布。
5. 全部成功后，由独立发布任务使用仓库的 `GITHUB_TOKEN` 通过 `gh release create` 将全部产物发布到同一个 Release，不需要额外的个人令牌。

只有发布任务申请 `contents: write` 权限；普通分支推送不会发布，重复标签也不会覆盖已有 Release。请勿修改已发布的资产名。macOS dmg 与 Linux deb 均未签名，且不打包任何系统级网络驱动或常驻服务。

---

## 平台支持与验证状态

| 平台 | 当前验证 | 早期系统接管研究条件（启动模式无需） |
| --- | --- | --- |
| Windows | 程序扫描、桌面操作、Nightly 启动与未签名构建 | 受限网络组件、必要驱动可正常加载、逐应用 DNS 归属、授权与清理验证 |
| macOS | 尚未在实机验证 | 宿主与 Network Extension 同团队签名、相应授权、系统批准、公证及非托管设备验证 |
| Linux | 本机 Deepin 桌面构建、窗口设置与扫描多选保存、后台常驻关窗、回环认证转发与核心测试，另有容器内桌面与系统解析对照实验 | 目标发行版实机验证、cgroup v2、受限助手权限、实际解析服务及发行包签名验证 |

> 当前桌面版采用「启动时应用规则」模式，不安装任何系统级网络驱动、扩展或常驻服务。

---

## 配置、备份与恢复

配置文件包含程序位置、代理地址和可选账号，**备份时请妥善保管**。

| 内容 | Windows | macOS | Linux |
| --- | --- | --- | --- |
| 配置文件 | `%APPDATA%\dev.application-proxy.desktop\config.json` | `~/Library/Application Support/dev.application-proxy.desktop/config.json` | `${XDG_CONFIG_HOME:-~/.config}/dev.application-proxy.desktop/config.json` |
| 浏览器启动 profile | `%LOCALAPPDATA%\dev.application-proxy.desktop\launch-profiles` | — | `${XDG_DATA_HOME:-~/.local/share}/dev.application-proxy.desktop/launch-profiles` |
| 扫描目录设置 | `%APPDATA%\dev.application-proxy.desktop\scan-folders.json` | — | — |
| 应用列表缓存（24 小时） | `%LOCALAPPDATA%\dev.application-proxy.desktop\applications-v2.json` | — | — |

恢复与清理建议：

- 恢复配置前，先关闭所有正在运行的实例。
- 配置损坏时，先保留原文件，再恢复此前备份，或将损坏文件改名以重新开始。
- 退出后可删除应用列表缓存，下次启动会自动重建。
- 移动便携版或卸载前，请先在设置中关闭「开机启动」。
- 没有随本版本安装的网络驱动、扩展或常驻服务；**请勿重置其他应用或系统的代理设置**。

---

## 开发

### 环境准备

先安装 [mise](https://mise.jdx.dev/) 和 [Tauri 对应平台的构建依赖](https://v2.tauri.app/start/prerequisites/)：

- Windows：MSVC C++ 工具链与 WebView2。桌面开发、运行、打包及用户态实验均无需 WDK。
- macOS：Xcode 命令行工具。
- Linux：WebKitGTK 等开发包。

在仓库根目录查看 `mise.toml` 后运行：

```sh
mise trust
mise install
mise run setup
mise run dev
```

首次编译会下载 Rust 依赖。窗口打开后，点击「运行信息」核对应用版本、平台与架构。修改前端源码后 Vite 会热更新。开发服务器固定使用 `127.0.0.1:1420`，不要同时运行 `dev` 和 `web`。

### 技术栈

- **桌面框架**：Tauri 2（Rust）
- **前端**：React 19、TypeScript ~7.0.2、Vite 8、Tailwind CSS 4
- **组件**：shadcn/ui（Base UI 原语）、cmdk、lucide-react
- **Rust**：Cargo workspace（`crates/proxy-core` 核心库 + `src-tauri` 桌面程序）
- **工具链**（由 mise 固定）：Node 22.23.1、pnpm 12.29.0、Rust 1.100.1、Python 3.12.13

### 常用任务

| 命令 | 用途 |
| --- | --- |
| `mise run setup` | 使用 pnpm 按锁文件安装前端依赖 |
| `mise run dev` | 启动 Tauri 与前端开发服务器 |
| `mise run web` | 仅在浏览器预览界面，访问 `http://127.0.0.1:1420` |
| `mise run fmt` | 格式化 Rust 代码 |
| `mise run check` | 检查 TypeScript、Rust 格式和 Clippy 警告 |
| `mise run test` | 执行 Rust 工作区测试，含 HTTP、SOCKS5、UDP 和 DNS 回环路径与故障计数 |
| `mise run test-ui` | 检查预览、配置表单、状态刷新与超时 |
| `mise run test-browser` | 用隔离浏览器与合成数据验证多选、失效重选、规则切换、密码表单、清理和退出确认；可用 `TEST_BROWSER` 指定可执行文件 |
| `mise run test-windows-nightly` | 使用本机 Playwright Firefox、临时独立配置和回环 HTTP/SOCKS5 代理验证实际请求 |
| `mise run test-windows-desktop` | 使用独立配置构建并运行 WebView2 测试窗口，验证真实扫描多选、保存、关窗取消、确认退出和重启读回（不启动选中应用） |
| `mise run build` | 生成当前平台的发布版可执行文件，不生成安装包 |

默认构建目录为 `target/release/`；设置了 `CARGO_TARGET_DIR` 时使用该目录的 `release/` 子目录。

### 打包与验包

| 命令 | 用途 |
| --- | --- |
| `mise run bundle` | 在 Windows 生成未签名的 `target/windows/application-proxy_<版本>_x64.exe`、`application-proxy_<版本>_x64.msi` 与 `.sha256`（无需证书，当前仅含桌面配置功能） |
| `mise run bundle-linux` | 在 Linux 生成未签名的 `target/linux/application-proxy_<版本>_<架构>.deb` 与 `.sha256`，核对包内容与内置程序 |
| `mise run verify-package` | 独立核对 Windows 安装包摘要、版本、内嵌程序与未签名状态，不重新构建或安装 |
| `mise run verify-package-linux` | 独立核对 Linux deb 摘要、版本、依赖、内容与内置程序摘要，不重新构建 |
| `mise run test-linux-package` | 构建并独立校验 deb，确认被篡改的测试副本会被拒绝 |
| `mise run test-windows-update` | 在打包后验证升级版本、资产来源、摘要与 MSI 产品信息，不执行安装 |
| `mise run test-windows-msi` | 执行 Windows 打包与验包，确认被修改的 MSI 副本会被拒绝 |
| `mise run bundle-macos` / `verify-package-macos` | 在 macOS 生成并校验 dmg |

### Linux 容器测试

需要本机 Podman 正常运行，且 Cargo 缓存中已有锁定版本的 Linux 依赖。先准备项目指定 Rust 版本与 Python 3.12 的镜像：

```sh
podman pull docker.io/library/rust:1.100.1-slim-bookworm
podman pull docker.io/library/python:3.12.13-slim-bookworm
mise run test-linux
```

测试只编译核心和不依赖 Tauri 的配置模块；临时容器禁用外网、不发布端口，仅 DNS 测试容器增加绑定低端口的权限并在自身回环地址监听 53 端口。测试临时使用独立的解析配置，不改宿主机设置。结果不覆盖桌面窗口、按应用接管或签名安装。详见[平台验收条件](native/acceptance.md)。

需要进一步核对共享解析、真实进程归属和临时链接释放时，按 [Linux 实验说明](native/linux/probe.md) 构建相应测试镜像；这些实验不会随日常测试自动运行。

**Linux 桌面构建与多选回归**：需要 x86_64 Podman、上述镜像以及项目锁定的完整 Linux Cargo 缓存。桌面镜像按 Tauri 的 Debian 构建依赖安装 WebKitGTK，并用 Xvfb 和 AT-SPI 操作隔离窗口。

```sh
podman build --pull=never --layers -f native/linux/Containerfile.desktop -t localhost/application-proxy-desktop:bookworm native/linux
mise run test-linux-desktop
```

测试运行器会把前端安装与桌面测试分开：安装阶段按默认包龄策略运行 `mise run setup`；第二阶段断网、以普通用户编译整个工作区、启动 web 和 dev，并用未打包的发布版核对保存结果。源码副本与 Cargo 缓存只读挂载，构建目录和测试配置均与本机隔离，任务结束时移除临时卷。此项不申请系统网络接管权限。

### 进阶实验与测量

以下命令对应早期系统接管研究与进程归属实验，不属于桌面版的日常使用路径：

| 命令 | 用途 |
| --- | --- |
| `mise run probe` | 编译并运行当前系统的只读接入检查，不申请系统接管权限 |
| `mise run test-windows-owners` | 对照 Windows 回环 TCP、UDP 的进程归属、父子关系及 WFP 程序标识 |
| `mise run test-windows-dns` | 使用临时 IPv6 回环解析器观察 Windows DNS Client 的发包进程（需满足 [Windows 实验条件](native/windows/probe.md)） |
| `mise run test-windows-dns-paths` | 三个协作进程通过 Windows 系统解析接口查询，核对 HTTP、SOCKS5 与对照路径的结果及缓存行为 |
| `mise run measure` | 测量 1、100 和 1,000 条规则的匹配与变更影响计算耗时 |
| `mise run test-fixtures` | 在 IPv4 和 IPv6 回环地址校验测试程序及子进程的 TCP 和 UDP 收发 |
| `mise run test-linux-resolve` | 对照系统解析服务和按调用方分流的隔离实验，需单独构建测试镜像 |
| `mise run test-linux-nss` | 验证系统解析、助手继承、两条回环代理、故障恢复与缓存等，需独立镜像和 BPF、NET_ADMIN、PERFMON 权限 |
| `mise run test-linux-cgroup` | 在断网容器内检查 TCP、UDP、DNS 选路与 cgroup/TCX 链接释放，需独立镜像和 BPF、NET_ADMIN、NET_BIND_SERVICE 权限 |
| `mise run test-linux-cgroup-users` | 对同一测试程序以两个非 root 用户复查路径隔离，容器启动测试进程时额外需要 SETUID |

若需单独实测本机回环 HTTP 隧道从确认退出到强制关闭的时间：

```sh
mise exec -- cargo test --locked -p application-proxy --lib real_exit_deadline -- --ignored --nocapture
```

### 国内镜像

镜像配置仅作用于当前项目。首次使用时先执行 `mise trust`，再运行 `mise install` 和 `mise run setup`；在项目外启动的工具不会继承这里的配置。

| 下载内容 | 镜像 |
| --- | --- |
| Node.js 安装包及校验文件 | npmmirror |
| pnpm 原生安装包 | 上海交通大学镜像站 |
| pnpm 前端依赖 | npmmirror |
| Rust 工具链、rustup 和 Cargo 依赖 | RsProxy |
| Python 预编译包 | 南京大学镜像站 |
| pip 和 uv 的默认 Python 包索引 | 清华大学镜像站 |

[项目 mise 配置](mise.toml) 设置工具下载地址和运行环境，[Cargo 配置](.cargo/config.toml) 将 crates.io 替换为 RsProxy 稀疏索引。镜像可能重定向至上游，mise 也可能访问官方服务获取版本数据或进行签名验证。运行 `mise exec -- pnpm config get registry` 应显示 `https://registry.npmmirror.com/`。已安装的工具可直接复用，无需为切换镜像重新安装。

### 前端依赖管理

前端只使用 pnpm。mise 安装项目指定版本，`mise run setup` 执行 `pnpm install --frozen-lockfile`。已有旧版工作目录时，先移走原来的 `node_modules`，再运行 `mise install` 和 `mise run setup`。

- 新增依赖：`mise exec -- pnpm add <包名>`，开发依赖加 `-D`。
- 移除依赖：`mise exec -- pnpm remove <包名>`。
- 添加 shadcn/ui 组件：`mise exec -- pnpm exec shadcn add <组件名>`。
- 修改依赖后请同时提交 `package.json` 和 `pnpm-lock.yaml`；升级 pnpm 时同步修改 `mise.toml`、`packageManager` 和 `devEngines.packageManager`。

---

## 项目结构

```text
.
├── src/                       React + TypeScript 前端
│   ├── App.tsx                应用入口
│   ├── components/            页面与交互组件
│   │   ├── Workspace.tsx      三标签工作区、搜索、快捷键与对话框
│   │   ├── Launchpad.tsx      快速启动
│   │   ├── RuleList.tsx       应用规则
│   │   ├── ApplicationList.tsx 应用选择与图标
│   │   ├── ProxyForm.tsx      代理表单
│   │   ├── Preferences.tsx    设置、外观、开机启动与关于
│   │   ├── CommandPalette.tsx 命令面板
│   │   └── ui/                shadcn/ui 基础组件
│   ├── lib/
│   │   ├── runtime.ts         桌面命令调用和预览模式
│   │   ├── proxy.ts           IPC 命令与数据结构
│   │   └── appearance.ts      主题与外观模式
│   └── index.css              Tailwind CSS 4 与主题变量
├── public/                    静态资源及应用图标源文件
├── docs/screenshots/          README 使用的界面截图
├── src-tauri/                 Tauri 桌面程序
│   ├── src/                   程序入口、命令注册、启动器、会话与扫描
│   ├── capabilities/          窗口权限
│   ├── icons/                 各平台桌面图标
│   └── tauri.conf.json        窗口、开发服务器与构建配置
├── crates/proxy-core/         独立 Rust 核心库与单元测试
├── native/                    平台实验说明、验收条件与容器文件
├── specs/                     按功能编号组织的规格、计划和任务
├── tests/                     前端与桌面测试
├── .specify/                  Spec Kit 配置、章程、模板和脚本
├── .agents/skills/            项目级 Codex 技能
├── Cargo.toml                 Rust 工作区
├── package.json               前端依赖及脚本
├── pnpm-lock.yaml             前端依赖锁文件
├── mise.toml                  工具版本与开发任务
└── .github/workflows/         CI 与发布工作流
```

可以沿着 `src/lib/runtime.ts` → `src-tauri/src/commands.rs` → `crates/proxy-core/src/lib.rs` 追踪一次只读调用；核心库可用 `mise exec -- cargo test -p proxy-core` 单独验证。

桌面窗口默认 960×640，最小 540×420。

---

## Spec Kit 工作流

仓库已通过 Spec Kit 1.5.0 初始化，包含 Codex 技能和 Python 脚本；新检出后直接打开项目即可，无需再次运行 `specify init`。项目约定见[章程](.specify/memory/constitution.md)和[协作指南](AGENTS.md)。仓库内置 [Ponytail v5.4.0](https://github.com/DietrichGebert/ponytail/tree/4b36f09c2754e7663f93afe1ee8b79b684e59356/skills/ponytail) 的[核心技能](.agents/skills/ponytail/SKILL.md)，Spec Kit 在规划、拆分任务和实现时按章程第六条默认采用 `full` 模式，优先复用现有实现并保留完整验收；也可以在 Codex 中单独输入 `$ponytail` 并附上任务。

新增功能时，在 Codex 中依次使用 `$speckit-specify`、`$speckit-plan`、`$speckit-tasks`、`$speckit-implement`；需求不清时可在规划前使用 `$speckit-clarify`。可参照初始化的[规格](specs/001-desktop-bootstrap/spec.md)、[实施计划](specs/001-desktop-bootstrap/plan.md)和[任务](specs/001-desktop-bootstrap/tasks.md)。

`.specify/feature.json` 是本地功能指针，由 Spec Kit 创建。检查已有规格时，将环境变量 `SPECIFY_FEATURE_DIRECTORY` 设为对应目录（例如 `specs/001-desktop-bootstrap`），或直接在 Spec Kit 创建功能后运行：

```sh
mise exec -- python -B .specify/scripts/python/check_prerequisites.py --require-spec --require-tasks --include-tasks
```

---

## 开源协议

本项目采用 [MIT License](LICENSE)。仓库内附带的第三方组件和工具保留各自的许可声明。
