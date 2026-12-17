import { useEffect, useRef, useState } from "react"
import { AppWindow, ArrowRight, Check, CircleAlert, KeyRound, Network, Pencil, Plus, RefreshCw, Search, Server, ShieldOff, Trash2, X } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { ProxyForm } from "@/components/ProxyForm"
import { RuleForm, RuleList, RuleChange } from "@/components/RuleList"
import {
  address, mergeApplications, scanApplications, pickApplications, splitSelections, problem, newest, watchConfig, saveEdit, retryCleanup, retryCredentials,
  type Confirmation, type Edit, type ProxyConfig, type Rule, type Selection, type Snapshot,
} from "@/lib/proxy"

type Editor =
  | { type: "proxy"; proxy?: ProxyConfig }
  | { type: "rule"; rule?: Rule; selections?: Selection[] }
  | { type: "delete"; edit: Edit; title: string }

function Empty({ rules, hasProxy, action, open }: {
  rules: boolean; hasProxy: boolean; action: string; open: () => void
}) {
  const Icon = rules ? AppWindow : Server
  return (
    <div className="empty-state flex flex-1 flex-col items-center justify-center px-6 py-10 text-center">
      <div className="route-art" aria-hidden="true">
        <div className="endpoint"><Icon /></div>
        <div className="dotted-path" />
        <div className="endpoint hub"><Network /></div>
        <div className="dotted-path" />
        <div className="endpoint"><Server /></div>
      </div>
      <h2 className="mt-6 text-lg font-semibold">
        {rules ? (hasProxy ? "为应用指定代理" : "从添加第一个代理开始") : "还没有代理服务器"}
      </h2>
      <p className="mt-2 max-w-sm text-sm leading-6 text-muted-foreground">
        {rules && hasProxy ? "从本机应用列表中多选程序，统一设置代理和故障策略。" :
          "添加 HTTP 或 SOCKS5 代理，再为不同应用分别指定联网路径。"}
      </p>
      <Button className="mt-5 px-4" size="lg" onClick={open}><Plus />{action}</Button>
    </div>
  )
}

