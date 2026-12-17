import { useState, type FormEvent, type RefObject } from "react"
import type { CredentialStatus, Edit, ProxyConfig } from "@/lib/proxy"

interface Props {
  proxy?: ProxyConfig
  canLogin?: boolean
  credential?: CredentialStatus
  vaultAvailable?: boolean
  passwordRef?: RefObject<HTMLInputElement | null>
  onSubmit: (edit: Edit) => void
}

export function ProxyForm({ proxy, onSubmit, canLogin, credential, vaultAvailable, passwordRef }: Props) {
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
      if (!hasPassword && remember) return setMessage("请输入需要记住的密码。")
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
      <label className="field">
        代理名称
        <input autoFocus name="name" placeholder="例如：公司网络" defaultValue={proxy?.name} required />
      </label>
      <fieldset>
        <legend className="mb-1.5 font-medium">代理类型</legend>
        <div className="grid grid-cols-2 gap-2">
          {(["http", "socks5"] as const).map(value => (
            <label key={value} className="choice">
              <input type="radio" name="kind" checked={value === kind} onChange={() => setKind(value)} />
              {value.toUpperCase()}
            </label>
          ))}
        </div>
      </fieldset>
      <div className="grid grid-cols-[1fr_6.5rem] gap-3">
        <label className="field">
          主机地址
          <input name="host" placeholder="127.0.0.1" required spellCheck={false} defaultValue={proxy?.host} />
        </label>
        <label className="field">
          端口
          <input type="number" name="port" min={1} max={65535} required placeholder={kind === "http" ? "8080" : "1080"} defaultValue={proxy?.port} />
        </label>
      </div>
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={login} onChange={event => { setLogin(event.target.checked); setClear(false); setMessage("") }} />
        需要账号密码
      </label>
      {login && <label className="field">
        账号
        <input name="username" required autoComplete="off" defaultValue={proxy?.auth.mode === "password" ? proxy.auth.username : ""} />
        {!canLogin && <span className="text-xs font-normal text-muted-foreground">目前只保存账号，暂不接收密码。</span>}
      </label>}
      {login && canLogin && <div className="grid gap-3">
        <label className="field">
          密码
          <input type="password" ref={passwordRef} autoComplete="new-password" disabled={clear}
            placeholder={clear ? "保存后清除" : hasPassword ? "留空保留当前密码" : "启用前需要填写"} />
        </label>
        {(hasPassword || credential?.remember) && <label className="flex items-center gap-2">
          <input type="checkbox" checked={clear} onChange={event => {
            setClear(event.target.checked)
            if (passwordRef?.current) passwordRef.current.value = ""
          }} />清除已有密码
        </label>}
        {vaultAvailable ? <label className="flex items-center gap-2">
          <input type="checkbox" disabled={clear} checked={!clear && remember}
            onChange={event => setRemember(event.target.checked)} />在本机安全记住密码
        </label> : <p className="text-xs text-muted-foreground">本机凭据库不可用，密码仅在本次运行中使用。</p>}
        <p className="text-xs leading-5 text-muted-foreground">
          {kind === "http" ? "HTTP Basic" : "SOCKS5 账号密码认证"}本身不加密密码。请仅使用可信且有传输保护的代理。
          {vaultAvailable && !remember && !clear && "退出后需重新输入密码。"}
          {!vaultAvailable && credential?.remember && "原有密码需待凭据库恢复后清除。"}
        </p>
      </div>}
      {message && <p role="alert" className="text-destructive">{message}</p>}
    </form>
  )
}
