import { invoke, isTauri } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { useSyncExternalStore } from "react"

export type Auth = { mode: "none" } | { mode: "password"; username: string }
export interface ProxyConfig {
  id: string
  name: string
  kind: "http" | "socks5"
  host: string
  port: number
  auth: Auth
}

interface Application { displayName: string; location: string; appKey: string }
export interface Selection { selectionId: string; label?: string; app: Application; store?: "desktop" | "system" }
export interface Rule {
  id: string
  app: Application
  proxyId: string
  onFailure: "block" | "restore"
  selected: boolean
}
export type Outcome = null | { state: "proxied" } |
  { state: "blocked" | "restored"; reason: "connect" | "login" | "unsupported" }

export interface Effective {
  ruleId: string
  proxy: ProxyConfig
  onFailure: Rule["onFailure"]
  instances: Array<{
    id: string
    name: string
    inherited: boolean
    tcp: Outcome
    udp: Outcome
    dns: Outcome
  }>
}

export interface ProtectionLost {
  ruleIds: string[]
  reason: "componentLost" | "attributionUnavailable" | "unknown"
  cleanupPending: boolean
}

export interface CredentialStatus {
  remember: boolean
  needsPassword: boolean
}

type LoginEdit = { mode: "none" } | {
  mode: "password"
  username: string
  remember?: boolean
  secretAction?: "keep" | "replace" | "clear"
}

export type Shortcut = { app: Application; label?: string | null; ruleId?: string }
export function shortcutKey(pin: Shortcut) {
  return pin.ruleId ?? pin.app.appKey
}
export type ShortcutEdit =
  | { kind: "add"; selectionIds: string[] }
  | { kind: "pin"; ruleId: string }
  | { kind: "remove"; key: string }

export function updateShortcuts(revision: number, change: ShortcutEdit) {
  return invoke<Snapshot>("update_shortcuts", { revision, change })
}

const launchMessages = {
  direct: "已常规启动，未传入代理设置。",
  restored: "代理检查失败，已按规则常规启动，应用可能直接联网。",
  environment: "已传入代理环境变量。应用若忽略这些变量或复用已有进程，仍可能直接联网。",
  flag: "已通过代理启动参数启动。若应用已有实例在运行，请先退出后再从本工具启动。",
  firefox: "已用独立的 Firefox 配置启动，不影响原浏览器配置。",
  chromium: "已用独立的浏览器配置启动，不影响原浏览器配置。",
}

export async function launchApplication(revision: number, key: string, ruleId?: string) {
  const request = ruleId ? { revision, key, ruleId } : { revision, key }
  const mode = await invoke<keyof typeof launchMessages>("launch_application", { request })
  return { message: launchMessages[mode], warning: mode === "restored" || mode === "environment" }
}

export interface Snapshot {
  shortcuts?: Shortcut[]
  credentials?: Record<string, CredentialStatus>
  vaultAvailable?: boolean
  credentialCleanupPending?: boolean
  canEnable?: boolean
  failedRules?: string[]
  effective?: Effective[]
  protectionLost?: ProtectionLost | null
  sessionId?: string
  sequence?: number
  generation?: number | null
  revision: number
  proxies: ProxyConfig[]
  rules: Rule[]
}

export type Edit =
  | { command: "set_rule_enabled"; request: { id: string; enabled: boolean } }
  | { command: "select_rule"; request: { id: string } }
  | { command: "save_proxy"; request: Omit<ProxyConfig, "id" | "auth"> & { id?: string; auth: LoginEdit } }
  | { command: "save_rule"; request: Pick<Rule, "proxyId" | "onFailure"> & { id?: string; selectionIds: string[]; appKey?: string } }
  | { command: "delete_rule" | "delete_proxy"; request: { id: string } }

export interface Confirmation {
  confirmation: string
  affected: string[]
  mayRestore: boolean
}

export function address(proxy: ProxyConfig) {
  const host = proxy.host.includes(":") ? "[" + proxy.host + "]" : proxy.host
  return host + ":" + proxy.port
}

