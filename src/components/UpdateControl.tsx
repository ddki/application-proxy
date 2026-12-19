import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { useCallback, useEffect, useState } from "react"
import { Download, LoaderCircle, RefreshCw } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { checkUpdate, installUpdate } from "@/lib/runtime"

export function useUpdates(enabled: boolean, current: string) {
  const [open, setOpen] = useState(false)
  const [version, setVersion] = useState<string | null>(null)
  const [state, setState] = useState<"checking" | "ready" | "error" | "installing" | "failed">("checking")
  const check = useCallback(async () => {
    setState("checking")
    try {
      setVersion(await checkUpdate())
      setState("ready")
    } catch { setState("error") }
  }, [])
  useEffect(() => {
    if (!enabled) return
    const timer = setTimeout(check, 0)
    return () => clearTimeout(timer)
  }, [check, enabled])

  const installing = state === "installing"
  const available = version && state !== "error"
  const title = available ? "有新版本 v" + version : "检查更新"
  async function install() {
    if (!version || installing) return
    setState("installing")
    try { await installUpdate(version) }
    catch { setState("failed") }
  }

  const show = () => {
    if (!enabled) return
    setOpen(true)
    if (state === "error" || (state === "ready" && !version)) void check()
  }
  const button = enabled && <Tooltip>
    <TooltipTrigger render={<Button variant="ghost" size="icon-sm" className="rounded-full text-primary"
      aria-label={title} onClick={show} />}>
      {available ? <Download /> : <RefreshCw className={state === "checking" ? "animate-spin" : undefined} />}
    </TooltipTrigger>
    <TooltipContent>{title}</TooltipContent>
  </Tooltip>
  const dialog = open && <Dialog open onOpenChange={value => { if (!installing) setOpen(value) }}>
      <DialogContent showCloseButton={!installing}>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>当前版本 v{current} · GitHub Releases</DialogDescription>
        </DialogHeader>
        {state === "checking" ? <p role="status">正在检查新版本…</p> :
          state === "error" ? <p role="alert">无法检查更新，请检查网络或稍后重试。</p> :
          state === "failed" ? <p role="alert">更新未能开始。请重新检查版本和安装包，或稍后重试。</p> :
          installing ? <p role="status" className="flex items-center gap-2"><LoaderCircle className="size-4 animate-spin" />正在下载并校验安装包…</p> :
          version ? <p className="text-sm leading-6">校验通过后将退出应用并启动 Windows 安装程序。已保存的配置会保留，需要密码的代理转发会停止。安装包未签名，便携版也将安装到系统。</p> :
          <p role="status">暂时没有可用更新。</p>}
        <DialogFooter>
          <Button variant="outline" disabled={installing} onClick={() => setOpen(false)}>{version ? "稍后" : "关闭"}</Button>
          {state === "error" || state === "failed" ? <Button onClick={check}>重新检查</Button> :
            state === "ready" && version && <Button onClick={install}><Download />下载并安装</Button>}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  return { button, dialog, show }
}
