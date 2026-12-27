import { AppWindow, ArrowUpRight, Info, LayoutGrid, Palette, Plus, RefreshCw, Server, Settings } from "lucide-react"
import { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandShortcut } from "@/components/ui/command"
import { ProgramIcon } from "@/components/ApplicationList"
import type { SettingsPage } from "@/components/Preferences"
import { address, useApplicationCatalog, type Snapshot } from "@/lib/proxy"

export function CommandPalette({ config, close, navigate, settings, add, update, launch }: {
  config: Snapshot
  close: () => void
  navigate: (tab: "shortcuts" | "rules" | "proxies") => void
  settings: (page: SettingsPage) => void
  add?: (type: "shortcut" | "rule" | "proxy") => void
  update?: () => void
  launch?: (key: string) => void
}) {
  const { catalog } = useApplicationCatalog()
  const apps = new Map(config.rules.map(({ app }) => [app.appKey, app]))
  const names = new Map(catalog?.items.map(s => [s.app.appKey, s.label]))
  for (const { app, label } of config.shortcuts ?? []) {
    apps.set(app.appKey, app)
    if (label) names.set(app.appKey, label)
  }
  const servers = new Map(config.proxies.map(proxy => [proxy.id, proxy]))
  const routes = new Map(config.rules.filter(rule => rule.selected).map(rule => [rule.app.appKey, servers.get(rule.proxyId)]))
  const actions = [
    ["快速启动", LayoutGrid, () => navigate("shortcuts")],
    ["应用规则", AppWindow, () => navigate("rules")],
    ["代理服务器", Server, () => navigate("proxies")],
    ["添加到快速启动", Plus, add && (() => add("shortcut"))],
    ["添加规则", Plus, config.proxies.length && add && (() => add("rule"))],
    ["添加代理", Plus, add && (() => add("proxy"))],
    ["设置", Settings, () => settings("general")],
    ["外观与主题", Palette, () => settings("appearance")],
    ["检查更新", RefreshCw, update],
    ["关于应用", Info, () => settings("about")],
  ] as const
  return <CommandDialog open onOpenChange={open => { if (!open) close() }}>
    <Command loop label="命令面板">
      <CommandInput autoFocus placeholder="搜索命令、应用或代理…" />
      <CommandList className="max-h-[min(52dvh,24rem)]">
        <CommandEmpty>未找到匹配的命令或应用</CommandEmpty>
        <CommandGroup heading="操作">
          {actions.map(([title, Icon, run]) => run ? <CommandItem key={title} value={title}
            onSelect={() => { close(); run() }}><Icon />{title}</CommandItem> : null)}
        </CommandGroup>
        {launch && apps.size > 0 && <CommandGroup heading="启动应用">
          {Array.from(apps, ([key, app]) => {
            const proxy = routes.get(key)
            const name = names.get(key) || app.displayName
            return <CommandItem key={key} value={"启动 " + name + " " + key}
              keywords={[app.location, app.displayName, proxy?.name ?? "", proxy ? address(proxy) : "常规启动"]}
              onSelect={() => { close(); launch(key) }}>
              <ProgramIcon icon={catalog?.icons[key]} />
              <span className="min-w-0 flex-1 truncate">{name}<span className="subline block">{app.location}</span></span>
              <CommandShortcut className="max-w-32 truncate tracking-normal">{proxy?.name ?? "常规启动"}</CommandShortcut><ArrowUpRight />
            </CommandItem>
          })}
        </CommandGroup>}
      </CommandList>
    </Command>
  </CommandDialog>
}
