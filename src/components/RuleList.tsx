import { useEffect, useState } from "react"
import { ArrowRight, Ban, FolderOpen, Pencil, Trash2, Undo2 } from "lucide-react"
import { ApplicationPicker, ProgramIcon } from "@/components/ApplicationList"
import { Button } from "@/components/ui/button"
import { address, checkRule, problem, useApplicationCatalog, type Edit, type Effective, type Outcome, type Rule, type Selection, type Snapshot } from "@/lib/proxy"

export function RuleForm({ rule, selections = [], config, onSubmit, onPick, onChange, disabled, preview }: {
  rule?: Rule
  selections?: Selection[]
  config: Snapshot
  onSubmit: (edit: Edit) => void
  onPick: () => void
  onChange: (items: Selection[]) => void
  preview: boolean
  disabled: boolean
}) {
  const [proxyId, setProxyId] = useState(rule?.proxyId ?? config.proxies[0]?.id ?? "")
  const [onFailure, setPolicy] = useState<Rule["onFailure"]>(rule?.onFailure ?? "block")
  const target = selections[0]?.app ?? rule?.app
  const [checkError, setCheckError] = useState("")
  const savedId = !preview && !selections.length ? rule?.id : undefined
  useEffect(() => {
    setCheckError("")
    if (!savedId) return
    let current = true
    checkRule(config.revision, savedId).catch(error => {
      if (current) setCheckError(problem(error))
    })
    return () => { current = false }
  }, [savedId, config.revision])
  return (
    <form id="edit" className={`grid min-w-0 gap-5 ${rule ? "" : "max-md:gap-2 md:grid-cols-[minmax(0,1.55fr)_minmax(0,1fr)]"}`} onSubmit={event => {
      event.preventDefault()
      if (target && proxyId && !disabled) onSubmit({ command: "save_rule", request: {
        id: rule?.id, selectionIds: selections.map(s => s.selectionId), proxyId, onFailure,
      } })
    }}>
      {rule ? (
        <div className="flex items-center gap-3 rounded-xl border bg-muted/30 p-3">
          <div className="min-w-0 flex-1 break-all">
            <p className="font-medium">{target?.displayName}</p>
            <p className="mt-1 text-xs text-muted-foreground">{target?.location}</p>
            {savedId && checkError && <p role="alert" className="mt-2 text-xs text-destructive">{checkError}</p>}
          </div>
          <Button type="button" variant="outline" size="sm" disabled={disabled} onClick={onPick}>
            <FolderOpen />重新选择
          </Button>
        </div>
      ) : <ApplicationPicker selected={selections} rules={config.rules} proxies={config.proxies} disabled={disabled}
          preview={preview} onChange={onChange} onPick={onPick} />}
      <div className={`grid min-w-0 content-start gap-4 rounded-xl bg-muted/40 p-4 ${rule ? "" : "max-md:order-first max-md:grid-cols-[1.25fr_1fr] max-md:gap-2 max-md:bg-transparent max-md:p-0 max-md:[&_select]:h-8 max-md:[&_select]:px-2 max-md:[&_select]:text-xs"}`}>
      <label className="field">
        使用代理
        <select value={proxyId} required onChange={event => setProxyId(event.target.value)}>
          {config.proxies.map(p => (
            <option key={p.id} value={p.id}>{p.name} · {p.kind.toUpperCase()} · {address(p)}</option>
          ))}
        </select>
      </label>
      {!rule && <label className="field md:hidden">
        代理不可用时
        <select value={onFailure} onChange={event => setPolicy(event.target.value === "block" ? "block" : "restore")}>
          <option value="block">阻止新连接</option>
          <option value="restore">恢复原路径（可能直连）</option>
        </select>
      </label>}
      <fieldset className={rule ? "grid gap-2" : "hidden gap-2 md:grid"}>
        <legend className="mb-2 font-medium">代理不可用时</legend>
        <label className="choice"><input type="radio" name="policy" checked={onFailure === "block"} onChange={() => setPolicy("block")} />阻止新连接</label>
        <label className="choice"><input type="radio" name="policy" checked={onFailure === "restore"} onChange={() => setPolicy("restore")} />恢复原有联网方式</label>
        <p className="text-xs leading-5 text-muted-foreground">恢复原路径可能导致直接联网。只有规则生效且执行组件正常时，才能阻止连接。</p>
      </fieldset>
      </div>
    </form>
  )
}

export function RuleChange({ config, edit }: { config: Snapshot; edit: Edit }) {
  if (edit.command === "save_proxy" || edit.command === "delete_proxy") return null
  const rule = config.rules.find(r => r.id === edit.request.id)
  const active = config.generation != null && config.effective?.find(r => r.ruleId === rule?.id)
  const id = edit.command === "save_rule" ? edit.request.proxyId : rule?.proxyId
  const next = config.proxies.find(p => p.id === id)
  const removing = edit.command === "delete_rule" || (edit.command === "set_rule_enabled" && !edit.request.enabled)
  const changingApp = edit.command === "save_rule" && edit.request.selectionIds.length > 0
  return <div className="space-y-1 rounded-lg bg-muted p-3 text-sm leading-6 break-all">
    {active && <p>当前生效 · {active.proxy.name} · {address(active.proxy)}</p>}
    {!removing && next && <p>{edit.command === "save_rule" && !active ? "保存为停用" : "变更后"} · {next.name} · {address(next)}</p>}
    {active && (changingApp || edit.command === "delete_rule") &&
      <p>原应用不再匹配这条规则时，将继承上级规则。没有上级规则时恢复原路径，可能直接联网。</p>}
    {active && <p>已有连接会继续使用原路径，子进程的新连接会重新匹配规则。</p>}
  </div>
}

