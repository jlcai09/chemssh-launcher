<template>
  <section class="backend-view">
    <div class="backend-grid">
      <div class="backend-side">
        <section class="settings-section backend-preferences">
          <div class="panel-header">
            <div>
              <strong>{{ t('backend.appearance') }}</strong>
              <p>{{ t('backend.appearanceHint') }}</p>
            </div>
          </div>
          <div class="backend-info">
            <div class="backend-row backend-language-row">
              <span>{{ t('backend.language') }}</span>
              <el-segmented :model-value="languagePreference" :options="languageOptions" @change="changeLanguage" />
            </div>
            <div class="backend-row backend-language-row">
              <span>{{ t('backend.theme') }}</span>
              <el-segmented :model-value="themePreference" :options="themeOptions" @change="changeTheme" />
            </div>
            <div class="backend-row backend-language-row">
              <span>{{ t('backend.systemLanguage') }}</span>
              <code :title="detectedSystemLanguage">{{ detectedSystemLanguage || '-' }}</code>
            </div>
            <div class="backend-row backend-version-row">
              <span>{{ t('backend.version') }}</span>
              <div class="backend-version-value">
                <code :title="appVersion">{{ appVersion || '-' }}</code>
                <el-button
                  v-if="tauriMode"
                  link
                  type="primary"
                  size="small"
                  :icon="Link"
                  :title="t('backend.openRelease')"
                  @click="openLatestRelease"
                >
                  {{ t('backend.manualDownload') }}
                </el-button>
                <el-tag
                  v-if="tauriMode && updateCheck"
                  size="small"
                  :type="updateCheck.update_available ? 'warning' : 'success'"
                >
                  {{ updateCheck.update_available ? `v${updateCheck.latest_version}` : t('backend.upToDate') }}
                </el-tag>
              </div>
              <el-button
                v-if="tauriMode"
                size="small"
                :loading="checkingUpdate"
                @click="checkForUpdates"
              >
                {{ checkingUpdate ? t('backend.checkingUpdates') : t('backend.checkUpdates') }}
              </el-button>
              <el-button
                v-if="tauriMode && updateCheck?.update_available"
                size="small"
                type="primary"
                @click="openUpdateDialog"
              >
                {{ t('backend.updateNow') }}
              </el-button>
            </div>
            <div v-if="tauriMode" class="backend-row backend-switch-row">
              <span class="backend-switch-label">{{ t('backend.autoCheckUpdates') }}</span>
              <el-switch :model-value="autoCheckUpdates" @change="toggleAutoCheckUpdates" />
            </div>
            <div v-if="tauriMode" class="backend-row backend-switch-row">
              <span class="backend-switch-label">{{ t('backend.closeToTray') }}</span>
              <el-switch :model-value="closeToTray" @change="toggleCloseToTray" />
            </div>
            <div v-if="tauriMode" class="backend-row backend-switch-row">
              <span class="backend-switch-label">{{ t('backend.confirmCloseActive') }}</span>
              <el-switch :model-value="confirmCloseActive" @change="toggleConfirmCloseActive" />
            </div>
          </div>
        </section>
        <section class="settings-section">
          <div class="panel-header">
            <div>
              <strong>{{ t('backend.title') }}</strong>
              <p>{{ t('backend.runningState') }}</p>
            </div>
            <div class="header-actions">
              <el-tooltip :content="t('backend.refresh')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <el-button :icon="Refresh" circle @click="refreshAll" />
              </el-tooltip>
            </div>
          </div>
          <div class="backend-info">
            <div class="backend-row">
              <span>{{ t('backend.configDir') }}</span>
              <code :title="info.config_dir || '-'">{{ info.config_dir || '-' }}</code>
              <el-tooltip :content="t('backend.copyPath')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <el-button :icon="CopyDocument" circle @click="copyPath(info.config_dir)" />
              </el-tooltip>
              <el-tooltip :content="t('backend.openDir')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <el-button :icon="FolderOpened" circle @click="openConfigDir" />
              </el-tooltip>
            </div>
            <div class="backend-row">
              <span>{{ t('backend.fileCacheDir') }}</span>
              <code :title="info.sftp_open_cache_dir || '-'">{{ info.sftp_open_cache_dir || '-' }}</code>
              <el-tooltip :content="t('backend.copyPath')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <el-button :icon="CopyDocument" circle @click="copyPath(info.sftp_open_cache_dir)" />
              </el-tooltip>
              <el-tooltip :content="t('backend.openDir')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <el-button :icon="FolderOpened" circle @click="openSftpCacheDir" />
              </el-tooltip>
            </div>
            <div class="backend-row">
              <span>{{ t('backend.clearPending') }}</span>
              <el-tag :type="info.clear_pending ? 'warning' : 'success'">{{ info.clear_pending ? t('backend.statusContinue') : t('backend.normal') }}</el-tag>
            </div>
          </div>
          <div class="cache-list">
            <div v-for="entry in info.cache_entries || []" :key="entry.path" class="cache-entry">
              <div class="cache-entry-head">
                <strong>{{ cacheEntryLabel(entry.kind) }}</strong>
                <el-tag size="small" :type="entry.exists ? 'success' : 'info'">{{ entry.exists ? t('backend.saved') : t('backend.notFound') }}</el-tag>
              </div>
              <button class="path-button" type="button" @click="copyPath(entry.path)">{{ entry.path || '-' }}</button>
            </div>
            <p v-if="!(info.cache_entries || []).length" class="empty">{{ t('backend.noCacheEntries') }}</p>
          </div>
          <div class="editor-actions backend-actions">
            <div class="action-group">
              <el-button :icon="Download" @click="exportProfiles">{{ t('backend.export') }}</el-button>
              <el-button :icon="Upload" @click="pickImport">{{ t('backend.import') }}</el-button>
            </div>
            <div class="action-group danger">
              <el-button :icon="Delete" type="danger" @click="clearCache">{{ t('backend.clearCache') }}</el-button>
            </div>
            <input ref="importInput" class="hidden-input" type="file" accept="application/json,.json" @change="importProfiles" />
          </div>
        </section>
      </div>

      <section class="log-panel backend-log">
        <div class="logs-title">
          <h2>{{ t('backend.logTitle') }}</h2>
          <el-tooltip :content="t('backend.refreshLogs')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="Refresh" circle @click="refreshLogs" />
          </el-tooltip>
        </div>
        <pre ref="logRef" @scroll="logScroller.onScroll">{{ logs.join('\n') }}</pre>
      </section>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { CopyDocument, Delete, Download, FolderOpened, Link, Refresh, Upload } from '@element-plus/icons-vue'
