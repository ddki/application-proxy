import { useEffect, useRef, useState } from "react"
import { AppWindow, Check, CircleAlert, Globe, Info, KeyRound, Plus, RefreshCw, Search, Server, LayoutGrid, X } from "lucide-react"
import { Launchpad, LaunchChooser } from "@/components/Launchpad"
import { ApplicationPicker } from "@/components/ApplicationList"
import { RowActions } from "@/components/RowActions"
import { Badge } from "@/components/ui/badge"
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from "@/components/ui/empty"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group"
import { Kbd } from "@/components/ui/kbd"
import { toast } from "@/components/ui/toast"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { CommandPalette } from "@/components/CommandPalette"
import { Preferences, type SettingsPage } from "@/components/Preferences"
import { useAppearance } from "@/lib/appearance"
import type { Runtime } from "@/lib/runtime"
import { useUpdates } from "@/components/UpdateControl"
import { Command as CommandIcon, Settings } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { ProxyForm } from "@/components/ProxyForm"
import { RuleForm, RuleList, RuleChange, AppRulesEditor } from "@/components/RuleList"
import {
  launchApplication, updateShortcuts, type ShortcutEdit, address, groupRules, mergeApplications, scanApplications, pickApplications, splitSelections, problem, newest, watchConfig, saveEdit, retryCleanup, retryCredentials,
  type CredentialStatus, type Confirmation, type Edit, type ProxyConfig, type Rule, type Selection, type Snapshot,
} from "@/lib/proxy"

type Editor =
  | { type: "shortcut"; selections: Selection[] }
  | { type: "proxy"; proxy?: ProxyConfig; credential?: CredentialStatus }
  | { type: "rule"; proxyId?: string; selections?: Selection[] }
  | { type: "appRules"; appKey: string }
  | { type: "delete"; edit: Edit; title: string }

function GettingStarted({ rules, hasProxy, action, open }: {
  rules: boolean; hasProxy: boolean; action: string; open: () => void
}) {
  return <Empty className="gap-5 py-6">
    <EmptyHeader>
      <div className="route-art" aria-hidden>
        <svg viewBox="0 0 360 138" fill="none" stroke="currentColor" strokeWidth="1.6">
          <path d="M76 39h22c27 0 18 30 46 30h72c28 0 19-30 46-30h20M76 99h22c27 0 18-30 46-30m72 0c28 0 19 30 46 30h20" />
          <g fill="currentColor" stroke="none">
            <circle cx="116" cy="46" r="3"/><circle cx="243" cy="92" r="3"/>
          </g>
        </svg>
        <span className="node top-[12%] left-[10%] text-sky-500"><Globe /></span>
        <span className="node bottom-[12%] left-[10%] text-violet-500"><AppWindow /></span>
        <img src="./app-icon.svg" className="absolute w-[19%] rounded-[25%] shadow-lg shadow-blue-600/25" alt="" />
        <span className="node top-[12%] right-[10%]"><Server /></span>
        <span className="node right-[10%] bottom-[12%]"><Server /></span>
      </div>
      <EmptyTitle className="text-xl font-semibold">
        {rules ? (hasProxy ? "为应用指定代理" : "先添加一个代理服务器") : "还没有代理服务器"}
      </EmptyTitle>
      <EmptyDescription>
        {rules && hasProxy ? "可一次选择多个应用，共用同一个代理。" :
          "添加 HTTP 或 SOCKS5 代理，再为应用分配联网路径。"}
      </EmptyDescription>
    </EmptyHeader>
    <Button size="lg" className="px-5" onClick={open}><Plus />{action}</Button>
  </Empty>
}

function setNotice(title: string, type = "success") {
  if (!title) return toast.close()
  toast.add({ title, type })
}

