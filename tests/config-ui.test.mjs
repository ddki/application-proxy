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
  assert.match(html, /添加代理/)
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
  for (const label of ["已选 2 个应用", "b/App.exe", "c/App.exe", "移除", "重新选择"]) {
    assert.ok(html.includes(label), label)
  }
  assert.doesNotMatch(html, /a\/App.exe/)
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
