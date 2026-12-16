import { useState, type FormEvent } from "react"
import type { Edit, ProxyConfig } from "@/lib/proxy"

interface Props {
  proxy?: ProxyConfig
  onSubmit: (edit: Edit) => void
}

export function ProxyForm({ proxy, onSubmit }: Props) {
  const [kind, setKind] = useState(proxy?.kind ?? "http")
  const [login, setLogin] = useState(proxy?.auth.mode === "password")
  const [message, setMessage] = useState("")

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
    setMessage("")
    onSubmit({ command: "save_proxy", request: {
      id: proxy?.id, name, host, port, kind,
      auth: login ? { mode: "password", username } : { mode: "none" },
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
        <input type="checkbox" checked={login} onChange={event => setLogin(event.target.checked)} />
        需要账号密码
      </label>
      {login && <label className="field">
        账号
        <input name="username" required autoComplete="off" defaultValue={proxy?.auth.mode === "password" ? proxy.auth.username : ""} />
        <span className="text-xs font-normal text-muted-foreground">目前只保存账号，暂不接收密码。</span>
      </label>}
      {message && <p role="alert" className="text-destructive">{message}</p>}
    </form>
  )
}