const messages: Record<string, string> = {
  launchFailed: "启动失败，请检查程序位置和运行权限。",
  browserBusy: "独立浏览器窗口已打开，请先退出该实例。",
  storeProxyUnsupported: "此商店应用需由 Windows 激活，无法传入代理。可将它添加到快速启动。",
  loginUnsupported: "启动方式暂不支持自动传递代理密码。为避免泄露密码，未启动应用。",
  proxyUnavailable: "代理检查失败，已取消启动。请检查服务、类型、端口及登录信息。",
  missingShortcut: "该应用已移除，请重新选择。",
  invalidName: "请填写代理名称。",
  invalidHost: "请填写有效的主机名或 IP 地址，不要包含协议、路径或端口。",
  invalidPort: "端口应为 1 到 65535 之间的整数。",
  invalidUsername: "请输入有效的代理账号。",
  missingSelection: "程序已失效，请重新选择。此次未保存任何规则。",
  invalidSelection: "程序已失效或选择已变更，请重新选择可执行文件。",
  pickerUnavailable: "无法打开系统选择器，请从应用列表中选择。",
  scanFailed: "扫描失败，请重试或选择程序文件。",
  invalidFolder: "请选择本机固定磁盘中的文件夹，不能选择整个磁盘。",
  folderLimit: "最多添加 8 个扫描目录，请先移除一个。",
  invalidApp: "请检查程序位置后重新选择。",
  missingApp: "找不到原程序或位置已改变。请重新选择程序，再保存规则。",
  missingProxy: "代理已不存在，请重新选择。",
  missingRule: "规则已不存在，请刷新后重试。",
  invalidConfig: "配置状态无效，请刷新后重试。",
  invalidId: "配置标识无效，请刷新后重试。",
  busy: "另一窗口正在管理此配置。请关闭另一窗口后重试。",
  corrupt: "配置文件损坏或版本不兼容。已保留原文件，请恢复配置后重试。",
  staleRevision: "配置或确认信息已变化，请刷新后重试。",
  releaseFailed: "未能确认清理完成，请重试清理。",
  rolledBack: "保存失败，已恢复原配置。切换期间建立的连接可能仍使用新路径。",
  applyFailed: "未能应用更改，请核对当前生效的规则后重试。",
  permissionDenied: "未获得系统授权，规则保持原状。请允许本机代理权限后重试。",
  listenerUnavailable: "无法启动本机转发监听，规则保持原状。请检查端口占用和本机网络权限后重试。",
  unsupported: "当前系统不支持所需的代理功能，规则保持原状。请检查系统版本和代理组件。",
  vaultUnavailable: "本机凭据库不可用。请解锁后重试，或取消记住密码，仅在本次运行中使用。",
  invalidPassword: "密码不能为空或包含控制字符。请检查账号和密码是否符合代理要求。",
  credentialRequired: "缺少代理密码，请先更新登录信息。",
  attributionUnavailable: "无法确定应用的网络请求来源，当前不能启用规则。",
  storageFailed: "无法读写本机配置，请检查目录权限后重试。",
}

export function problem(error: unknown, config?: Snapshot): string {
  const issue = error as { code?: string; field?: { code?: string; ruleId?: string }; affected?: string[] } | null
  const code = issue?.field?.code ?? issue?.code
  if (code === "duplicateApp") {
    const existing = config?.rules.find(rule => rule.id === issue?.field?.ruleId)
    return "该程序位置已创建规则，请编辑 " + (existing?.app.displayName ?? "原规则") + "。"
  }
  if (code === "duplicateProxy") {
    const existing = config?.rules.find(rule => rule.id === issue?.field?.ruleId)
    const proxy = config?.proxies.find(item => item.id === existing?.proxyId)
    return (existing?.app.displayName ? existing.app.displayName + " " : "") + "已配置该代理" + (proxy ? "（" + proxy.name + "）" : "") + "，请编辑原条目。"
  }
  if (code === "notCurrent") return "请先在代理下拉中选择该条目。"
  if (code === "inUse") return "请先解除以下应用的关联：" + issue?.affected?.join("、")
  return (code && messages[code]) || "操作未完成，请重试。"
}

export function readConfig() {
  if (!isTauri()) return Promise.resolve<Snapshot>({ revision: 0, proxies: [], rules: [] })
  return invoke<Snapshot>("proxy_snapshot")
}

export function newest(current: Snapshot | undefined, incoming: Snapshot) {
  if (!current) return incoming
  if (current.sessionId && incoming.sessionId !== current.sessionId) return current
  if (incoming.revision < current.revision) return current
  if (current.sequence != null) return (incoming.sequence ?? -1) > current.sequence ? incoming : current
  return incoming.revision > current.revision ? incoming : current
}

export function watchConfig(
  update: (data: Snapshot) => void, fail: (message: string) => void,
  page: Pick<Document, "hidden" | "addEventListener" | "removeEventListener"> = document,
  read = readConfig, timeoutMs = 5000,
) {
  let stopped = false
  let reading = false
  let timer: ReturnType<typeof setTimeout> | undefined

  function stop() {
    stopped = true
    clearTimeout(timer)
    page.removeEventListener("visibilitychange", refresh)
  }
  function refresh() {
    if (stopped || reading) return
    clearTimeout(timer)
    if (page.hidden) return
    reading = true
    timer = setTimeout(() => {
      stop()
      fail("读取超时，当前状态未知。请重试。")
    }, timeoutMs)
    read().then(data => {
      if (stopped) return
      clearTimeout(timer)
      reading = false
      if (page.hidden) return
      update(data)
      timer = setTimeout(refresh, 3000)
    }, e => {
      if (stopped) return
      stop()
      fail(problem(e))
    })
  }
  page.addEventListener("visibilitychange", refresh)
  refresh()
  return stop
}

