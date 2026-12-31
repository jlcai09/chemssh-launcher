export interface InstallerTarget {
  scope: string
  runtime: 'rust' | 'python'
  install_dir: string
}

export function installerTargetScope(profileId: string, savedTarget: string, options: readonly unknown[]) {
  return profileId && savedTarget ? JSON.stringify([profileId, savedTarget, ...options]) : ''
}

export function currentInstallerTarget(target: InstallerTarget | null, scope: string) {
  return scope && target?.scope === scope ? target : null
}

export function checkedInstallerTarget(scope: string, result: {
  installed: boolean
  action: string
  installed_runtime?: string | null
  install_dir: string
}): InstallerTarget | null {
  const runtime = result.installed_runtime
  return scope && result.installed && (result.action === 'up_to_date' || result.action === 'ahead')
    && (runtime === 'rust' || runtime === 'python') && result.install_dir
    ? { scope, runtime, install_dir: result.install_dir }
    : null
}

export function completedInstallerTarget(expected: InstallerTarget | null, scope: string, progress: {
  phase: string
  runtime?: string | null
  install_dir?: string | null
}): InstallerTarget | null {
  const target = currentInstallerTarget(expected, scope)
  return target && progress.phase === 'done' && progress.runtime === target.runtime
    && progress.install_dir === target.install_dir ? target : null
}
