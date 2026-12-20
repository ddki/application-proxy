import { Label } from "@/components/ui/label"
import { useEffect, useState, type CSSProperties } from "react"
import { Check, Copy, CirclePower, Info, Laptop, Moon, Palette, Power, Settings2, Shrink, Sun } from "lucide-react"
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Button } from "@/components/ui/button"
import { Badge } from "@/components/ui/badge"
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@/components/ui/tabs"
import { Field, FieldContent, FieldLabel, FieldDescription } from "@/components/ui/field"
import { Separator } from "@/components/ui/separator"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { Switch } from "@/components/ui/switch"
import { Item, ItemTitle, ItemContent, ItemDescription } from "@/components/ui/item"
import { toast } from "@/components/ui/toast"
import { themes, type Theme, type Scheme, type useAppearance } from "@/lib/appearance"
import { readOptions, setOption, type DesktopOptions, type Runtime } from "@/lib/runtime"
import { author, homepage, license } from "../../package.json"
import { requestExit } from "@/lib/proxy"

export type SettingsPage = "general" | "appearance" | "about"

export function StartupOptions() {
  const [options, setOptions] = useState<DesktopOptions>()
  const [error, setError] = useState("")
  const [saving, setSaving] = useState(false)
  useEffect(() => {
    readOptions().then(setOptions, () => setError("无法读取启动设置。"))
  }, [])
  async function change(key: keyof DesktopOptions, enabled: boolean) {
    setSaving(true)
    setError("")
    try {
      const next = await setOption(key, enabled)
      if (next[key] !== enabled) throw new Error()
      setOptions(next)
      toast.add({ type: "success", title: "设置已保存" })
    } catch { setError("无法更改设置，请检查托盘状态或当前账户权限。") }
    finally { setSaving(false) }
  }
  return <div className="preference-group">
    {([
      ["startup", "开机启动", "登录系统时自动打开本程序。", CirclePower],
      ["background", "后台常驻", "关闭窗口时缩到系统托盘，点击托盘图标恢复。", Shrink],
    ] as const).map(([key, label, hint, Icon]) => (
      <Field key={key} orientation="horizontal" className="items-center p-4">
        <Icon className="size-5 text-primary" />
        <FieldContent>
          <FieldLabel htmlFor={key}>{label}</FieldLabel>
          <FieldDescription>{options?.[key] === null ? "当前登录启动项不可用，或由其他安装位置管理。" : hint}</FieldDescription>
        </FieldContent>
        <Switch id={key} aria-label={label} disabled={saving || options?.[key] == null} checked={!!options?.[key]}
          onCheckedChange={checked => change(key, checked)} />
      </Field>
    ))}
    {error && <p role="alert" className="p-3 text-sm text-destructive">{error}</p>}
  </div>
}

export function startupSettingsFor(platform?: string) {
  return platform === "Windows" || platform === "Linux"
}

export function Preferences({ page, runtime, appearance, close, update }: {
  page: SettingsPage
  runtime?: Runtime
  appearance: ReturnType<typeof useAppearance>
  close: () => void
  update?: () => void
}) {
  const info = runtime?.state === "ready" ? runtime.info : undefined
  const modes = [["auto", "跟随系统", Laptop], ["light", "浅色", Sun], ["dark", "深色", Moon]] as const
  return <Dialog open onOpenChange={open => { if (!open) close() }}>
    <DialogContent className="settings-dialog max-h-[calc(100dvh-2rem)] gap-4 overflow-y-auto sm:max-w-xl">
      <DialogHeader>
        <DialogTitle>设置</DialogTitle>
        <DialogDescription className="sr-only">管理启动、外观和应用信息</DialogDescription>
      </DialogHeader>
      <Tabs defaultValue={page} className="gap-4">
        <TabsList className="w-full" aria-label="设置分类">
          <TabsTrigger value="general"><Settings2 />通用</TabsTrigger>
          <TabsTrigger value="appearance"><Palette />外观</TabsTrigger>
          <TabsTrigger value="about"><Info />关于</TabsTrigger>
        </TabsList>
        <TabsContent value="general" className="space-y-4">
          {startupSettingsFor(info?.platform) ? <StartupOptions /> :
            <p className="text-sm text-muted-foreground">开机启动与系统托盘仅在 Windows 和 Linux 桌面版提供。</p>}
          <div className="preference-group">
            <Item>
              <ItemContent>
                <ItemTitle>软件更新</ItemTitle>
                <ItemDescription>{info ? "当前版本 v" + info.version : "浏览器预览"} · {update ? "启动时自动检查" : "此平台暂不支持"}</ItemDescription>
              </ItemContent>
              {update && <Button variant="outline" size="sm" onClick={update}>检查更新</Button>}
            </Item>
          </div>
          {info && <Button className="w-full text-destructive" variant="outline" onClick={() => {
            close()
            void requestExit("request").catch(() => toast.add({ type: "error", title: "退出失败，请重试" }))
          }}><Power />退出应用</Button>}
        </TabsContent>
        <TabsContent value="appearance" className="space-y-4">
          <RadioGroup aria-label="外观模式" className="grid-cols-3" value={appearance.scheme}
            onValueChange={scheme => appearance.change({ scheme: scheme as Scheme })}>
            {modes.map(([id, name, Icon]) => <Label key={id} className="leading-5 choice justify-center px-1">
              <RadioGroupItem aria-label={name} value={id} className="sr-only" /><Icon className="size-4" />{name}
            </Label>)}
          </RadioGroup>
          <Separator />
          <RadioGroup aria-label="主题配色" className="grid-cols-4 gap-3" value={appearance.theme}
            onValueChange={theme => appearance.change({ theme: theme as Theme })}>
            {themes.map(([id, label, tint, a, b, c]) => <Label key={id} className="theme-option leading-5"
              style={{ "--tint": tint, "--wave-a": a, "--wave-b": b, "--wave-c": c } as CSSProperties}>
              <RadioGroupItem value={id} aria-label={label} className="sr-only" />
              <span className="wallpaper">{id === appearance.theme && <Check />}</span>{label}
            </Label>)}
          </RadioGroup>
        </TabsContent>
        <TabsContent value="about" className="space-y-4">
          <div className="flex flex-col items-center gap-2 py-2">
            <img alt="" src="./app-icon.svg" className="size-14 rounded-2xl shadow-sm" />
            <h3 className="text-lg font-semibold">Application Proxy</h3>
          </div>
          <div className="preference-group">
            <Item>
              <ItemTitle>GitHub</ItemTitle>
              <span className="ml-auto break-all text-xs select-text">{homepage}</span>
              <Button size="icon-xs" variant="ghost" aria-label="复制 GitHub 地址" title="复制 GitHub 地址" onClick={async () => {
                try {
                  await navigator.clipboard.writeText(homepage)
                  toast.add({ type: "success", title: "已复制 GitHub 地址" })
                } catch { toast.add({ type: "error", title: "复制失败，请选中地址后手动复制" }) }
              }}><Copy /></Button>
            </Item>
            <Item><ItemTitle>作者</ItemTitle><span className="ml-auto select-text">{author}</span></Item>
            <Item><ItemTitle>开源协议</ItemTitle><Badge className="ml-auto" variant="secondary">{license}</Badge></Item>
          </div>
        </TabsContent>
      </Tabs>
    </DialogContent>
  </Dialog>
}
