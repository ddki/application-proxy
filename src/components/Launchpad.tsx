import { useState } from "react"
import { Minus, Plus, Settings2, Check, Server } from "lucide-react"
import { ProgramIcon } from "@/components/ApplicationList"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { address, shortcutKey, useApplicationCatalog, type ProxyConfig, type Rule, type Shortcut, type Snapshot } from "@/lib/proxy"

export function LaunchChooser({ rules, proxies, busy, onChoose }: {
  rules: Rule[]
  proxies: ProxyConfig[]
  busy: boolean
  onChoose: (ruleId: string) => void
}) {
  const proxyById = new Map(proxies.map(proxy => [proxy.id, proxy]))
  return <div className="grid gap-2" aria-label="选择启动使用的代理">
    {rules.map(rule => {
      const proxy = proxyById.get(rule.proxyId)
      return <Button key={rule.id} variant="outline" disabled={busy}
        className="h-auto justify-start gap-3 py-2.5 text-left"
        aria-label={"使用 " + (proxy?.name ?? "代理") + " 启动"}
        onClick={() => onChoose(rule.id)}>
        <Server className="size-4 shrink-0" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-medium">{proxy?.name ?? "代理"}</span>
          <span className="block truncate text-xs text-muted-foreground">
            {proxy ? `${proxy.kind.toUpperCase()} · ${address(proxy)}` : "代理"}
          </span>
          <span className="block truncate text-xs text-muted-foreground">
            {rule.onFailure === "restore" ? "常规启动（可能直连）" : "取消启动"}
          </span>
        </span>
        {rule.selected && <Badge variant="secondary">默认</Badge>}
      </Button>
    })}
  </div>
}

export function Launchpad({ config, term, busy, onAdd, onRemove, onLaunch }: {
  config: Snapshot
  busy: boolean
  term: string
  onAdd: () => void
  onRemove: (key: string) => void
  onLaunch: (key: string, ruleId?: string) => void
}) {
  const { catalog } = useApplicationCatalog()
  const [editing, setEditing] = useState(false)
  const pins = config.shortcuts ?? []
  const names = new Map(catalog?.items.map(item => [item.app.appKey, item.label]))
  const proxies = new Map(config.proxies.map(p => [p.id, p.name]))
  const rules = new Map(config.rules.map(rule => [rule.id, rule]))
  const routes = new Map(config.rules.filter(rule => rule.selected).map(rule => [rule.app.appKey, proxies.get(rule.proxyId)]))
  const routeFor = (pin: Shortcut) => {
    const rule = pin.ruleId ? rules.get(pin.ruleId) : undefined
    return rule ? proxies.get(rule.proxyId) ?? "常规启动" : routes.get(pin.app.appKey) ?? "常规启动"
  }
  const visible = pins.filter(pin => !term ||
    [pin.label, names.get(pin.app.appKey), pin.app.displayName, pin.app.location, routeFor(pin)].some(value => value?.toLowerCase().includes(term)))
  return <section aria-label="快速启动" className="launchpad relative isolate flex-1 overflow-y-auto">
    <svg aria-hidden className="landscape" viewBox="0 0 1100 480" preserveAspectRatio="none">
      <defs>
        <linearGradient id="ridge">
          <stop stopColor="var(--wave-a)" />
          <stop offset=".56" stopColor="var(--wave-b)" />
          <stop offset="1" stopColor="var(--wave-c)" />
        </linearGradient>
        <linearGradient id="slope" x2="0.15" y2="1">
          <stop stopColor="var(--wave-c)" />
          <stop offset="1" stopColor="var(--tint)" />
        </linearGradient>
      </defs>
      <path fill="url(#ridge)" opacity=".65" d="M0 205C285 168 390 456 735 265S1020 103 1100 125V480H0Z" />
      <path fill="url(#slope)" opacity=".62" d="M0 248C172 155 386 414 587 350S901 143 1100 177V480H0Z" />
      <path fill="url(#ridge)" d="M0 261C280 139 362 446 758 345S949 267 1100 255V480H0Z" />
      <path fill="url(#slope)" opacity=".8" d="M0 454C224 450 331 270 610 363S899 405 1100 295V480H0Z" />
      <path fill="url(#ridge)" opacity=".78" d="M0 378C205 260 397 535 730 424S980 359 1100 387V480H0Z" />
    </svg>
    <div className="px-4 py-4 sm:px-6">
    <div className="mb-5 flex items-center justify-between gap-4">
      <span className="text-[13px] font-medium opacity-80">{editing ? "移除图标会保留应用和代理规则。" :
        term && !visible.length ? "没有匹配的快捷应用" : pins.length ? "点击图标启动，已有规则会自动应用。" : "添加常用应用，随时一键启动。"}</span>
      {!!pins.length && <Button size="sm" className="rounded-full" variant="outline" disabled={busy} onClick={() => setEditing(!editing)}>
        {editing ? <><Check />完成</> : <><Settings2 />编辑</>}
      </Button>}
    </div>
    <ul className="grid grid-cols-[repeat(auto-fill,minmax(7rem,1fr))] gap-x-2 gap-y-6">
      {visible.map(pin => {
        const { app, label } = pin
        const key = shortcutKey(pin)
        const icon = catalog?.icons[app.appKey]
        const name = label || names.get(key) || names.get(app.appKey) || app.displayName.replace(/\.exe$/i, "")
        const route = routeFor(pin)
        return <li key={key}>
          <Button variant="ghost" className="launch-item" disabled={busy} title={app.location + " · " + route}
            aria-label={(editing ? "移除 " : "启动 ") + name}
            onClick={() => {
              if (!editing) return onLaunch(app.appKey, pin.ruleId)
              if (pins.length === 1) setEditing(false)
              onRemove(key)
            }}>
            <span className="launch-icon">
              {icon ? <ProgramIcon icon={icon} /> : <span className="text-2xl font-semibold text-primary">{name.charAt(0).toUpperCase()}</span>}
              {editing && <span className="absolute -top-1.5 -left-1.5 rounded-full bg-foreground p-1 text-background"><Minus className="size-4" /></span>}
            </span>
            <span className="mt-2 w-full truncate text-sm font-medium">{name}</span>
            <span className="w-full truncate text-xs opacity-75">{route}</span>
          </Button>
        </li>
      })}
      {!editing && <li><Button variant="ghost" className="launch-item" disabled={busy} onClick={onAdd}>
        <span className="launch-icon add-icon text-primary"><Plus className="size-8" /></span>
        <span className="mt-2 text-sm font-medium">添加应用</span>
      </Button></li>}
    </ul>
    </div>
  </section>
}
