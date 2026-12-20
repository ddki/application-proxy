import { useEffect, useState } from "react"
import { RefreshCw } from "lucide-react"
import { Toaster } from "@/components/ui/toast"
import { TooltipProvider } from "@/components/ui/tooltip"
import { Workspace } from "@/components/Workspace"
import { Button } from "@/components/ui/button"
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from "@/components/ui/dialog"
import { onExitProgress, onExitRequest, requestExit } from "@/lib/proxy"
import { readRuntime, type Runtime } from "@/lib/runtime"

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
  const [runtime, setRuntime] = useState<Runtime>({ state: "loading" })

  useEffect(() => {
    if (runtime.state !== "loading") return
    let active = true
    readRuntime().then(result => {
      if (active) setRuntime(result)
    })
    return () => { active = false }
  }, [runtime.state])

  return (
    <TooltipProvider delay={400}>
      <Toaster limit={3} timeout={5000}>
        <div className="flex h-dvh flex-col">
          {runtime.state !== "preview" && <ExitControl ready={runtime.state === "ready"} />}
          {runtime.state === "ready" || runtime.state === "preview" ?
            <Workspace runtime={runtime} preview={runtime.state === "preview"} native={runtime.state === "ready" && (runtime.info.platform === "Windows" || runtime.info.platform === "Linux")} /> :
            <main className="m-auto grid justify-items-center gap-4 p-8">
              <p role="status">{runtime.state === "error" ? "无法连接桌面端，请重试。" : "正在读取本机运行信息…"}</p>
              {runtime.state === "error" && <Button onClick={() => setRuntime({ state: "loading" })}>
                <RefreshCw />重试
              </Button>}
            </main>}
        </div>
      </Toaster>
    </TooltipProvider>
  )
}