export function Workspace({ preview, native, runtime }: { preview: boolean; native?: boolean; runtime?: Runtime }) {
  const appearance = useAppearance()
  const info = runtime?.state === "ready" ? runtime.info : undefined
  const updates = useUpdates(!!info?.updates, info?.version ?? "", !!info?.install_supported)
  const [settings, setSettings] = useState<SettingsPage>()
  const [command, setCommand] = useState(false)
  const [config, setConfig] = useState<Snapshot | undefined>(
    preview ? { revision: 0, proxies: [], rules: [] } : undefined,
  )
  const passwordRef = useRef<HTMLInputElement>(null)
  const [failure, setFailure] = useState("")
  const [tab, setTab] = useState<"rules" | "proxies" | "shortcuts">("shortcuts")
  const [editor, setEditor] = useState<Editor & { revision: number }>()
  const [pending, setPending] = useState<{ edit: Edit; prompt: Confirmation; revision: number }>()
  const [launchChoice, setLaunchChoice] = useState<{ key: string; app: Rule["app"]; rules: Rule[] }>()
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  const [reload, setReload] = useState(0)
  const [query, setQuery] = useState("")
  const searchRef = useRef<HTMLInputElement>(null)
  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (!(event.ctrlKey || event.metaKey) || event.isComposing || !searchRef.current) return
      if (document.querySelector('[data-slot="dialog-content"]')) return
      switch (event.key.toLowerCase()) {
        case "k": setCommand(true); break
        case ",": setSettings("general"); break
        case "f": searchRef.current.focus(); searchRef.current.select(); break
        default: return
      }
      event.preventDefault()
    }
    window.addEventListener("keydown", shortcut)
    return () => window.removeEventListener("keydown", shortcut)
  }, [])
  // Warm the desktop list while the proxy is being configured.
  const ready = !!config
  useEffect(() => {
    if (native && ready && !preview) void scanApplications()
  }, [native, ready, preview])
  const locked = !!config?.protectionLost?.cleanupPending
  useEffect(() => {
    if (!locked) return
    setEditor(undefined)
    setPending(undefined)
    setLaunchChoice(undefined)
    setNotice("")
    setError("")
  }, [locked])

  useEffect(() => {
    if (preview) return
    setFailure("")
    return watchConfig(data => setConfig(current => newest(current, data)), message => {
      setFailure(message)
      setPending(undefined)
      setEditor(undefined)
      setConfig(undefined)
      setError("")
    })
  }, [preview, reload])

  async function chooseFiles() {
    if (busy || preview || (editor?.type !== "rule" && editor?.type !== "shortcut") || !config) return
    setBusy(true)
    try {
      const items = await pickApplications(true)
      if (!items.length) return
      if (editor.type === "shortcut") {
        const used = new Set(config.shortcuts?.map(p => p.app.appKey))
        const selected = items.filter(item => !used.has(item.app.appKey))
        setError(selected.length === items.length ? "" : "已跳过快速启动中的应用。")
        setEditor({ ...editor, selections: mergeApplications(editor.selections, selected) })
        return
      }
      const proxyId = editor.proxyId ?? config.proxies[0]?.id
      const { fresh, duplicates } = splitSelections(items, config.rules, proxyId)
      setError(duplicates.length ? "已跳过已关联此代理的应用 " + duplicates.map(r => r.app.location).join("、") : "")
      if (fresh.length) {
        const selections = mergeApplications(editor.selections ?? [], fresh)
        setEditor(current => current === editor ? { ...editor, selections } : current)
      }
    } catch (e) {
      setError(problem(e))
    } finally { setBusy(false) }
  }

  if (failure) return <div className="m-auto grid justify-items-center gap-4 p-8 text-sm" role="alert">
    <CircleAlert />{failure}<Button variant="outline" onClick={() => setReload(v => v + 1)}><RefreshCw />重试</Button>
  </div>
  if (!config) return <p role="status" className="m-auto text-sm">正在读取本机配置…</p>

  const loss = config.protectionLost
  async function retryRelease(credentials = false) {
    if (preview || busy) return
    setBusy(true)
    setNotice("")
    try {
      const next = await (credentials ? retryCredentials() : retryCleanup())
      setConfig(current => newest(current, next))
    } catch (e) {
      setNotice(problem(e), "error")
    } finally { setBusy(false) }
  }

  const rules = tab === "rules"
  const hasProxy = config.proxies.length > 0
  const isEmpty = (config[tab]?.length ?? 0) === 0
  const term = query.trim().toLowerCase()
  const groups = groupRules(config.rules)
  const proxyById = new Map(config.proxies.map(p => [p.id, p]))
  const matches = (...fields: string[]) => fields.some(value => value.toLowerCase().includes(term))
  const proxies = term ? config.proxies.filter(p => matches(p.name, p.kind, address(p))) : config.proxies
  const usage = new Map<string, number>()
  if (!rules) for (const rule of config.rules) usage.set(rule.proxyId, (usage.get(rule.proxyId) ?? 0) + 1)
  const hits = new Map<string, string>()
  const matchedGroups = term ? groups.flatMap(group => {
    const appHit = matches(group.app.displayName, group.app.location)
    const proxyHit = group.rules.find(rule => {
      const proxy = proxyById.get(rule.proxyId)
      return proxy ? matches(proxy.name, proxy.kind, address(proxy)) : false
    })
    if (!appHit && !proxyHit) return []
    if (!appHit && proxyHit && proxyHit.id !== group.selected.id) {
      hits.set(group.appKey, proxyById.get(proxyHit.proxyId)?.name ?? "代理")
    }
    return [group]
  }) : groups
  const filtered = matchedGroups.flatMap(group => group.rules)
  const noResults = !(rules ? filtered : proxies).length
  const action = rules && hasProxy ? "添加规则" : "添加代理"
  const open = () => setEditor({ revision: config.revision, type: rules && hasProxy ? "rule" : "proxy" })
  const close = () => { setEditor(undefined); setPending(undefined); setError("") }
  const addingRules = editor?.type === "rule" && !pending
  const picking = addingRules || editor?.type === "shortcut"
  const title = editor?.type === "shortcut" ? "添加到快速启动" : pending ? "确认变更" : editor?.type === "proxy"
    ? (editor.proxy ? "编辑代理" : "添加代理") : editor?.type === "rule"
      ? "添加规则" : editor?.type === "appRules" ? "编辑规则" : "确认删除"

  async function reselectApp(appKey: string) {
    if (busy || preview || !config) return
    try {
      const items = await pickApplications(false)
      if (!items.length) return
      const group = groupRules(config.rules).find(item => item.appKey === appKey)
      if (!group) return
      const target = group.selected
      const edit: Edit = { command: "save_rule", request: {
        id: target.id, selectionIds: [items[0].selectionId], proxyId: target.proxyId, onFailure: target.onFailure,
      } }
      setBusy(true)
      setError("")
      try {
        const next = await saveEdit(edit, config.revision)
        setConfig(current => newest(current, next))
        const moved = next.rules.find(rule => rule.id === target.id)
        if (moved) setEditor(current => current?.type === "appRules" ? { ...current, appKey: moved.app.appKey } : current)
        setNotice("已保存。")
      } catch (e) {
        const issue = e as Confirmation & { code?: string }
        if (issue?.code === "confirmationRequired") setPending({ edit, prompt: issue, revision: config.revision })
        else setError(problem(e, config))
      } finally { setBusy(false) }
    } catch (e) { setError(problem(e)) }
  }

  const launchWith = async (key: string, ruleId?: string) => {
    if (preview || busy) return
    setBusy(true)
    setNotice("")
    try {
      const { message, warning } = await launchApplication(config.revision, key, ruleId)
      setNotice(message, warning ? "warning" : "success")
    } catch (e) { setNotice(problem(e, config), "error") }
    finally { setBusy(false) }
  }

  const launch = (key: string, ruleId?: string) => {
    if (preview || busy) return
    if (ruleId) {
      void launchWith(key, ruleId)
      return
    }
    const group = groups.find(item => item.appKey === key)
    if (group && group.rules.length > 1) {
      setLaunchChoice({ key, app: group.app, rules: group.rules })
      return
    }
    void launchWith(key)
  }

  const customize = async (change: ShortcutEdit) => {
    if (preview || busy) return
    setBusy(true)
    try {
      const next = await updateShortcuts(editor?.revision ?? config.revision, change)
      setConfig(current => newest(current, next))
      setNotice(change.kind === "remove" ? "已从快速启动移除。" : "已添加到快速启动。")
      close()
    } catch (e) {
      if (editor) setError(problem(e, config))
      else setNotice(problem(e, config), "error")
    } finally { setBusy(false) }
  }

  const submit = async (edit: Edit, confirmation?: string) => {
    if (preview || busy) return
    setBusy(true)
    setError("")
    const revision = pending?.revision ?? (editor?.type === "appRules" ? config.revision : editor?.revision ?? config.revision)
    try {
      if (revision !== config.revision) throw { code: "staleRevision" }
      const next = await saveEdit(edit, revision, confirmation, passwordRef.current?.value)
      setConfig(current => newest(current, next))
      const keep = editor?.type === "appRules" && (edit.command === "save_rule" || edit.command === "select_rule")
      if (keep) {
        setNotice("已保存。")
        setError("")
        setPending(undefined)
        if (edit.command === "save_rule" && edit.request.id) {
          const moved = next.rules.find(rule => rule.id === edit.request.id)
          if (moved) setEditor(current => current?.type === "appRules" ? { ...current, appKey: moved.app.appKey } : current)
        }
        if (edit.command === "save_rule") setTab("rules")
        return
      }
      if (edit.command !== "save_rule" || edit.request.id) setNotice(edit.command.startsWith("delete") ? "已删除。" : "已保存。")
      if (edit.command === "save_proxy" && !edit.request.id) setQuery("")
      if (edit.command === "save_rule") {
        setTab("rules")
        if (!edit.request.id) setQuery("")
        if (!edit.request.id) setNotice(`已保存 ${edit.request.selectionIds.length} 条规则。点击启动按钮即可按规则打开应用。`)
      }
      close()
    } catch (e) {
      const issue = e as Confirmation & { code?: string; selectionId?: string }
      if (issue?.code === "confirmationRequired") {
        setPending({ edit, prompt: issue, revision })
        if (confirmation) setError("受影响的应用或运行实例已变化，请重新核对后确认。")
      } else {
        setPending(undefined)
        setError(problem(e, config))
        if (issue?.code === "credentialRequired" && (edit.command === "set_rule_enabled" || edit.command === "select_rule")) {
          const target = config.rules.find(rule => rule.id === edit.request.id)
          const proxy = config.proxies.find(p => p.id === target?.proxyId)
          if (proxy) setEditor({ revision: config.revision, type: "proxy", proxy, credential: config.credentials?.[proxy.id] })
        }
        if (issue?.code === "missingSelection" && editor?.type === "rule") {
          const stale = editor.selections?.find(s => s.selectionId === issue.selectionId)
          if (stale) {
            setError(stale.app.location + " 已失效。此次未保存任何规则，请核对其余选择后重试。")
            setEditor({ ...editor, selections: editor.selections?.filter(item => item !== stale) })
            void scanApplications({ kind: "refresh" })
          }
        }
        if (edit.command === "set_rule_enabled" || edit.command === "select_rule") setNotice(problem(e, config), "error")
        if (["staleRevision", "rolledBack", "applyFailed"].includes(issue?.code ?? "")) {
          close()
          setNotice(problem(e), "error")
          setConfig(undefined)
          setReload(v => v + 1)
        }
      }
    } finally { setBusy(false) }
  }

  function navigate(key: typeof tab) {
    setTab(key)
    setQuery("")
  }
  function add(type: "shortcut" | "rule" | "proxy") {
    if (!config || busy || locked) return
    navigate(type === "shortcut" ? "shortcuts" : type === "rule" ? "rules" : "proxies")
    const revision = config.revision
    setEditor(type === "shortcut" ? { type, revision, selections: [] } : { type, revision })
  }
  const update = info?.updates ? () => { setSettings(undefined); updates.show() } : undefined
  const editingGroup = editor?.type === "appRules" ? groups.find(group => group.appKey === editor.appKey) : undefined

  return (
    <main className="mx-auto flex min-h-0 w-full max-w-7xl flex-1 flex-col gap-2 px-3 pt-2 sm:px-5 sm:pt-3">
      {loss && <div className="flex items-center gap-3 rounded-lg bg-destructive/10 px-4 py-3 text-sm text-destructive">
          <CircleAlert className="size-4 shrink-0" />
          <p role="alert" className="flex-1">
            {loss.reason === "componentLost" ? "执行组件已失联。" : loss.reason === "attributionUnavailable" ? "无法确认应用的网络请求来源。" : "无法确认实际生效的规则。"}
            {locked ? "可能还有规则或监听未释放，应用可能直接联网。" : "已完成清理。请在系统能力恢复后重新启用受影响的规则。"}
          </p>
          {locked && <Button variant="outline" size="sm" disabled={busy} onClick={() => retryRelease()}><RefreshCw />重试清理</Button>}
      </div>}
      {config.credentialCleanupPending && <div className="flex items-center gap-2 text-xs text-destructive" role="alert">
        <p className="flex-1">旧密码尚未从本机凭据库清除，已停止使用。请解锁凭据库后重试。</p>
        <Button variant="outline" disabled={busy || locked} onClick={() => retryRelease(true)}>重试清除</Button>
      </div>}
      <Tabs value={tab} onValueChange={key => {
        if (key === "rules" || key === "proxies" || key === "shortcuts") navigate(key)
      }} className="min-h-36 flex-1 gap-0">
        <div className="workspace-toolbar">
          <TabsList aria-label="配置分类">
            {(["shortcuts", "rules", "proxies"] as const).map(key => {
              const Icon = key === "rules" ? AppWindow : key === "proxies" ? Server : LayoutGrid
              return <TabsTrigger key={key} value={key} aria-label={key === "rules" ? "应用规则" : key === "proxies" ? "代理服务器" : "快速启动"}>
                <Icon />{key === "rules" ? "应用规则" : key === "proxies" ? "代理服务器" : "快速启动"}
                <span className="tab-count">{config[key]?.length ?? 0}</span>
              </TabsTrigger>
            })}
          </TabsList>
          <InputGroup className="ml-auto min-w-0 flex-1 rounded-xl bg-card shadow-none sm:max-w-64">
            <InputGroupAddon><Search /></InputGroupAddon>
            <InputGroupInput ref={searchRef} aria-keyshortcuts="Control+f Meta+f"
              aria-label={rules ? "查找规则" : tab === "shortcuts" ? "查找快捷应用" : "查找代理"} value={query}
              onChange={e => setQuery(e.target.value)} onKeyDown={e => { if (e.key === "Escape") setQuery("") }}
              placeholder={tab === "proxies" ? "搜索代理" : "搜索应用或代理"} />
            {query && <InputGroupAddon align="inline-end">
              <Button size="icon-xs" variant="ghost" aria-label="清除筛选" onClick={() => {
                setQuery("")
                searchRef.current?.focus()
              }}><X /></Button>
            </InputGroupAddon>}
          </InputGroup>
          {!isEmpty && tab !== "shortcuts" && <Button disabled={locked || busy} onClick={open}><Plus />{action}</Button>}
          <Button variant="ghost" className="gap-1.5 px-2" aria-label="命令面板" title="命令面板 (Ctrl / ⌘ K)"
            aria-keyshortcuts="Control+k Meta+k" onClick={() => setCommand(true)}>
            <CommandIcon /><Kbd className="hidden min-[960px]:inline-flex">{info?.platform === "macOS" ? "⌘" : "Ctrl"} K</Kbd>
          </Button>
          <Button variant="ghost" size="icon" aria-label="设置" title="设置 (Ctrl / ⌘ ,)" onClick={() => setSettings("general")}><Settings /></Button>
        </div>
        <TabsContent key={tab} value={tab} className="flex min-h-0 flex-col overflow-y-auto rounded-2xl border bg-card shadow-xs">
          {tab === "shortcuts" ? <Launchpad config={config} term={term} busy={busy || preview || locked} onLaunch={launch}
            onAdd={() => setEditor({ type: "shortcut", revision: config.revision, selections: [] })}
            onRemove={key => customize({ kind: "remove", key })} /> : <fieldset disabled={locked} className={noResults ? "my-auto min-w-0" : "min-w-0"}>
            <h1 className="sr-only">{rules ? "应用规则" : "代理服务器"}</h1>
            {isEmpty ? <GettingStarted rules={rules} hasProxy={hasProxy} action={action} open={open} /> :
              noResults ? <Empty>
                <Search className="size-7 text-muted-foreground" />
                <p role="status">没有匹配的{rules ? "规则" : "代理"}</p>
                <Button variant="outline" size="sm" onClick={() => { setQuery(""); searchRef.current?.focus() }}>清除筛选</Button>
              </Empty> :
              rules ? <RuleList config={{ ...config, rules: filtered }} busy={busy} hints={hits}
                onLaunch={launch} onPin={(rule, pinned) => {
                  if (!pinned) {
                    void customize({ kind: "pin", ruleId: rule.id })
                    return
                  }
                  const shortcut = config.shortcuts?.find(pin => pin.ruleId === rule.id)
                    ?? config.shortcuts?.find(pin => !pin.ruleId && pin.app.appKey === rule.app.appKey)
                  if (shortcut) void customize({ kind: "remove", key: shortcut.ruleId ?? shortcut.app.appKey })
                }}
                onToggle={(id, enabled) => submit({ command: "set_rule_enabled", request: { id, enabled } })}
                onSelect={rule => submit({ command: "select_rule", request: { id: rule.id } })}
                onEdit={rule => setEditor({ revision: config.revision, type: "appRules", appKey: rule.app.appKey })}
                onDelete={rule => setEditor({ revision: config.revision, type: "delete", title: rule.app.displayName, edit: { command: "delete_rule", request: { id:rule.id } } })} />
              : <ul className="divide-y">{proxies.map(p => (
                <li key={p.id} className="flex items-center gap-2 px-3 py-3 hover:bg-muted/60 sm:gap-3 sm:px-5">
                  <div className="tile bg-primary/8 text-primary"><Server /></div>
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <strong className="truncate text-sm font-medium" title={p.name}>{p.name}</strong>
                      <Badge variant="secondary" className="rounded-md text-[11px]">{p.kind.toUpperCase()}</Badge>
                      {p.auth.mode === "password" && <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
                        <KeyRound aria-label="需要登录" className="size-3.5" />
                        {(config.credentials?.[p.id]?.needsPassword ? "缺少密码" : config.credentials?.[p.id]?.remember ? "已记住" : "仅本次")}
                      </span>}
                    </div>
                    <p className="mt-1 truncate font-mono text-xs text-muted-foreground" title={address(p)}>{address(p)}</p>
                  </div>
                  <span className="text-xs text-muted-foreground">{usage.get(p.id) ?? 0} 条规则</span>
                  <Button size="sm" variant="outline" aria-label={"为 " + p.name + " 添加规则"} disabled={busy}
                    onClick={() => setEditor({ revision: config.revision, type: "rule", proxyId: p.id })}><Plus />添加规则</Button>
                  <RowActions label={"代理 " + p.name} busy={busy}
                    onEdit={() => setEditor({ revision: config.revision, type: "proxy", proxy: p, credential: config.credentials?.[p.id] })}
                    onDelete={() => setEditor({ revision: config.revision, type: "delete", title: p.name,
                      edit: { command: "delete_proxy", request: { id: p.id } } })} />
                </li>
              ))}</ul>}
          </fieldset>}
        </TabsContent>
      </Tabs>
      <footer className="flex items-center gap-2 pb-2 text-xs leading-5 text-muted-foreground">
        <Info className="size-3.5 shrink-0" />
        <p>{preview ? "浏览器预览 · 无法保存配置或启用代理" : loss ? "请检查受影响的规则，应用可能直接联网。" :
          !config.canEnable && config.generation == null ? "仅通过本工具启动时传入代理。普通应用需支持代理环境变量。" :
          "仅在规则已生效且执行组件正常时提供保护。"}</p>
        <div className="ml-auto flex shrink-0 items-center gap-1">
          {info && <Button variant="ghost" size="sm" className="h-7 rounded-full p-0" aria-label={"关于应用 v" + info.version} onClick={() => setSettings("about")}>
            <Badge variant="outline" className="h-6 bg-card/80 font-mono text-muted-foreground">v{info.version}</Badge>
          </Button>}
          {updates.button}
        </div>
      </footer>
      {settings && <Preferences page={settings} runtime={runtime} appearance={appearance} update={update} close={() => setSettings(undefined)} />}
      {updates.dialog}
      {command && <CommandPalette config={config} close={() => setCommand(false)} navigate={navigate}
        settings={setSettings} update={update} add={busy || locked ? undefined : add} launch={preview || busy || locked ? undefined : launch} />}
      {launchChoice && !locked && <Dialog open onOpenChange={value => { if (!value && !busy) setLaunchChoice(undefined) }}>
        <DialogContent showCloseButton={!busy} className="grid-rows-[auto_minmax(0,1fr)_auto] overflow-hidden p-5 sm:max-w-md">
          <DialogHeader>
            <DialogTitle>选择启动使用的代理</DialogTitle>
            <DialogDescription>{launchChoice.app.displayName} 配置了多个代理，请选择本次启动使用的代理。选择不会改变默认规则。</DialogDescription>
          </DialogHeader>
          <div className="-mx-5 my-1 grid min-h-0 gap-2 overflow-y-auto px-5 py-1">
            <LaunchChooser rules={launchChoice.rules} proxies={config.proxies} busy={busy} onChoose={ruleId => {
              const choice = launchChoice
              setLaunchChoice(undefined)
              void launchWith(choice.key, ruleId)
            }} />
          </div>
          <DialogFooter className="-mx-5 -mb-5 flex-row justify-end border-t bg-popover px-5 py-3">
            <Button variant="outline" disabled={busy} onClick={() => setLaunchChoice(undefined)}>取消</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>}
      {(editor || pending) && !locked && <Dialog open onOpenChange={value => { if (!value && !busy) close() }}>
        <DialogContent showCloseButton={!busy}
          initialFocus={picking ? () => document.querySelector<HTMLInputElement>('[data-slot="dialog-content"] input[type="search"]') : undefined}
          className={`max-h-[calc(100dvh-2rem)] grid-rows-[auto_minmax(0,1fr)_auto] overflow-hidden p-5 ${picking ? "max-md:gap-2 sm:max-w-[min(54rem,calc(100vw-2rem))]" : editor?.type === "appRules" ? "sm:max-w-lg" : "sm:max-w-md"}`}>
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription className={picking ? "max-md:sr-only" : undefined}>{pending ? "以下应用将受影响，请核对后确认。" :
              editor?.type === "delete" ? "移除后将无法恢复此配置。" : editor?.type === "appRules" ? "管理该应用的代理条目，切换后从当前规则启动或生效。" :
                preview ? "浏览器预览不保存配置。" : config.effective?.length ? "变更生效后仅影响新连接。" : "从本工具启动时应用规则，外部启动保持原设置。"}</DialogDescription>
          </DialogHeader>
          <div className="-mx-5 -my-1 grid min-h-0 gap-3 overflow-y-auto px-5 py-1">
            {pending && <div className="space-y-2">
              <ul aria-label="变更影响范围" className="max-h-40 space-y-1 overflow-y-auto text-sm">
                {pending.prompt.affected.map(path => <li key={path} className="break-all">{path}</li>)}
              </ul>
              <RuleChange config={config} edit={pending.edit} />
              {pending.edit.command === "set_rule_enabled" && <p className="text-sm leading-6">
                {pending.edit.request.enabled
                  ? "启用后，本程序及继承规则的子进程的新连接会使用指定代理。系统可能要求授权，并按需在本机临时监听转发连接。停用最后一条规则后停止接收，已有连接结束后释放。"
                  : "停用后，新连接将重新匹配上级规则，没有上级规则时恢复原路径。"}
              </p>}
              {pending.edit.command === "select_rule" && <p className="text-sm leading-6">
                确认后该应用的新连接将使用所选代理与故障策略，已有连接继续使用原路径。
              </p>}
              {pending.prompt.mayRestore && <p className="text-destructive">恢复原路径可能直接联网。</p>}
            </div>}
            <div hidden={!!pending} className="min-w-0">
              {editor?.type === "proxy" && <ProxyForm proxy={editor.proxy} onSubmit={submit} canLogin={!preview} native={native}
                credential={editor.credential} vaultAvailable={config.vaultAvailable} passwordRef={passwordRef} />}
              {editor?.type === "shortcut" && <ApplicationPicker selected={editor.selections} rules={config.shortcuts ?? []}
                disabled={busy || preview} preview={preview} onPick={chooseFiles}
                onChange={selections => { setEditor({ ...editor, selections }); setError("") }} />}
              {editor?.type === "rule" && <RuleForm initialProxyId={editor.proxyId} selections={editor.selections}
                config={config} onSubmit={submit} onPick={chooseFiles} disabled={busy || preview}
                onProxyChange={proxyId => setEditor(current => current?.type === "rule" ? { ...current, proxyId } : current)}
                preview={preview} onChange={selections => { setEditor({ ...editor, selections }); setError("") }} />}
              {editor?.type === "appRules" && editingGroup && <AppRulesEditor group={editingGroup} config={config} busy={busy} preview={preview}
                onSave={(rule, proxyId, onFailure) => submit({ command: "save_rule", request: { id: rule.id, selectionIds: [], proxyId, onFailure } })}
                onSelect={rule => submit({ command: "select_rule", request: { id: rule.id } })}
                onDelete={rule => setEditor({ revision: config.revision, type: "delete", title: rule.app.displayName, edit: { command: "delete_rule", request: { id: rule.id } } })}
                onAdd={(proxyId, onFailure) => submit({ command: "save_rule", request: { selectionIds: [], appKey: editor.appKey, proxyId, onFailure } })}
                onReselect={() => reselectApp(editor.appKey)} />}
              {editor?.type === "delete" && <p className="break-all">{editor.title}</p>}
            </div>
            {error && <Alert variant="destructive"><CircleAlert /><AlertDescription className="break-all">{error}</AlertDescription></Alert>}
          </div>
          <DialogFooter className="-mx-5 -mb-5 flex-row justify-end border-t bg-popover px-5 py-3 [&_button]:min-w-16">
            <Button variant="outline" disabled={busy} onClick={() => {
              if (passwordRef.current) passwordRef.current.value = ""
              if (pending && editor) { setPending(undefined); setError("") }
              else close()
            }}>{pending && editor ? "返回" : "取消"}</Button>
            {pending ? <Button disabled={busy} onClick={() => submit(pending.edit,pending.prompt.confirmation)}><Check />确认变更</Button>
              : editor?.type === "delete" ? <Button variant="destructive" disabled={busy} onClick={() => submit(editor.edit)}>删除</Button>
              : editor?.type === "shortcut" ? <Button disabled={preview || busy || !editor.selections.length}
                onClick={() => customize({ kind: "add", selectionIds: editor.selections.map(s => s.selectionId) })}>添加所选应用</Button>
              : editor?.type === "appRules" ? null
              : <Button form="edit" type="submit" disabled={preview || busy || (editor?.type === "rule" && !editor.selections?.length)}>{busy ? "请稍候…" : editor?.type === "rule" && (editor.selections?.length ?? 0) > 1 ? `保存 ${editor.selections?.length} 条规则` : "保存"}</Button>}
          </DialogFooter>
        </DialogContent>
      </Dialog>}
    </main>
  )
}
