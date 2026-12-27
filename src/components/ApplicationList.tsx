import { Badge } from "@/components/ui/badge"
import { Checkbox } from "@/components/ui/checkbox"
import { Label } from "@/components/ui/label"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible"
import { useEffect, useRef, useState, type RefObject } from "react"
import { AppWindow, FolderOpen, FolderPlus, RefreshCw, Search, ShoppingBag, Settings2, X } from "lucide-react"
import { Input } from "@/components/ui/input"
import { Button } from "@/components/ui/button"
import {
  address, filterApplications, mergeApplications, scanApplications, useApplicationCatalog,
  type ProxyConfig, type Rule, type Selection,
} from "@/lib/proxy"

export function ProgramIcon({ icon }: { icon?: string }) {
  const [failed, setFailed] = useState("")
  if (!icon || failed === icon) return <AppWindow className="size-5 text-muted-foreground" aria-hidden />
  return <img alt="" loading="lazy" width="24" height="24" className="size-6 object-contain"
    src={"data:image/png;base64," + icon} onError={() => setFailed(icon)} />
}

interface ListProps {
  selected: Selection[]
  rules: (Rule | Pick<Rule, "app">)[]
  proxies?: ProxyConfig[]
  proxyId?: string
  disabled: boolean
  onChange: (items: Selection[]) => void
}

function systemOnly(item: Selection, proxies?: ProxyConfig[]) {
  return proxies !== undefined && item.store === "system"
}

export function ApplicationList({ items, selected, rules, proxies, proxyId, disabled, onChange, focusOnEmpty }: ListProps & {
  items: Selection[]
  focusOnEmpty?: RefObject<HTMLButtonElement | null>
}) {
  const { catalog } = useApplicationCatalog()
  const checked = new Set(selected.map(s => s.app.appKey))
  const existing = new Map<string, (Rule | Pick<Rule, "app">)[]>()
  for (const rule of rules) {
    const list = existing.get(rule.app.appKey)
    if (list) list.push(rule)
    else existing.set(rule.app.appKey, [rule])
  }
  const byId = new Map(proxies?.map(p => [p.id, p]))
  return (
    <ul className="max-h-[clamp(6.25rem,calc(100dvh-20rem),17rem)] overflow-y-auto overscroll-contain p-1 md:max-h-[min(36dvh,20rem)]" aria-label="本机应用列表">
      {items.map(item => {
        const { app, label } = item
        const unavailable = systemOnly(item, proxies)
        const group = existing.get(app.appKey) ?? []
        const entries = group.filter(rule => "proxyId" in rule) as Rule[]
        const duplicate = entries.length > 0 && (!proxyId || entries.some(rule => rule.proxyId === proxyId))
        const blocked = group.length > 0 && (entries.length === 0 || duplicate || !proxyId)
        return <li key={app.appKey} className="relative">
          <Label className="flex cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-2 hover:bg-muted/70 focus-within:ring-2 focus-within:ring-inset focus-within:ring-ring has-checked:bg-primary/8 has-checked:text-primary has-disabled:cursor-default has-disabled:opacity-60">
            <Checkbox aria-label={label ?? app.displayName} disabled={disabled || blocked || unavailable}
              checked={checked.has(app.appKey)} onCheckedChange={next => {
                // In the selected-only view the focused row is about to disappear.
                if (!next && focusOnEmpty) {
                  const row = document.activeElement?.closest("li")
                  const sibling = row?.nextElementSibling ?? row?.previousElementSibling
                  const target = sibling?.querySelector<HTMLElement>('[role="checkbox"]') ?? focusOnEmpty.current
                  target?.focus()
                }
                onChange(next
                  ? mergeApplications(selected, [item]) : selected.filter(s => s.app.appKey !== app.appKey))
              }} />
            <span className="grid size-7 shrink-0 place-items-center"><ProgramIcon icon={catalog?.icons[app.appKey]} /></span>
            <span className="min-w-0 flex-1" title={app.location}>
              <span className="flex items-center gap-1.5">
                <span className="truncate text-sm font-medium">{label ?? app.displayName}</span>
                {item.store && <Badge variant="secondary" className="text-[10px]">商店</Badge>}
              </span>
              <span className={`mt-0.5 block text-xs leading-4 text-muted-foreground ${focusOnEmpty ? "break-all" : "truncate"}`}>{unavailable ? "仅快速启动 · 系统激活无法传入代理" : item.store ? app.location.split("\\").at(-1) : app.location}</span>
            </span>
            {group.length > 0 && <span className="text-xs">
              {entries.length === 0 ? "已添加" : duplicate ? "已有此代理规则" : `已有 ${entries.length} 条代理`}
            </span>}
          </Label>
          {entries.length > 0 && <Collapsible className="px-3 pb-2 pl-10 text-xs leading-5">
            <CollapsibleTrigger render={<Button type="button" variant="link" size="xs" />}>查看原规则</CollapsibleTrigger>
            <CollapsibleContent>
              {entries.map(rule => {
                const proxy = byId.get(rule.proxyId)
                return <div key={rule.id} className="mt-1">
                  <div className="break-all">{proxy ? `${proxy.name} · ${proxy.kind.toUpperCase()} · ${address(proxy)}` : "代理"}</div>
                  <div>{rule.onFailure === "restore" ? "检查失败时常规启动，可能直接联网" : "检查失败时取消启动"}</div>
                </div>
              })}
            </CollapsibleContent>
          </Collapsible>}
        </li>
      })}
    </ul>
  )
}