import { api, postJSON } from '../api'
import { isTauriRuntime } from '../tauriBridge'
import { createAutoScroll } from '../autoScroll'
import { notifyProfilesChanged } from '../profileEvents'
import { languagePreference, setLanguagePreference, systemLanguageTag, t } from '../i18n'
import type { LanguagePreference } from '../i18n'
import { setThemePreference, themePreference, type ThemePreference } from '../theme'

interface CacheEntry {
  kind: string
  path: string
  exists: boolean
}

interface BackendInfo {
  config_dir: string
  sftp_open_cache_dir: string
  clear_pending: boolean
  cache_entries: CacheEntry[]
}

const info = reactive<BackendInfo>({ config_dir: '', sftp_open_cache_dir: '', clear_pending: false, cache_entries: [] })
const logs = ref<string[]>([])
const logRef = ref<HTMLElement | null>(null)
const logScroller = createAutoScroll(() => logRef.value)
const importInput = ref<HTMLInputElement | null>(null)
const appVersion = ref('')
const tauriMode = isTauriRuntime()
const autoCheckUpdates = ref(true)
const closeToTray = ref(false)
const confirmCloseActive = ref(true)
const checkingUpdate = ref(false)
interface LauncherUpdateCheck {
  current_version: string
  latest_version: string
  update_available: boolean
  notes: string
  published_at: string
  download_url: string
  sha256: string
  size: number
  source: string
  can_self_update: boolean
}
const updateCheck = ref<LauncherUpdateCheck | null>(null)
const detectedSystemLanguage = systemLanguageTag()
const languageOptions = computed(() => [
  { label: t('language.system'), value: 'system' },
  { label: t('language.zh'), value: 'zh' },
  { label: t('language.en'), value: 'en' }
])
const themeOptions = computed(() => [
  { label: t('theme.system'), value: 'system' },
  { label: t('theme.light'), value: 'light' },
  { label: t('theme.dark'), value: 'dark' }
])

