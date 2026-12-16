import { invoke, isTauri } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"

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
export interface Selection { selectionId: string; app: Application }
export interface Rule {
  id: string
  app: Application
  proxyId: string
  onFailure: "block" | "restore"
}
export interface Snapshot {
  revision: number
  proxies: ProxyConfig[]
  rules: Rule[]
}

export type Edit =
  | { command: "save_proxy"; request: Omit<ProxyConfig, "id"> & { id?: string } }
  | { command: "save_rule"; request: Pick<Rule, "proxyId" | "onFailure"> & { id?: string; selectionIds: string[] } }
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
  invalidName: "请填写代理名称。",
  invalidHost: "请填写有效的主机名或 IP 地址，不要包含协议、路径或端口。",
  invalidPort: "端口应为 1 到 65535 之间的整数。",
  invalidUsername: "请输入有效的代理账号。",
  invalidSelection: "程序已失效或选择已变更，请重新选择可执行文件。",
  pickerUnavailable: "无法打开系统选择器，请从文件管理器拖入程序文件。",
  invalidApp: "请检查程序位置后重新选择。",
  missingProxy: "代理已不存在，请重新选择。",
  missingRule: "规则已不存在，请刷新后重试。",
  busy: "另一窗口正在管理此配置。请关闭另一窗口后重试。",
  corrupt: "配置文件损坏或版本不兼容。已保留原文件，请恢复配置后重试。",
  staleRevision: "配置或确认信息已变化，请刷新后重试。",
  storageFailed: "无法读写本机配置，请检查目录权限后重试。",
}

export function problem(error: unknown, config?: Snapshot): string {
  const issue = error as { code?: string; field?: { code?: string; ruleId?: string }; affected?: string[] } | null
  const code = issue?.field?.code ?? issue?.code
  if (code === "duplicateApp") {
    const existing = config?.rules.find(rule => rule.id === issue?.field?.ruleId)
    return "已为 " + (existing?.app.displayName ?? "该程序") + " 创建规则，请编辑原规则。"
  }
  if (code === "inUse") return "请先解除以下应用的关联：" + issue?.affected?.join("、")
  return (code && messages[code]) || "操作未完成，请重试。"
}

export function readConfig() {
  if (!isTauri()) return Promise.resolve<Snapshot>({ revision: 0, proxies: [], rules: [] })
  return invoke<Snapshot>("proxy_snapshot")
}

export function newest(current: Snapshot | undefined, incoming: Snapshot) {
  return current && current.revision >= incoming.revision ? current : incoming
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

export async function saveEdit(edit: Edit, revision: number, confirmation?: string) {
  if (!isTauri()) throw new Error("preview")
  return invoke<Snapshot>(edit.command, { request: { ...edit.request, revision, confirmation } })
}

export async function pickApplications(multiple: boolean) {
  if (!isTauri()) throw new Error("preview")
  return invoke<Selection[]>("pick_application", { multiple })
}

export function splitSelections(items: Selection[], rules: Rule[]) {
  const existing = new Map(rules.map(rule => [rule.app.appKey, rule]))
  const duplicates: Rule[] = []
  const fresh: Selection[] = []
  for (const item of items) {
    const rule = existing.get(item.app.appKey)
    if (rule) duplicates.push(rule)
    else fresh.push(item)
  }
  return { fresh, duplicates }
}

export function onApplicationDrop(onDrop: (items: Selection[] | null) => void) {
  if (!isTauri()) return Promise.resolve(() => {})
  return listen<Selection[] | null>("application-drop", event => onDrop(event.payload))
}

export function onExitRequest(prompt: (token: string) => void) {
  if (!isTauri()) return Promise.resolve(() => {})
  return listen<string>("confirm-exit", event => prompt(event.payload))
}

export async function requestExit(action: "request" | "shown" | "cancel" | "confirm", token?: string) {
  if (!isTauri()) throw new Error("preview")
  return invoke<void>("request_exit", { action, token })
}
