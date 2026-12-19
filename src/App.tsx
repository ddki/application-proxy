import { useEffect, useState } from "react"
import { Info, LogOut, Moon, RefreshCw, Sun } from "lucide-react"
import { UpdateControl } from "@/components/UpdateControl"
import { Workspace } from "@/components/Workspace"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, DialogTrigger,
} from "@/components/ui/dialog"
import { onExitProgress, onExitRequest, requestExit } from "@/lib/proxy"
import { readRuntime, type Runtime } from "@/lib/runtime"

function RuntimeDialog({ runtime }: { runtime: Runtime }) {
  const details = runtime.state === "ready"
    ? [["应用版本", runtime.info.version], ["目标平台", runtime.info.platform], ["处理器架构", runtime.info.arch]]
    : [["运行模式", "浏览器预览"], ["桌面端", "未连接"]]

  return (
    <Dialog>
      <DialogTrigger render={<Button size="icon" variant="ghost" aria-label="运行信息" title="运行信息" />}>
        <Info />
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

function ExitControl({ ready }: { ready: boolean }) {
  const [token, setToken] = useState("")
  const [affected, setAffected] = useState<string[]>([])
  const [remaining, setRemaining] = useState<number>()
  const [error, setError] = useState(false)
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    function quit(event: KeyboardEvent) {
      if (ready && !document.querySelector('[role="dialog"][data-open]') && event.ctrlKey && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "q") {
        event.preventDefault()
        if (!event.repeat) void requestExit("request").catch(() => setError(true))
      }
    }
    window.addEventListener("keydown", quit)
    let active = true
    const registration = onExitRequest(next => {
      if (!active) return
      requestExit("shown", next.token).then(() => {
        if (active) { setError(false); setToken(next.token); setAffected(next.affected) }
      }, () => { if (active) setError(true) })
    })
    const progress = onExitProgress(seconds => {
      if (active) {
        setToken("")
        setError(false)
        setRemaining(seconds)
      }
    })
    for (const subscription of [registration, progress]) {
      subscription.catch(() => { if (active) setError(true) })
    }
    return () => {
      active = false
      window.removeEventListener("keydown", quit)
      for (const subscription of [registration, progress]) {
        void subscription.then(stop => stop()).catch(() => {})
      }
    }
  }, [ready])

  async function respond(action: "confirm" | "cancel") {
    if (busy || !token) return
    setBusy(true)
    try {
      await requestExit(action, token)
      setToken("")
    } catch { setError(true) }
    finally { setBusy(false) }
  }

  const affectedList = affected.length > 0 && <ul className="max-h-32 space-y-1 overflow-y-auto text-xs" aria-label="受影响应用">
    {affected.map(path => <li key={path} className="break-all">{path}</li>)}
  </ul>
  async function requestOrRetryExit() {
    if (busy) return
    setBusy(true)
    setError(false)
    try { await requestExit("request") }
    catch { setError(true) }
    finally { setBusy(false) }
  }

  return <>
    {ready && <Button variant="ghost" size="icon" aria-label="退出" title="退出"
      disabled={busy} onClick={requestOrRetryExit}><LogOut /></Button>}
    {error && !token && remaining === undefined && <span role="alert" className="text-xs text-destructive">请尝试关闭窗口</span>}
    {remaining !== undefined && <Dialog open>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>{remaining ? "正在结束转发" : "未能确认清理完成"}</DialogTitle>
          <DialogDescription>{remaining
            ? "已停止接管新连接。剩余连接将在 " + remaining + " 秒内关闭，下载可能中断。"
            : "可能仍有规则或连接未释放。应用可能直接联网，请重试清理。"}</DialogDescription>
          {affectedList}
        </DialogHeader>
        {error && <p role="alert" className="text-sm text-destructive">未能重试清理，请再次尝试或关闭窗口重试。</p>}
        {remaining === 0 && <DialogFooter>
          <Button disabled={busy} onClick={requestOrRetryExit}>重试清理</Button>
        </DialogFooter>}
      </DialogContent>
    </Dialog>}
    {remaining === undefined && <Dialog open={!!token} onOpenChange={open => { if (!open) void respond("cancel") }}>
      <DialogContent showCloseButton={!busy}>
        <DialogHeader>
          <DialogTitle>退出 Application Proxy？</DialogTitle>
          <DialogDescription>已保存的配置会保留。已启动的应用不会关闭，需密码的代理转发会停止。{affected.length > 0 &&
            "确认后立即停止接管新连接，应用可能直接联网。下载等未完成的连接可能在 30 秒后中断。"}</DialogDescription>
          {affectedList}
        </DialogHeader>
        {error && <p role="alert" className="text-sm text-destructive">未能完成退出，请重试。</p>}
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={() => respond("cancel")}>取消</Button>
          <Button disabled={busy} onClick={() => respond("confirm")}>确认退出</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>}
  </>
}

export function App() {
  const [dark, setDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches)
  const [runtime, setRuntime] = useState<Runtime>({ state: "loading" })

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
    <div className="flex h-dvh flex-col">
      <header className="border-b bg-card">
        <div className="mx-auto flex h-14 max-w-6xl items-center gap-2 px-4 sm:px-7">
          <img src="./app-icon.svg" alt="" className="mr-0.5 size-7 shadow-sm" />
          <span className="font-semibold tracking-tight">Application Proxy</span>
          {runtime.state === "ready" && <Badge variant="secondary">v{runtime.info.version}</Badge>}
          <div className="ml-auto flex items-center gap-1 text-muted-foreground">
            {runtime.state === "ready" && runtime.info.updates && <UpdateControl current={runtime.info.version} />}
            <RuntimeDialog runtime={runtime} />
            <Button variant="ghost" size="icon" title={dark ? "切换浅色主题" : "切换深色主题"} aria-label={dark ? "切换浅色主题" : "切换深色主题"} onClick={() => setDark(!dark)}>
              {dark ? <Sun /> : <Moon />}
            </Button>
            {runtime.state !== "preview" && <ExitControl ready={runtime.state === "ready"} />}
          </div>
        </div>
      </header>
      {runtime.state === "ready" || runtime.state === "preview" ?
        <Workspace preview={runtime.state === "preview"} windows={runtime.state === "ready" && runtime.info.platform === "Windows"} /> :
        <main className="m-auto grid justify-items-center gap-4 p-8">
          <p role="status">{runtime.state === "error" ? "无法连接桌面端，请重试。" : "正在读取本机运行信息…"}</p>
          {runtime.state === "error" && <Button onClick={() => setRuntime({ state: "loading" })}>
            <RefreshCw />重试
          </Button>}
        </main>}
    </div>
  )
}
