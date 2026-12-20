import { invoke, isTauri } from "@tauri-apps/api/core"

interface RuntimeInfo {
  platform: string
  arch: string
  version: string
  updates?: boolean
  install_supported?: boolean
}

export type Runtime =
  | { state: "loading" | "preview" | "error" }
  | { state: "ready"; info: RuntimeInfo }

export async function readRuntime(): Promise<Runtime> {
  if (!isTauri()) return { state: "preview" }

  try {
    const info = await invoke<RuntimeInfo>("runtime_info")
    return { state: "ready", info }
  } catch {
    return { state: "error" }
  }
}

export function checkUpdate() {
  if (!isTauri()) return Promise.reject(new Error("preview"))
  return invoke<string | null>("check_update")
}

export function installUpdate(version: string) {
  if (!isTauri()) return Promise.reject(new Error("preview"))
  return invoke<void>("install_update", { version })
}

export interface DesktopOptions {
  startup: boolean | null
  background: boolean
}

export function readOptions() {
  if (!isTauri()) return Promise.reject(new Error("preview"))
  return invoke<DesktopOptions>("desktop_options")
}

export function setOption(key: keyof DesktopOptions, enabled: boolean) {
  if (!isTauri()) return Promise.reject(new Error("preview"))
  return invoke<DesktopOptions>("set_desktop_option", { key, enabled })
}