const recovery = {
  connect: "无法连接代理，请检查地址、端口和服务状态。",
  login: "代理登录失败，请核对账号和密码。",
  unsupported: "此代理不支持该类通信，请更换代理。",
}

function Traffic({ label, outcome }: { label: string; outcome: Outcome }) {
  if (!outcome || outcome.state === "proxied") {
    return <span className="text-muted-foreground">{label} · {outcome ? "已代理" : "未验证"}</span>
  }
  return <span className="basis-full text-destructive">
    {label} · {outcome.state === "blocked" ? "已阻止" : "已恢复原路径，可能直接联网"}。{recovery[outcome.reason]}
  </span>
}

function Communication({ active, source }: { active: Effective; source: string }) {
  return <div className="mt-2 space-y-2 text-xs leading-5">
    {active.instances.length === 0 && <p className="text-muted-foreground">TCP、UDP 和 DNS 均未验证</p>}
    {active.instances.map((instance, index) => <div key={instance.id} className="rounded-md bg-muted/50 p-2">
      <p className="break-all font-medium">{instance.name} · 实例 {index + 1}
        {instance.inherited && <span> · 继承自 {source}</span>}
      </p>
      <div className="flex flex-wrap gap-x-4">
        <Traffic label="TCP" outcome={instance.tcp} />
        <Traffic label="UDP" outcome={instance.udp} />
        <Traffic label="DNS" outcome={instance.dns} />
      </div>
    </div>)}
  </div>
}

export function RuleList({ config, onEdit, onDelete, onToggle, busy }: {
  onToggle: (id: string, enabled: boolean) => void
  busy: boolean
  config: Snapshot
  onEdit: (rule: Rule) => void
  onDelete: (rule: Rule) => void
}) {
  const { catalog } = useApplicationCatalog()
  const loss = config.protectionLost
  const activeRules = new Map(config.generation == null ? [] : config.effective?.map(item => [item.ruleId, item]))
  return <ul className="divide-y">
    {config.rules.map(rule => {
      const lost = loss?.ruleIds.includes(rule.id)
      const active = lost ? undefined : activeRules.get(rule.id)
      const failed = !active && !lost && config.failedRules?.includes(rule.id)
      const p = active?.proxy ?? config.proxies.find(item => item.id === rule.proxyId)
      const block = (active?.onFailure ?? rule.onFailure) === "block"
      const Icon = block ? Ban : Undo2
      return <li key={rule.id} className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-3 px-4 py-3 hover:bg-muted/30">
        <div className="tile"><ProgramIcon icon={catalog?.icons[rule.app.appKey]} /></div>
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2 text-sm font-medium">
            <span className="break-all">{rule.app.displayName}</span>
            <ArrowRight className="size-3.5 text-muted-foreground" />
            <span className="break-all text-primary">{p?.name}</span>
            <span className={`rounded-md px-1.5 py-0.5 text-xs ${lost || failed ? "bg-destructive/10 text-destructive" : active ? "bg-primary/10 text-primary" : "bg-muted text-muted-foreground"}`}>
              {lost ? (loss?.reason === "unknown" ? "状态未知" : "保护失效") : failed ? "启用失败" : active ? `已生效 · 版本 ${config.generation}` : "未启用"}
            </span>
          </div>
          <div className="mt-1 truncate text-xs text-muted-foreground" title={rule.app.location}>{rule.app.location}</div>
          <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            {p && <span className="mr-2 break-all">{p.kind.toUpperCase()} · {address(p)}</span>}
            <Icon className="size-3" />{block ? "故障时阻止连接" : "故障时恢复原路径"}
          </div>
          {active && <Communication active={active} source={rule.app.displayName} />}
          {failed && <p className="mt-2 text-xs leading-5 text-destructive">本规则未生效。请核对系统授权和程序位置后重试。</p>}
          {lost && <p className="mt-2 text-xs leading-5 text-destructive">当前无法保证阻止连接，应用可能直接联网。请核对清理结果，恢复系统能力后重新启用。</p>}
        </div>
        <div className="flex gap-1">
          {config.canEnable && <Button size="sm" variant="outline" disabled={busy} onClick={() => onToggle(rule.id, !active)}>{active ? "停用" : "启用"}</Button>}
          <Button variant="ghost" size="icon" disabled={busy} aria-label={"编辑规则 " + rule.app.displayName} onClick={() => onEdit(rule)}><Pencil /></Button>
          <Button variant="ghost" size="icon" disabled={busy} aria-label={"删除规则 " + rule.app.displayName} onClick={() => onDelete(rule)}><Trash2 /></Button>
        </div>
      </li>
    })}
  </ul>
}
