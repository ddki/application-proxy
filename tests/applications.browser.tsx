import { createRoot } from "react-dom/client"
import { mockIPC } from "@tauri-apps/api/mocks"
import { emit } from "@tauri-apps/api/event"
import { App } from "../src/App"
import "../src/index.css"

const items = ["Alpha", "Beta", "已有", "手动"].map(key => ({
  selectionId: key, label: key, app: { displayName: key + ".exe", location: "C:/Apps/" + key + ".exe", appKey: key },
}))
const config = {
  revision: 1,
  proxies: [
    { id: "p", name: "Office", kind: "http", host: "localhost", port: 8080, auth: { mode: "none" } },
    { id: "other", name: "Backup", kind: "socks5", host: "localhost", port: 9090, auth: { mode: "none" } },
  ],
  rules: [{ id: "r", app: items[2].app, proxyId: "p", onFailure: "block", selected: true }],
}
let snapshot: unknown = config
const activated = {
  ...config, revision: 2, sequence: 3, canEnable: true, generation: 1,
  effective: [{ ruleId: "r", proxy: config.proxies[0], onFailure: "block", instances: [
    { id: "a", name: "helper.exe", inherited: true, tcp: { state: "proxied" }, udp: { state: "blocked", reason: "unsupported" }, dns: null },
  ] }],
}
const lost = { ruleIds: ["r"], reason: "attributionUnavailable", cleanupPending: true }
const saves: string[][] = []
const exits: string[] = []
const launches: string[] = []
let pins: Array<(typeof items)[number] & { ruleId?: string }> = []
let updates = 0
let installs = 0
let logins = 0
let scans = 0
let folders: {id: string; path: string}[] = []
let removed = false
Object.defineProperty(window, "isTauri", { value: true, configurable: true })
mockIPC((command, args) => {
  if (command === "runtime_info") return { platform: "fixture", arch: "test", version: "1.0.0", updates: true, install_supported: true }
  if (command === "check_update") return ++updates === 1 ? "1.0.1" : null
  if (command === "install_update") {
    if ((args as { version: string }).version !== "1.0.1") throw new Error("wrong version")
    installs++
    return Promise.reject("invalid")
  }
  if (command === "request_exit") {
    const { action, token } = args as { action: string; token?: string }
    if (action !== "request" && token !== "token") throw new Error("Unexpected exit token")
    if (action === "request" && exits.at(-1) !== "request") {
      exits.push(action)
      return Promise.reject({ code: "releaseFailed" })
    }
    exits.push(action)
    return
  }
  if (command === "launch_application") {
    const { request } = args as { request: { revision: number; key: string; ruleId?: string } }
    const keys = Object.keys(request).sort().join()
    if ((keys !== "key,revision" && keys !== "key,revision,ruleId") || request.revision !== (snapshot as typeof config).revision) throw new Error("Invalid launch")
    launches.push(request.key)
    return request.key === "已有" ? "firefox" : "direct"
  }
  if (command === "update_shortcuts") {
    const { revision, change } = args as { revision: number; change: { kind: string; selectionIds: string[]; ruleId: string; key: string } }
    if (change.kind === "pin" && change.ruleId === "r") pins.push({ ...items[2], ruleId: "r" })
    else if (change.kind === "add") pins.push(...items.filter(i => change.selectionIds.includes(i.selectionId)))
    else if (change.kind === "remove") pins = pins.filter(pin => (pin.ruleId ?? pin.app.appKey) !== change.key)
    else throw new Error("Invalid edit")
    return snapshot = { ...config, shortcuts: [...pins], revision: revision + 1, sequence: revision + 10 }
  }
  if (command === "proxy_snapshot") return snapshot
  if (command === "set_rule_enabled") {
    const { request } = args as {request: {id: string; enabled: boolean; confirmation?: string}}
    if (request.id !== "r" || !request.enabled) throw new Error("Unexpected state")
    if (!request.confirmation) return Promise.reject({
      code: "confirmationRequired", affected: ["C:/Apps/已有.exe"], confirmation: "switch-on", mayRestore: false,
    })
    if (request.confirmation === "switch-on") return Promise.reject({
      code: "confirmationRequired", affected: ["C:/Apps/已有.exe", "C:/Apps/child.exe"], confirmation: "updated", mayRestore: false,
    })
    if (request.confirmation !== "updated") throw new Error("Unexpected confirmation")
    return snapshot = activated
  }
  if (command === "retry_cleanup") {
    return snapshot = { ...config, revision: 2, sequence: 5, protectionLost: { ...lost, cleanupPending: false } }
  }
  if (command === "check_rule") return Promise.reject({ code: "missingApp" })
  if (command === "scan_applications") {
    if (++scans === 1) return Promise.reject({ code: "scanFailed" })
    const { change } = args as {change?: {kind: string; id?: string}}
    if (change?.kind === "addFolder") folders = [{id: "fixture", path: "C:/Custom apps"}]
    if (change?.kind === "removeFolder") {
      if (change.id !== "fixture") throw new Error("Wrong folder ID")
      folders = []
    }
    return {
      items: items.slice(0,folders.length ? 4 : 3).filter(item => !removed || item.selectionId !== "Beta"),
      icons: {Alpha: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="},
      folders, limited: false, cached: false,
    }
  }
  if (command === "pick_application") return (args as { multiple: boolean }).multiple ? items.slice(1) : [items[3]]
  if (command === "delete_rule") {
    return Promise.reject({ code: "confirmationRequired", affected: [items[2].app.location], confirmation: "remove" })
  }
  if (command === "save_proxy") {
    const { request } = args as { request: { confirmation?: string; auth: Record<string, unknown> } }
    if (request.auth.secretAction !== "replace" || request.auth.password !== "fixture-login" ||
      request.auth.remember !== true || request.auth.username !== "fixture") throw new Error("unexpected credentials")
    logins++
    if (!request.confirmation) return Promise.reject({ code: "confirmationRequired", confirmation: "save", affected: ["A.exe"] })
    if (request.confirmation !== "save") throw new Error("unexpected confirmation")
    return snapshot = { ...config, revision: 5, sequence: 9, canEnable: true, vaultAvailable: true,
      proxies: [{ ...config.proxies[0], auth: { mode: "password", username: "fixture" } }, config.proxies[1]],
      credentials: { p: { remember: true, needsPassword: false } } }
  }
  if (command === "select_rule") {
    const { request } = args as { request: { id: string; confirmation?: string } }
    const current = snapshot as typeof config & { sequence?: number; effective?: typeof activated.effective; generation?: number | null }
    if (request.id === "r2") {
      if (!request.confirmation && current.effective?.length) return Promise.reject({
        code: "confirmationRequired", affected: [items[2].app.location], confirmation: "select", mayRestore: false,
      })
      if (request.confirmation && request.confirmation !== "select") throw new Error("Unexpected select confirmation")
      const rules = current.rules.map(rule => ({ ...rule, selected: rule.id === "r2" }))
      return snapshot = { ...current, revision: current.revision + 1, sequence: (current.sequence ?? 0) + 1, rules,
        effective: current.effective?.map(item => ({ ...item, ruleId: "r2", proxy: config.proxies[1] })) }
    }
    throw new Error("Unexpected select " + request.id)
  }
  if (command === "save_rule") {
    const { request } = args as { request: { id?: string; proxyId: string; onFailure: string; selectionIds?: string[]; appKey?: string; confirmation?: string } }
    const ids = request.selectionIds ?? []
    const current = snapshot as typeof config & { sequence?: number; canEnable?: boolean }
    if (request.appKey && !request.id) {
      if (request.proxyId !== "other" || request.appKey !== items[2].app.appKey) throw new Error("Unexpected add entry")
      const entry = { id: "r2", app: current.rules[0].app, proxyId: request.proxyId, onFailure: request.onFailure, selected: false }
      return snapshot = { ...current, revision: current.revision + 1, sequence: (current.sequence ?? 0) + 1,
        rules: [...current.rules.filter(rule => rule.id !== "r2"), entry] }
    }
    if (request.id && ids.length === 1) {
      const rules = current.rules.map(rule => rule.id === request.id ? { ...rule, app: items[3].app } : rule)
      return snapshot = { ...current, revision: current.revision + 1, sequence: (current.sequence ?? 0) + 1, rules }
    }
    if (request.id) {
      if (request.proxyId !== "other" || request.onFailure !== "block") throw new Error("unexpected rule")
      if (!request.confirmation) return Promise.reject({ code: "confirmationRequired", confirmation: "change", affected: [items[2].app.location] })
      if (request.confirmation !== "change") throw new Error("unexpected confirmation")
      return Promise.reject({ code: "rolledBack" })
    }
    if (ids.join() === "Alpha,Beta" && !removed) {
      removed = true
      return Promise.reject({ code: "missingSelection", selectionId: "Beta" })
    }
    saves.push(ids)
    return snapshot = { ...current, revision: current.revision + 1, sequence: (current.sequence ?? 0) + 1, canEnable: true }
  }
  throw new Error(command)
}, { shouldMockEvents: true })

const node = document.getElementById("root")!
createRoot(node).render(<App />)
const wait = () => new Promise(done => setTimeout(done, 40))
const button = (name: string) => Array.from(document.querySelectorAll("button")).find(b => b.textContent?.trim() === name)
async function check(label: string, condition: () => unknown) {
  for (let n = 0; n < 30; n++) {
    if (condition()) return
    await wait()
  }
  const panel = document.querySelector('[role="tabpanel"]')
  throw new Error(label + " viewport=" + [innerWidth, innerHeight].join("x") +
    " panel=" + [panel?.clientWidth, panel?.scrollWidth, document.documentElement.scrollWidth, document.querySelector("footer")?.getBoundingClientRect().bottom].join(",") +
    " events=" + exits.join() + " open=" + !!document.querySelector("[data-slot=dialog-content][data-open]"))
}

async function run() {
  const tab = (label: string) => Array.from(document.querySelectorAll<HTMLButtonElement>("button[role=tab]")).find(el => el.textContent?.includes(label))!
  await check("default launchpad", () => button("添加应用") && document.querySelector("[role=tab]") === tab("快速启动"))
  const available = () => document.querySelector<HTMLButtonElement>('[aria-label="有新版本 v1.0.1"]')
  await check("auto check", () => available() && updates === 1)
  await check("icon-only update and version badge", () => available()?.textContent === "" &&
    document.querySelector('footer [data-slot="badge"]')?.textContent === "v1.0.0")
  available()!.click()
  await check("offer", () => button("稍后"))
  button("稍后")!.click()
  await check("defer", () => !document.querySelector("[data-slot=dialog-content]") && installs === 0)
  available()!.click()
  await check("offer again", () => button("下载并安装"))
  button("下载并安装")!.click()
  await check("failed update", () => installs === 1 && button("重新检查"))
  button("重新检查")!.click()
  await check("current version", () => document.body.textContent?.includes("暂时没有可用更新"))
  button("关闭")?.click()
  await check("close updates", () => !document.querySelector("[data-slot=dialog-content]"))
  tab("应用规则").click()
  await check("open", () => button("添加规则"))
  await check("desktop layout", () => {
    const panel = document.querySelector<HTMLElement>('[role="tabpanel"]')
    const status = document.querySelector("footer")
    return panel && status && status.getBoundingClientRect().bottom <= innerHeight + 1 &&
      panel.scrollWidth <= panel.clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth
  })
  const dark = () => document.documentElement.classList.contains("dark")
  const initial = dark()
  const radio = (name: string) => document.querySelector<HTMLElement>('[role=radio][aria-label="' + name + '"]')!
  const pressCtrl = (key: string) => document.dispatchEvent(new KeyboardEvent("keydown", { key, ctrlKey: true, bubbles: true }))
  document.querySelector<HTMLButtonElement>('[aria-label="设置"]')!.click()
  await check("settings", () => tab("外观") && button("退出应用"))
  tab("外观").click()
  await check("eight themes", () => document.querySelectorAll('[aria-label="主题配色"] [role=radio]').length === 8)
  radio(initial ? "浅色" : "深色").click()
  await check("switch theme", () => dark() !== initial)
  radio("紫藤").click()
  await check("palette", () => document.documentElement.dataset.theme === "violet" && localStorage.getItem("appearance.v1")?.includes("violet"))
  radio("跟随系统").click()
  await check("restore theme", () => dark() === initial)
  tab("关于").click()
  await check("about", () => {
    const about = document.querySelector("[data-slot=dialog-content] h3")?.closest("[role=tabpanel]")?.textContent
    return ["Application Proxy", "https://github.com/ddki/application-proxy", "作者ddki", "开源协议MIT"].every(part => about?.includes(part))
  })
  document.querySelector<HTMLButtonElement>('[data-slot="dialog-close"]')!.click()
  await check("close settings", () => !document.querySelector("[data-slot=dialog-content]"))
  const command = async (search: string) => {
    pressCtrl("k")
    await check("command focus", () => document.activeElement?.matches("[cmdk-input]"))
    const input = document.activeElement as HTMLInputElement
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, search)
    input.dispatchEvent(new Event("input", { bubbles: true }))
    await check("command match", () => document.querySelector('[cmdk-item][aria-selected=true]')?.textContent?.includes(search))
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }))
    await check("command dismissed", () => !document.querySelector("[cmdk-input]"))
  }
  await command("代理服务器")
  await check("command navigation", () => tab("代理服务器").getAttribute("aria-selected") === "true")
  await command("应用规则")
  const filter = document.querySelector<HTMLInputElement>('input[aria-label="查找规则"]')!
  pressCtrl("f")
  await check("focus shortcut", () => document.activeElement === filter)
  function typeFilter(value: string) {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(filter, value)
    filter.dispatchEvent(new Event("input", { bubbles: true }))
  }
  typeFilter("no-such-rule")
  await check("empty filter", () => document.body.textContent?.includes("没有匹配的规则"))
  filter.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }))
  await check("clear filter", () => filter.value === "")
  typeFilter("office")
  await check("match proxy", () => document.querySelector('[aria-label="编辑规则 已有.exe"]'))
  typeFilter("")
  const edit = document.querySelector<HTMLButtonElement>('button[aria-label="编辑规则 已有.exe"]')!
  edit.focus()
  edit.click()
  await check("missing file", () => document.querySelector('[role="alert"]')?.textContent?.includes("重新选择程序"))
  button("取消")!.click()
  await check("close editor", () => !document.querySelector("[data-slot=dialog-content]"))
  await check("restore focus", () => document.activeElement === edit)
  button("添加规则")!.click()
  await check("retry", () => button("重试"))
  await check("focus search", () => document.activeElement === document.querySelector('input[type=search]'))
  button("重试")!.click()
  const boxes = () => document.querySelectorAll<HTMLElement>('ul[aria-label="本机应用列表"] [role=checkbox]')
  const checked = (index: number) => boxes()[index].getAttribute("aria-checked") === "true"
  await check("list", () => boxes().length === 3 && boxes()[2].matches("[data-disabled]"))
  const dialog = document.querySelector<HTMLElement>("[data-slot=dialog-content]")!
  await check("layout", () => dialog && dialog.scrollWidth <= dialog.clientWidth + 1)
  await check("save stays visible", () => button("保存")!.getBoundingClientRect().bottom <= innerHeight + 1)
  const visiblePolicy = [...dialog.querySelectorAll("fieldset,select")].filter(el =>
    el.textContent?.includes("取消启动") && el.getClientRects().length > 0)
  if (visiblePolicy.length !== 1) throw new Error("Expected exactly one visible failure policy")
  const original = button("查看原规则")!
  original.click()
  await check("view existing", () => original.getAttribute("aria-expanded") === "true" &&
    dialog.querySelector('[data-slot="collapsible-content"]')?.textContent?.includes("localhost:8080"))
  boxes()[0].click()
  await check("first", () => button("已选 1 个应用"))
  const search = document.querySelector<HTMLInputElement>("input[type=search]")!
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(search, "beta")
  search.dispatchEvent(new Event("input", { bubbles: true }))
  await check("filter", () => boxes().length === 1)
  boxes()[0].click()
  await check("second", () => button("保存 2 条规则"))
  button("已选 2 个应用")!.click()
  await check("selected only", () => boxes().length === 2 && button("显示全部"))
  boxes()[0].focus()
  boxes()[0].click()
  await check("remove selected", () => boxes().length === 1 && button("保存"))
  await check("focus remaining choice", () => document.activeElement === boxes()[0])
  button("显示全部")!.click()
  await check("keep choice", () => boxes().length === 3 && checked(1) && !checked(0))
  button("已选 1 个应用")!.click()
  await check("last selected", () => boxes().length === 1 && checked(0))
  boxes()[0].focus()
  boxes()[0].click()
  await check("focus empty selection", () => boxes().length === 0 && document.activeElement === button("显示全部"))
  button("显示全部")!.click()
  await check("show catalog", () => boxes().length === 3 && !checked(1))
  boxes()[1].click()
  await check("select again", () => button("已选 1 个应用"))
  button("取消")!.click()
  await check("cancel", () => !document.querySelector("[data-slot=dialog-content]") && saves.length === 0)
  button("添加规则")!.click()
  await check("reopen", () => boxes().length === 3 && !checked(0))
  if (scans !== 2) throw new Error("Reopened list must reuse the scan")
  await check("icon", () => document.querySelector<HTMLImageElement>('ul[aria-label="本机应用列表"] img')?.naturalWidth)
  button("扫描目录")!.click()
  await check("manage folders", () => button("添加目录"))
  button("添加目录")!.click()
  await check("add folder", () => boxes().length === 4 && document.body.textContent?.includes("C:/Custom apps"))
  document.querySelector<HTMLButtonElement>('button[aria-label="移除扫描目录 C:/Custom apps"]')!.click()
  await check("remove folder", () => boxes().length === 3 && !document.body.textContent?.includes("C:/Custom apps"))
  button("扫描目录")!.click()
  boxes()[0].click()
  await check("before refresh", () => checked(0))
  document.querySelector<HTMLButtonElement>('button[aria-label="重新扫描"]')!.click()
  await check("refresh", () => scans === 5 && checked(0))
  button("全选结果")!.click()
  await check("all", () => button("保存 2 条规则"))
  button("保存 2 条规则")!.click()
  await check("invalid target", () => removed && saves.length === 0 && document.querySelector("[role=alert]")?.textContent?.includes("Beta.exe") && button("已选 1 个应用") && boxes().length === 2)
  await check("retained", () => checked(0) && !button("选择文件")!.disabled)
  removed = false
  button("选择文件")!.click()
  await check("manual", () => button("保存 3 条规则"))
  button("保存 3 条规则")!.click()
  await check("atomic", () => saves.length === 1 && saves[0].join() === "Alpha,Beta,手动")
  await check("saved", () => !document.querySelector("[data-slot=dialog-content]") && button("启用"))
  button("启用")!.click()
  await check("permission notice", () => button("确认变更") && document.body.textContent?.includes("临时监听"))
  button("取消")!.click()
  await check("cancel enable", () => !button("确认变更") && !button("停用"))
  button("启用")!.click()
  await check("second enable", () => button("确认变更"))
  button("确认变更")!.click()
  await check("changed impact", () => document.querySelector('[aria-label="变更影响范围"]')?.textContent?.includes("child.exe")
    && document.querySelector('[data-slot=dialog-content] [role=alert]')?.textContent?.includes("运行实例已变化") && !button("停用"))
  button("确认变更")!.click()
  await check("active", () => button("停用") && document.body.textContent?.includes("UDP · 已阻止") && document.body.textContent?.includes("继承自 已有.exe"))
  document.querySelector<HTMLButtonElement>('button[aria-label="编辑规则 已有.exe"]')!.click()
  await check("edit entries", () => button("保存条目") && document.body.textContent?.includes("当前使用"))
  const entryProxy = document.querySelector<HTMLSelectElement>('select[aria-label="条目代理 r"]')!
  entryProxy.value = "other"
  entryProxy.dispatchEvent(new Event("change", { bubbles: true }))
  await check("entry proxy changed", () => entryProxy.value === "other")
  button("保存条目")!.click()
  await check("compare paths", () => button("确认变更") && document.body.textContent?.includes("当前生效 · Office") && document.body.textContent.includes("变更后 · Backup"))
  button("返回")!.click()
  await check("review edit", () => button("保存条目") && entryProxy.value === "other")
  button("保存条目")!.click()
  await check("confirm again", () => button("确认变更"))
  button("确认变更")!.click()
  await check("rollback", () => button("停用") && document.body.textContent?.includes("已恢复原配置") && document.body.textContent.includes("已生效 · 版本 1"))
  document.querySelector<HTMLButtonElement>('button[aria-label="删除规则 已有.exe"]')!.click()
  await check("delete", () => button("删除"))
  button("删除")!.click()
  await check("impact", () => button("确认变更") && document.body.textContent?.includes("没有上级规则时恢复原路径"))
  snapshot = { ...config, revision: 2, sequence: 4, protectionLost: lost }
  document.dispatchEvent(new Event("visibilitychange"))
  await check("protection lost", () => button("重试清理") && !document.body.textContent?.includes("已阻止") && button("添加规则")!.disabled)
  button("重试清理")!.click()
  await check("clean", () => !document.querySelector("[data-slot=dialog-content]") && !button("重试清理") && document.body.textContent?.includes("已完成清理") && !button("添加规则")!.disabled)
  snapshot = { ...config, revision: 2, sequence: 6, canEnable: false, vaultAvailable: true, proxies: activated.proxies }
  document.dispatchEvent(new Event("visibilitychange"))
  await check("reloaded rules", () => document.querySelector('button[aria-label="编辑规则 已有.exe"]'))
  document.querySelector<HTMLButtonElement>('button[aria-label="编辑规则 已有.exe"]')!.click()
  await check("reopen edit", () => button("添加代理条目") && document.body.textContent?.includes("当前使用"))
  button("添加代理条目")!.click()
  await check("second entry", () => document.querySelector('button[aria-label="删除条目 Backup"]'))
  button("取消")!.click()
  await check("close edit", () => !document.querySelector("[data-slot=dialog-content]"))
  const ruleSelect = document.querySelector<HTMLSelectElement>('select[aria-label="选择 已有.exe 的代理"]')!
  ruleSelect.value = "r2"
  ruleSelect.dispatchEvent(new Event("change", { bubbles: true }))
  await check("switch selected entry", () => document.querySelector<HTMLSelectElement>('select[aria-label="选择 已有.exe 的代理"]')?.value === "r2" && document.body.textContent?.includes("SOCKS5"))
  tab("代理服务器").click()
  const editProxy = () => document.querySelector<HTMLButtonElement>('button[aria-label="编辑代理 Office"]')
  await check("edit proxy", editProxy)
  const shortcut = () => document.querySelector<HTMLButtonElement>('[aria-label="为 Backup 添加规则"]')
  await check("new rule from proxy", shortcut)
  shortcut()!.click()
  await check("selected proxy preset", () => document.querySelector<HTMLSelectElement>("#edit select")?.value === "other")
  const fallback = document.querySelector<HTMLElement>('#edit [role=radio][aria-label="常规启动"]')!
  const compactPolicy = document.querySelectorAll<HTMLSelectElement>("#edit select")[1]
  if (fallback.getClientRects().length) fallback.closest("label")!.click()
  else {
    compactPolicy.value = "restore"
    compactPolicy.dispatchEvent(new Event("change", { bubbles: true }))
  }
  await check("policy shared across layouts", () => fallback.getAttribute("aria-checked") === "true" && compactPolicy.value === "restore")
  button("取消")!.click()
  await check("cancel preset", () => !document.querySelector("[data-slot=dialog-content]"))
  editProxy()!.click()
  await check("login option", () => document.querySelector("#edit [role=switch]"))
  const kind = (label: string) => document.querySelector<HTMLElement>('#edit [role=radio][aria-label="' + label + '"]')!
  kind("SOCKS5").closest("label")!.click()
  await check("choose SOCKS5 by label", () => kind("SOCKS5").getAttribute("aria-checked") === "true")
  kind("HTTP").click()
  await check("choose HTTP", () => kind("HTTP").getAttribute("aria-checked") === "true")
  document.querySelector<HTMLElement>("#edit [role=switch]")!.click()
  const pass = () => document.querySelector<HTMLInputElement>("#edit input[type=password]")
  await check("masked", () => pass() && document.body.textContent?.includes("在本机安全记住密码"))
  document.querySelector<HTMLInputElement>("#edit input[name=username]")!.value = "fixture"
  pass()!.value = "fixture-login"
  document.querySelector<HTMLElement>("#edit [role=checkbox]")!.click()
  await check("remember checked", () => document.querySelector("#edit [role=checkbox]")?.getAttribute("aria-checked") === "true")
  button("保存")!.click()
  await check("credential confirmation", () => button("返回") && logins === 1 && !document.body.textContent?.includes("fixture-login"))
  button("返回")!.click()
  await check("return clears secret", () => button("保存") && pass()?.value === "")
  pass()!.value = "fixture-login"
  button("保存")!.click()
  await check("second credential confirmation", () => button("确认变更") && logins === 2)
  button("确认变更")!.click()
  await check("login saved", () => logins === 3 && !pass() && document.body.textContent?.includes("已记住"))
  editProxy()!.click()
  await check("never prefills password", () => pass()?.value === "" && document.body.textContent?.includes("清除已有密码"))
  await check("credential layout", () => {
    const dialog = document.querySelector<HTMLElement>("[data-slot=dialog-content]")!
    return dialog.scrollWidth <= dialog.clientWidth + 1 && dialog.clientHeight <= innerHeight
  })
  snapshot = { ...config, revision: 6, sequence: 12, canEnable: true, proxies: [{ ...config.proxies[0], name: "Remote update" }] }
  document.dispatchEvent(new Event("visibilitychange"))
  await check("new revision", () => document.querySelector('button[aria-label="编辑代理 Remote update"]'))
  button("保存")!.click()
  await check("reject stale editor", () => !pass() && logins === 3 && document.body.textContent?.includes("配置或确认信息已变化"))
  tab("应用规则").click()
  const named = (name: string) => document.querySelector<HTMLButtonElement>('button[aria-label="' + name + '"]')
  await check("launch rule", () => named("启动 已有.exe"))
  named("启动 已有.exe")!.click()
  await check("launch status", () => document.body.textContent?.includes("独立的 Firefox") && launches.join() === "已有")
  named("固定到快速启动 已有.exe")!.click()
  await check("pinned", () => named("取消固定 已有.exe")?.getAttribute("aria-pressed") === "true" && pins.length === 1)
  named("取消固定 已有.exe")!.click()
  await check("unpinned", () => named("固定到快速启动 已有.exe") && pins.length === 0)
  named("固定到快速启动 已有.exe")!.click()
  await check("pinned again", () => named("取消固定 已有.exe") && pins.length === 1)
  await check("floating notice", () => {
    const toast = document.querySelector('[data-slot=toast-viewport]')
    return toast?.textContent?.includes("已添加到快速启动") && getComputedStyle(toast).position === "fixed"
  })
  // The DOM node stays mounted during the slide-out transition.
  const pinnedToast = () => [...document.querySelectorAll('[data-slot="toast"]:not([data-ending-style])')]
    .some(el => el.textContent?.includes("已添加到快速启动"))
  await new Promise(resolve => setTimeout(resolve, 4600))
  if (!pinnedToast()) throw new Error("Toast closed too early")
  await check("five second dismissal", () => !pinnedToast())
  tab("快速启动").click()
  await check("pad", () => named("启动 已有") && button("添加应用"))
  button("添加应用")!.click()
  await check("shortcut picker", () => boxes().length >= 2 && boxes()[boxes().length - 1].matches("[data-disabled]"))
  boxes()[0].click()
  await check("selection", () => button("添加所选应用") && !button("添加所选应用")!.disabled)
  button("添加所选应用")!.click()
  await check("new shortcut", () => named("启动 Alpha") && pins.length === 2)
  named("启动 Alpha")!.click()
  await check("regular launch", () => document.body.textContent?.includes("常规启动，未传入") && launches.join() === "已有,Alpha")
  await command("Alpha")
  await check("launch once from command", () => launches.join() === "已有,Alpha,Alpha")
  button("编辑")!.click()
  await check("edit pad", () => named("移除 Alpha"))
  named("移除 Alpha")!.click()
  await check("remove", () => !named("移除 Alpha") && named("移除 已有") && pins.length === 1)
  await emit("confirm-exit", { token: "token", affected: ["C:/Apps/Alpha.exe"] })
  await check("prompt", () => button("确认退出") && document.querySelector('[aria-label="受影响应用"]')?.textContent?.includes("Alpha.exe") && document.body.textContent?.includes("30 秒后中断"))
  button("取消")!.click()
  await check("cancel exit", () => !document.querySelector("[data-slot=dialog-content][data-open]") && exits.join() === "shown,cancel")
  await emit("confirm-exit", { token: "token", affected: ["C:/Apps/Alpha.exe"] })
  await check("second prompt", () => exits.at(-1) === "shown" && document.querySelector("[data-slot=dialog-content][data-open]"))
  button("确认退出")!.click()
  await check("confirm", () => exits.join() === "shown,cancel,shown,confirm")
  await emit("exit-progress", 19)
  await check("deadline", () => document.body.textContent?.includes("19 秒内关闭"))
  await emit("exit-progress", 0)
  await check("retry cleanup", () => button("重试清理") && document.querySelector('[aria-label="受影响应用"]')?.textContent?.includes("Alpha.exe"))
  button("重试清理")!.click()
  await check("retry error", () => !button("确认退出") && document.querySelector('[data-slot=dialog-content][data-open] [role=alert]')?.textContent?.includes("未能重试清理"))
  button("重试清理")!.click()
  await check("retry requested", () => exits.slice(-2).join() === "request,request")
}

run().then(() => document.title = "PASS", e => document.title = "FAIL " + e.message)
