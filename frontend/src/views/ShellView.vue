<template>
  <section class="browser-shell">
    <header class="browser-chrome">
      <div class="browser-tabs">
        <button
          v-for="tab in orderedTabs"
          :key="tab.id"
          class="browser-tab"
          :class="{ active: tab.id === activeID, pinned: tab.pinned }"
          type="button"
          draggable="true"
          @click="activate(tab.id)"
          @dragstart="startTabDrag(tab.id, $event)"
          @dragover.prevent="moveBefore(tab.id, $event)"
          @drop.prevent="draggingID = ''"
          @dragend="draggingID = ''"
        >
          <span>{{ tabLabel(tab) }}</span>
          <el-icon v-if="!tab.pinned" class="browser-tab-close" @click.stop="closeTab(tab.id)"><Close /></el-icon>
        </button>
        <el-tooltip :content="t('shell.newTab')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
          <el-button :icon="Plus" circle :aria-label="t('shell.newTab')" @click="createTab('', 'about:blank')" />
        </el-tooltip>
      </div>
      <div class="browser-tools">
        <button
          v-if="updateInfo?.update_available"
          type="button"
          class="shell-update-pill"
          :title="t('updater.title')"
          @click="openUpdateDialog()"
        >
          <span>↑ {{ t('updater.pill', { version: updateInfo.latest_version }) }}</span>
        </button>
        <el-tooltip :content="t('shell.reload')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
          <el-button :icon="Refresh" circle :loading="activeTab?.checkingReload" :aria-label="t('shell.reload')" @click="reloadActive" />
        </el-tooltip>
        <el-tooltip :content="t('app.commandPalette') + ' (Ctrl+Shift+P)'" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
          <el-button :icon="Search" circle :aria-label="t('app.commandPalette')" @click="openShellPalette" />
        </el-tooltip>
        <el-tooltip :content="t('shell.downloads')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
          <el-button :icon="Download" circle :aria-label="t('shell.downloads')" @click="openDownloadsPanel" />
        </el-tooltip>
      </div>
    </header>

    <main class="browser-pages">
      <section v-for="tab in tabs" :key="tab.id" class="browser-page" :class="{ active: tab.id === activeID }">
        <div v-if="tab.url === 'about:blank'" class="blank-page">
          <strong>{{ t('shell.blankTitle') }}</strong>
          <p class="blank-hint">{{ t('shell.blankHint') }}</p>
          <div class="quick-links">
            <el-button :icon="VideoPlay" type="primary" @click="navigateTab(tab.id, '/')">{{ t('app.launcher') }}</el-button>
            <el-button :icon="Monitor" @click="navigateTab(tab.id, '/terminal')">{{ t('app.terminal') }}</el-button>
            <el-button :icon="FolderOpened" @click="navigateTab(tab.id, '/sftp')">{{ t('app.sftp') }}</el-button>
            <el-button :icon="Operation" @click="navigateTab(tab.id, '/launcher-logs')">{{ t('app.backend') }}</el-button>
          </div>
        </div>
        <iframe v-else :key="tab.reloadKey" :ref="el => setTabFrame(tab.id, el)" :allow="iframeAllowForURL(tab.url)" :src="tab.url" :title="tabLabel(tab)" @load="syncLoadedURL(tab.id)" />
      </section>
    </main>

    <el-dialog
      v-model="updateDialogVisible"
      :title="t('updater.title')"
      width="440px"
      :close-on-click-modal="!updateBusy"
      :close-on-press-escape="!updateBusy"
      :show-close="!updateBusy"
      align-center
    >
      <div v-if="updateInfo" class="shell-update-body">
        <div class="shell-update-meta">
          <strong>{{ t('updater.versionChange', { current: updateInfo.current_version, latest: updateInfo.latest_version }) }}</strong>
          <span class="shell-update-source">
            {{ updateInfo.source === 'official' ? t('updater.sourceOfficial') : t('updater.sourceMirror', { source: updateInfo.source }) }}
          </span>
        </div>
        <p v-if="!updateReady" class="shell-update-notes">{{ updateInfo.notes || t('updater.noNotes') }}</p>
        <div v-if="updateBusy || updateReady || updateError" class="shell-update-progress">
          <el-progress
            v-if="updateBusy || updateReady"
            :percentage="updateProgress.percent"
            :indeterminate="updateProgress.phase === 'verifying' || updateProgress.phase === 'installing' || (updateProgress.phase === 'downloading' && !updateProgress.total_bytes)"
            :stroke-width="8"
          />
          <p class="shell-update-status" :class="{ 'is-error': Boolean(updateError) }">
            {{ updateStatusText }}
          </p>
          <template v-if="updateReady">
            <strong>{{ t('updater.openTabs', { count: tabs.length }) }}</strong>
            <p class="shell-update-notes">{{ tabs.map(tabLabel).join(' · ') }}</p>
            <p v-if="activeWorkText" class="shell-update-status">{{ activeWorkText }}</p>
            <p class="shell-update-notes">{{ t('updater.restartWarning') }}</p>
          </template>
        </div>
        <p v-else-if="!updateInfo.can_self_update" class="shell-update-status">
          {{ t('updater.unsupported') }}
        </p>
      </div>
      <template #footer>
        <el-button :disabled="updateBusy" @click="updateDialogVisible = false">{{ t(updateReady ? 'updater.later' : 'updater.cancel') }}</el-button>
        <el-button v-if="updateReady" type="primary" :disabled="updateBusy" @click="installLauncherUpdate">
          {{ t('updater.restart') }}
        </el-button>
        <el-button
          v-else
          type="primary"
          :loading="updateBusy"
          :disabled="!updateInfo?.can_self_update || updateBusy"
          @click="startLauncherUpdate"
        >
          {{ t(updateError ? 'updater.retry' : 'updater.downloadAndUpdate') }}
        </el-button>
      </template>
    </el-dialog>

    <Teleport to="body">
      <div v-if="paletteOpen" class="lumen-command-palette-backdrop" @mousedown.self="closeShellPalette">
        <div class="lumen-command-palette" role="dialog" aria-modal="true" :aria-label="t('palette.title')">
          <div class="lumen-command-palette-search">
            <el-icon><Search /></el-icon>
            <input
              ref="paletteInput"
              v-model="paletteQuery"
              type="text"
              spellcheck="false"
              autocomplete="off"
              :placeholder="t('palette.placeholder')"
              @keydown="handlePaletteKeydown"
            />
            <kbd>Esc</kbd>
          </div>
          <div v-if="filteredPaletteCommands.length" class="lumen-command-palette-list" role="listbox">
            <template v-for="(command, index) in filteredPaletteCommands" :key="command.id">
              <div
                v-if="index === 0 || filteredPaletteCommands[index - 1].group !== command.group"
                class="lumen-command-palette-group-label"
              >
                {{ t(command.group === 'navigate' ? 'palette.groupNavigate' : 'palette.groupActions') }}
              </div>
              <button
                type="button"
                role="option"
                class="lumen-command-palette-item"
                :class="{ 'is-active': index === paletteIndex }"
                :aria-selected="index === paletteIndex"
                @mousemove="paletteIndex = index"
                @click="runShellPaletteCommand(command)"
              >
                <span class="lumen-command-palette-icon"><el-icon><component :is="command.icon" /></el-icon></span>
                <span class="lumen-command-palette-label">{{ t(command.labelKey) }}</span>
                <span v-if="command.hint" class="lumen-command-palette-hint">{{ command.hint }}</span>
              </button>
            </template>
          </div>
          <div v-else class="lumen-command-palette-empty">{{ t('palette.noResults') }}</div>
          <div class="lumen-command-palette-footer">{{ t('palette.navigateHint') }}</div>
        </div>
      </div>
    </Teleport>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch, type Component } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { ElMessage } from 'element-plus'
