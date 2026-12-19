export interface SessionTabURL {
  url: string
}

export interface ShellSessionStatus {
  profile_id: string
  name: string
  open_seq: number
  open_browser: boolean
  auto_reconnected: boolean
  running: boolean
  forwarding: boolean
  phase: string
  url: string
}

export type SessionReloadCheck = 'local' | 'reachable' | 'unreachable' | 'inactive'

export function sessionReloadWarning(check: SessionReloadCheck, offline: boolean) {
  if (check === 'local') return null
  if (offline) return 'shell.reloadOffline'
  if (check === 'inactive') return 'shell.reloadInactive'
  if (check !== 'reachable') return 'shell.reloadUnreachable'
  return null
}

function absoluteURL(value: string, origin: string) {
  try {
    return new URL(value, origin).href
  } catch {
    return value
  }
}

export function chemsshProfileIDOf(url: string, origin: string) {
  if (!url || url === 'about:blank') return ''
  try {
    const parsed = new URL(url, origin)
    const isLocal =
      parsed.origin === origin ||
      parsed.hostname === '127.0.0.1' ||
      parsed.hostname === 'localhost'
    if (!isLocal) return ''
    const parts = parsed.pathname.split('/').filter(Boolean)
    const isChemssh =
      (parsed.origin === origin && parsed.pathname === '/chemssh-wait') ||
      parts[0] === 'chemssh' ||
      parts[1] === 'chemssh'
    if (!isChemssh) return ''
    return parsed.searchParams.get('profile_id')?.trim() || ''
  } catch {
    return ''
  }
}

export function sessionTargetOf(url: string, origin: string) {
  try {
    const parsed = new URL(url, origin)
    if (parsed.origin === origin && parsed.pathname === '/chemssh-wait') {
      return absoluteURL(parsed.searchParams.get('target') || '', origin)
    }
  } catch {
    return absoluteURL(url, origin)
  }
  return absoluteURL(url, origin)
}

// A background reconnect can finish out of order, without ever becoming the
// launcher's active session. Compare against this tab's own generation.
export function recoveredSessionURL(url: string, status: ShellSessionStatus | undefined, origin: string) {
  if (!status?.running || !status.forwarding || status.phase !== 'ready' || !status.url) return ''
  if (!status.profile_id || chemsshProfileIDOf(url, origin) !== status.profile_id) return ''
  const target = sessionTargetOf(url, origin)
  if (target === status.url) return url === target ? '' : target
  if (!status.auto_reconnected) return ''
  try {
    const seq = Number(new URL(target).searchParams.get('launcher_open_seq'))
    return status.open_seq > seq ? status.url : ''
  } catch {
    return ''
  }
}

export function findSessionTab<T extends SessionTabURL>(
  tabs: T[],
  target: string,
  profileID: string,
  origin: string
) {
  const finalTarget = absoluteURL(target, origin)
  return tabs.find(tab =>
    sessionTargetOf(tab.url, origin) === finalTarget ||
    (profileID && chemsshProfileIDOf(tab.url, origin) === profileID)
  )
}

export type SessionTabAction =
  | { type: 'ignore' }
  | { type: 'create' }
  | { type: 'reuse'; id: string; navigate: boolean; activate: boolean }

export function planSessionTabUpdate<T extends SessionTabURL & { id: string }>(
  tabs: T[],
  activeID: string,
  target: string,
  profileID: string,
  origin: string,
  autoReconnected: boolean
): SessionTabAction {
  const finalTarget = absoluteURL(target, origin)
  const existing = findSessionTab(tabs, finalTarget, profileID, origin)
  if (existing) {
    return {
      type: 'reuse',
      id: existing.id,
      navigate: sessionTargetOf(existing.url, origin) !== finalTarget,
      activate: !autoReconnected || existing.id === activeID
    }
  }
  if (autoReconnected) {
    return { type: 'ignore' }
  }
  return { type: 'create' }
}
