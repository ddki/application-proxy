import { useState } from "react"
import { AppWindow, ArrowRight, Ban, FolderOpen, Pencil, Trash2, Undo2, X } from "lucide-react"
import { Button } from "@/components/ui/button"
import { address, type Edit, type Rule, type Selection, type Snapshot } from "@/lib/proxy"

export function RuleForm({ rule, selections = [], config, onSubmit, onPick, onRemove, disabled }: {
  rule?: Rule
  selections?: Selection[]
  config: Snapshot
  onSubmit: (edit: Edit) => void
  onPick: () => void
  onRemove: (id: string) => void
  disabled: boolean
}) {
  const [proxyId, setProxyId] = useState(rule?.proxyId ?? config.proxies[0]?.id ?? "")
  const [onFailure, setPolicy] = useState<Rule["onFailure"]>(rule?.onFailure ?? "block")
  const apps = selections.length ? selections.map(item => item.app) : rule ? [rule.app] : []
  return (
    <form id="edit" className="grid min-w-0 gap-4" onSubmit={event => {
      event.preventDefault()
      if (apps.length && proxyId && !disabled) onSubmit({ command: "save_rule", request: {
        id: rule?.id, selectionIds: selections.map(s => s.selectionId), proxyId, onFailure,
      } })
    }}>
      <div className="min-w-0 rounded-xl border border-dashed border-primary/40 bg-primary/5 p-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-sm font-medium" role="status">
            {rule ? "目标应用" : apps.length ? `已选 ${apps.length} 个应用` : "应用程序（可多选）"}
          </span>
          <Button type="button" variant="outline" size="sm" disabled={disabled} onClick={onPick}>
            <FolderOpen />{apps.length ? "重新选择" : "选择应用"}
          </Button>
        </div>
        {apps.length > 0 && <ul className="mt-2 max-h-40 divide-y overflow-y-auto" aria-label="目标应用">
          {apps.map((app, index) => <li key={app.appKey} className="flex items-center gap-2 py-2">
            <div className="min-w-0 flex-1 break-all">
              <p className="font-medium">{app.displayName}</p>
              <p className="mt-0.5 text-xs text-muted-foreground">{app.location}</p>
            </div>
            {!rule && <Button type="button" size="icon" variant="ghost" disabled={disabled}
              aria-label={"移除 " + app.location} onClick={() => onRemove(selections[index].selectionId)}><X /></Button>}
          </li>)}
        </ul>}
        <p className="mt-2 text-xs leading-5 text-muted-foreground">
          {rule ? "可选择或拖入一个程序替换当前目标。" :
            "可一次选择或拖入多个程序。重新选择会替换列表，保存后可逐条编辑。"}
        </p>
      </div>
      <label className="field">
        使用代理
        <select value={proxyId} required onChange={event => setProxyId(event.target.value)}>
          {config.proxies.map(p => (
            <option key={p.id} value={p.id}>{p.name} · {p.kind.toUpperCase()} · {address(p)}</option>
          ))}
        </select>
      </label>
      <fieldset className="grid gap-2">
        <legend className="mb-2 font-medium">代理不可用时</legend>
        <label className="choice"><input type="radio" name="policy" checked={onFailure === "block"} onChange={() => setPolicy("block")} />阻止新连接</label>
        <label className="choice"><input type="radio" name="policy" checked={onFailure === "restore"} onChange={() => setPolicy("restore")} />恢复原有联网方式</label>
        <p className="text-xs leading-5 text-muted-foreground">{onFailure === "restore"
          ? "恢复原路径可能导致直接联网。"
          : "只有规则生效且执行组件正常时，才能阻止连接。"}</p>
      </fieldset>
    </form>
  )
}

export function RuleList({ config, onEdit, onDelete }: {
  config: Snapshot
  onEdit: (rule: Rule) => void
  onDelete: (rule: Rule) => void
}) {
  return <ul className="divide-y">
    {config.rules.map(rule => {
      const p = config.proxies.find(item => item.id === rule.proxyId)
      const block = rule.onFailure === "block"
      const Icon = block ? Ban : Undo2
      return <li key={rule.id} className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-3 px-5 py-4">
        <div className="tile"><AppWindow /></div>
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2 text-sm font-medium">
            <span className="break-all">{rule.app.displayName}</span>
            <ArrowRight className="size-3.5 text-muted-foreground" />
            <span className="break-all text-primary">{p?.name}</span>
            <span className="rounded-md bg-muted px-1.5 py-0.5 text-xs text-muted-foreground">未启用</span>
          </div>
          <div className="mt-1 text-xs break-all text-muted-foreground">{rule.app.location}</div>
          <div className="mt-2 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            {p && <span className="mr-2 break-all">{p.kind.toUpperCase()} · {address(p)}</span>}
            <Icon className="size-3" />{block ? "故障时阻止连接" : "故障时恢复原路径"}
          </div>
        </div>
        <div className="flex gap-1">
          <Button variant="ghost" size="icon" aria-label={"编辑规则 " + rule.app.displayName} onClick={() => onEdit(rule)}><Pencil /></Button>
          <Button variant="ghost" size="icon" aria-label={"删除规则 " + rule.app.displayName} onClick={() => onDelete(rule)}><Trash2 /></Button>
        </div>
      </li>
    })}
  </ul>
}