import { Close, Connection, Download, Folder, FolderOpened, House, Monitor, Operation, Plus, Refresh, Search, Setting, VideoPlay } from '@element-plus/icons-vue'
import { api, formatBytes, postJSON } from '../api'
import { iframeAllowForURL } from '../shellPermissions'
import { requestFrameDisposal } from '../frameDisposal'
import {
  chemsshProfileIDOf, isSessionPageReady, planSessionRecovery, planSessionTabUpdate, requestSessionRecovery,
  sameSessionDocument, sessionReloadWarning, sessionTargetOf, type SessionReloadCheck, type ShellSessionStatus
} from '../shellSessionTabs'
import { activeWorkSummary, isTauriRuntime } from '../tauriBridge'
import { t } from '../i18n'
import { cycleThemePreference } from '../theme'

type PageTitleKey = 'app.launcher' | 'app.terminal' | 'app.sftp' | 'app.backend' | 'shell.blankTitle'

interface BrowserTab {
  id: string
  reloadKey: number
  checkingReload?: boolean
  recoveredBlankURL?: string
  chemsshReady?: boolean
  recoveredOpenSeq?: number
  // Server name that keeps labelling a ChemSSH tab after its page changes.
  sessionName?: string
  title: string
  titleKey: PageTitleKey | ''
  url: string
  pinned: boolean
}

interface TabTitle {
  title: string
  titleKey: PageTitleKey | ''
}

declare global {
  interface Window {
    chemsshOpenDownloads?: () => Promise<void>
    chemsshCloseDownloads?: () => Promise<void>
  }
}

const tabs = reactive<BrowserTab[]>([])
const tabOrder = ref<string[]>([])
const activeID = ref('')
const draggingID = ref('')
const currentSessionURL = ref('')
const currentSessionOpenSeq = ref(0)
const lastSessionURL = ref('')
const lastSessionOpenSeq = ref(0)
const dismissedSessionURL = ref('')
const dismissedSessionOpenSeq = ref(0)
// Starts and automatic reconnects both advance open_seq. Selecting another
// running profile keeps its existing sequence and must not reopen a tab.
let maxSeenOpenSeq = 0
let suppressAutoOpenUntil = 0
let sessionStatusPrimed = false
let nextID = 1
let pollTimer: number | undefined
let pollInFlight = false
let disposed = false

const tabFrames = new Map<string, HTMLIFrameElement>()
const sessionReadyProbeCleanup = new Map<string, () => void>()
const pendingSessionRecovery = new Map<string, { openSeq: number; cancel: () => void }>()
const disposingTabIDs = new Set<string>()
// A page is only addressable once it announces it is ready: booting takes an
// async settings fetch, so the iframe load event fires before it can answer.
const readyTabs = new Set<string>()
interface SftpOpenRequest {
  profile: string
  path: string
  forceNew: boolean
}
const pendingSftpProfiles = new Map<string, SftpOpenRequest[]>()
const pendingTerminalProfiles = new Map<string, string[]>()

function setTabFrame(id: string, element: unknown) {
  if (element instanceof HTMLIFrameElement) tabFrames.set(id, element)
  else tabFrames.delete(id)
}

function forgetTab(id: string) {
  sessionReadyProbeCleanup.get(id)?.()
  pendingSessionRecovery.get(id)?.cancel()
  tabFrames.delete(id)
  readyTabs.delete(id)
  pendingSftpProfiles.delete(id)
  pendingTerminalProfiles.delete(id)
}

function postToTab(id: string, message: Record<string, unknown>) {
  tabFrames.get(id)?.contentWindow?.postMessage(message, window.location.origin)
}

function markTabReady(source: Window | null) {
  const tab = tabs.find(item => tabFrames.get(item.id)?.contentWindow === source)
  if (!tab) return
  readyTabs.add(tab.id)
  const queuedSftp = pendingSftpProfiles.get(tab.id)
  if (queuedSftp) {
    pendingSftpProfiles.delete(tab.id)
    queuedSftp.forEach(request =>
      postToTab(tab.id, { type: 'chemssh-sftp:open-profile', profile: request.profile, path: request.path, forceNew: request.forceNew })
    )
  }
  const queuedTerminal = pendingTerminalProfiles.get(tab.id)
  if (queuedTerminal) {
    pendingTerminalProfiles.delete(tab.id)
    queuedTerminal.forEach(profile =>
      postToTab(tab.id, { type: 'chemssh-launcher:terminal-connect', profile })
    )
  }
}

const activeTab = computed(() => tabs.find(tab => tab.id === activeID.value))
const orderedTabs = computed(() => {
  const byID = new Map(tabs.map(tab => [tab.id, tab]))
  const ordered = tabOrder.value
    .map(id => byID.get(id))
    .filter((tab): tab is BrowserTab => Boolean(tab))
  const missing = tabs.filter(tab => !tabOrder.value.includes(tab.id))
  return [...ordered, ...missing]
})

function normalizeAddressInput(value: string) {
  return String(value || '').trim().replace(/[\u3002\uff0e\uff61]/g, '.')
}

function looksLikeNetworkAddress(text: string) {
  return text.includes('.') || text.includes(':')
}

