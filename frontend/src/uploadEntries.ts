export type UploadConflictAction = 'overwrite' | 'skip' | 'suffix' | 'cancel'

export type UploadConflictResolution = {
  action: UploadConflictAction
  applyAll: boolean
}

type UploadDestination = { name: string; is_dir: boolean; is_symlink?: boolean }

// Capture only exact files already observed, before asking for approval.
// A directory merge never authorizes every possible pathname under the root.
export async function snapshotUploadFileConflicts(
  paths: readonly string[],
  rootEntries: readonly UploadDestination[],
  listChildren: (relativeDirectory: string) => Promise<readonly UploadDestination[]>,
): Promise<ReadonlySet<string>> {
  const index = (entries: readonly UploadDestination[]) => new Map(entries.map(entry => [entry.name, entry] as const))
  const known = new Map<string, ReadonlyMap<string, UploadDestination>>([['', index(rootEntries)]])
  const missing = new Set<string>()
  const conflicts = new Set<string>()

  for (const path of paths) {
    const parts = path.split('/')
    const name = parts.pop()!
    let directory = ''
    for (const part of parts) {
      const child = directory ? `${directory}/${part}` : part
      if (!known.has(child) && !missing.has(child)) {
        const entry = known.get(directory)?.get(part)
        if (entry?.is_dir && !entry.is_symlink) known.set(child, index(await listChildren(child)))
        else missing.add(child)
      }
      directory = child
    }
    const entry = known.get(directory)?.get(name)
    if (entry && !entry.is_dir && !entry.is_symlink) conflicts.add(path)
  }
  return conflicts
}

export function authorizeUploadOverwrite(form: FormData, exactRemotePath: string) {
  form.set('overwrite', 'true')
  form.set('overwrite_path', exactRemotePath)
}

export type UploadEntry = {
  file: File
  relativePath: string
  displayPath: string
  rootName: string
}

type FileSystemEntryLike = {
  isFile: boolean
  isDirectory: boolean
  name: string
  file?: (callback: (file: File) => void, errorCallback?: (error: unknown) => void) => void
  createReader?: () => {
    readEntries: (callback: (entries: FileSystemEntryLike[]) => void, errorCallback?: (error: unknown) => void) => void
  }
}

const SAFE_UPLOAD_SEGMENT_RE = /^[A-Za-z0-9._()\-]+$/

export function filesToUploadEntries(files: File[]) {
  return files
    .filter(file => file.name)
    .map(file => {
      const relativePath = sanitizeRelativePath(file.webkitRelativePath || file.name)
      return {
        file,
        relativePath,
        displayPath: relativePath,
        rootName: relativePath.split('/')[0] ?? file.name
      } satisfies UploadEntry
    })
}

export function normalizeUploadEntries(entries: UploadEntry[]) {
  let invalidCount = 0
  let renamedCount = 0
  const normalized: UploadEntry[] = []
  const destinations = new Map<string, string>()
  const files = new Set<string>()
  const directories = new Set<string>()
  const collisions = new Set<string>()

  for (const entry of entries) {
    const originalPath = sanitizeRelativePath(entry.relativePath)
    const originalDisplayPath = sanitizeRelativePath(entry.displayPath || entry.relativePath)
    const relativePath = normalizeUploadRelativePath(originalPath)
    const displayPath = normalizeUploadRelativePath(originalDisplayPath)
    if (!relativePath || !isSafeUploadRelativePath(relativePath)) {
      invalidCount += 1
      continue
    }
    const originalSegments = originalPath.split('/')
    const segments = relativePath.split('/')
    for (let length = 1; length <= segments.length; length += 1) {
      const original = originalSegments.slice(0, length).join('/')
      const destination = segments.slice(0, length).join('/')
      const prior = destinations.get(destination)
      if (prior !== undefined && prior !== original) collisions.add(destination)
      destinations.set(destination, original)
      if (length === segments.length) {
        if (files.has(destination) || directories.has(destination)) collisions.add(destination)
        files.add(destination)
      } else {
        if (files.has(destination)) collisions.add(destination)
        directories.add(destination)
      }
    }
    if (relativePath !== originalPath || displayPath !== originalDisplayPath) renamedCount += 1
    normalized.push({
      ...entry,
      relativePath,
      displayPath,
      rootName: relativePath.split('/')[0] ?? entry.file.name
    })
  }

  return { entries: normalized, invalidCount, renamedCount, collisions: [...collisions] }
}

function sanitizeRelativePath(path: string) {
  return path.split('/').filter(part => part && part !== '.' && part !== '..').join('/')
}

export function normalizeUploadRelativePath(path: string) {
  return sanitizeRelativePath(path)
    .split('/')
    .map(normalizeUploadSegment)
    .filter(Boolean)
    .join('/')
}

function normalizeUploadSegment(value: string) {
  return value.replace(/\s+/g, '_')
}

export function isSafeUploadRelativePath(path: string) {
  const parts = path.split('/').filter(Boolean)
  return parts.length > 0 && parts.every(part => SAFE_UPLOAD_SEGMENT_RE.test(part))
}

export function hasFileDrag(event: DragEvent) {
  return Array.from(event.dataTransfer?.types ?? []).includes('Files')
}

export function setUploadDropEffect(event: DragEvent) {
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy'
}

export async function collectDropUploadEntries(event: DragEvent) {
  const items = Array.from(event.dataTransfer?.items ?? [])
  if (items.length > 0) {
    const entries = await Promise.all(items.map(item => collectDataTransferItem(item)))
    const flattened = entries.flat().filter(entry => entry.file.name)
    if (flattened.length > 0) return flattened
  }
  return filesToUploadEntries(Array.from(event.dataTransfer?.files ?? []).filter(file => file.name))
}

async function collectDataTransferItem(item: DataTransferItem): Promise<UploadEntry[]> {
  if (item.kind !== 'file') return []
  const getEntry = (item as DataTransferItem & { webkitGetAsEntry?: () => FileSystemEntryLike | null }).webkitGetAsEntry
  const entry = getEntry?.call(item)
  if (!entry) {
    const file = item.getAsFile()
    return file ? filesToUploadEntries([file]) : []
  }
  return collectFileSystemEntry(entry, '')
}

async function collectFileSystemEntry(entry: FileSystemEntryLike, parentPath: string): Promise<UploadEntry[]> {
  const relativePath = sanitizeRelativePath(parentPath ? `${parentPath}/${entry.name}` : entry.name)
  if (entry.isFile) {
    const file = await readFileSystemEntryFile(entry)
    return file
      ? [{
          file,
          relativePath,
          displayPath: relativePath,
          rootName: relativePath.split('/')[0] ?? file.name
        }]
      : []
  }
  if (!entry.isDirectory || !entry.createReader) return []
  const children = await readAllDirectoryEntries(entry)
  const nested = await Promise.all(children.map(child => collectFileSystemEntry(child, relativePath)))
  return nested.flat()
}

function readFileSystemEntryFile(entry: FileSystemEntryLike) {
  return new Promise<File | null>(resolve => {
    if (!entry.file) {
      resolve(null)
      return
    }
    entry.file(file => resolve(file), () => resolve(null))
  })
}

async function readAllDirectoryEntries(entry: FileSystemEntryLike) {
  const reader = entry.createReader?.()
  if (!reader) return []
  const entries: FileSystemEntryLike[] = []
  while (true) {
    const batch = await new Promise<FileSystemEntryLike[]>(resolve => {
      reader.readEntries(resolve, () => resolve([]))
    })
    if (batch.length === 0) break
    entries.push(...batch)
  }
  return entries
}
