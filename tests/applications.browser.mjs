// Runs an isolated browser with synthetic IPC data and no desktop permissions.
import { build } from "vite"
import { execFileSync } from "node:child_process"
import { copyFileSync, existsSync, mkdtempSync, readdirSync, writeFileSync, rmSync, realpathSync } from "node:fs"
import { join, resolve, dirname, basename } from "node:path"
import { pathToFileURL } from "node:url"
import { tmpdir } from "node:os"

// On Windows an Edge launcher may return before the child writes --dump-dom.
// Prefer an installed Playwright Chromium, without downloading a browser.
function windowsChromium() {
  if (process.platform !== "win32" || !process.env.LOCALAPPDATA) return []
  const cache = join(process.env.LOCALAPPDATA, "ms-playwright")
  if (!existsSync(cache)) return []
  return readdirSync(cache)
    .filter(name => /^chromium-\d+$/.test(name))
    .sort((a, b) => b.localeCompare(a, "en", { numeric: true }))
    .map(name => join(cache, name, "chrome-win64", "chrome.exe"))
}

const browser = process.env.TEST_BROWSER || [
  ...windowsChromium(),
  join(process.env["ProgramFiles(x86)"] ?? "", "Microsoft/Edge/Application/msedge.exe"),
  "/usr/bin/chromium", "/usr/bin/google-chrome", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
].find(path => existsSync(path))
if (!browser) throw new Error("Set TEST_BROWSER to a Chromium executable")
const temp = realpathSync(tmpdir())
const work = mkdtempSync(join(temp, "proxy-apps-"))
process.once("exit", () => {
  if (dirname(realpathSync(work)) === temp && basename(work).startsWith("proxy-apps-")) {
    rmSync(work, { recursive: true, maxRetries: 3 })
  }
})
const [{ output }] = await build({
  logLevel: "error", publicDir: false, define: { "process.env.NODE_ENV": JSON.stringify("production") },
  build: {
    write: false, lib: { entry: resolve("tests/applications.browser.tsx"), name: "Test", formats: ["iife"] },
  },
}).then(result => Array.isArray(result) ? result : [result])
const app = output.find(file => file.type === "chunk")
const css = output.find(file => file.fileName.endsWith(".css"))
copyFileSync(resolve("public/app-icon.svg"), join(work, "app-icon.svg"))
writeFileSync(join(work, "test.js"), app.code)
writeFileSync(join(work, "test.css"), css.source)
writeFileSync(join(work, "index.html"),
  '<!doctype html><meta charset="utf-8"><title>waiting</title><link rel="stylesheet" href="test.css"><div id="root"></div><script>window.onerror = msg => { document.title = "ERROR " + msg }</script><script src="test.js"></script>')
for (const size of ["960,640", "540,420"]) {
  const html = execFileSync(browser, [
    "--headless", "--no-sandbox", "--disable-gpu", "--no-first-run", "--disable-background-networking", "--disable-extensions",
    "--user-data-dir=" + join(work, "profile"), "--window-size=" + size,
    "--virtual-time-budget=15000", "--dump-dom", pathToFileURL(join(work, "index.html")).href,
  ], { encoding: "utf8", timeout: 30000, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] })
  if (!html.trim()) throw new Error("No DOM from " + basename(browser) + ". Set TEST_BROWSER to a Chromium executable.")
  const result = html.match(/<title>(.*?)<\/title>/)?.[1]
  console.log(size, result)
  if (result !== "PASS") throw new Error("Browser test failed " + html.replace(/<[^>]*>/g, "").slice(-500))
}
