// Run with mise exec -- pnpm exec node --test tests/config-ui.test.mjs
import assert from "node:assert/strict"
import { after, test } from "node:test"
import { createElement } from "react"
import { renderToStaticMarkup } from "react-dom/server"
import { createServer } from "vite"

const vite = await createServer({
  server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
})
after(() => vite.close())

const { Workspace } = await vite.ssrLoadModule("/src/components/Workspace.tsx")
const { ProxyForm } = await vite.ssrLoadModule("/src/components/ProxyForm.tsx")
const { RuleForm, RuleList } = await vite.ssrLoadModule("/src/components/RuleList.tsx")
const { readConfig, saveEdit } = await vite.ssrLoadModule("/src/lib/proxy.ts")
const proxy = { id: "p", name: "Office", kind: "http", host: "::1", port: 8080, auth: { mode: "none" } }
const rule = { id: "r", app: { displayName: "App.exe", location: "work/App.exe", appKey: "work/App.exe" }, proxyId: "p", onFailure: "restore" }
const config = { revision: 1, proxies: [proxy], rules: [rule] }

test("browser preview is labelled and cannot persist changes", async () => {
  assert.deepEqual((await readConfig()).rules, [])
  await assert.rejects(saveEdit({ command: "delete_rule", request: { id: "r" } }, 1), /preview/)
  const html = renderToStaticMarkup(createElement(Workspace, { preview: true }))
  assert.match(html, /浏览器预览/)
  assert.match(html, /快速启动/)
  assert.match(html, /添加应用/)
})

test("proxy and rule forms present limits and direct-connection warning", () => {
  const html = renderToStaticMarkup(createElement(ProxyForm, { proxy }))
  assert.match(html, /min="1"/)
  assert.match(html, /max="65535"/)
  assert.doesNotMatch(html, /type="password"/)
  const edit = renderToStaticMarkup(createElement(RuleForm, { rule, config }))
  assert.match(edit, /可能导致直接联网/)
  assert.match(edit, /\[::1\]:8080/)
})

test("saved rule shows its path and stays inactive", () => {
  const html = renderToStaticMarkup(createElement(RuleList, { config }))
  for (const label of ["work/App.exe", "Office", "未启用", "故障时恢复原路径", "编辑规则", "删除规则"]) {
    assert.ok(html.includes(label), label)
  }
})

test("multi-select lists full locations, protects existing rules and permits removal", async () => {
  const { pickApplications, splitSelections } = await vite.ssrLoadModule("/src/lib/proxy.ts")
  await assert.rejects(pickApplications(true), /preview/)
  const items = ["a", "b", "c"].map(key => ({
    selectionId: key, app: { displayName: "App.exe", location: key + "/App.exe", appKey: key },
  }))
  const existing = { ...rule, app: items[0].app }
  const { fresh, duplicates } = splitSelections(items, [existing])
  assert.deepEqual(fresh, items.slice(1))
  assert.deepEqual(duplicates, [existing])
  const html = renderToStaticMarkup(createElement(RuleForm, { config, selections: fresh }))
  for (const label of ["已选 2 个应用", "b/App.exe", "c/App.exe", "清空", "选择文件", "搜索应用名称或路径"]) {
    assert.ok(html.includes(label), label)
  }
  assert.doesNotMatch(html, /a\/App.exe/)
})

test("session snapshots reject stale responses even for the same config revision", async () => {
  const { newest, checkRule, problem } = await vite.ssrLoadModule("/src/lib/proxy.ts")
  const current = { ...config, sessionId: "s", sequence: 3, generation: null }
  const next = { ...current, sequence: 4, generation: 2 }
  assert.equal(newest(current, next), next)
  assert.equal(newest(next, current), next)
  assert.equal(newest(next, { ...current, sequence: 5, revision: 0 }), next)
  assert.equal(newest(next, { ...next, sessionId: "old", sequence: 9 }), next)
  await assert.rejects(checkRule(1, "r"), /preview/)
  assert.match(problem({ code: "missingApp" }), /重新选择/)
  for (const [code, reason] of [["permissionDenied", /授权/], ["listenerUnavailable", /端口占用/], ["unsupported", /系统版本/]]) {
    const message = problem({ code, message: "internal-detail" })
    assert.match(message, reason)
    assert.match(message, /规则保持原状/)
    assert.doesNotMatch(message, /internal-detail/)
  }
})

