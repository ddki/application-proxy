import { FieldSet, FieldLegend, FieldError } from "@/components/ui/field"
import { Label } from "@/components/ui/label"
import { useEffect, useState } from "react"
import { Ban, FolderOpen, Pin, Play, Undo2 } from "lucide-react"
import { ApplicationPicker, ProgramIcon } from "@/components/ApplicationList"
import { RowActions } from "@/components/RowActions"
import { Badge } from "@/components/ui/badge"
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { Button } from "@/components/ui/button"
import { address, checkRule, problem, useApplicationCatalog, type Edit, type Effective, type Outcome, type Rule, type Selection, type Snapshot } from "@/lib/proxy"

export function RuleForm({ rule, initialProxyId, selections = [], config, onSubmit, onPick, onChange, disabled, preview }: {
  rule?: Rule
  initialProxyId?: string
  selections?: Selection[]
  config: Snapshot
  onSubmit: (edit: Edit) => void
  onPick: () => void
  onChange: (items: Selection[]) => void
  preview: boolean
  disabled: boolean
}) {
  const [proxyId, setProxyId] = useState(rule?.proxyId ?? initialProxyId ?? config.proxies[0]?.id ?? "")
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
            {savedId && checkError && <FieldError className="mt-2 text-xs">{checkError}</FieldError>}
          </div>
          <Button type="button" variant="outline" size="sm" disabled={disabled} onClick={onPick}>
            <FolderOpen />重新选择
          </Button>
        </div>
      ) : <ApplicationPicker selected={selections} rules={config.rules} proxies={config.proxies} disabled={disabled}
          preview={preview} onChange={onChange} onPick={onPick} />}
      <div className={`grid min-w-0 content-start gap-4 ${rule ? "" : "max-md:order-first max-md:grid-cols-[1.25fr_1fr] max-md:gap-2 md:border-l md:pl-5"}`}>
        <Label className="grid field leading-5">
          使用代理
          <NativeSelect className="w-full min-w-0" value={proxyId} required onChange={event => setProxyId(event.target.value)}>
            {config.proxies.map(p => (
              <NativeSelectOption key={p.id} value={p.id}>{p.name} · {p.kind.toUpperCase()} · {address(p)}</NativeSelectOption>
            ))}
          </NativeSelect>
        </Label>
        {!rule && <Label className="grid field leading-5 md:hidden">
          启动前检查失败时
          <NativeSelect className="w-full min-w-0" value={onFailure} onChange={event => setPolicy(event.target.value === "block" ? "block" : "restore")}>
            <NativeSelectOption value="block">取消启动</NativeSelectOption>
            <NativeSelectOption value="restore">常规启动（可能直连）</NativeSelectOption>
          </NativeSelect>
        </Label>}
        <FieldSet className={rule ? "grid gap-2" : "hidden gap-2 md:grid"}>
          <FieldLegend variant="label" className="mb-2 font-medium">启动前检查失败时</FieldLegend>
          <RadioGroup aria-label="启动前检查失败时" value={onFailure} onValueChange={value => setPolicy(value === "block" ? "block" : "restore")}>
            <Label className="leading-5 choice">
              <RadioGroupItem value="block" aria-label="取消启动" />
              <span>取消启动<span className="leading-5 choice-hint">检查通过后才能启动应用。</span></span>
            </Label>
            <Label className="leading-5 choice">
              <RadioGroupItem value="restore" aria-label="常规启动" />
              <span>常规启动<span className="leading-5 choice-hint">恢复原路径可能导致直接联网。</span></span>
            </Label>
          </RadioGroup>
          <p className="text-xs leading-5 text-muted-foreground">仅检查启动时的代理可用性。启动后由应用处理网络故障。</p>
        </FieldSet>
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
    {!removing && next && <p>{edit.command === "save_rule" && !active ? "下次启动时使用" : "变更后"} · {next.name} · {address(next)}</p>}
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