export function Workspace({ preview, windows }: { preview: boolean; windows?: boolean }) {
  const [config, setConfig] = useState<Snapshot | undefined>(
    preview ? { revision: 0, proxies: [], rules: [] } : undefined,
  )
  const passwordRef = useRef<HTMLInputElement>(null)
  const [failure, setFailure] = useState("")
  const [tab, setTab] = useState<"rules" | "proxies">("rules")
  const [editor, setEditor] = useState<Editor & { revision: number }>()
  const [pending, setPending] = useState<{ edit: Edit; prompt: Confirmation; revision: number }>()
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  const [reload, setReload] = useState(0)
  const [query, setQuery] = useState("")
  // Warm the Windows list while the proxy is being configured.
  const ready = !!config
  useEffect(() => {
    if (windows && ready && !preview) void scanApplications()
  }, [windows, ready, preview])
  const [notice, setNotice] = useState("")

  const locked = !!config?.protectionLost?.cleanupPending
  useEffect(() => {
    if (!locked) return
    setEditor(undefined)
    setPending(undefined)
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
    if (busy || preview || editor?.type !== "rule" || !config) return
    setBusy(true)
    try {
      const items = await pickApplications(!editor.rule)
      if (!items.length) return
      const { fresh, duplicates } = splitSelections(items, config.rules.filter(r => r.id !== editor.rule?.id))
      setError(duplicates.length ? "已跳过有规则的应用 " + duplicates.map(r => r.app.location).join("、") : "")
      if (fresh.length) {
        const selections = editor.rule ? fresh : mergeApplications(editor.selections ?? [], fresh)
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
      setNotice(problem(e))
    } finally { setBusy(false) }
  }

  const rules = tab === "rules"
  const hasProxy = config.proxies.length > 0
  const isEmpty = config[tab].length === 0
  const term = query.trim().toLowerCase()
  const matches = (...fields: string[]) => fields.some(value => value.toLowerCase().includes(term))
  const proxies = term ? config.proxies.filter(p => matches(p.name, p.kind, address(p))) : config.proxies
  const proxyIds = new Set(proxies.map(p => p.id))
  const filtered = term ? config.rules.filter(rule => matches(rule.app.displayName, rule.app.location) || proxyIds.has(rule.proxyId)) : config.rules
  const action = rules && hasProxy ? "添加规则" : "添加代理"
  const open = () => setEditor({ revision: config.revision, type: rules && hasProxy ? "rule" : "proxy" })
  const close = () => { setEditor(undefined); setPending(undefined); setError("") }
  const addingRules = editor?.type === "rule" && !editor.rule && !pending
  const title = pending ? "确认变更" : editor?.type === "proxy"
    ? (editor.proxy ? "编辑代理" : "添加代理") : editor?.type === "rule"
      ? (editor.rule ? "编辑规则" : "添加规则") : "确认删除"

  const submit = async (edit: Edit, confirmation?: string) => {
    if (preview || busy) return
    setBusy(true)
    setError("")
    const revision = pending?.revision ?? editor?.revision ?? config.revision
    try {
      if (revision !== config.revision) throw { code: "staleRevision" }
      const next = await saveEdit(edit, revision, confirmation, passwordRef.current?.value)
      setConfig(current => newest(current, next))
      setNotice("")
      if (edit.command === "save_proxy" && !edit.request.id) setTab("proxies")
      if (edit.command === "save_rule") {
        setTab("rules")
        if (!edit.request.id) setNotice(`已保存 ${edit.request.selectionIds.length} 条规则，均未启用。`)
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
        if (issue?.code === "credentialRequired" && edit.command === "set_rule_enabled") {
          const target = config.rules.find(rule => rule.id === edit.request.id)
          const proxy = config.proxies.find(p => p.id === target?.proxyId)
          if (proxy) setEditor({ revision: config.revision, type: "proxy", proxy })
        }
        if (issue?.code === "missingSelection" && editor?.type === "rule") {
          const stale = editor.selections?.find(s => s.selectionId === issue.selectionId)
          if (stale) {
            setError(stale.app.location + " 已失效。此次未保存任何规则，请核对其余选择后重试。")
            setEditor({ ...editor, selections: editor.selections?.filter(item => item !== stale) })
            void scanApplications({ kind: "refresh" })
          }
        }
        if (edit.command === "set_rule_enabled") setNotice(problem(e, config))
        if (["staleRevision", "rolledBack", "applyFailed"].includes(issue?.code ?? "")) {
          close()
          setNotice(problem(e))
          setConfig(undefined)
          setReload(v => v + 1)
        }
      }
    } finally { setBusy(false) }
  }

  return (
    <main className="mx-auto flex w-full max-w-5xl flex-1 flex-col gap-4 p-5 sm:px-9 sm:py-6">
      <div className="flex items-center gap-3">
        <div className="flex gap-1 rounded-xl border bg-card p-1" aria-label="配置分类">
          {(["rules", "proxies"] as const).map(key => {
            const Icon = key === "rules" ? AppWindow : Server
            return <Button key={key} variant="ghost" aria-pressed={key === tab}
              className="px-3 text-muted-foreground aria-pressed:bg-primary/10 aria-pressed:text-primary"
              onClick={() => { setTab(key); setNotice(""); setQuery("") }}>
              <Icon />{key === "rules" ? "应用规则" : "代理服务器"}
              <span className="text-xs tabular-nums">{config[key].length}</span>
            </Button>
          })}
        </div>
        {!isEmpty && <Button className="ml-auto" size="lg" disabled={locked} onClick={open}><Plus />{action}</Button>}
      </div>
      <div className="flex items-center gap-2 rounded-lg bg-primary/6 px-3 py-2.5 text-xs leading-5 text-foreground">
        <ShieldOff className="size-4 shrink-0 text-primary" />
        {loss ? <>
          <p role="alert" className="flex-1">
            {loss.reason === "componentLost" ? "执行组件已失联。" : loss.reason === "attributionUnavailable" ? "无法确认应用的网络请求来源。" : "无法确认实际生效的规则。"}
            {locked ? "可能还有规则或监听未释放，应用可能直接联网。" : "已完成清理。请在系统能力恢复后重新启用受影响的规则。"}
          </p>
          {locked && <Button variant="outline" size="sm" disabled={busy} onClick={() => retryRelease()}><RefreshCw />重试清理</Button>}
        </> : <p>{preview ? "浏览器预览 · 仅可查看表单，无法保存配置或启用代理。" :
          !config.canEnable && config.generation == null ? "仅配置模式 · 尚未接入系统代理，应用仍按原路径联网。" :
          "仅在规则已生效且执行组件正常时提供保护。新连接会重新尝试指定的代理。"}</p>}
      </div>
      {config.credentialCleanupPending && <div className="flex items-center gap-2 text-xs text-destructive" role="alert">
        <p className="flex-1">旧密码尚未从本机凭据库清除，已停止使用。请解锁凭据库后重试。</p>
        <Button variant="outline" disabled={busy || locked} onClick={() => retryRelease(true)}>重试清除</Button>
      </div>}
      {notice && <p role="status" className="text-sm text-muted-foreground">{notice}</p>}
      <fieldset disabled={locked} className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-2xl border bg-card shadow-xs">
        <h1 className="sr-only">{rules ? "应用规则" : "代理服务器"}</h1>
        {!isEmpty && <div className="flex items-center gap-2 border-b px-4 py-2">
          <Search aria-hidden className="size-4 shrink-0 text-muted-foreground" />
          <input className="h-8 min-w-0 flex-1 bg-transparent text-sm outline-none focus-visible:underline"
            aria-label={rules ? "查找规则" : "查找代理"} value={query} onChange={e => setQuery(e.target.value)}
            placeholder={rules ? "查找应用、路径或代理" : "查找代理名称、类型或地址"} />
          {query && <button type="button" aria-label="清除筛选" onClick={() => setQuery("")}><X className="size-4" /></button>}
          {!rules && hasProxy && <Button variant="ghost" size="sm" className="text-primary" onClick={() => setEditor({ revision: config.revision, type:"rule" })}>添加规则<ArrowRight /></Button>}
        </div>}
        {isEmpty ? <Empty rules={rules} hasProxy={hasProxy} action={action} open={open} /> :
          !(rules ? filtered : proxies).length ? <p role="status" className="m-auto p-6 text-sm text-muted-foreground">没有匹配的{rules ? "规则" : "代理"}</p> :
          rules ? <RuleList config={{ ...config, rules: filtered }} busy={busy}
            onToggle={(id, enabled) => submit({ command: "set_rule_enabled", request: { id, enabled } })}
            onEdit={rule => setEditor({ revision: config.revision, type: "rule", rule })}
            onDelete={rule => setEditor({ revision: config.revision, type: "delete", title: rule.app.displayName, edit: { command: "delete_rule", request: { id:rule.id } } })} />
          : <ul className="divide-y">{proxies.map(p => {
            const refs = config.rules.filter(r => r.proxyId === p.id)
            return <li key={p.id} className="flex items-center gap-3 px-5 py-4">
              <div className="tile"><Server /></div>
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <strong className="text-sm font-medium break-all">{p.name}</strong>
                  <span className="rounded bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground">{p.kind.toUpperCase()}</span>
                  {p.auth.mode === "password" && <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
                    <KeyRound aria-label="需要登录" className="size-3.5" />
                    {config.canEnable && (config.credentials?.[p.id]?.needsPassword ? "缺少密码" : config.credentials?.[p.id]?.remember ? "已记住" : "仅本次")}
                  </span>}
                </div>
                <p className="mt-1 font-mono text-xs break-all text-muted-foreground">{address(p)}</p>
              </div>
              <span className="text-xs text-muted-foreground">{refs.length} 条规则</span>
              <Button variant="ghost" size="icon" aria-label={"编辑代理 " + p.name} onClick={() => setEditor({ revision: config.revision, type:"proxy",proxy:p })}><Pencil /></Button>
              <Button variant="ghost" size="icon" aria-label={"删除代理 " + p.name} onClick={() => setEditor({ revision: config.revision, type:"delete", title:p.name,edit:{command:"delete_proxy",request:{id:p.id}} })}><Trash2 /></Button>
            </li>
          })}</ul>}
      </fieldset>
      {(editor || pending) && !locked && <Dialog open onOpenChange={value => { if (!value && !busy) close() }}>
        <DialogContent showCloseButton={!busy}
          initialFocus={addingRules ? () => document.querySelector<HTMLInputElement>('#edit input[type="search"]') : undefined}
          className={`max-h-[calc(100dvh-2rem)] overflow-y-auto p-5 ${addingRules ? "max-md:gap-2 sm:max-w-[min(54rem,calc(100vw-2rem))]" : "sm:max-w-md"}`}>
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription className={addingRules ? "max-md:sr-only" : undefined}>{pending ? "以下应用将受影响，请核对后确认。" :
              editor?.type === "delete" ? "移除后将无法恢复此配置。" :
                preview ? "浏览器预览不保存配置。" : config.effective?.length ? "变更生效后仅影响新连接。" : "仅保存到本机，不会改变当前联网方式。"}</DialogDescription>
          </DialogHeader>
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
            {pending.prompt.mayRestore && <p className="text-destructive">恢复原路径可能直接联网。</p>}
          </div>}
          <div hidden={!!pending}>
            {editor?.type === "proxy" && <ProxyForm proxy={editor.proxy} onSubmit={submit} canLogin={!preview && config.canEnable}
              credential={editor.proxy && config.credentials?.[editor.proxy.id]} vaultAvailable={config.vaultAvailable} passwordRef={passwordRef} />}
            {editor?.type === "rule" && <RuleForm key={editor.rule?.id} rule={editor.rule} selections={editor.selections}
              config={config} onSubmit={submit} onPick={chooseFiles} disabled={busy || preview}
              preview={preview} onChange={selections => { setEditor({ ...editor, selections }); setError("") }} />}
            {editor?.type === "delete" && <p className="break-all">{editor.title}</p>}
          </div>
          {error && <p role="alert" className="text-sm break-all text-destructive">{error}</p>}
          <DialogFooter className="sticky -bottom-5 z-10 -mx-5 -mb-5 flex-row justify-end border-t bg-background px-5 py-3">
            <Button variant="outline" disabled={busy} onClick={() => {
              if (passwordRef.current) passwordRef.current.value = ""
              if (pending && editor) { setPending(undefined); setError("") }
              else close()
            }}>{pending && editor ? "返回" : "取消"}</Button>
            {pending ? <Button disabled={busy} onClick={() => submit(pending.edit,pending.prompt.confirmation)}><Check />确认变更</Button>
              : editor?.type === "delete" ? <Button variant="destructive" disabled={busy} onClick={() => submit(editor.edit)}>删除</Button>
              : <Button form="edit" type="submit" disabled={preview || busy || (editor?.type === "rule" && !editor.selections?.length && !editor.rule)}>{busy ? "请稍候…" : editor?.type === "rule" && (editor.selections?.length ?? 0) > 1 ? `保存 ${editor.selections?.length} 条规则` : "保存"}</Button>}
          </DialogFooter>
        </DialogContent>
      </Dialog>}
    </main>
  )
}
