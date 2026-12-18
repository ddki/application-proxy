import { useState } from "react"
import { Minus, Plus, Settings2, Check } from "lucide-react"
import { ProgramIcon } from "@/components/ApplicationList"
import { Button } from "@/components/ui/button"
import { useApplicationCatalog, type Snapshot } from "@/lib/proxy"

export function Launchpad({ config, term, busy, onAdd, onRemove, onLaunch }: {
  config: Snapshot
  busy: boolean
  term: string
  onAdd: () => void
  onRemove: (key: string) => void
  onLaunch: (key: string) => void
}) {
  const { catalog } = useApplicationCatalog()
  const [editing, setEditing] = useState(false)
  const pins = config.shortcuts ?? []
  const names = new Map(catalog?.items.map(item => [item.app.appKey, item.label]))
  const proxies = new Map(config.proxies.map(p => [p.id, p.name]))
  const routes = new Map(config.rules.map(r => [r.app.appKey, proxies.get(r.proxyId)]))
  const visible = pins.filter(({ app, label }) => !term ||
    [label, names.get(app.appKey), app.displayName, app.location, routes.get(app.appKey)].some(value => value?.toLowerCase().includes(term)))
  return <section aria-label="快速启动" className="launchpad flex-1 px-5 py-4 sm:px-8">
    <div className="mb-6 flex items-center justify-between gap-4">
      <span className="text-sm">{editing ? "移除图标会保留应用和代理规则。" :
        term && !visible.length ? "没有匹配的快捷应用" : pins.length ? "点击图标启动，已有规则会自动应用。" : "添加常用应用，随时一键启动。"}</span>
      {!!pins.length && <Button size="sm" className="rounded-full" variant="outline" disabled={busy} onClick={() => setEditing(!editing)}>
        {editing ? <><Check />完成</> : <><Settings2 />编辑</>}
      </Button>}
    </div>
    <ul className="grid grid-cols-[repeat(auto-fill,minmax(6.5rem,1fr))] gap-x-2 gap-y-7">
      {visible.map(({ app, label }) => {
        const key = app.appKey
        const icon = catalog?.icons[key]
        const name = label || names.get(key) || app.displayName.replace(/\.exe$/i, "")
        const route = routes.get(key) ?? "常规启动"
        return <li key={key}>
          <button className="launch-item" disabled={busy} title={app.location + " · " + route}
            aria-label={(editing ? "移除 " : "启动 ") + name}
            onClick={() => {
              if (!editing) return onLaunch(key)
              if (pins.length === 1) setEditing(false)
              onRemove(key)
            }}>
            <span className="launch-icon">
              {icon ? <ProgramIcon icon={icon} /> : <span className="text-2xl font-semibold text-primary">{name.charAt(0).toUpperCase()}</span>}
              {editing && <span className="absolute -top-1.5 -left-1.5 rounded-full bg-foreground p-1 text-background"><Minus className="size-4" /></span>}
            </span>
            <span className="mt-2 w-full truncate text-sm font-medium">{name}</span>
            <span className="w-full truncate text-xs opacity-75">{route}</span>
          </button>
        </li>
      })}
      {!editing && <li><button className="launch-item" disabled={busy} onClick={onAdd}>
        <span className="launch-icon text-primary"><Plus className="size-8" /></span>
        <span className="mt-2 text-sm font-medium">添加应用</span>
      </button></li>}
    </ul>
  </section>
}
