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

const openSequenceQuery = 'launcher_open_seq'

function compareSessionURL(value: string, origin: string) {
  const url = new URL(value, origin)
  url.searchParams.delete(openSequenceQuery)
  url.searchParams.sort()
  return url.href
}

/** The reconnect generation is bookkeeping, not part of the iframe endpoint. */
export function sameSessionDocument(first: string, second: string, origin: string) {
  const profileID = chemsshProfileIDOf(first, origin)
  if (!profileID || profileID !== chemsshProfileIDOf(second, origin)) return false
  try {
    return compareSessionURL(first, origin) === compareSessionURL(second, origin)
  } catch {
    return false
  }
}

interface RecoverableSessionTab extends SessionTabURL {
  chemsshReady?: boolean
  recoveredOpenSeq?: number
}

export type SessionRecoveryAction =
  | { type: 'ignore' }
  | { type: 'navigate'; url: string }
  | {
      type: 'resume'
      targetOrigin: string
      message: {
        type: 'chemssh-launcher:session-reconnected'
        profileId: string
        authScope: string
        openSeq: number
        url: string
      }
    }

// A reconnect can finish while a different profile is active. Compare with
// this tab's own generation, not the active session's previous URL.
export function planSessionRecovery(
  tab: RecoverableSessionTab,
  status: ShellSessionStatus | undefined,
  origin: string
): SessionRecoveryAction {
  if (!status?.running || !status.forwarding || status.phase !== 'ready' || !status.url) {
    return { type: 'ignore' }
  }
  const profileID = status.profile_id
  if (!profileID || chemsshProfileIDOf(tab.url, origin) !== profileID ||
      chemsshProfileIDOf(status.url, origin) !== profileID) {
    return { type: 'ignore' }
  }
  const current = absoluteURL(tab.url, origin)
  const target = sessionTargetOf(current, origin)
  const recovered = absoluteURL(status.url, origin)
  const waiting = current !== target
  if (target === recovered) return waiting ? { type: 'navigate', url: recovered } : { type: 'ignore' }
  if (!status.auto_reconnected || !Number.isSafeInteger(status.open_seq)) return { type: 'ignore' }

  let url: URL
  try {
    url = new URL(target, origin)
  } catch {
    return { type: 'ignore' }
  }
  const urlSeq = Number(url.searchParams.get(openSequenceQuery))
  const lastHandled = Math.max(Number.isSafeInteger(urlSeq) ? urlSeq : 0, tab.recoveredOpenSeq ?? 0)
  if (status.open_seq <= lastHandled) return { type: 'ignore' }

  // A healthy document already has its xterm buffers and reconnect logic.
  // Wait pages, uninitialized/failed documents and changed targets still
  // need navigation; only a generation change of a ready page may stay put.
  if (waiting || !tab.chemsshReady || !sameSessionDocument(target, recovered, origin)) {
    return { type: 'navigate', url: recovered }
  }
  return {
    type: 'resume',
    targetOrigin: url.origin,
    message: {
      type: 'chemssh-launcher:session-reconnected',
      profileId: profileID,
      authScope: url.searchParams.get('launcher_auth_scope') ?? '',
      openSeq: status.open_seq,
      url: url.href
    }
  }
}

export type SessionResumePlan = Extract<SessionRecoveryAction, { type: 'resume' }>

/** Deliver the hint over a private one-off reply channel. The parent must
 * not mark a generation handled just because postMessage was queued: the
 * living document can reject it or may have disappeared in the meantime. */
export function requestSessionRecovery(
  frame: Pick<Window, 'postMessage'>,
  plan: SessionResumePlan,
  onSettled: (acknowledged: boolean) => void,
  timeoutMs = 3000
) {
  const channel = new MessageChannel()
  let settled = false
  const finish = (acknowledged: boolean) => {
    if (settled) return
    settled = true
    clearTimeout(timer)
    channel.port1.close()
    onSettled(acknowledged)
  }
  const timer = setTimeout(() => finish(false), timeoutMs)
  channel.port1.onmessage = event => finish(event.data === true)
  try {
    frame.postMessage(plan.message, plan.targetOrigin, [channel.port2])
  } catch {
    channel.port2.close()
    finish(false)
  }
  return () => finish(false)
}

/** Ready messages must come from the exact iframe document, not another
 * profile on the same loopback proxy or a previous navigation. */
export function isSessionPageReady(url: string, reportedURL: unknown, eventOrigin: string, origin: string) {
  if (typeof reportedURL !== 'string' || !chemsshProfileIDOf(url, origin)) return false
  try {
    const iframeURL = new URL(url, origin)
    return iframeURL.href === sessionTargetOf(url, origin) &&
      iframeURL.origin === eventOrigin && new URL(reportedURL).href === iframeURL.href
  } catch {
    return false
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

export function planSessionTabUpdate<T extends RecoverableSessionTab & { id: string }>(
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
    const existingURL = absoluteURL(existing.url, origin)
    const existingTarget = sessionTargetOf(existing.url, origin)
    const keepDocument = autoReconnected && existing.chemsshReady && existingURL === existingTarget &&
      sameSessionDocument(existingURL, finalTarget, origin)
    return {
      type: 'reuse',
      id: existing.id,
      navigate: !keepDocument && (existingTarget !== finalTarget || (autoReconnected && existingURL !== finalTarget)),
      activate: !autoReconnected || existing.id === activeID
    }
  }
  if (autoReconnected) {
    return { type: 'ignore' }
  }
  return { type: 'create' }
}