export function ApplicationPicker({ selected, rules, proxies, proxyId, onChange, onPick, disabled, preview }: ListProps & {
  preview: boolean
  onPick: () => void
}) {
  const { catalog, error, loading } = useApplicationCatalog()
  const [query, setQuery] = useState("")
  const [onlySelected, setOnlySelected] = useState(false)
  const [storeOnly, setStoreOnly] = useState(false)
  const [settings, setSettings] = useState(false)
  const selectionToggle = useRef<HTMLButtonElement>(null)

  useEffect(() => {
    if (!preview) void scanApplications()
  }, [preview])

  const choices = onlySelected ? selected : mergeApplications(catalog?.items ?? [], selected)
  const stores = choices.filter(s => s.store)
  const filterStore = storeOnly && stores.length > 0 && !onlySelected
  const visible = filterApplications(filterStore ? stores : choices, query)
  const blocked = new Set(rules
    .filter(rule => !("proxyId" in rule) || !proxyId || rule.proxyId === proxyId)
    .map(rule => rule.app.appKey))
  const available = visible.filter(s => !blocked.has(s.app.appKey) && !systemOnly(s, proxies))
  return (
    <div className="grid min-w-0 content-start gap-1.5 md:gap-2">
      <div className="flex flex-wrap items-center gap-1">
        <span className="mr-auto text-sm font-medium">选择应用</span>
        {!onlySelected && stores.length > 0 && <Button type="button" size="sm" variant={filterStore ? "secondary" : "ghost"}
          aria-pressed={filterStore} aria-label="仅显示商店应用" disabled={disabled}
          onClick={() => setStoreOnly(!filterStore)}><ShoppingBag />商店 {stores.length}</Button>}
        {catalog?.folders && <Button type="button" size="sm" variant="ghost" disabled={disabled}
          aria-expanded={settings} onClick={() => setSettings(!settings)}><Settings2 />扫描目录</Button>}
        <Button type="button" size="sm" variant="outline" disabled={disabled} onClick={onPick}>
          <FolderOpen />选择文件
        </Button>
      </div>
      {settings && catalog?.folders && <div className="grid min-w-0 gap-2 rounded-xl border bg-muted/40 p-3 text-xs">
        <div className="flex items-center justify-between gap-2">
          <strong className="font-medium">开始菜单、商店和已注册应用</strong>
          <Button type="button" size="sm" variant="outline" disabled={disabled || loading || catalog.folders.length >= 8}
            onClick={() => void scanApplications({ kind: "addFolder" })}><FolderPlus />添加目录</Button>
        </div>
        <p className="leading-5 text-muted-foreground">可另加 8 个本机目录，包含两层子目录。移除目录会保留已保存的规则。</p>
        {catalog.folders.map(folder => <div key={folder.id} className="flex min-w-0 items-center gap-2">
          <span className="flex-1 break-all">{folder.path}</span>
          <Button type="button" size="icon" variant="ghost" disabled={disabled || loading}
            aria-label={"移除扫描目录 " + folder.path} onClick={() => void scanApplications({ kind: "removeFolder", id: folder.id })}><X /></Button>
        </div>)}
        <p className="text-muted-foreground">列表在本机缓存 24 小时，可随时刷新。</p>
      </div>}
      <div className="overflow-hidden rounded-lg border">
        <div className="flex items-center gap-2 border-b px-3 focus-within:border-primary focus-within:bg-primary/5">
          <Search className="size-4 text-muted-foreground" />
          <Input type="search" autoFocus placeholder="搜索应用名称或路径" aria-label="搜索应用名称或路径"
            className="h-9 min-w-0 flex-1 rounded-none border-0 bg-transparent px-0 text-sm shadow-none focus-visible:ring-0 dark:bg-transparent"
            value={query} onChange={event => setQuery(event.target.value)}
            onKeyDown={event => { if (event.key === "Enter") event.preventDefault() }} />
          {query && <Button size="icon-xs" variant="ghost" type="button" aria-label="清除搜索" onClick={() => setQuery("")}><X className="size-4" /></Button>}
          <span className="text-xs tabular-nums text-muted-foreground">{visible.length} 项</span>
          <Button type="button" size="icon" variant="ghost" aria-label="重新扫描" title="重新扫描"
            disabled={disabled || loading} onClick={() => void scanApplications({ kind: "refresh" })}>
            <RefreshCw className={loading ? "animate-spin" : ""} />
          </Button>
        </div>
        {catalog?.limited && <p role="status" className="px-3 pt-2 text-xs text-muted-foreground">部分目录不可读取或已达扫描上限，可直接选择文件。</p>}
        {error && <p className="p-3 text-xs text-destructive" role="alert">{error} <Button variant="link" size="xs" type="button" className="underline" onClick={() => void scanApplications({ kind: "refresh" })}>重试</Button></p>}
        {visible.length > 0 ? <ApplicationList proxies={proxies} proxyId={proxyId} items={visible} selected={selected} rules={rules}
          focusOnEmpty={onlySelected ? selectionToggle : undefined} disabled={disabled} onChange={onChange} /> :
          <p role="status" className="px-4 py-8 text-center text-sm text-muted-foreground">
            {preview ? "浏览器预览无法扫描本机应用" : loading ? "正在扫描本机应用…" :
              query ? "没有匹配的应用" : onlySelected ? "尚未选择应用" : "未发现应用，可手动选择文件"}
          </p>}
      </div>
      <div className="flex flex-wrap items-center justify-between gap-1 text-xs">
        <Button variant="link" size="xs" ref={selectionToggle} type="button" className="rounded px-1 py-1 text-primary hover:underline"
          aria-pressed={onlySelected} onClick={() => { setOnlySelected(!onlySelected); setStoreOnly(false); setQuery("") }}>
          {onlySelected ? "显示全部" : `已选 ${selected.length} 个应用`}
        </Button>
        <div className="flex items-center gap-3">
          {!onlySelected && <Button variant="link" size="xs" type="button" disabled={disabled || !available.length}
            className="text-primary disabled:text-muted-foreground" onClick={() => onChange(mergeApplications(selected, available))}>全选结果</Button>}
          <Button variant="link" size="xs" type="button" disabled={disabled || !selected.length} className="flex items-center gap-1 disabled:text-muted-foreground"
            onClick={() => { onChange([]); setOnlySelected(false) }}><X className="size-3" />清空</Button>
        </div>
      </div>
    </div>
  )
}
