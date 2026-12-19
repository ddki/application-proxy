import { useEffect, useLayoutEffect, useState } from "react"

export const themes = [
  ["ocean", "海湾", "#1965df", "#84bdff", "#97ddff", "#b1b4fe"],
  ["violet", "紫藤", "#7644d7", "#b399ff", "#e9b5ff", "#969fff"],
  ["rose", "樱花", "#bb3465", "#ff91ba", "#ffcbda", "#ffc187"],
  ["amber", "琥珀", "#ad5508", "#ffa852", "#ffe98f", "#ff9179"],
  ["mint", "薄荷", "#007f79", "#42d8bb", "#96e7fe", "#a0ecbf"],
  ["forest", "松林", "#39782e", "#7dc770", "#c2ec86", "#6ac0ab"],
  ["indigo", "星河", "#4845be", "#7882ff", "#89b8fc", "#c376ed"],
  ["slate", "石墨", "#475569", "#9dacbf", "#c9d1dc", "#a3a1b8"],
] as const
export type Theme = (typeof themes)[number][0]
export type Scheme = "auto" | "light" | "dark"
const key = "appearance.v1"

function load(): { theme: Theme; scheme: Scheme } {
  try {
    const saved = JSON.parse(localStorage.getItem(key) || "{}")
    if (themes.some(([id]) => id === saved.theme) && ["auto", "light", "dark"].includes(saved.scheme)) return saved
  } catch { /* Storage may be disabled in a preview. */ }
  return { theme: "ocean", scheme: "auto" }
}

export function useAppearance() {
  const [value, set] = useState(load)
  const [systemDark, setSystemDark] = useState(() => typeof matchMedia === "function" && matchMedia("(prefers-color-scheme: dark)").matches)
  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)")
    const update = () => setSystemDark(media.matches)
    media.addEventListener("change", update)
    return () => media.removeEventListener("change", update)
  }, [])
  useLayoutEffect(() => {
    const root = document.documentElement
    const [, , primary, a, b, c] = themes.find(([id]) => id === value.theme) ?? themes[0]
    root.classList.toggle("dark", value.scheme === "auto" ? systemDark : value.scheme === "dark")
    root.dataset.theme = value.theme
    root.style.setProperty("--tint", primary)
    root.style.setProperty("--wave-a", a)
    root.style.setProperty("--wave-b", b)
    root.style.setProperty("--wave-c", c)
  }, [value, systemDark])
  function change(next: Partial<typeof value>) {
    const updated = { ...value, ...next }
    set(updated)
    try { localStorage.setItem(key, JSON.stringify(updated)) } catch { /* Session only. */ }
  }
  return { ...value, change }
}
