import { useEffect, useState } from "react"
import { AppWindow, ArrowRight, Check, CircleAlert, FolderInput, KeyRound, Network, Pencil, Plus, RefreshCw, Server, ShieldOff, Trash2 } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { ProxyForm } from "@/components/ProxyForm"
import { RuleForm, RuleList } from "@/components/RuleList"
import {
  address, onApplicationDrop, pickApplications, splitSelections, problem, newest, watchConfig, saveEdit,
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
        {rules && hasProxy ? "多选或拖入应用程序，统一设置代理和故障策略。" :
          "添加 HTTP 或 SOCKS5 代理，再为不同应用分别指定联网路径。"}
      </p>
      <Button className="mt-5 px-4" size="lg" onClick={open}><Plus />{action}</Button>
    </div>
  )
}

export function Workspace({ preview }: { preview: boolean }) {
  const [config, setConfig] = useState<Snapshot | undefined>(
    preview ? { revision: 0, proxies: [], rules: [] } : undefined,
  )
  const [failure, setFailure] = useState("")
  const [tab, setTab] = useState<"rules" | "proxies">("rules")
  const [editor, setEditor] = useState<Editor>()
  const [pending, setPending] = useState<{ edit: Edit; prompt: Confirmation }>()
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  const [reload, setReload] = useState(0)
  const [notice, setNotice] = useState("")

  useEffect(() => {
    if (preview) return
    setFailure("")
    return watchConfig(data => setConfig(current => newest(current, data)), setFailure)
  }, [preview, reload])

  function acceptFiles(items: Selection[] | null) {
    if (!config || (editor && editor.type !== "rule")) return
    if (!config.proxies.length) {
      setNotice("请先添加一个代理，再选择应用程序。")
      return
    }
    const report = editor ? setError : setNotice
    if (!items?.length) {
      report("有文件无法识别。请选择有效的程序文件，不能使用快捷方式。")
      return
    }
    setNotice("")
    const rule = editor?.rule
    const { fresh, duplicates } = splitSelections(items, config.rules.filter(r => r.id !== rule?.id))
    if (rule && (items.length !== 1 || duplicates.length)) {
      setError("编辑时只能选择一个尚未关联其他规则的程序。请重新选择。")
      setEditor({ type: "rule", rule })
      return
    }
    if (!fresh.length && duplicates.length === 1) {
      setEditor({ type: "rule", rule: duplicates[0] })
      setError("该应用已有规则，已打开原规则。")
      return
    }
    setError(duplicates.length ? "以下应用已有规则，已跳过 " +
      duplicates.map(r => r.app.location).join("、") : "")
    setEditor({ type: "rule", rule, selections: fresh })
  }

  async function chooseFiles() {
    if (busy || preview || editor?.type !== "rule") return
    setBusy(true)
    try {
      const items = await pickApplications(!editor.rule)
      if (items.length) acceptFiles(items)
    } catch (e) {
      setError(problem(e))
    } finally { setBusy(false) }
  }

  useEffect(() => {
    if (preview || !config || busy || pending || (editor && editor.type !== "rule")) return
    let active = true
    const registration = onApplicationDrop(items => { if (active) acceptFiles(items) })
    registration.catch(() => { if (active) setNotice("无法接收拖入的文件，请使用选择应用按钮。") })
    return () => {
      active = false
      void registration.then(stop => stop()).catch(() => {})
    }
  }, [preview, config, busy, pending, editor])

  if (failure) return <div className="m-auto grid justify-items-center gap-4 p-8 text-sm" role="alert">
    <CircleAlert />{failure}<Button variant="outline" onClick={() => setReload(v => v + 1)}><RefreshCw />重试</Button>
  </div>
  if (!config) return <p role="status" className="m-auto text-sm">正在读取本机配置…</p>

  const rules = tab === "rules"
  const hasProxy = config.proxies.length > 0
  const isEmpty = config[tab].length === 0
  const action = rules && hasProxy ? "添加规则" : "添加代理"
  const open = () => setEditor({ type: rules && hasProxy ? "rule" : "proxy" })
  const close = () => { setEditor(undefined); setPending(undefined); setError("") }
  const title = pending ? "确认变更" : editor?.type === "proxy"
    ? (editor.proxy ? "编辑代理" : "添加代理") : editor?.type === "rule"
      ? (editor.rule ? "编辑规则" : "添加规则") : "确认删除"

  const submit = async (edit: Edit, confirmation?: string) => {
    if (preview || busy) return
    setBusy(true)
    setError("")
    try {
      const next = await saveEdit(edit, config.revision, confirmation)
      setConfig(current => newest(current, next))
      setNotice("")
      if (edit.command === "save_proxy" && !edit.request.id) setTab("proxies")
      if (edit.command === "save_rule") {
        setTab("rules")
        if (!edit.request.id) setNotice(`已保存 ${edit.request.selectionIds.length} 条规则，均未启用。`)
      }
      close()
    } catch (e) {
      const issue = e as Confirmation & { code?: string }
      if (issue?.code === "confirmationRequired") setPending({ edit, prompt: issue })
      else {
        setPending(undefined)
        setError(problem(e, config))
        if (issue?.code === "staleRevision") {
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
              onClick={() => { setTab(key); setNotice("") }}>
              <Icon />{key === "rules" ? "应用规则" : "代理服务器"}
              <span className="text-xs tabular-nums">{config[key].length}</span>
            </Button>
          })}
        </div>
        {!isEmpty && <Button className="ml-auto" size="lg" onClick={open}><Plus />{action}</Button>}
      </div>
      <div className="flex items-center gap-2 rounded-lg bg-primary/6 px-3 py-2.5 text-xs leading-5 text-foreground">
        <ShieldOff className="size-4 shrink-0 text-primary" />
        <p>{preview ? "浏览器预览 · 仅可查看表单，无法保存配置或启用代理。" : "仅配置模式 · 规则保存在本机，尚未接入系统代理组件，应用仍按原路径联网。"}</p>
      </div>
      {notice && <p role="status" className="text-sm text-muted-foreground">{notice}</p>}
      <section className="flex flex-1 flex-col overflow-hidden rounded-2xl border bg-card shadow-xs">
        <div className="flex items-center justify-between gap-2 border-b px-5 py-4">
          <h1 className="font-semibold">{rules ? "应用规则" : "代理服务器"}</h1>
          {rules && hasProxy && !preview && <span className="flex items-center gap-1.5 text-xs text-muted-foreground"><FolderInput className="size-4" />支持多选和批量拖入</span>}
          {!rules && hasProxy && <Button variant="ghost" size="sm" className="text-primary" onClick={() => setEditor({ type:"rule" })}>添加规则<ArrowRight /></Button>}
        </div>
        {isEmpty ? <Empty rules={rules} hasProxy={hasProxy} action={action} open={open} /> :
          rules ? <RuleList config={config} onEdit={rule => setEditor({ type: "rule", rule })}
            onDelete={rule => setEditor({ type: "delete", title: rule.app.displayName, edit: { command: "delete_rule", request: { id:rule.id } } })} />
          : <ul className="divide-y">{config.proxies.map(p => {
            const refs = config.rules.filter(r => r.proxyId === p.id)
            return <li key={p.id} className="flex items-center gap-3 px-5 py-4">
              <div className="tile"><Server /></div>
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <strong className="text-sm font-medium break-all">{p.name}</strong>
                  <span className="rounded bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground">{p.kind.toUpperCase()}</span>
                  {p.auth.mode === "password" && <KeyRound aria-label="需要登录" className="size-3.5" />}
                </div>
                <p className="mt-1 font-mono text-xs break-all text-muted-foreground">{address(p)}</p>
              </div>
              <span className="text-xs text-muted-foreground">{refs.length} 条规则</span>
              <Button variant="ghost" size="icon" aria-label={"编辑代理 " + p.name} onClick={() => setEditor({ type:"proxy",proxy:p })}><Pencil /></Button>
              <Button variant="ghost" size="icon" aria-label={"删除代理 " + p.name} onClick={() => setEditor({ type:"delete", title:p.name,edit:{command:"delete_proxy",request:{id:p.id}} })}><Trash2 /></Button>
            </li>
          })}</ul>}
      </section>
      <Dialog open={!!editor} onOpenChange={value => { if (!value && !busy) close() }}>
        <DialogContent showCloseButton={!busy} className="max-h-[calc(100dvh-2rem)] overflow-y-auto p-5 sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription>{pending ? "以下应用将受影响，请核对后确认。" :
              editor?.type === "delete" ? "移除后将无法恢复此配置。" :
                preview ? "浏览器预览不保存配置。" : "仅保存到本机，不会改变当前联网方式。"}</DialogDescription>
          </DialogHeader>
          {pending && <div className="space-y-2">
            {pending.prompt.affected.map(path => <p key={path} className="break-all">{path}</p>)}
            {pending.prompt.mayRestore && <p className="text-destructive">恢复原路径可能直接联网。</p>}
          </div>}
          <div hidden={!!pending}>
            {editor?.type === "proxy" && <ProxyForm proxy={editor.proxy} onSubmit={submit} />}
            {editor?.type === "rule" && <RuleForm key={editor.rule?.id} rule={editor.rule} selections={editor.selections}
              config={config} onSubmit={submit} onPick={chooseFiles} disabled={busy || preview}
              onRemove={id => setEditor({ ...editor, selections: editor.selections?.filter(s => s.selectionId !== id) })} />}
            {editor?.type === "delete" && <p className="break-all">{editor.title}</p>}
          </div>
          {error && <p role="alert" className="text-sm break-all text-destructive">{error}</p>}
          <DialogFooter className="-mx-5 -mb-5 flex-row justify-end">
            <Button variant="outline" disabled={busy} onClick={() => pending ? setPending(undefined) : close()}>{pending ? "返回" : "取消"}</Button>
            {pending ? <Button disabled={busy} onClick={() => submit(pending.edit,pending.prompt.confirmation)}><Check />确认变更</Button>
              : editor?.type === "delete" ? <Button variant="destructive" disabled={busy} onClick={() => submit(editor.edit)}>删除</Button>
              : <Button form="edit" type="submit" disabled={preview || busy || (editor?.type === "rule" && !editor.selections?.length && !editor.rule)}>{busy ? "请稍候…" : editor?.type === "rule" && (editor.selections?.length ?? 0) > 1 ? `保存 ${editor.selections?.length} 条规则` : "保存"}</Button>}
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </main>
  )
}
