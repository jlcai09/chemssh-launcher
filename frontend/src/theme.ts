import { computed, ref } from 'vue'
import { api } from './api'

export type ThemePreference = 'system' | 'light' | 'dark'
export type ResolvedTheme = 'light' | 'dark'

const THEME_STORAGE_KEY = 'chemssh-launcher.theme'
const THEME_CHANNEL = 'chemssh-launcher:theme'

const systemPrefersDark = ref(detectSystemDark())
export const themePreference = ref<ThemePreference>(readStoredTheme())
export const resolvedTheme = computed<ResolvedTheme>(() => {
  if (themePreference.value === 'dark') return 'dark'
  if (themePreference.value === 'light') return 'light'
  return systemPrefersDark.value ? 'dark' : 'light'
})

let themeChannel: BroadcastChannel | null = null
let mediaListenerInstalled = false

function detectSystemDark(): boolean {
  try {
    return typeof window !== 'undefined' && window.matchMedia?.('(prefers-color-scheme: dark)').matches === true
  } catch {
    return false
  }
}

function isThemePreference(value: unknown): value is ThemePreference {
  return value === 'system' || value === 'light' || value === 'dark'
}

function readStoredTheme(): ThemePreference {
  try {
    const raw = localStorage.getItem(THEME_STORAGE_KEY)
    if (isThemePreference(raw)) return raw
  } catch {
    // ignore storage errors
  }
  return 'system'
}

function writeStoredTheme(pref: ThemePreference) {
  try {
    localStorage.setItem(THEME_STORAGE_KEY, pref)
  } catch {
    // ignore storage errors
  }
}

function syncDocumentTheme() {
  if (typeof document === 'undefined') return
  const dark = resolvedTheme.value === 'dark'
  document.documentElement.dataset.theme = dark ? 'dark' : 'light'
  document.documentElement.classList.toggle('dark', dark)
}

function applyThemePreference(pref: ThemePreference) {
  themePreference.value = pref
  writeStoredTheme(pref)
  syncDocumentTheme()
}

function ensureThemeListeners() {
  if (!mediaListenerInstalled && typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    mediaListenerInstalled = true
    const mq = window.matchMedia('(prefers-color-scheme: dark)')
    const onChange = (event: MediaQueryListEvent) => {
      systemPrefersDark.value = event.matches
      syncDocumentTheme()
    }
    if (typeof mq.addEventListener === 'function') {
      mq.addEventListener('change', onChange)
    }
  }
  if (!themeChannel && typeof BroadcastChannel !== 'undefined') {
    themeChannel = new BroadcastChannel(THEME_CHANNEL)
    themeChannel.addEventListener('message', event => {
      const pref = event.data?.theme
      if (isThemePreference(pref)) applyThemePreference(pref)
    })
  }
}

function broadcastThemePreference(pref: ThemePreference) {
  ensureThemeListeners()
  themeChannel?.postMessage({ theme: pref })
}

export async function initTheme() {
  ensureThemeListeners()
  syncDocumentTheme()
  try {
    const settings = await Promise.race([
      api<{ theme?: string }>('/api/ui-settings'),
      new Promise<never>((_, reject) => window.setTimeout(() => reject(new Error('timeout')), 1200)),
    ])
    if (isThemePreference(settings.theme)) {
      applyThemePreference(settings.theme)
    }
  } catch {
    syncDocumentTheme()
  }
}

export async function setThemePreference(preference: ThemePreference) {
  const previous = themePreference.value
  if (previous === preference) return
  applyThemePreference(preference)
  broadcastThemePreference(preference)
  try {
    const currentSettings = await api<Record<string, unknown>>('/api/ui-settings').catch(() => ({}))
    await api('/api/ui-settings', {
      method: 'PUT',
      body: JSON.stringify({ ...currentSettings, theme: preference }),
    })
  } catch (error) {
    applyThemePreference(previous)
    broadcastThemePreference(previous)
    throw error
  }
}

export function cycleThemePreference(): Promise<void> {
  const next: ThemePreference =
    resolvedTheme.value === 'dark' ? 'light' : 'dark'
  return setThemePreference(next)
}