test("visible refresh is single-flight, ignores stale results and stops after timeout", async () => {
  const { watchConfig, newest } = await vite.ssrLoadModule("/src/lib/proxy.ts")
  const page = Object.assign(new EventTarget(), { hidden: true })
  let calls = 0
  const results = []
  let resolve
  const read = () => {
    calls++
    return new Promise(done => { resolve = done })
  }
  const stop = watchConfig(data => results.push(data), msg => results.push(msg), page, read, 20)
  assert.equal(calls, 0)
  page.hidden = false
  page.dispatchEvent(new Event("visibilitychange"))
  page.dispatchEvent(new Event("visibilitychange"))
  assert.equal(calls, 1)
  resolve(config)
  await new Promise(done => setTimeout(done, 0))
  assert.deepEqual(results, [config])
  assert.equal(newest(config, { ...config, revision: 0 }), config)
  page.hidden = true
  page.dispatchEvent(new Event("visibilitychange"))
  page.hidden = false
  page.dispatchEvent(new Event("visibilitychange"))
  assert.equal(calls, 2)
  await new Promise(done => setTimeout(done, 40))
  assert.match(results[1], /状态未知/)
  resolve(config)
  stop()
  await Promise.resolve()
  assert.equal(results.length, 2)
})

test("browser preview never requests a desktop exit", async () => {
  const { requestExit } = await vite.ssrLoadModule("/src/lib/proxy.ts")
  await assert.rejects(requestExit("request"), /preview/)
})

test("application scan keeps selections across filters and excludes existing rules", async () => {
  const { scanApplications, mergeApplications, filterApplications } = await vite.ssrLoadModule("/src/lib/proxy.ts")
  await assert.rejects(scanApplications(), /preview/)
  const { ApplicationList } = await vite.ssrLoadModule("/src/components/ApplicationList.tsx")
  const items = ["Alpha", "Beta", "Work"].map(key => ({
    selectionId: key, label: key + " Editor",
    app: { displayName: "app.exe", location: key + "/app.exe", appKey: key },
  }))
  const existing = { ...rule, app: items[2].app }
  const first = filterApplications(items, " alpha ed ")
  const second = filterApplications(items, "BETA/app")
  const selected = mergeApplications(first, [...second, ...first])
  assert.deepEqual(selected, items.slice(0, 2))
  const html = renderToStaticMarkup(createElement(ApplicationList, {
    items, selected, rules: [existing], query: "", loading: false,
  }))
  assert.match(html, /已有规则/)
  assert.equal((html.match(/role="checkbox"/g) ?? []).length, 3)
  assert.equal((html.match(/aria-checked="true"/g) ?? []).length, 2)
  assert.match(html, /disabled=""/)
  assert.ok(html.includes("Alpha/app.exe"))
  assert.ok(html.includes("Beta/app.exe"))
})

test("a rule reports per-instance traffic, inherited source and concrete recovery actions", () => {
  const first = { id: "one", name: "helper.exe", inherited: true, tcp: { state: "proxied" }, udp: null, dns: { state: "restored", reason: "login" } }
  const active = { ruleId: "r", proxy, onFailure: "restore", instances: [first, { ...first, id: "two", dns: null }] }
  const snapshot = { ...config, generation: 1, effective: [active] }
  const render = config => renderToStaticMarkup(createElement(RuleList, { config }))
  const html = render(snapshot)
  for (const text of ["已生效", "继承自 App.exe", "实例 1", "实例 2", "TCP · 已代理", "UDP · 未验证", "DNS · 已恢复原路径", "可能直接联网", "代理登录失败"]) assert.ok(html.includes(text), text)
  const recovered = render({ ...snapshot, effective: [{ ...active, instances: [{ ...first, dns: { state: "proxied" } }] }] })
  assert.ok(recovered.includes("DNS · 已代理"))
  assert.ok(!recovered.includes("代理登录失败"))
  const idle = render({ ...snapshot, effective: [{ ...active, instances: [] }] })
  assert.ok(idle.includes("均未验证"))
  assert.ok(!idle.includes("已代理"))
  assert.ok(!render({ ...snapshot, generation: null }).includes("已生效"))
})

