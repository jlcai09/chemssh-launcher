type PathKind = 'local' | 'remote'

// Remote paths are POSIX. For native local operations infer Windows syntax
// from a drive or UNC root; a backslash inside a POSIX name is not a separator.
export function usesWindowsPaths(path: string, kind: PathKind): boolean {
  if (kind !== 'local') return false
  if (/^[A-Za-z]:/.test(path) || path.startsWith('\\\\')) return true
  const windowsHost = typeof navigator !== 'undefined' && /^Win/i.test(navigator.platform || '')
  if (path.startsWith('/')) return windowsHost && path.startsWith('//')
  return windowsHost
}

export function baseName(path: string, kind: PathKind = 'local') {
  const parts = usesWindowsPaths(path, kind) ? path.split(/[\\/]/) : path.split('/')
  return parts.filter(Boolean).at(-1) || path || '.'
}

export function parentPath(value: string, kind: PathKind) {
  const path = value || '.'
  if (path === '.') return path
  const windows = usesWindowsPaths(path, kind)
  if (windows) {
    const normalized = path.replace(/\\/g, '/')
    const separator = path.includes('\\') ? '\\' : '/'
    const toNative = (part: string) => part.replace(/\//g, separator)
    const unc = normalized.match(/^\/\/[^/]+\/[^/]+(?=\/|$)/)?.[0]
    const drive = normalized.match(/^[A-Za-z]:\//)?.[0]
    const root = unc || drive || (normalized.startsWith('/') ? '/' : '')
    const parts = normalized.slice(root.length).split('/').filter(Boolean)
    if (!parts.length) return root ? toNative(root) : '.'
    parts.pop()
    return toNative(root + (root && !root.endsWith('/') && parts.length ? '/' : '') + parts.join('/')) || '.'
  }
  const clean = path.replace(/\/+$/, '')
  const slash = clean.lastIndexOf('/')
  if (slash === -1) return clean ? '.' : '/'
  return slash === 0 ? '/' : clean.slice(0, slash)
}

export function joinPath(parent: string, name: string, kind: PathKind) {
  const windows = usesWindowsPaths(parent, kind)
  const separator = windows && (parent.includes('\\') || !parent.includes('/')) ? '\\' : '/'
  const normalized = windows ? name.replace(/[\\/]+/g, separator) : name
  const clean = windows ? normalized.replace(/^[\\/]+/, '') : normalized.replace(/^\/+/, '')
  if (!clean) return parent
  if (!parent || parent === '.') return clean
  if (parent.endsWith('/') || (windows && parent.endsWith('\\'))) return parent + clean
  return parent + separator + clean
}
