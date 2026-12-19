import { FieldSet, FieldLegend, FieldError } from "@/components/ui/field"
import { Label } from "@/components/ui/label"
import { useState, type FormEvent, type RefObject } from "react"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { Switch } from "@/components/ui/switch"
import type { CredentialStatus, Edit, ProxyConfig } from "@/lib/proxy"

interface Props {
  proxy?: ProxyConfig
  canLogin?: boolean
  windows?: boolean
  credential?: CredentialStatus
  vaultAvailable?: boolean
  passwordRef?: RefObject<HTMLInputElement | null>
  onSubmit: (edit: Edit) => void
}

export function ProxyForm({ proxy, onSubmit, canLogin, windows, credential, vaultAvailable, passwordRef }: Props) {
  const [kind, setKind] = useState(proxy?.kind ?? "http")
  const [login, setLogin] = useState(proxy?.auth.mode === "password")
  const [message, setMessage] = useState("")
  const [clear, setClear] = useState(false)
  const [rememberRequested, setRemember] = useState(credential?.remember ?? false)
  const remember = !!vaultAvailable && rememberRequested
  const hasPassword = !!credential && !credential.needsPassword

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const data = new FormData(event.currentTarget)
    const name = String(data.get("name")).trim()
    const host = String(data.get("host")).trim()
    const port = Number(data.get("port"))
    const username = String(data.get("username") ?? "").trim()
    if (!name) return setMessage("请填写代理名称。")
    if (!host || /[\s/@?#]/.test(host)) return setMessage("请填写主机名或 IP 地址，不要包含协议和路径。")
    if (login && !username) return setMessage("请填写账号。")
    const replacement = !!passwordRef?.current?.value
    const changed = proxy && (proxy.host !== host || proxy.port !== port || proxy.kind !== kind ||
      proxy.auth.mode !== "password" || proxy.auth.username !== username)
    if (login && canLogin && !clear && !replacement) {
      if (changed && hasPassword) return setMessage("代理或账号已更改，请填写新密码或明确清除旧密码。")
      if (!hasPassword) return setMessage("请填写代理密码。")
    }
    setMessage("")
    onSubmit({ command: "save_proxy", request: {
      id: proxy?.id, name, host, port, kind,
      auth: !login ? { mode: "none" } : !canLogin ? { mode: "password", username } : {
        mode: "password", username, remember: !clear && remember,
        secretAction: clear ? "clear" : replacement ? "replace" : "keep",
      },
    } })
  }

  return (
    <form id="edit" className="grid gap-4" onSubmit={submit}>
      <Label className="grid field leading-5">
        代理名称
        <Input autoFocus name="name" placeholder="例如 公司网络" defaultValue={proxy?.name} required />
      </Label>
      <FieldSet>
        <FieldLegend variant="label" className="mb-1.5 font-medium">代理类型</FieldLegend>
        <RadioGroup className="grid-cols-2" aria-label="代理类型" value={kind} onValueChange={value => setKind(value === "http" ? "http" : "socks5")}>
          {(["http", "socks5"] as const).map(value => (
            <Label key={value} className="leading-5 choice">
              <RadioGroupItem value={value} aria-label={value.toUpperCase()} />{value.toUpperCase()}
            </Label>
          ))}
        </RadioGroup>
      </FieldSet>
      <div className="grid grid-cols-[1fr_6.5rem] gap-3">
        <Label className="grid field leading-5">
          主机地址
          <Input name="host" placeholder="127.0.0.1" required spellCheck={false} defaultValue={proxy?.host} />
        </Label>
        <Label className="grid field leading-5">
          端口
          <Input type="number" name="port" min={1} max={65535} required placeholder={kind === "http" ? "8080" : "1080"} defaultValue={proxy?.port} />
        </Label>
      </div>
      <Label className="flex cursor-pointer items-center justify-between gap-2 border-t pt-4 font-medium">
        需要账号密码
        <Switch aria-label="需要账号密码" checked={login} onCheckedChange={checked => {
          setLogin(checked)
          setClear(false)
          setMessage("")
        }} />
      </Label>
      {login && <Label className="grid field leading-5">
        账号
        <Input name="username" required autoComplete="off" defaultValue={proxy?.auth.mode === "password" ? proxy.auth.username : ""} />
        {!canLogin && <span className="text-xs font-normal text-muted-foreground">预览模式不接收密码。</span>}
      </Label>}
      {login && canLogin && <div className="grid gap-3">
        <Label className="grid field leading-5">
          密码
          <Input type="password" ref={passwordRef} autoComplete="new-password" disabled={clear}
            placeholder={clear ? "保存后清除" : hasPassword ? "留空保留当前密码" : "请输入代理密码"} />
        </Label>
        {(hasPassword || credential?.remember) && <Label className="flex items-center gap-2">
          <Checkbox aria-label="清除已有密码" checked={clear} onCheckedChange={checked => {
            setClear(checked)
            if (passwordRef?.current) passwordRef.current.value = ""
          }} />清除已有密码
        </Label>}
        {vaultAvailable ? <Label className="flex items-center gap-2">
          <Checkbox aria-label="在本机安全记住密码" disabled={clear} checked={!clear && remember}
            onCheckedChange={setRemember} />在本机安全记住密码
        </Label> : <p className="text-xs text-muted-foreground">本机凭据库不可用，密码仅在本次运行中使用。</p>}
        <p className="text-xs leading-5 text-muted-foreground">
          {windows ? "启动时通过临时本机端口转发，使用期间请保持本工具运行。HTTP 代理需支持 CONNECT。" : "当前平台未开放带密码的代理启动。"}
        </p>
        <p className="text-xs leading-5 text-muted-foreground">
          {kind === "http" ? "HTTP Basic" : "SOCKS5 账号密码认证"}本身不加密密码。请仅使用可信且有传输保护的代理。
          {vaultAvailable && !remember && !clear && "退出后需重新输入密码。"}
          {!vaultAvailable && credential?.remember && "原有密码需待凭据库恢复后清除。"}
        </p>
      </div>}
      {message && <FieldError>{message}</FieldError>}
    </form>
  )
}