test("protection loss removes obsolete blocked results and warns about direct traffic", async () => {
  const status = { id: "one", name: "App.exe", inherited: false, tcp: null, udp: { state: "blocked", reason: "unsupported" }, dns: null }
  const data = { ...config, generation: 1, effective: [{ ruleId: "r", proxy, onFailure: "block", instances: [status] }] }
  const render = config => renderToStaticMarkup(createElement(RuleList, { config }))
  assert.match(render(data), /UDP · 已阻止。此代理不支持该类通信/)
  const lost = render({ ...data, protectionLost: { ruleIds: ["r"], reason: "componentLost", cleanupPending: true } })
  assert.match(lost, /保护失效/)
  assert.match(lost, /可能直接联网/)
  assert.doesNotMatch(lost, /已生效|已阻止|已代理/)
  const { retryCleanup } = await vite.ssrLoadModule("/src/lib/proxy.ts")
  await assert.rejects(retryCleanup(), /preview/)
})

test("a known enable rejection never claims to have blocked or lost traffic", () => {
  const html = renderToStaticMarkup(createElement(RuleList, { config: { ...config, canEnable: true, failedRules: ["r"] } }))
  assert.match(html, /启用失败/)
  assert.match(html, /授权和程序位置后重试/)
  assert.doesNotMatch(html, /保护失效|已阻止|已生效/)
})

test("password fields require platform capability and never echo stored values", async () => {
  const protectedProxy = { ...proxy, auth: { mode: "password", username: "fixture" } }
  const render = props => renderToStaticMarkup(createElement(ProxyForm, { proxy: protectedProxy, ...props }))
  assert.doesNotMatch(render({}), /type="password"/)
  const session = render({ canLogin: true, vaultAvailable: false })
  assert.match(session, /type="password"/)
  assert.match(session, /仅在本次运行中使用/)
  assert.doesNotMatch(session, /在本机安全记住密码/)
  assert.match(session, /HTTP Basic/)
  const remembered = render({ canLogin: true, vaultAvailable: true, credential: { remember: true, needsPassword: false } })
  assert.match(remembered, /清除已有密码/)
  assert.match(remembered, /留空保留当前密码/)
  assert.doesNotMatch(remembered, /type="password"[^>]*value=/)
  const { retryCredentials, problem } = await vite.ssrLoadModule("/src/lib/proxy.ts")
  await assert.rejects(retryCredentials(), /preview/)
  assert.equal(problem({ code: "vaultUnavailable", message:"private-data" }).includes("private-data"),false)
})

test("Store applications are searchable, but system activation is only selectable in quick launch", async () => {
  const { ApplicationList } = await vite.ssrLoadModule("/src/components/ApplicationList.tsx")
  const { filterApplications } = await vite.ssrLoadModule("/src/lib/proxy.ts")
  const items = ["desktop", "system"].map((store, i) => ({
    store, selectionId: store, app: { appKey: store, displayName: ["编辑器", "计算器"][i], location: "shell:AppsFolder\\Example_" + store + "!App" },
  }))
  assert.equal(filterApplications(items, "商店").length, 2)
  assert.deepEqual(filterApplications(items, "system!App"), [items[1]])
  assert.deepEqual(filterApplications(items, "计算"), [items[1]])
  const render = proxies => renderToStaticMarkup(createElement(ApplicationList, {
    items, selected: [], rules: [], disabled: false, proxies,
  }))
  assert.doesNotMatch(render(undefined), /仅快速启动|aria-disabled="true"/)
  const rules = render([])
  assert.match(rules, /仅快速启动/)
  assert.equal((rules.match(/aria-disabled="true"/g) ?? []).length, 1)
})

test("Linux desktop offers credentialed launch and startup or tray settings", async () => {
  const { StartupOptions, startupSettingsFor } = await vite.ssrLoadModule("/src/components/Preferences.tsx")
  const protectedProxy = { ...proxy, auth: { mode: "password", username: "fixture" } }
  assert.match(renderToStaticMarkup(createElement(ProxyForm, { proxy: protectedProxy, canLogin: true, native: true })), /临时本机端口转发/)
  assert.match(renderToStaticMarkup(createElement(ProxyForm, { proxy: protectedProxy, canLogin: true })), /未开放带密码的代理启动/)
  assert.equal(startupSettingsFor("Linux"), true)
  assert.equal(startupSettingsFor("Windows"), true)
  assert.equal(startupSettingsFor("macOS"), false)
  const options = renderToStaticMarkup(createElement(StartupOptions))
  for (const label of ["开机启动", "后台常驻", "登录系统时自动打开本程序"]) assert.ok(options.includes(label), label)
})
