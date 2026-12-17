export interface SessionTabURL {
  url: string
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