async function changeTheme(value: string | number | boolean) {
  const preference = String(value)
  if (preference !== 'system' && preference !== 'light' && preference !== 'dark') return
  try {
    await setThemePreference(preference as ThemePreference)
    setNotice(t('backend.themeSaved'), 'success')
  } catch {
    setNotice(t('backend.themeSaveFailed'), 'error')
  }
}

async function changeLanguage(value: string | number | boolean) {
  const preference = String(value)
  if (preference !== 'system' && preference !== 'zh' && preference !== 'en') return
  try {
    await setLanguagePreference(preference as LanguagePreference)
    setNotice(t('backend.languageSaved'), 'success')
  } catch {
    setNotice(t('backend.languageSaveFailed'), 'error')
  }
}

function setNotice(message: string, type: 'success' | 'info' | 'warning' | 'error' = 'info') {
  ElMessage({ message, type, grouping: true })
}

async function refreshBackendInfo() {
  Object.assign(info, await api<BackendInfo>('/api/backend'))
}

async function refreshLogs() {
  const data = await api<{ lines: string[] }>('/api/launcher-logs')
  logs.value = data.lines || []
  await nextTick()
  logScroller.scrollToBottom()
}

async function refreshAll() {
  await Promise.all([refreshBackendInfo(), refreshLogs()])
}

async function refreshVersion() {
  try {
    const data = await api<{ version: string }>('/api/version')
    appVersion.value = data.version.trim()
  } catch {
    appVersion.value = ''
  }
}

async function loadUpdatePreference() {
  if (!tauriMode) return
  try {
    const settings = await api<{
      auto_check_updates?: boolean
      close_to_tray?: boolean
      confirm_close_active?: boolean
    }>('/api/ui-settings')
    autoCheckUpdates.value = settings.auto_check_updates !== false
    closeToTray.value = Boolean(settings.close_to_tray)
    confirmCloseActive.value = settings.confirm_close_active !== false
  } catch {
    autoCheckUpdates.value = true
    closeToTray.value = false
    confirmCloseActive.value = true
  }
}

async function toggleCloseToTray(value: string | number | boolean) {
  const next = Boolean(value)
  const prev = closeToTray.value
  closeToTray.value = next
  try {
    await api('/api/ui-settings', {
      method: 'PATCH',
      body: JSON.stringify({ close_to_tray: next })
    })
    setNotice(t('backend.behaviorSaved'), 'success')
  } catch {
    closeToTray.value = prev
    setNotice(t('backend.behaviorSaveFailed'), 'error')
  }
}

async function toggleConfirmCloseActive(value: string | number | boolean) {
  const next = Boolean(value)
  const prev = confirmCloseActive.value
  confirmCloseActive.value = next
  try {
    await api('/api/ui-settings', {
      method: 'PATCH',
      body: JSON.stringify({ confirm_close_active: next })
    })
    setNotice(t('backend.behaviorSaved'), 'success')
  } catch {
    confirmCloseActive.value = prev
    setNotice(t('backend.behaviorSaveFailed'), 'error')
  }
}

async function toggleAutoCheckUpdates(value: string | number | boolean) {
  const next = Boolean(value)
  const prev = autoCheckUpdates.value
  autoCheckUpdates.value = next
  try {
    await api('/api/ui-settings', {
      method: 'PATCH',
      body: JSON.stringify({ auto_check_updates: next })
    })
    setNotice(t('backend.updateSettingSaved'), 'success')
  } catch {
    autoCheckUpdates.value = prev
    setNotice(t('backend.updateSettingFailed'), 'error')
  }
}

