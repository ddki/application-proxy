import { invoke, isTauri } from "@tauri-apps/api/core"

interface RuntimeInfo {
  platform: string
  arch: string
  version: string
}

export type Runtime =
  | { state: "loading" | "preview" | "error" }
  | { state: "ready"; info: RuntimeInfo }

export async function readRuntime(): Promise<Runtime> {
  if (!isTauri()) return { state: "preview" }

  try {
    const info = await invoke<RuntimeInfo>("runtime_info")
    return { state: "ready", info }
  } catch (error) {
    console.error("runtime_info failed", error)
    return { state: "error" }
  }
}