function defaultSchemeForAddress(text: string) {
  const host = text
    .split(/[/?#]/, 1)[0]
    .replace(/^\[/, '')
    .replace(/\]$/, '')
    .split(':', 1)[0]
    .toLowerCase()
  return host.startsWith('127.') ? 'http' : 'https'
}

// A shell tab must never point back at the shell itself, so same-origin
// /shell addresses fall back to the launcher page.
function normalizeShellURL(value: string) {
  if (!value || value === 'about:blank') return value
  try {
    const parsed = new URL(value, window.location.origin)
    if (parsed.origin !== window.location.origin) return value
    if (parsed.pathname === '/shell' || parsed.pathname === '/shell/') {
      return new URL('/', parsed.origin).href
    }
  } catch {
    // Leave malformed addresses for the iframe to report.
  }
  return value
}

const embeddableSchemes = ['http:', 'https:', 'tauri:']

function absoluteURL(value: string) {
  const text = normalizeAddressInput(value)
  if (!text) return 'about:blank'
  if (text === 'about:blank') return text
  const scheme = text.match(/^([a-zA-Z][a-zA-Z\d+.-]*:)/)?.[1].toLowerCase()
  // An iframe src accepts javascript:, data:, file: and friends; the shell only
  // ever embeds web pages, so any other scheme is dropped instead of loaded.
  if (scheme && !embeddableSchemes.includes(scheme)) return 'about:blank'
  let finalURL = ''
  if (scheme) {
    finalURL = text
  } else if (text.startsWith('/')) {
    finalURL = new URL(text, window.location.origin).href
  } else if (looksLikeNetworkAddress(text)) {
    finalURL = `${defaultSchemeForAddress(text)}://${text}`
  } else {
    finalURL = new URL(text, window.location.origin).href
  }
  return normalizeShellURL(finalURL)
}

function titleForURL(url: string): TabTitle {
  if (url === 'about:blank') return { title: '', titleKey: 'shell.blankTitle' }
  try {
    const parsed = new URL(url)
    if (parsed.origin === window.location.origin) {
      if (parsed.pathname === '/') return { title: '', titleKey: 'app.launcher' }
      if (parsed.pathname === '/terminal') return { title: '', titleKey: 'app.terminal' }
      if (parsed.pathname === '/sftp') return { title: '', titleKey: 'app.sftp' }
      if (parsed.pathname === '/launcher-logs') return { title: '', titleKey: 'app.backend' }
      if (parsed.pathname === '/chemssh-wait') return { title: parsed.searchParams.get('name') || 'ChemSSH', titleKey: '' }
    }
    if (
      parsed.origin === window.location.origin ||
      parsed.hostname === '127.0.0.1' ||
      parsed.hostname === 'localhost'
    ) {
      const parts = parsed.pathname.split('/').filter(Boolean)
      if (parts.length >= 2 && parts[1] === 'chemssh') return { title: decodeURIComponent(parts[0]), titleKey: '' }
    }
    return { title: parsed.hostname || url, titleKey: '' }
  } catch {
    return { title: url, titleKey: '' }
  }
}

function tabLabel(tab: BrowserTab) {
  return tab.titleKey ? t(tab.titleKey) : tab.title
}

function applyTabTitle(tab: BrowserTab, preferredTitle = '') {
  const meta = titleForURL(tab.url)
  tab.titleKey = meta.titleKey
  tab.title = meta.titleKey ? '' : (preferredTitle || tab.sessionName || meta.title)
}

function createTab(title: string, url: string, pinned = false, focus = true) {
  const finalURL = absoluteURL(url)
  const tab: BrowserTab = {
    id: `tab-${nextID++}`,
    reloadKey: 0,
    title: '',
    titleKey: '',
    url: finalURL,
    pinned
  }
  applyTabTitle(tab, title)
  tabs.push(tab)
  tabOrder.value.push(tab.id)
  if (focus) activate(tab.id)
  return tab.id
}

function activate(id: string) {
  const tab = tabs.find(item => item.id === id)
  if (!tab) return
  activeID.value = id
  const profileID = chemsshProfileIDOf(tab.url, window.location.origin)
  if (profileID) {
    void postJSON('/api/session/activate', { profile_id: profileID }).catch(() => {})
  }
}

async function prepareFrameRemoval(tab: BrowserTab): Promise<boolean> {
  const frame = tabFrames.get(tab.id)?.contentWindow
  const url = new URL(tab.url, window.location.origin)
  if (!frame || url.origin !== window.location.origin || !['/terminal', '/sftp'].includes(url.pathname)) return true
  if (disposingTabIDs.has(tab.id)) return false
  disposingTabIDs.add(tab.id)
  try {
    const result = await requestFrameDisposal(frame, url.origin)
    // Only an uninitialized frame may be unloaded without an acknowledgement.
    if (result === 'done' || (result === 'no-listener' && !readyTabs.has(tab.id))) return true
    ElMessage.warning(t('shell.tabCleanupPending'))
    return false
  } finally {
    disposingTabIDs.delete(tab.id)
  }
}

async function closeTab(id: string) {
  const tab = tabs.find(item => item.id === id)
  if (!tab || tab.pinned) return
  const url = tab.url
  const key = tab.reloadKey
  if (!(await prepareFrameRemoval(tab)) || disposed || tab.url !== url || tab.reloadKey !== key) return
  const index = tabs.findIndex(item => item.id === id)
  if (index < 0) return
  rememberClosedSessionTab(tab.url)
  const orderIndex = tabOrder.value.indexOf(id)
  const nextActiveID = orderIndex >= 0
    ? (tabOrder.value[orderIndex - 1] || tabOrder.value[orderIndex + 1] || '')
    : (tabs[Math.max(0, index - 1)]?.id || tabs[0]?.id || '')
  tabs.splice(index, 1)
  forgetTab(id)
  tabOrder.value = tabOrder.value.filter(tabID => tabID !== id)
  if (activeID.value === id) activate(nextActiveID)
}

async function navigateTab(id: string, url: string) {
  const tab = tabs.find(item => item.id === id)
  if (!tab) return
  const previousURL = tab.url
  const nextURL = absoluteURL(url)
  if (previousURL === nextURL) return
  const key = tab.reloadKey
  if (!(await prepareFrameRemoval(tab)) || disposed || tab.url !== previousURL || tab.reloadKey !== key || !tabs.includes(tab)) return
  sessionReadyProbeCleanup.get(id)?.()
  pendingSessionRecovery.get(id)?.cancel()
  tab.url = nextURL
  tab.recoveredBlankURL = undefined
  tab.chemsshReady = false
  tab.recoveredOpenSeq = undefined
  readyTabs.delete(id)
  applyTabTitle(tab)
}

async function reloadWarning(profileID: string) {
  const offline = navigator.onLine === false
  const check = await postJSON<SessionReloadCheck>('/api/session/check-reload', {
    profile_id: profileID,
    offline
  }).catch(() => 'unreachable' as const)
  return sessionReloadWarning(check, offline || navigator.onLine === false)
}

async function reloadActive() {
  const tab = activeTab.value
  if (!tab || tab.checkingReload) return
  const url = tab.url
  const profileID = chemsshProfileIDOf(url, window.location.origin)
  if (profileID) {
    tab.checkingReload = true
    try {
      const warning = await reloadWarning(profileID)
      // A reconnect may have navigated this tab while the SSH ping was pending.
      if (disposed || activeTab.value !== tab || tab.url !== url) return
      if (warning) {
        ElMessage.warning(t(warning))
        return
      }
    } finally {
      tab.checkingReload = false
    }
  }
  const key = tab.reloadKey
  if (!(await prepareFrameRemoval(tab)) || disposed || tab.url !== url || tab.reloadKey !== key || !tabs.includes(tab)) return
  readyTabs.delete(tab.id)
  pendingSftpProfiles.delete(tab.id)
  pendingTerminalProfiles.delete(tab.id)
  sessionReadyProbeCleanup.get(tab.id)?.()
  pendingSessionRecovery.get(tab.id)?.cancel()
  tab.recoveredBlankURL = undefined
  tab.chemsshReady = false
  tab.reloadKey++
}

// The proxy document owns the DOM. Reply to that exact document so it can
// recheck its root after the SSH probe, even if the iframe has navigated.
async function allowBlankPageRecovery(event: MessageEvent) {
  const tab = tabs.find(item => tabFrames.get(item.id)?.contentWindow === event.source)
  const port = event.ports[0]
  if (!tab || !port || tab.checkingReload || tab.recoveredBlankURL === tab.url) return
  const url = tab.url
  const profileID = chemsshProfileIDOf(url, window.location.origin)
  if (!profileID || event.origin !== new URL(url).origin || event.data.url !== url) return
  sessionReadyProbeCleanup.get(tab.id)?.()
  pendingSessionRecovery.get(tab.id)?.cancel()
  tab.chemsshReady = false
  const key = tab.reloadKey
  try {
    if (await reloadWarning(profileID)) return
    const status = await api<ShellSessionStatus>('/api/session/status?profile_id=' + encodeURIComponent(profileID))
    if (disposed || tab.url !== url || tab.reloadKey !== key || tab.checkingReload ||
        tab.recoveredBlankURL === url || tabFrames.get(tab.id)?.contentWindow !== event.source) return
    if (status?.phase !== 'ready' || !status.running || !status.forwarding ||
        !sameSessionDocument(status.url, url, window.location.origin)) return
    tab.recoveredBlankURL = url
    port.postMessage(true)
  } catch {
    // A new session will be picked up by the regular status poll.
  } finally {
    port.close()
  }
}

function startTabDrag(id: string, event: DragEvent) {
  draggingID.value = id
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = 'move'
    event.dataTransfer.setData('text/plain', id)
  }
}

function moveBefore(targetID: string, event?: DragEvent) {
  if (event?.dataTransfer) event.dataTransfer.dropEffect = 'move'
  if (!draggingID.value || draggingID.value === targetID) return
  const from = tabOrder.value.findIndex(id => id === draggingID.value)
  const to = tabOrder.value.findIndex(id => id === targetID)
  if (from < 0 || to < 0) return
  const nextOrder = [...tabOrder.value]
  const [tabID] = nextOrder.splice(from, 1)
  nextOrder.splice(to, 0, tabID)
  tabOrder.value = nextOrder
}

function syncLoadedURL(id: string) {
  const tab = tabs.find(item => item.id === id)
  if (!tab) return
  // A browser document load alone says nothing about Vue being mounted.
  tab.chemsshReady = false
  applyTabTitle(tab)

  // Some WebViews omit the referrer for a custom-scheme parent. Probe via a
  // one-off reply port, so the child can confirm readiness without using an
  // unpinned parent origin. This does not authorize any terminal operation.
  sessionReadyProbeCleanup.get(id)?.()
  pendingSessionRecovery.get(id)?.cancel()
  const parentOrigin = window.location.origin
  const url = tab.url
  const frame = tabFrames.get(id)?.contentWindow
  if (!frame || typeof MessageChannel !== 'function' || !chemsshProfileIDOf(url, parentOrigin)) return
  const targetOrigin = new URL(url).origin
  if (targetOrigin === 'null' || !isSessionPageReady(url, url, targetOrigin, parentOrigin)) return
  const key = tab.reloadKey
  const channel = new MessageChannel()
  const close = () => {
    window.clearTimeout(timer)
    channel.port1.close()
    if (sessionReadyProbeCleanup.get(id) === close) sessionReadyProbeCleanup.delete(id)
  }
  const timer = window.setTimeout(close, 3000)
  sessionReadyProbeCleanup.set(id, close)
  channel.port1.onmessage = event => {
    if (event.data === true && !disposed && tabs.includes(tab) && tab.url === url && tab.reloadKey === key &&
        tabFrames.get(id)?.contentWindow === frame) tab.chemsshReady = true
    close()
  }
  try {
    frame.postMessage({ type: 'chemssh-launcher:probe-session-page', url }, targetOrigin, [channel.port2])
  } catch {
    channel.port2.close()
    close()
  }
}

function isSftpTabURL(url: string) {
  try {
    const parsed = new URL(url, window.location.origin)
    return parsed.origin === window.location.origin && parsed.pathname === '/sftp'
  } catch {
    return false
  }
}

function isTerminalTabURL(url: string) {
  try {
    const parsed = new URL(url, window.location.origin)
    return parsed.origin === window.location.origin && parsed.pathname === '/terminal'
  } catch {
    return false
  }
}

// A server profile opens inside the SFTP page that is already on screen, so
// repeated launches grow that page's pane tabs instead of stacking shell tabs.
// `path` is empty unless a terminal tab asked for the SFTP tab to land in the
// directory that shell is in; the sidebar and launcher commands omit it.
// `forceNew` comes from the terminal shortcut and makes the SFTP page append a
// pane tab instead of focusing one that already shows the requested directory.
function openSftpProfile(profileID: string, profileName: string, path = '', forceNew = false) {
  const targetPath = String(path || '').trim()
  const sftpTabs = tabs.filter(tab => isSftpTabURL(tab.url))
  const existing = sftpTabs.find(tab => tab.id === activeID.value) || sftpTabs[0]
  if (existing) {
    activate(existing.id)
    if (readyTabs.has(existing.id)) {
      postToTab(existing.id, { type: 'chemssh-sftp:open-profile', profile: profileID, path: targetPath, forceNew })
    } else {
      const queued = pendingSftpProfiles.get(existing.id) || []
      queued.push({ profile: profileID, path: targetPath, forceNew })
      pendingSftpProfiles.set(existing.id, queued)
    }
    return
  }
  const url = new URL('/sftp', window.location.origin)
  url.searchParams.set('profile', profileID)
  if (profileName) url.searchParams.set('name', profileName)
  if (targetPath) url.searchParams.set('path', targetPath)
  createTab(profileName, url.href)
}

function findTabByURL(url: string) {
  const finalURL = absoluteURL(url)
  return tabs.find(tab => tab.url === finalURL)
}

// A waiting tab stands in for the ChemSSH page it is about to hand over to.
function waitURLFor(status: { profile_id?: string; name?: string; open_seq?: number }, target: string) {
  const wait = new URL('/chemssh-wait', window.location.origin)
  wait.searchParams.set('profile_id', String(status.profile_id || ''))
  wait.searchParams.set('name', String(status.name || 'ChemSSH'))
  wait.searchParams.set('target', target)
  wait.searchParams.set('open_seq', String(status.open_seq || 0))
  return wait.href
}

function openSessionTab(
  name: string,
  target: string,
  tabURL: string,
  profileID = '',
  autoReconnected = false
) {
  const plan = planSessionTabUpdate(
    tabs,
    activeID.value,
    target,
    profileID,
    window.location.origin,
    autoReconnected
  )
  if (plan.type === 'ignore') return
  if (plan.type === 'reuse') {
    if (plan.navigate) {
      navigateTab(plan.id, tabURL)
    }
    if (plan.activate) {
      activate(plan.id)
    }
    return
  }
  const id = createTab(name, tabURL)
  const tab = tabs.find(item => item.id === id)
  if (tab) {
    tab.sessionName = name
    applyTabTitle(tab)
  }
}

function finishWaitingTab(source: Window | null, target: string, name: string) {
  const tab = tabs.find(item => tabFrames.get(item.id)?.contentWindow === source)
  if (!tab || !target || new URL(tab.url).pathname !== '/chemssh-wait') return
  tab.sessionName = name || tab.sessionName
  navigateTab(tab.id, target)
}

function focusLauncherTab() {
  const pinned = tabs.find(tab => tab.pinned)
  if (pinned) activate(pinned.id)
}

function rememberClosedSessionTab(url: string) {
  const origin = window.location.origin
  const finalURL = sessionTargetOf(url, origin)
  if (!currentSessionURL.value ||
      (finalURL !== currentSessionURL.value && !sameSessionDocument(finalURL, currentSessionURL.value, origin))) return
  dismissedSessionURL.value = currentSessionURL.value
  dismissedSessionOpenSeq.value = currentSessionOpenSeq.value
  lastSessionURL.value = currentSessionURL.value
  lastSessionOpenSeq.value = currentSessionOpenSeq.value
}

function isDismissedSession(url: string, openSeq: number) {
  if (!url) return false
  if (openSeq > 0) return openSeq === dismissedSessionOpenSeq.value
  return url === dismissedSessionURL.value
}

// An already-open terminal page keeps its iframe, so its mount hook never runs
// again. Ask it to start the session the launcher wanted instead of only
// switching to a page the user still has to start by hand.
function nudgeTerminalTab(id: string, url: string) {
  let parsed: URL
  try {
    parsed = new URL(url, window.location.origin)
  } catch {
    return
  }
  if (parsed.origin !== window.location.origin || parsed.pathname !== '/terminal') return
  const profile = parsed.searchParams.get('profile') || ''
  if (!profile) return
  if (readyTabs.has(id)) {
    postToTab(id, { type: 'chemssh-launcher:terminal-connect', profile })
  } else {
    const queued = pendingTerminalProfiles.get(id) || []
    queued.push(profile)
    pendingTerminalProfiles.set(id, queued)
  }
}

function openOrFocus(title: string, url: string) {
  const existing = isTerminalTabURL(url)
    ? (tabs.find(tab => isTerminalTabURL(tab.url) && tab.id === activeID.value) ||
       tabs.find(tab => isTerminalTabURL(tab.url)))
    : findTabByURL(url)
  if (existing) {
    if (title && !existing.titleKey) existing.title = title
    activate(existing.id)
    nudgeTerminalTab(existing.id, url)
    return
  }
  createTab(title, url)
}

async function openDownloadsPanel() {
  if (typeof window.chemsshOpenDownloads !== 'function') return
  await window.chemsshOpenDownloads()
}

async function closeDownloadsPanel() {
  if (typeof window.chemsshCloseDownloads === 'function') await window.chemsshCloseDownloads()
}

async function reconcileSessionTabs(active: ShellSessionStatus) {
  const origin = window.location.origin
  const needsOthers = tabs.some(tab => {
    const id = chemsshProfileIDOf(tab.url, origin)
    return id && id !== active.profile_id
  })
  const others = needsOthers
    ? await api<{ statuses: Record<string, ShellSessionStatus> }>('/api/session/statuses')
    : undefined
  if (disposed) return
  for (const tab of tabs) {
    const id = chemsshProfileIDOf(tab.url, origin)
    if (!id) continue
    const status = others ? others.statuses[id] : active
    const plan = planSessionRecovery(tab, status, origin)
    if (plan.type === 'navigate') {
      void navigateTab(tab.id, plan.url)
    } else if (plan.type === 'resume') {
      const frame = tabFrames.get(tab.id)?.contentWindow
      if (!frame) continue
      if (typeof MessageChannel !== 'function') continue
      const pending = pendingSessionRecovery.get(tab.id)
      if (pending && pending.openSeq >= plan.message.openSeq) continue
      pending?.cancel()
      const url = tab.url
      const key = tab.reloadKey
      const request = { openSeq: plan.message.openSeq, cancel: () => {} }
      pendingSessionRecovery.set(tab.id, request)
      request.cancel = requestSessionRecovery(frame, plan, acknowledged => {
        if (pendingSessionRecovery.get(tab.id) !== request) return
        pendingSessionRecovery.delete(tab.id)
        if (!acknowledged || disposed || !tabs.includes(tab) || tab.url !== url || tab.reloadKey !== key ||
            tabFrames.get(tab.id)?.contentWindow !== frame || !tab.chemsshReady) return
        tab.recoveredOpenSeq = Math.max(tab.recoveredOpenSeq ?? 0, request.openSeq)
      })
    }
  }
}

async function pollSession() {
  // The 1.5s tick is faster than a stalled /api/session/status can be; two
  // overlapping polls would race on maxSeenOpenSeq and could open a tab twice.
  if (pollInFlight || disposed) return
  pollInFlight = true
  try {
    const status = await api<ShellSessionStatus>('/api/session/status')
    if (disposed) return
    await reconcileSessionTabs(status).catch(() => {})
    if (disposed) return
    const starting = status.phase === 'starting'
    const url = (status.forwarding || starting) && status.url ? status.url : ''
    const openSeq = Number(status.open_seq || 0)
    currentSessionURL.value = url
    currentSessionOpenSeq.value = openSeq
    if (!sessionStatusPrimed) {
      sessionStatusPrimed = true
      lastSessionURL.value = url
      lastSessionOpenSeq.value = openSeq
      if (openSeq > maxSeenOpenSeq) maxSeenOpenSeq = openSeq
      return
    }
    // Automatic reconnects are handled per tab above, once forwarding is ready.
    // Re-promoting an already-running session (selecting another profile in the
    // launcher, or another session being promoted after a stop) keeps its
    // open_seq, so this never re-opens a tab just because the user switched
    // which running profile they are viewing or stopped one.
    const shouldOpen = !status.auto_reconnected && openSeq > maxSeenOpenSeq
    const autoOpenSuppressed = Date.now() < suppressAutoOpenUntil
    // Suppression (set after a stop action) blocks re-opening of an already-
    // seen session, but must NEVER block a genuine Start, whose open_seq has
    // advanced past the high-water mark.
    if (url && autoOpenSuppressed && !shouldOpen) {
      return
    }
    if (url && status.open_browser !== false && shouldOpen && !isDismissedSession(url, openSeq)) {
      lastSessionURL.value = url
      lastSessionOpenSeq.value = openSeq
      const tabURL = status.phase === 'ready' ? url : waitURLFor(status, url)
      openSessionTab(
        status.name || 'ChemSSH',
        url,
        tabURL,
        String(status.profile_id || ''),
        Boolean(status.auto_reconnected)
      )
    }
    if (openSeq > maxSeenOpenSeq) maxSeenOpenSeq = openSeq
    if (!url) {
      lastSessionURL.value = ''
      lastSessionOpenSeq.value = 0
    }
  } catch {
    // Polling should stay quiet while the backend is starting or stopping.
  } finally {
    pollInFlight = false
  }
}

interface LauncherUpdateInfo {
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

interface LauncherUpdateProgress {
  phase: string
  downloaded_bytes: number
  total_bytes: number
  percent: number
  source: string
  message: string
  error: string
}

const updateInfo = ref<LauncherUpdateInfo | null>(null)
const updateDialogVisible = ref(false)
const updateBusy = ref(false)
const updateError = ref('')
const activeWorkText = ref('')
const updateProgress = reactive<LauncherUpdateProgress>({
  phase: 'idle',
  downloaded_bytes: 0,
  total_bytes: 0,
  percent: 0,
  source: '',
  message: '',
  error: '',
})
let updateStartupTimer: number | null = null
let updateProgressTimer: number | null = null
const updateReady = computed(() => updateProgress.phase === 'ready')

const updateStatusText = computed(() => {
  if (updateError.value) return t('updater.failed', { error: updateError.value })
  if (updateProgress.phase === 'downloading') {
    const src = updateProgress.source === 'official'
      ? t('updater.sourceOfficial')
      : (updateProgress.source || 'mirror')
    const base = t('updater.downloading', { source: src })
    if (updateProgress.downloaded_bytes > 0) {
      const dl = formatBytes(updateProgress.downloaded_bytes)
      const total = updateProgress.total_bytes > 0 ? ` / ${formatBytes(updateProgress.total_bytes)}` : ''
      return `${base} ${dl}${total}`
    }
    return base
  }
  if (updateProgress.phase === 'checking-cache') return t('updater.checkingCache')
  if (updateProgress.phase === 'verifying') return t('updater.verifying')
  if (updateReady.value) return t(updateProgress.source === 'cache' ? 'updater.cachedReady' : 'updater.ready')
  if (updateProgress.phase === 'installing') return t('updater.installing')
  return ''
})

function stopUpdateProgressPoll() {
  if (updateProgressTimer !== null) {
    window.clearInterval(updateProgressTimer)
    updateProgressTimer = null
  }
}

async function pollUpdateProgress(timer: number) {
  try {
    const snap = await api<LauncherUpdateProgress>('/api/updater/progress')
    if (timer !== updateProgressTimer || !['downloading', 'verifying'].includes(snap.phase)) return
    Object.assign(updateProgress, snap)
  } catch {
    // ignore transient poll errors
  }
}

async function checkUpdateSilently() {
  if (!isTauriRuntime() || disposed) return
  try {
    const settings = await api<{ auto_check_updates?: boolean }>('/api/ui-settings')
    if (settings.auto_check_updates === false || disposed) return
    const result = await api<LauncherUpdateInfo>('/api/updater/check')
    if (!disposed && !updateDialogVisible.value && !updateReady.value && result?.update_available) {
      updateInfo.value = result
    }
  } catch {
    // Silent startup check should never interrupt the user on offline/firewalled networks.
  }
}

async function refreshActiveWork() {
  activeWorkText.value = ''
  try {
    const summary = await activeWorkSummary()
    const transfers = summary.active_transfers + summary.active_drag_jobs
    const parts: string[] = []
    if (summary.active_sessions) parts.push(t('app.closePartSessions', { count: summary.active_sessions }))
    if (summary.active_terminals) parts.push(t('app.closePartTerminals', { count: summary.active_terminals }))
    if (transfers) parts.push(t('app.closePartTransfers', { count: transfers }))
    activeWorkText.value = parts.join(' / ')
  } catch {
    activeWorkText.value = t('updater.workUnknown')
  }
}

async function openUpdateDialog() {
  updateDialogVisible.value = true
  if (updateReady.value && !updateBusy.value) {
    updateBusy.value = true
    await refreshActiveWork()
    updateBusy.value = false
  }
}

async function installLauncherUpdate() {
  if (!updateReady.value || updateBusy.value || !updateInfo.value) return
  updateBusy.value = true
  updateProgress.phase = 'installing'
  try {
    await postJSON('/api/updater/install', { sha256: updateInfo.value.sha256 })
  } catch (error) {
    updateError.value = (error as Error).message || String(error)
    updateProgress.phase = 'error'
    updateBusy.value = false
  }
}

async function startLauncherUpdate() {
  if (!updateInfo.value || !updateInfo.value.can_self_update || updateBusy.value) return
  updateBusy.value = true
  updateError.value = ''
  Object.assign(updateProgress, {
    phase: 'checking-cache',
    downloaded_bytes: 0,
    total_bytes: updateInfo.value.size || 0,
    percent: 0,
    source: updateInfo.value.source,
    message: '',
    error: '',
  })
  stopUpdateProgressPoll()
  const timer = window.setInterval(() => {
    void pollUpdateProgress(timer)
  }, 300)
  updateProgressTimer = timer
  try {
    const result = await postJSON<{ cached: boolean }>('/api/updater/download', {
      download_url: updateInfo.value.download_url,
      sha256: updateInfo.value.sha256,
      total_size: updateInfo.value.size || null,
    })
    stopUpdateProgressPoll()
    await refreshActiveWork()
    updateProgress.source = result?.cached ? 'cache' : updateInfo.value.source
    updateProgress.percent = 100
    updateProgress.phase = 'ready'
  } catch (error) {
    updateError.value = (error as Error).message || String(error)
    updateProgress.phase = 'error'
  } finally {
    updateBusy.value = false
    stopUpdateProgressPoll()
  }
}

function handleWindowMessage(event: MessageEvent) {
  if (event.data?.type === 'chemssh-launcher:session-page-ready') {
    const tab = tabs.find(item => tabFrames.get(item.id)?.contentWindow === event.source)
    if (tab && isSessionPageReady(tab.url, event.data.url, event.origin, window.location.origin)) {
      sessionReadyProbeCleanup.get(tab.id)?.()
      tab.chemsshReady = true
    }
    return
  }
  if (event.data?.type === 'chemssh-launcher:blank-page') {
    void allowBlankPageRecovery(event)
    return
  }
  if (event.origin !== window.location.origin) return
  const data = event.data || {}
  if (data.type === 'chemssh-sftp:ready' || data.type === 'chemssh-terminal:ready') {
    markTabReady(event.source as Window | null)
  }
  if ((data.type === 'chemssh-launcher:update-found' || data.type === 'chemssh-launcher:open-update') && data.info) {
    if (!updateDialogVisible.value && !updateBusy.value) {
      if (updateInfo.value?.sha256 !== data.info.sha256) {
        updateProgress.phase = 'idle'
        updateError.value = ''
      }
      updateInfo.value = data.info as LauncherUpdateInfo
    }
    if (data.type === 'chemssh-launcher:open-update') void openUpdateDialog()
  }
  if (data.type === 'chemssh-launcher:new-tab' && data.url) {
    const finalURL = absoluteURL(data.url)
    openOrFocus(titleForURL(finalURL).title, finalURL)
  }
  if (data.type === 'chemssh-launcher:open-sftp' && data.profile) {
    openSftpProfile(String(data.profile), String(data.name || ''), String(data.path || ''), data.forceNew === true)
  }
  if (data.type === 'chemssh-launcher:wait-ready' && data.target) {
    finishWaitingTab(event.source as Window | null, String(data.target), String(data.name || ''))
  }
  if (data.type === 'chemssh-launcher:session-updated') void pollSession()
  if (data.type === 'chemssh-launcher:focus-launcher') focusLauncherTab()
  if (data.type === 'chemssh-launcher:close-downloads') closeDownloadsPanel()
  if (data.type === 'chemssh-launcher:suppress-auto-open') suppressAutoOpenUntil = Date.now() + 10000
  if (data.type === 'chemssh-launcher:open-session-url' && data.url) {
    openSessionTab(String(data.name || 'ChemSSH'), String(data.url), String(data.url), String(data.profile_id || ''))
  }
  if (data.type === 'chemssh-shell:open-palette') openShellPalette()
  if (data.type === 'chemssh-shell:focus-route' && data.path) focusShellRoute(String(data.path))
  if (data.type === 'chemssh-shell:cycle-tab') cycleShellTab(Number(data.delta) < 0 ? -1 : 1)
  if (data.type === 'chemssh-shell:select-tab-index') selectShellTabIndex(Number(data.index))
  if (data.type === 'chemssh-shell:close-active-tab') closeActiveShellTab()
  if (data.type === 'chemssh-shell:reload-active-tab') reloadActive()
}

interface ShellPaletteCommand {
  id: string
  labelKey: Parameters<typeof t>[0]
  group: 'navigate' | 'actions'
  hint?: string
  icon: Component
  run: () => void
}

const SHELL_TABS_KEY = 'chemssh-launcher.shell-tabs'
const RESTORABLE_SHELL_PATHS = new Set(['/terminal', '/sftp', '/launcher-logs'])
const SHELL_VIEW_SHORTCUTS: Record<string, string> = {
  Digit1: '/',
  Digit2: '/terminal',
  Digit3: '/sftp',
  Digit4: '/launcher-logs',
}

const paletteOpen = ref(false)
const paletteQuery = ref('')
const paletteIndex = ref(0)
const paletteInput = ref<HTMLInputElement | null>(null)

const shellPaletteCommands = computed<ShellPaletteCommand[]>(() => [
  { id: 'launcher', labelKey: 'palette.openLauncher', group: 'navigate', hint: 'Ctrl+Shift+1', icon: House, run: () => focusShellRoute('/') },
  { id: 'terminal', labelKey: 'palette.openTerminal', group: 'navigate', hint: 'Ctrl+Shift+2', icon: Connection, run: () => focusShellRoute('/terminal') },
  { id: 'sftp', labelKey: 'palette.openSftp', group: 'navigate', hint: 'Ctrl+Shift+3', icon: FolderOpened, run: () => focusShellRoute('/sftp') },
  { id: 'backend', labelKey: 'palette.openBackend', group: 'navigate', hint: 'Ctrl+Shift+4', icon: Setting, run: () => focusShellRoute('/launcher-logs') },
  { id: 'toggle-theme', labelKey: 'palette.toggleTheme', group: 'actions', icon: Setting, run: () => { void cycleThemePreference() } },
  { id: 'open-config-dir', labelKey: 'palette.openConfigDir', group: 'actions', icon: Folder, run: () => { void openShellConfigDir() } },
])

const filteredPaletteCommands = computed(() => {
  const query = paletteQuery.value.trim().toLowerCase()
  if (!query) return shellPaletteCommands.value
  return shellPaletteCommands.value.filter(command =>
    t(command.labelKey).toLowerCase().includes(query) ||
    command.id.includes(query) ||
    (command.hint || '').toLowerCase().includes(query)
  )
})

watch(paletteQuery, () => {
  paletteIndex.value = 0
})

function openShellPalette() {
  paletteOpen.value = true
  paletteQuery.value = ''
  paletteIndex.value = 0
  void nextTick(() => paletteInput.value?.focus())
}

function closeShellPalette() {
  paletteOpen.value = false
}

function runShellPaletteCommand(command: ShellPaletteCommand) {
  closeShellPalette()
  command.run()
}

async function openShellConfigDir() {
  try {
    await postJSON('/api/backend/open-config-dir', {})
    ElMessage.success(t('palette.openConfigDirDone'))
  } catch (error) {
    ElMessage.error((error as Error)?.message || t('palette.openConfigDirFailed'))
  }
}

function handlePaletteKeydown(event: KeyboardEvent) {
  if (event.key === 'ArrowDown') {
    event.preventDefault()
    const count = filteredPaletteCommands.value.length
    if (count) paletteIndex.value = (paletteIndex.value + 1) % count
    return
  }
  if (event.key === 'ArrowUp') {
    event.preventDefault()
    const count = filteredPaletteCommands.value.length
    if (count) paletteIndex.value = (paletteIndex.value - 1 + count) % count
    return
  }
  if (event.key === 'Enter') {
    event.preventDefault()
    const command = filteredPaletteCommands.value[paletteIndex.value]
    if (command) runShellPaletteCommand(command)
    return
  }
  if (event.key === 'Escape') {
    event.preventDefault()
    closeShellPalette()
  }
}

function focusShellRoute(path: string) {
  if (path === '/') {
    focusLauncherTab()
    return
  }
  openOrFocus('', path)
}

function cycleShellTab(delta: number) {
  const list = orderedTabs.value
  if (list.length <= 1) return
  const idx = list.findIndex(item => item.id === activeID.value)
  const next = list[(Math.max(0, idx) + delta + list.length) % list.length]
  if (next) activate(next.id)
}

function selectShellTabIndex(index: number) {
  const target = orderedTabs.value[index]
  if (target) activate(target.id)
}

function closeActiveShellTab() {
  const tab = activeTab.value
  if (tab && !tab.pinned) closeTab(tab.id)
}

function handleShellShortcut(event: KeyboardEvent) {
  const mod = event.ctrlKey || event.metaKey
  if (paletteOpen.value) {
    if (event.key === 'Escape' || (mod && event.shiftKey && !event.altKey && event.key.toLowerCase() === 'p')) {
      event.preventDefault()
      event.stopPropagation()
      closeShellPalette()
    }
    return
  }
  if (event.key === 'F5' && !event.altKey) {
    event.preventDefault()
    event.stopPropagation()
    reloadActive()
    return
  }
  if (mod && !event.altKey && event.key.toLowerCase() === 'r') {
    event.preventDefault()
    event.stopPropagation()
    if (event.shiftKey) {
      reloadActive()
    }
    return
  }
  if (mod && event.shiftKey && !event.altKey && event.key.toLowerCase() === 'p') {
    event.preventDefault()
    event.stopPropagation()
    openShellPalette()
    return
  }
  if (mod && event.shiftKey && !event.altKey) {
    const path = SHELL_VIEW_SHORTCUTS[event.code]
    if (path) {
      event.preventDefault()
      event.stopPropagation()
      focusShellRoute(path)
      return
    }
    if (event.key.toLowerCase() === 'w') {
      event.preventDefault()
      event.stopPropagation()
      closeActiveShellTab()
      return
    }
  }
  if (event.altKey && !mod && !event.shiftKey && /^Digit[1-9]$/.test(event.code)) {
    event.preventDefault()
    event.stopPropagation()
    selectShellTabIndex(Number(event.code.slice(5)) - 1)
    return
  }
  if (event.ctrlKey && !event.altKey && event.key === 'Tab') {
    event.preventDefault()
    event.stopPropagation()
    cycleShellTab(event.shiftKey ? -1 : 1)
  }
}

function persistWorkspaceTabs() {
  try {
    const paths: string[] = []
    for (const tab of orderedTabs.value) {
      if (tab.pinned) continue
      try {
        const parsed = new URL(tab.url, window.location.origin)
        if (parsed.origin === window.location.origin && RESTORABLE_SHELL_PATHS.has(parsed.pathname)) {
          if (!paths.includes(parsed.pathname)) paths.push(parsed.pathname)
        }
      } catch {
        // skip invalid URLs
      }
    }
    localStorage.setItem(SHELL_TABS_KEY, JSON.stringify(paths))
  } catch {
    // ignore storage errors
  }
}

function restoreWorkspaceTabs() {
  try {
    const raw = localStorage.getItem(SHELL_TABS_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw)
    if (!Array.isArray(parsed)) return
    for (const item of parsed) {
      if (typeof item === 'string' && RESTORABLE_SHELL_PATHS.has(item)) {
        createTab('', item, false, false)
      }
    }
  } catch {
    // ignore corrupt stored tabs
  }
}

watch(() => tabs.map(t => t.url).join('|') + '::' + tabOrder.value.join(','), () => {
  persistWorkspaceTabs()
})

let unlistenReloadShortcut: UnlistenFn | null = null

onMounted(() => {
  createTab('', '/', true, true)
  restoreWorkspaceTabs()
  pollSession()
  pollTimer = window.setInterval(pollSession, 1500)
  window.addEventListener('message', handleWindowMessage)
  window.addEventListener('keydown', handleShellShortcut, true)
  if (isTauriRuntime()) {
    void listen('chemssh-shell:reload-active-tab', () => {
      reloadActive()
    }).then(unlisten => {
      if (disposed) {
        unlisten()
      } else {
        unlistenReloadShortcut = unlisten
      }
    }).catch(() => {})
    updateStartupTimer = window.setTimeout(() => {
      updateStartupTimer = null
      void checkUpdateSilently()
    }, 1500)
  }
})

onBeforeUnmount(() => {
  disposed = true
  for (const cleanup of sessionReadyProbeCleanup.values()) cleanup()
  for (const pending of pendingSessionRecovery.values()) pending.cancel()
  if (unlistenReloadShortcut) {
    unlistenReloadShortcut()
    unlistenReloadShortcut = null
  }
  if (updateStartupTimer !== null) {
    window.clearTimeout(updateStartupTimer)
    updateStartupTimer = null
  }
  stopUpdateProgressPoll()
  if (pollTimer !== undefined) {
    window.clearInterval(pollTimer)
    pollTimer = undefined
  }
  window.removeEventListener('message', handleWindowMessage)
  window.removeEventListener('keydown', handleShellShortcut, true)
})
</script>