export function RuleList({ config, onEdit, onDelete, onToggle, onLaunch, onPin, busy }: {
  onLaunch?: (key: string) => void
  onPin?: (id: string) => void
  onToggle: (id: string, enabled: boolean) => void
  busy: boolean
  config: Snapshot
  onEdit: (rule: Rule) => void
  onDelete: (rule: Rule) => void
}) {
  const { catalog } = useApplicationCatalog()
  const loss = config.protectionLost
  const activeRules = new Map(config.generation == null ? [] : config.effective?.map(item => [item.ruleId, item]))
  const proxies = new Map(config.proxies.map(item => [item.id, item]))
  return <div className={config.canEnable ? "with-toggle" : undefined}>
    <div aria-hidden className="rule-grid rule-head sticky top-0 z-10">
      <span>应用程序</span><span>代理服务器</span><span>检查失败时</span><span>状态</span><span className="text-right">操作</span>
    </div>
    <ul className="divide-y">
      {config.rules.map(rule => {
        const lost = loss?.ruleIds.includes(rule.id)
        const active = lost ? undefined : activeRules.get(rule.id)
        const failed = !active && !lost && config.failedRules?.includes(rule.id)
        const p = active?.proxy ?? proxies.get(rule.proxyId)
        const block = (active?.onFailure ?? rule.onFailure) === "block"
        const Icon = block ? Ban : Undo2
        const pinned = config.shortcuts?.some(pin => pin.app.appKey === rule.app.appKey)
        const status = lost ? (loss?.reason === "unknown" ? "状态未知" : "保护失效") : failed ? "启用失败" : active ? "已生效" : onLaunch ? "启动时应用" : "未启用"
        return <li key={rule.id} className="rule-grid py-3 hover:bg-muted/50">
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="tile"><ProgramIcon icon={catalog?.icons[rule.app.appKey]} /></div>
            <div className="min-w-0">
              <p className="truncate text-sm font-medium" title={rule.app.displayName}>{rule.app.displayName}</p>
              <p className="subline" title={rule.app.location}>{rule.app.location}</p>
            </div>
          </div>
          <div className="min-w-0 max-md:col-start-1 max-md:row-start-2 max-md:pl-12">
            <p className="truncate font-medium" title={p?.name}>{p?.name}</p>
            {p && <p className="subline" title={address(p)}>{p.kind.toUpperCase()} · {address(p)}</p>}
          </div>
          <span className="flex items-center gap-1.5 whitespace-nowrap text-xs text-muted-foreground max-md:col-span-2 max-md:justify-end">
            <Icon className="size-3.5" />{onLaunch && !active ? (block ? "取消启动" : "常规启动") : (block ? "故障时阻止连接" : "故障时恢复原路径")}
          </span>
          <div className="max-md:col-start-2 max-md:row-start-1">
            <Badge variant={lost || failed ? "destructive" : "secondary"}
              className={active ? "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300" : lost || failed ? "" : "text-muted-foreground"}>
              <span className="size-1.5 rounded-full bg-current opacity-70" />{status}{active && <span className="sr-only"> · 版本 {config.generation}</span>}
            </Badge>
          </div>
          <div className="flex items-center justify-end gap-1 max-md:col-start-3 max-md:row-start-1">
            {config.canEnable && <Button size="sm" variant="outline" disabled={busy} onClick={() => onToggle(rule.id, !active)}>{active ? "停用" : "启用"}</Button>}
            {onLaunch && <Button size="icon-sm" variant="ghost" className="text-primary" aria-label={"启动 " + rule.app.displayName} title="按规则启动" disabled={busy} onClick={() => onLaunch(rule.app.appKey)}><Play /></Button>}
            {onPin && <Button size="icon-sm" variant="ghost" disabled={busy || pinned} aria-label={"固定到快速启动 " + rule.app.displayName}
              title={pinned ? "已在快速启动中" : "固定到快速启动"} onClick={() => onPin(rule.id)}><Pin fill={pinned ? "currentColor" : "none"} /></Button>}
            <RowActions label={"规则 " + rule.app.displayName} busy={busy}
              onEdit={() => onEdit(rule)} onDelete={() => onDelete(rule)} />
          </div>
          {active && <div className="col-span-full"><Communication active={active} source={rule.app.displayName} /></div>}
          {failed && <p className="col-span-full text-xs text-destructive">本规则未生效。请核对系统授权和程序位置后重试。</p>}
          {lost && <p className="col-span-full text-xs text-destructive">当前无法保证阻止连接，应用可能直接联网。请核对清理结果，恢复系统能力后重新启用。</p>}
        </li>
      })}
    </ul>
  </div>
}