export async function retryCredentials() {
  if (!isTauri()) throw new Error("preview")
  return invoke<Snapshot>("retry_credentials")
}

export async function saveEdit(edit: Edit, revision: number, confirmation?: string, password?: string) {
  if (!isTauri()) throw new Error("preview")
  if (edit.command === "save_proxy" && edit.request.auth.mode === "password" && edit.request.auth.secretAction === "replace") {
    if (!password) throw { code: "credentialRequired" }
    return invoke<Snapshot>(edit.command, { request: {
      ...edit.request, revision, confirmation, auth: { ...edit.request.auth, password },
    } })
  }
  return invoke<Snapshot>(edit.command, { request: { ...edit.request, revision, confirmation } })
}

export async function retryCleanup() {
  if (!isTauri()) throw new Error("preview")
  return invoke<Snapshot>("retry_cleanup")
}

export async function checkRule(revision: number, id: string) {
  if (!isTauri()) throw new Error("preview")
  return invoke<void>("check_rule", { request: { revision, id } })
}

export async function pickApplications(multiple: boolean) {
  if (!isTauri()) throw new Error("preview")
  return invoke<Selection[]>("pick_application", { multiple })
}

export function splitSelections(items: Selection[], rules: Rule[], proxyId?: string) {
  const duplicates: Rule[] = []
  const fresh: Selection[] = []
  for (const item of items) {
    const matches = rules.filter(rule => rule.app.appKey === item.app.appKey && (!proxyId || rule.proxyId === proxyId))
    if (matches.length) duplicates.push(matches[0])
    else fresh.push(item)
  }
  return { fresh, duplicates }
}

export function groupRules(rules: Rule[]) {
  const groups = new Map<string, Rule[]>()
  for (const rule of rules) {
    const list = groups.get(rule.app.appKey)
    if (list) list.push(rule)
    else groups.set(rule.app.appKey, [rule])
  }
  return Array.from(groups, ([appKey, entries]) => ({
    appKey,
    app: entries[0].app,
    rules: entries,
    selected: entries.find(rule => rule.selected) ?? entries[0],
  }))
}

interface Catalog {
  items: Selection[]
  icons: Record<string, string>
  folders: { id: string; path: string }[] | null
  limited: boolean
  cached: boolean
  age_seconds?: number
}

type ScanChange = { kind: "refresh" | "addFolder" } | { kind: "removeFolder"; id: string }
interface ScanState { catalog?: Catalog; loading: boolean; error: string }
const empty: ScanState = { loading: false, error: "" }
let state = empty
let expires = 0
const listeners = new Set<() => void>()
function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}
function publish(next: ScanState) {
  state = next
  listeners.forEach(listener => listener())
}

export function useApplicationCatalog() {
  return useSyncExternalStore(subscribe, () => state, () => empty)
}

// Selection IDs belong to this WebView session. Never persist them in browser storage.
export async function scanApplications(change?: ScanChange) {
  if (!isTauri()) throw new Error("preview")
  if (state.loading || (!change && state.catalog && Date.now() < expires)) return
  publish({ ...state, loading: true, error: "" })
  try {
    const catalog = await invoke<Catalog>("scan_applications", { change })
    expires = Date.now() + Math.max(0, 86400 - (catalog.age_seconds ?? 0)) * 1000
    publish({ catalog, loading: false, error: "" })
  } catch (error) {
    publish({ ...state, loading: false, error: problem(error) })
  }
}

export function mergeApplications(first: Selection[], more: Selection[]) {
  const entries = new Map(first.map(s => [s.app.appKey, s]))
  for (const item of more) if (!entries.has(item.app.appKey)) entries.set(item.app.appKey, item)
  return [...entries.values()]
}

export function filterApplications(items: Selection[], search: string) {
  const query = search.trim().toLowerCase()
  return query ? items.filter(({ label, app, store }) =>
    [label, app.displayName, app.location, store && "微软商店 Microsoft Store"].some(s => s?.toLowerCase().includes(query))) : items
}

interface ExitPrompt { token: string; affected: string[] }

export function onExitRequest(prompt: (request: ExitPrompt) => void) {
  if (!isTauri()) return Promise.resolve(() => {})
  return listen<ExitPrompt>("confirm-exit", event => prompt(event.payload))
}

export function onExitProgress(update: (seconds: number) => void) {
  if (!isTauri()) return Promise.resolve(() => {})
  return listen<number>("exit-progress", event => update(event.payload))
}

export async function requestExit(action: "request" | "shown" | "cancel" | "confirm", token?: string) {
  if (!isTauri()) throw new Error("preview")
  return invoke<void>("request_exit", { action, token })
}
