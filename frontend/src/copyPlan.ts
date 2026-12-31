import type { UploadConflictAction, UploadConflictResolution } from './uploadEntries'

export interface CopyRoot<T> {
  entry: T
  rootName: string
  overwrite: boolean
}

// Only this plan resolves destination names and permissions. Both the server
// optimization and the streamed fallback must consume it unchanged.
export async function planCopyRoots<T>(
  candidates: readonly { entry: T; name: string }[],
  existing: readonly { name: string }[],
  key: (name: string) => string,
  ask: (name: string) => Promise<UploadConflictResolution>,
  collision: (name: string) => Error,
): Promise<CopyRoot<T>[] | null> {
  const snapshot = new Set(existing.map(entry => key(entry.name)))
  const reserved = new Set<string>()
  for (const { name } of candidates) {
    const destination = key(name)
    if (reserved.has(destination)) throw collision(name)
    reserved.add(destination)
  }

  const plan: CopyRoot<T>[] = []
  let applyAllAction: UploadConflictAction | null = null
  for (const { entry, name } of candidates) {
    const exists = snapshot.has(key(name))
    let action: UploadConflictAction | null = null
    if (exists) {
      const resolution: UploadConflictResolution = applyAllAction
        ? { action: applyAllAction, applyAll: true }
        : await ask(name)
      if (resolution.applyAll) applyAllAction = resolution.action
      action = resolution.action
    }
    if (action === 'cancel') return null
    if (action === 'skip') continue
    let rootName = name
    if (action === 'suffix') {
      do { rootName += '.new' } while (snapshot.has(key(rootName)) || reserved.has(key(rootName)))
      reserved.add(key(rootName))
    }
    plan.push({ entry, rootName, overwrite: exists && action === 'overwrite' })
  }
  return plan
}
