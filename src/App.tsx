import { useEffect, useState } from "react"
import { Info, Moon, RefreshCw, Sun } from "lucide-react"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogTrigger,
} from "@/components/ui/dialog"
import { readRuntime, type Runtime } from "@/lib/runtime"

const messages = {
  loading: ["正在连接桌面端", "正在读取本机运行信息…"],
  ready: ["桌面端已就绪", "尚未启用代理，应用流量仍按系统设置连接。"],
  preview: ["浏览器预览", "当前仅显示界面。请在桌面端查看本机运行信息。"],
  error: ["无法连接桌面端", "读取运行信息失败，请重试。"],
}

function RuntimeDialog({ runtime }: { runtime: Runtime }) {
  const details = runtime.state === "ready"
    ? [["应用版本", runtime.info.version], ["目标平台", runtime.info.platform], ["处理器架构", runtime.info.arch]]
    : [["运行模式", "浏览器预览"], ["桌面端", "未连接"]]

  return (
    <Dialog>
      <DialogTrigger render={<Button size="lg" />}>
        <Info data-icon="inline-start" />
        运行信息
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>运行信息</DialogTitle>
          <DialogDescription>Application Proxy</DialogDescription>
        </DialogHeader>
        <dl className="flex flex-col gap-3">
          {details.map(([name, value]) => (
            <div key={name} className="flex justify-between">
              <dt className="text-muted-foreground">{name}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </DialogContent>
    </Dialog>
  )
}

export function App() {
  const [dark, setDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches)
  const [runtime, setRuntime] = useState<Runtime>({ state: "loading" })
  const [title, description] = messages[runtime.state]

  useEffect(() => {
    document.documentElement.classList.toggle("dark", dark)
  }, [dark])

  useEffect(() => {
    if (runtime.state !== "loading") return
    let active = true
    readRuntime().then(result => {
      if (active) setRuntime(result)
    })
    return () => { active = false }
  }, [runtime.state])

  return (
    <div className="flex min-h-dvh flex-col">
      <header className="flex items-center gap-3 px-6 py-4">
        <img src="/app-icon.svg" alt="" className="size-8" />
        <span className="font-semibold tracking-tight">Application Proxy</span>
        {runtime.state === "ready" && <Badge variant="secondary">v{runtime.info.version}</Badge>}
        <Button
          className="ml-auto" variant="outline" size="icon"
          aria-label={dark ? "切换浅色主题" : "切换深色主题"}
          onClick={() => setDark(!dark)}
        >
          {dark ? <Sun /> : <Moon />}
        </Button>
      </header>
      <main className="flex flex-1 flex-col items-center justify-center gap-6 px-6 pb-16 text-center">
        <div className="network-art grid w-full max-w-lg place-items-center" aria-hidden="true">
          <svg className="col-start-1 row-start-1 w-full text-primary" viewBox="0 0 480 128" fill="none">
            <g stroke="currentColor" strokeOpacity=".35" strokeWidth="1.5">
              <path d="M50 28h76c40 0 32 36 76 36h76c44 0 36-36 76-36h76M50 100h76c40 0 32-36 76-36h76c44 0 36 36 76 36h76" />
              <path d="M25 64h430" strokeDasharray="3 6" />
            </g>
            {[50, 430].map(x => (
              <g key={x} fill="currentColor">
                <circle cx={x} cy="28" r="4" />
                <circle cx={x} cy="100" r="4" />
                <circle cx={x < 240 ? 95 : 385} cy="64" r="3" />
              </g>
            ))}
          </svg>
          <img src="/app-icon.svg" alt="" className="col-start-1 row-start-1 size-20 rounded-[25%] shadow-xl shadow-primary/20 ring-8 ring-background" />
        </div>
        <div role="status" className="flex flex-col gap-2">
          <h1 className="text-3xl font-semibold tracking-tight">{title}</h1>
          <p className="text-sm text-muted-foreground">{description}</p>
        </div>
        {runtime.state === "error" ? (
          <Button onClick={() => setRuntime({ state: "loading" })}>
            <RefreshCw data-icon="inline-start" />重试
          </Button>
        ) : runtime.state !== "loading" && <RuntimeDialog runtime={runtime} />}
      </main>
    </div>
  )
}
