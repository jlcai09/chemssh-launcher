const LOCAL_CLIPBOARD_ALLOW = 'clipboard-read; clipboard-write'

function isLoopbackHost(hostname: string): boolean {
  const host = hostname.toLowerCase()
  return (
    host === 'localhost' ||
    host === '::1' ||
    host === '[::1]' ||
    /^127(?:\.\d{1,3}){3}$/.test(host)
  )
}

/**
 * Returns the iframe `allow` Permissions-Policy string for a shell tab URL.
 *
 * In Tauri v2 the shell runs on `http://tauri.localhost` (or `tauri://localhost`)
 * while embedded ChemSSH tabs load from the local loopback proxy
 * (`http://127.0.0.1:<port>/...`). Because those origins differ, Chromium/WebView2
 * and WebKit block `navigator.clipboard.readText()` / `writeText()` inside the
 * iframe unless the parent explicitly delegates `clipboard-read` and
 * `clipboard-write`. Untrusted external sites are not granted clipboard access.
 */
export function iframeAllowForURL(url: string, currentOrigin?: string): string | undefined {
  if (!url || url === 'about:blank') return undefined
  const baseOrigin =
    currentOrigin ?? (typeof window !== 'undefined' ? window.location.origin : undefined)
  try {
    const parsed = baseOrigin ? new URL(url, baseOrigin) : new URL(url)
    if (baseOrigin) {
      const base = new URL(baseOrigin)
      if (parsed.protocol === base.protocol && parsed.host.toLowerCase() === base.host.toLowerCase()) {
        return LOCAL_CLIPBOARD_ALLOW
      }
    }
    if (
      (parsed.protocol === 'http:' || parsed.protocol === 'https:') &&
      isLoopbackHost(parsed.hostname)
    ) {
      return LOCAL_CLIPBOARD_ALLOW
    }
  } catch {
    return undefined
  }
  return undefined
}