async function checkForUpdates() {
  if (!tauriMode || checkingUpdate.value) return
  checkingUpdate.value = true
  try {
    const result = await api<LauncherUpdateCheck>('/api/updater/check')
    updateCheck.value = result
    if (result.update_available) {
      setNotice(t('backend.updateAvailable', { version: result.latest_version }), 'success')
      if (window.parent && window.parent !== window) {
        window.parent.postMessage({ type: 'chemssh-launcher:update-found', info: result }, window.location.origin)
      }
    } else {
      setNotice(t('backend.upToDate'), 'info')
    }
  } catch (error) {
    const message = (error as Error).message || String(error)
    setNotice(t('backend.updateCheckFailed', { error: message }), 'error')
    try {
      await ElMessageBox.confirm(
        t('backend.updateCheckFailedPrompt', { error: message }),
        t('backend.updateCheckFailedTitle'),
        {
          type: 'error',
          confirmButtonText: t('backend.openReleaseNow'),
          cancelButtonText: t('updater.cancel'),
        },
      )
      await openLatestRelease()
    } catch {
      // User dismissed the dialog.
    }
  } finally {
    checkingUpdate.value = false
  }
}

async function openLatestRelease() {
  try {
    await postJSON('/api/updater/open-release', {})
  } catch (error) {
    setNotice(t('backend.openReleaseFailed', { error: (error as Error).message || String(error) }), 'error')
  }
}

function openUpdateDialog() {
  if (!updateCheck.value || !window.parent || window.parent === window) return
  // postMessage cannot clone the Vue proxy. The manifest contains only scalar fields.
  window.parent.postMessage({ type: 'chemssh-launcher:open-update', info: { ...updateCheck.value } }, window.location.origin)
}

async function openConfigDir() {
  await postJSON('/api/backend/open-config-dir', {})
  setNotice(t('backend.openedConfigDir'), 'success')
}

async function openSftpCacheDir() {
  await postJSON('/api/backend/open-sftp-cache-dir', {})
  setNotice(t('backend.openedSftpCacheDir'), 'success')
}

async function copyPath(path: string) {
  if (!path || !navigator.clipboard) {
    setNotice(t('backend.clipboardUnsupported'), 'error')
    return
  }
  await navigator.clipboard.writeText(path)
  setNotice(t('backend.pathCopied'), 'success')
}

function cacheEntryLabel(kind: string) {
  if (kind === 'sftp-open') return t('backend.cacheEntry.sftpOpen')
  if (kind === 'managed') return t('backend.cacheEntry.currentWebview')
  return t('backend.cacheEntry.legacyWebview')
}

async function clearCache() {
  await ElMessageBox.confirm(t('backend.clearCacheConfirm'), t('backend.clearCache'), { type: 'warning' })
  const result = await postJSON<{ info: BackendInfo; messages: string[] }>('/api/backend/clear-cache', {})
  Object.assign(info, result.info || {})
  setNotice(t('backend.clearCacheDone'), 'success')
  await refreshLogs()
}

async function exportProfiles() {
  let blob: Blob
  if (isTauriRuntime()) {
    const rawJson = await api<string>('/api/backend/export')
    blob = new Blob([rawJson], { type: 'application/json;charset=utf-8' })
  } else {
    const res = await fetch('/api/backend/export')
    if (!res.ok) {
      const data = await res.json()
      throw new Error(data.error || t('backend.exportFailed'))
    }
    blob = await res.blob()
  }
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = 'chemssh-launcher-profiles.json'
  document.body.appendChild(link)
  link.click()
  link.remove()
  URL.revokeObjectURL(url)
  setNotice(t('backend.configExported'), 'success')
}

function pickImport() {
  importInput.value?.click()
}

async function importProfiles(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = ''
  if (!file) return
  try {
    const text = await file.text()
    await api('/api/backend/import', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: text
    })
    notifyProfilesChanged()
    setNotice(t('backend.configImported'), 'success')
    await refreshAll()
  } catch (error) {
    setNotice(error instanceof Error ? error.message : String(error), 'error')
  }
}

let refreshTimer: number | undefined
let disposed = false

onMounted(async () => {
  await Promise.all([refreshAll(), refreshVersion(), loadUpdatePreference()])
  if (!disposed) {
    refreshTimer = window.setInterval(refreshAll, 2500)
  }
})

onBeforeUnmount(() => {
  disposed = true
  if (refreshTimer !== undefined) {
    window.clearInterval(refreshTimer)
    refreshTimer = undefined
  }
})
</script>
