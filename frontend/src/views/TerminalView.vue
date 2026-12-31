<template>
  <section class="terminal-view" :style="{ '--terminal-sidebar-width': `${sidebarWidth}px` }">
    <aside ref="sidebarEl" class="terminal-sessions">
      <section
        class="terminal-side-section terminal-servers-section"
        :class="{ 'is-collapsed': serverSectionCollapsed }"
        :style="serverSectionStyle"
      >
        <header class="terminal-sessions-title">
          <button
            type="button"
            class="terminal-side-toggle"
            :title="serverSectionCollapsed ? t('terminal.serversExpand') : t('terminal.serversCollapse')"
            @click="toggleServerSection"
          >
            <el-icon><ArrowRight v-if="serverSectionCollapsed" /><ArrowDown v-else /></el-icon>
            <span class="terminal-sessions-label">{{ t('terminal.servers') }}</span>
          </button>
          <span class="terminal-sessions-actions">
            <button
              type="button"
              class="terminal-sessions-refresh"
              :class="{ 'is-refreshing': refreshingProfiles }"
              :title="t('terminal.refreshServers')"
              :aria-label="t('terminal.refreshServers')"
              :disabled="refreshingProfiles"
              @click="refreshProfiles"
            >
              <el-icon><Refresh /></el-icon>
            </button>
            <span class="terminal-sessions-count">{{ remoteProfiles.length }}</span>
          </span>
        </header>
        <div v-show="!serverSectionCollapsed" class="terminal-session-list" role="list">
          <button
            v-for="profile in remoteProfiles"
            :key="profile.id"
            class="terminal-session"
            :class="{ 'is-active': profile.id === selectedProfileID }"
            type="button"
            :title="profileSessionTitle(profile)"
            @click="selectProfile(profile)"
            @dblclick="openProfileSession(profile)"
            @contextmenu.prevent.stop="openProfileMenu(profile, $event)"
          >
            <span class="terminal-session-icon"><el-icon><Connection /></el-icon></span>
            <span class="terminal-session-text">
              <strong>{{ profile.name || profile.ssh_host || profile.id }}</strong>
              <small>{{ profileMeta(profile) }}</small>
            </span>
            <span
              v-if="profileHasOpenTab(profile.id)"
              class="terminal-session-dot"
              :class="{ 'is-live': profileIsConnected(profile.id) }"
            />
          </button>
          <div v-if="!remoteProfiles.length" class="terminal-sessions-empty">
            <span>{{ t('terminal.noProfiles') }}</span>
            <small>{{ t('terminal.noProfilesHint') }}</small>
          </div>
        </div>
      </section>
      <div
        v-if="!serverSectionCollapsed && sftpPanelOpen"
        class="terminal-side-vsplitter"
        role="separator"
        aria-orientation="horizontal"
        :title="t('terminal.sftpSplitResize')"
        @mousedown.prevent="beginServerSplitResize"
      />
      <section
        class="terminal-side-section terminal-sftp-section"
        :class="{ 'is-open': sftpPanelOpen }"
      >
        <header class="terminal-sessions-title terminal-sftp-title">
          <button
            type="button"
            class="terminal-side-toggle"
            :title="sftpPanelOpen ? t('terminal.sftpCollapse') : t('terminal.sftpExpand')"
            @click="toggleSftpSection"
          >
            <el-icon><ArrowRight v-if="!sftpPanelOpen" /><ArrowDown v-else /></el-icon>
            <span class="terminal-sessions-label">SFTP</span>
          </button>
          <span v-if="sftpPanelOpen" class="terminal-sessions-actions">
            <button
              type="button"
              class="terminal-sessions-refresh"
              :title="t('sftp.newFile')"
              :aria-label="t('sftp.newFile')"
              :disabled="!sftpPanelAvailable"
              @click="createSftpFile"
            >
              <el-icon><DocumentAdd /></el-icon>
            </button>
            <button
              type="button"
              class="terminal-sessions-refresh"
              :title="t('sftp.newFolder')"
              :aria-label="t('sftp.newFolder')"
              :disabled="!sftpPanelAvailable"
              @click="createSftpFolder"
            >
              <el-icon><FolderAdd /></el-icon>
            </button>
            <el-dropdown trigger="click" placement="bottom" :disabled="!sftpPanelAvailable" @command="(cmd: string | number | object) => triggerSftpUpload(String(cmd) as 'files' | 'folder')">
              <button
                type="button"
                class="terminal-sessions-refresh"
                :title="t('terminal.sftpUploadMenu')"
                :aria-label="t('terminal.sftpUploadMenu')"
                :disabled="!sftpPanelAvailable"
              >
                <el-icon><Upload /></el-icon>
              </button>
              <template #dropdown>
                <el-dropdown-menu>
                  <el-dropdown-item command="files" :icon="Upload">{{ t('sftp.uploadFile') }}</el-dropdown-item>
                  <el-dropdown-item command="folder" :icon="FolderOpened">{{ t('sftp.uploadFolder') }}</el-dropdown-item>
                </el-dropdown-menu>
              </template>
            </el-dropdown>
            <button
              type="button"
              class="terminal-sessions-refresh"
              :title="t('sftp.download')"
              :aria-label="t('sftp.download')"
              :disabled="!sftpPanelAvailable || !sftpHasDownloadableSelection"
              @click="downloadSftpSelection"
            >
              <el-icon><Download /></el-icon>
            </button>
            <button
              type="button"
              class="terminal-sessions-refresh"
              :title="t('sftp.delete')"
              :aria-label="t('sftp.delete')"
              :disabled="!sftpPanelAvailable || sftpSelectedEntries.length === 0"
              @click="deleteSftpSelection"
            >
              <el-icon><Delete /></el-icon>
            </button>
            <button
              type="button"
              class="terminal-sftp-sync"
              :class="{ 'is-on': sftpShowHidden }"
              :title="sftpShowHidden ? t('sftp.hideDotfiles') : t('sftp.showDotfiles')"
              :aria-label="sftpShowHidden ? t('sftp.hideDotfiles') : t('sftp.showDotfiles')"
              :aria-pressed="sftpShowHidden"
              :disabled="!sftpPanelAvailable"
              @click="toggleSftpHidden"
            >
              <el-icon><View v-if="sftpShowHidden" /><Hide v-else /></el-icon>
            </button>
            <button
              type="button"
              class="terminal-sftp-sync"
              :class="{ 'is-on': sftpSyncOn }"
              :title="sftpSyncOn ? t('terminal.sftpSyncDisable') : t('terminal.sftpSyncEnable')"
              :aria-pressed="sftpSyncOn"
              :disabled="!sftpPanelAvailable"
              @click="toggleSftpSync"
            >
              <el-icon><Link /></el-icon>
            </button>
            <button
              type="button"
              class="terminal-sessions-refresh"
              :class="{ 'is-refreshing': sftpPanelLoading }"
              :title="t('terminal.sftpRefresh')"
              :aria-label="t('terminal.sftpRefresh')"
              :disabled="sftpPanelLoading || !sftpPanelAvailable"
              @click="refreshSftpPanel"
            >
              <el-icon><Refresh /></el-icon>
            </button>
          </span>
        </header>
        <div
          v-if="sftpPanelOpen"
          class="terminal-sftp-body"
          :class="{ 'is-drop-active': sftpDropActive, 'is-resizing-cols': Boolean(sftpColResizing) }"
          :style="sftpBodyStyle"
          @dragenter="handleSftpDragEnter"
          @dragover="handleSftpDragOver"
          @dragleave="handleSftpDragLeave"
          @drop="handleSftpDrop"
          @contextmenu.prevent="openSftpContextMenu(null, $event)"
        >
          <div v-if="!sftpPanelAvailable" class="terminal-sftp-hint">{{ t('terminal.sftpNeedsTerminal') }}</div>
          <template v-else>
            <div class="terminal-sftp-pathbar">
              <button
                type="button"
                class="terminal-sftp-path-action"
                :title="t('terminal.sftpBack')"
                :disabled="!sftpCanGoBack"
                @click="goSftpBack"
              >
                <el-icon><Back /></el-icon>
              </button>
              <button
                type="button"
                class="terminal-sftp-path-action"
                :title="t('terminal.sftpHome')"
                :disabled="!sftpPanelAvailable"
                @click="goSftpHome"
              >
                <el-icon><House /></el-icon>
              </button>
              <input
                v-model="sftpPathInput"
                class="terminal-sftp-path-input"
                type="text"
                spellcheck="false"
                autocomplete="off"
                :placeholder="t('terminal.sftpPathPlaceholder')"
                @keydown.enter.prevent.stop="goSftpPath"
              />
            </div>
            <div class="terminal-sftp-filterbar">
              <el-icon class="terminal-sftp-filter-icon"><Search /></el-icon>
              <input
                v-model="sftpFilterQuery"
                class="terminal-sftp-filter-input"
                type="text"
                spellcheck="false"
                autocomplete="off"
                :placeholder="t('terminal.sftpFilterPlaceholder')"
                @keydown.esc.stop="sftpFilterQuery = ''"
              />
              <button
                v-if="sftpFilterQuery"
                type="button"
                class="terminal-sftp-filter-clear"
                :aria-label="t('launcher.logFilterClear')"
                @click="sftpFilterQuery = ''"
              >
                <el-icon><Close /></el-icon>
              </button>
            </div>
            <div ref="sftpColumnsRef" class="terminal-sftp-columns" role="row">
              <div class="terminal-sftp-col-cell is-name">
                <button
                  type="button"
                  class="terminal-sftp-col is-name"
                  :class="{ 'is-active': sftpSortBy === 'name' }"
                  @click="toggleSftpSort('name')"
                >
                  <span>{{ t('sftp.name') }}</span>
                  <span v-if="sftpSortBy === 'name'" class="terminal-sftp-sort-arrow">{{ sftpSortDir === 'asc' ? '▲' : '▼' }}</span>
                </button>
                <span
                  class="terminal-sftp-col-resizer"
                  :class="{ 'is-active': sftpColResizing === 'name-size' }"
                  role="separator"
                  aria-orientation="vertical"
                  @mousedown.stop.prevent="startSftpColResize('name-size', $event)"
                  @click.stop.prevent
                  @dblclick.stop.prevent="resetSftpColWidths"
                />
              </div>
              <div class="terminal-sftp-col-cell is-size">
                <button
                  type="button"
                  class="terminal-sftp-col is-size"
                  :class="{ 'is-active': sftpSortBy === 'size' }"
                  @click="toggleSftpSort('size')"
                >
                  <span>{{ t('sftp.size') }}</span>
                  <span v-if="sftpSortBy === 'size'" class="terminal-sftp-sort-arrow">{{ sftpSortDir === 'asc' ? '▲' : '▼' }}</span>
                </button>
                <span
                  class="terminal-sftp-col-resizer"
                  :class="{ 'is-active': sftpColResizing === 'size-time' }"
                  role="separator"
                  aria-orientation="vertical"
                  @mousedown.stop.prevent="startSftpColResize('size-time', $event)"
                  @click.stop.prevent
                  @dblclick.stop.prevent="resetSftpColWidths"
                />
              </div>
              <div class="terminal-sftp-col-cell is-time">
                <button
                  type="button"
                  class="terminal-sftp-col is-time"
                  :class="{ 'is-active': sftpSortBy === 'mod_time' }"
                  @click="toggleSftpSort('mod_time')"
                >
                  <span>{{ t('sftp.modified') }}</span>
                  <span v-if="sftpSortBy === 'mod_time'" class="terminal-sftp-sort-arrow">{{ sftpSortDir === 'asc' ? '▲' : '▼' }}</span>
                </button>
              </div>
            </div>
            <div v-if="sftpPanelError" class="terminal-sftp-hint is-error">
              {{ t('terminal.sftpLoadFailed', { error: sftpPanelError }) }}
            </div>
            <div v-else-if="sftpPanelLoading && !sortedSftpEntries.length && !sftpParentPath" class="terminal-sftp-hint">
              {{ t('terminal.sftpLoading') }}
            </div>
            <div v-else-if="!sortedSftpEntries.length && !sftpParentPath && !sftpFilterQuery.trim()" class="terminal-sftp-hint">
              {{ t('terminal.sftpEmpty') }}
            </div>
            <div
              v-else
              ref="sftpListRef"
              class="terminal-sftp-list"
              role="list"
              tabindex="0"
              @scroll="handleSftpListScroll"
              @click.self="clearSftpSelection"
              @keydown="handleSftpListKeydown"
            >
              <button
                v-if="sftpParentPath"
                type="button"
                class="terminal-sftp-entry is-dir is-parent"
                :class="{ 'is-move-drop-target': isSftpFolderDropTarget(sftpParentPath) }"
                :title="t('terminal.sftpUp')"
                @click="clearSftpSelection"
                @dblclick="openSftpParent"
                @dragenter="handleSftpTargetDragOver(sftpParentPath, $event)"
                @dragover="handleSftpTargetDragOver(sftpParentPath, $event)"
                @dragleave="handleSftpTargetDragLeave(sftpParentPath, $event)"
                @drop="handleSftpTargetDrop(sftpParentPath, '..', $event)"
              >
                <span class="terminal-sftp-entry-icon"><el-icon><FolderOpened /></el-icon></span>
                <span class="terminal-sftp-entry-name">..</span>
                <span class="terminal-sftp-entry-size" />
                <span class="terminal-sftp-entry-time" />
              </button>
              <div v-if="!sortedSftpEntries.length && sftpFilterQuery.trim()" class="terminal-sftp-hint">
                {{ t('terminal.sftpFilterNoMatch') }}
              </div>
              <div v-if="sftpTopSpacer > 0" class="terminal-sftp-spacer" :style="{ height: `${sftpTopSpacer}px` }" aria-hidden="true" />
              <button
                v-for="{ entry, index } in virtualSftpEntries"
                :key="entry.path || entry.name"
                type="button"
                class="terminal-sftp-entry"
                :class="{
                  'is-dir': entry.is_dir,
                  'is-selected': isSftpEntrySelected(entry),
                  'is-dragging-out': isSftpEntryDraggingOut(entry),
                  'is-move-drop-target': entry.is_dir && isSftpFolderDropTarget(sftpEntryPath(activeTab!, entry))
                }"
                :draggable="!nativeSidebarDragSupported"
                :title="entry.is_dir ? t('terminal.sftpEntryDirTitle', { name: entry.path }) : t('terminal.sftpEntryFileTitle', { name: entry.path })"
                @mousedown.left="beginSftpEntryPress(entry, $event)"
                @click="handleSftpEntryClick(entry, index, $event)"
                @dblclick="openSftpEntry(entry)"
                @contextmenu.prevent.stop="openSftpContextMenu(entry, $event)"
                @dragstart="startSftpEntryDrag(entry, $event)"
                @dragend="finishSftpSidebarDrag"
                @dragenter="entry.is_dir && handleSftpTargetDragOver(sftpEntryPath(activeTab!, entry), $event)"
                @dragover="entry.is_dir && handleSftpTargetDragOver(sftpEntryPath(activeTab!, entry), $event)"
                @dragleave="entry.is_dir && handleSftpTargetDragLeave(sftpEntryPath(activeTab!, entry), $event)"
                @drop="entry.is_dir && handleSftpTargetDrop(sftpEntryPath(activeTab!, entry), entry.name, $event)"
              >
                <span class="terminal-sftp-entry-icon">
                  <el-icon><FolderOpened v-if="entry.is_dir" /><Document v-else /></el-icon>
                  <el-icon v-if="entry.is_symlink" class="terminal-sftp-link-badge" :class="{ 'is-broken': entry.link_broken }"><Link /></el-icon>
                </span>
                <span class="terminal-sftp-entry-name">{{ entry.name }}</span>
                <span class="terminal-sftp-entry-size">{{ entry.is_dir ? '' : formatBytes(entry.size) }}</span>
                <span class="terminal-sftp-entry-time" :title="entry.mod_time || ''">{{ formatSftpTime(entry.mod_time) }}</span>
              </button>
              <div v-if="sftpBottomSpacer > 0" class="terminal-sftp-spacer" :style="{ height: `${sftpBottomSpacer}px` }" aria-hidden="true" />
            </div>
            <div v-if="sftpSidebarActivityText" class="terminal-sftp-activity" role="status" :title="sftpSidebarActivityText">
              <span class="sftp-activity-spinner" aria-hidden="true" />
              <span class="terminal-sftp-activity-text">{{ sftpSidebarActivityText }}</span>
            </div>
            <div class="terminal-sftp-footer" :title="sftpStatsText">{{ sftpStatsText }}</div>
            <input ref="sftpFileInput" type="file" multiple hidden class="hidden-file-input" @change="handleSftpUploadInput('files', $event)" />
            <input ref="sftpFolderInput" type="file" webkitdirectory multiple hidden class="hidden-file-input" @change="handleSftpUploadInput('folder', $event)" />
          </template>
          <div v-if="sftpDropActive" class="terminal-sftp-drop-hint">{{ t('terminal.sftpDropUpload') }}</div>
        </div>
      </section>
    </aside>
    <div
      class="terminal-side-resizer"
      role="separator"
      aria-orientation="vertical"
      :title="t('terminal.sidebarResize')"
      @mousedown.prevent="beginSidebarResize"
    />
    <div class="terminal-card">
      <div class="terminal-tabs">
        <button
          v-for="tab in tabs"
          :key="tab.id"
          class="terminal-tab"
          :class="{
            active: tab.id === activeTabID,
            'is-tab-dragging': isTabDragging(tab.id),
            'is-tab-drop-before': isTabDropTarget(tab.id, 'before'),
            'is-tab-drop-after': isTabDropTarget(tab.id, 'after')
          }"
          type="button"
          draggable="true"
          :title="tabTitle(tab)"
          @click="activateTab(tab.id)"
          @dblclick="duplicateTab(tab)"
          @contextmenu.prevent="openTabMenu(tab, $event)"
          @dragstart="startTabDrag(tab.id, $event)"
          @dragover="handleTabDragOver(tab.id, $event)"
          @dragleave="handleTabDragLeave(tab.id, $event)"
          @drop.prevent.stop="handleTabDrop(tab.id)"
          @dragend="finishTabDrag"
        >
          <span class="terminal-tab-dot" :class="`is-${tab.status}`" />
          <span class="terminal-tab-label">{{ tabLabel(tab) }}</span>
          <span v-if="tab.hasActivity && tab.id !== activeTabID" class="terminal-tab-activity" :title="t('terminal.tabActivity')" />
          <span class="terminal-tab-close" role="button" tabindex="-1" @click.stop="closeTab(tab.id)" @dblclick.stop>
            <el-icon><Close /></el-icon>
          </span>
        </button>
        <el-tooltip :content="t('terminal.newTab')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
          <el-button class="terminal-add-tab" :icon="Plus" circle @click="createTab()" />
        </el-tooltip>
      </div>
      <div v-if="connected" class="terminal-x11-status" :class="{ 'is-warning': Boolean(activeTab?.x11Error) }" role="status">
        {{ activeTab?.x11Error ? t('terminal.x11Degraded', { error: activeTab.x11Error }) : activeTab?.x11Enabled ? t('terminal.x11Ready') : t('terminal.x11Disabled') }}
      </div>
      <div
        ref="stageRef"
        class="terminal-stage"
        @dragenter="handleFileDragEnter"
        @dragover="handleFileDragOver"
        @dragleave="handleFileDragLeave"
        @drop="handleFileDrop"
        @mousedown.capture="handleTerminalMouseDown"
        @auxclick.capture="handleTerminalAuxClick"
        @contextmenu.prevent="handleTerminalContextMenu"
        @wheel="handleTerminalWheel"
      >
        <div
          v-for="tab in tabs"
          v-show="tab.id === activeTabID"
          :key="tab.id"
          :ref="el => setTabHost(tab.id, el)"
          class="terminal-host"
        />
        <div v-if="!tabs.length" class="terminal-placeholder">
          <strong>{{ t('terminal.noTabs') }}</strong>
          <span>{{ t('terminal.noTabsHint') }}</span>
        </div>
        <div v-else-if="!remoteProfiles.length" class="terminal-placeholder">
          <strong>{{ t('terminal.noProfiles') }}</strong>
          <span>{{ t('terminal.noProfilesHint') }}</span>
        </div>
        <div v-if="dropActive" class="terminal-drop-overlay">
          <el-icon><UploadFilled /></el-icon>
          <strong>{{ !connected ? t('terminal.connectFirst') : uploading ? t('terminal.uploadBusy') : t('terminal.dropToUpload') }}</strong>
          <span v-if="connected && !uploading">{{ t('terminal.uploadTarget', { path: uploadTargetLabel }) }}</span>
        </div>
        <div v-if="searchVisible" class="terminal-search" @mousedown.stop>
          <el-icon class="terminal-search-icon"><Search /></el-icon>
          <input
            ref="searchInputRef"
            v-model="searchQuery"
            class="terminal-search-input"
            type="text"
            spellcheck="false"
            autocomplete="off"
            :placeholder="t('terminal.searchPlaceholder')"
            @input="runSearch(false)"
            @keydown.enter.prevent.stop="runSearch($event.shiftKey)"
            @keydown.esc.prevent.stop="closeSearch()"
          />
          <span class="terminal-search-count">{{ searchStatus }}</span>
          <button type="button" class="terminal-search-action" :title="t('terminal.searchPrevious')" @mousedown.prevent @click="runSearch(true)">
            <el-icon><ArrowUp /></el-icon>
          </button>
          <button type="button" class="terminal-search-action" :title="t('terminal.searchNext')" @mousedown.prevent @click="runSearch(false)">
            <el-icon><ArrowDown /></el-icon>
          </button>
          <button type="button" class="terminal-search-action" :title="t('terminal.searchClose')" @mousedown.prevent @click="closeSearch()">
            <el-icon><Close /></el-icon>
          </button>
        </div>
      </div>
      <footer class="terminal-footer">
        <div class="terminal-footer-actions">
          <el-tooltip :content="t('terminal.clear')" placement="top" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button circle :disabled="!activeTab" @click="clearActiveTab">
              <el-icon>
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <g transform="translate(0 -0.6) rotate(-45 12 12)">
                    <rect x="5.5" y="9.5" width="13" height="5" rx="1.4" />
                    <path d="M14.4 9.5v5" />
                  </g>
                  <path d="M4 19.1h16" stroke-width="1.6" />
                </svg>
              </el-icon>
            </el-button>
          </el-tooltip>
          <span
            class="terminal-upload-ring"
            :class="{ 'is-active': uploading }"
            :style="{ '--terminal-upload-progress': uploadPercent }"
          >
            <el-tooltip :content="t('terminal.upload')" placement="top" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
              <el-button :icon="Upload" circle :disabled="!connected || uploading" @click="pickAndUploadManually" />
            </el-tooltip>
            <span v-if="uploading" class="terminal-upload-percent">{{ uploadPercent }}%</span>
          </span>
          <el-tooltip :content="t('terminal.search')" placement="top" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="Search" circle :disabled="!activeTab" @click="toggleSearch" />
          </el-tooltip>
          <el-popover placement="top-start" :width="300" trigger="click" popper-class="terminal-snippets-popover">
            <template #reference>
              <el-button :icon="Tickets" circle :title="t('terminal.snippets')" />
            </template>
            <div class="terminal-snippets-panel">
              <div class="terminal-settings-title">{{ t('terminal.snippets') }}</div>
              <div v-if="snippets.length" class="terminal-snippets-list">
                <div v-for="item in snippets" :key="item.id" class="terminal-snippet-row">
                  <button
                    type="button"
                    class="terminal-snippet-send"
                    :disabled="!connected"
                    :title="item.command"
                    @click="sendSnippet(item)"
                  >
                    <strong>{{ item.name }}</strong>
                    <code>{{ item.command }}</code>
                  </button>
                  <button
                    type="button"
                    class="terminal-snippet-del"
                    :title="t('terminal.snippetDelete')"
                    @click="deleteSnippet(item.id)"
                  >
                    <el-icon><Close /></el-icon>
                  </button>
                </div>
              </div>
              <div v-else class="terminal-settings-hint">{{ t('terminal.snippetsEmpty') }}</div>
              <form class="terminal-snippet-form" @submit.prevent="addSnippet">
                <input v-model="newSnippetName" type="text" :placeholder="t('terminal.snippetNamePlaceholder')" />
                <input v-model="newSnippetCommand" type="text" :placeholder="t('terminal.snippetCmdPlaceholder')" />
                <el-button size="small" type="primary" native-type="submit" :disabled="!newSnippetCommand.trim()">
                  {{ t('terminal.snippetAdd') }}
                </el-button>
              </form>
            </div>
          </el-popover>
          <el-popover placement="top-start" :width="290" trigger="click" popper-class="terminal-settings-popover">
            <template #reference>
              <el-button :icon="Setting" circle :title="t('terminal.displaySettings')" />
            </template>
            <div class="terminal-settings-panel">
              <div class="terminal-settings-title">{{ t('terminal.displaySettings') }}</div>
              <div class="terminal-settings-row">
                <span class="terminal-settings-label">{{ t('terminal.fontSize') }}</span>
                <div class="terminal-font-stepper">
                  <button
                    type="button"
                    :disabled="displaySettings.fontSize <= TERMINAL_FONT_MIN"
                    :title="t('terminal.fontSizeDecrease')"
                    @click="adjustFontSize(-1)"
                  >
                    <el-icon><Minus /></el-icon>
                  </button>
                  <span class="terminal-font-value">{{ t('terminal.fontSizeValue', { size: displaySettings.fontSize }) }}</span>
                  <button
                    type="button"
                    :disabled="displaySettings.fontSize >= TERMINAL_FONT_MAX"
                    :title="t('terminal.fontSizeIncrease')"
                    @click="adjustFontSize(1)"
                  >
                    <el-icon><Plus /></el-icon>
                  </button>
                </div>
              </div>
              <div class="terminal-settings-row">
                <span class="terminal-settings-label">{{ t('terminal.fontFamily') }}</span>
                <el-select v-model="displaySettings.fontFamily" size="small" class="terminal-scrollback-select" @change="applyFontFamily">
                  <el-option
                    v-for="opt in TERMINAL_FONT_OPTIONS"
                    :key="opt.value"
                    :label="opt.labelKey ? t(opt.labelKey) : opt.label"
                    :value="opt.value"
                  />
                </el-select>
              </div>
              <div class="terminal-settings-row">
                <span class="terminal-settings-label">{{ t('terminal.scrollback') }}</span>
                <el-select v-model="displaySettings.scrollback" size="small" class="terminal-scrollback-select" @change="applyScrollback">
                  <el-option
                    v-for="value in SCROLLBACK_OPTIONS"
                    :key="value"
                    :label="t('terminal.scrollbackValue', { count: value })"
                    :value="value"
                  />
                </el-select>
              </div>
              <div class="terminal-settings-row">
                <span class="terminal-settings-label">{{ t('terminal.copyOnSelect') }}</span>
                <el-switch v-model="displaySettings.copyOnSelect" size="small" @change="persistCopyOnSelect" />
              </div>
              <div class="terminal-settings-hint">{{ t('terminal.searchShortcutHint') }}</div>
              <div class="terminal-settings-hint">{{ t('terminal.zoomHint') }}</div>
            </div>
          </el-popover>
        </div>
        <div class="terminal-footer-address" :title="connectionAddress">
          {{ connectionAddress || t('terminal.noSession') }}
        </div>
        <div class="terminal-status" :class="`is-${statusKind}`">
          <span class="state-dot" :class="{ running: statusKind === 'connected' }" />
          <span>{{ statusText }}</span>
          <el-tooltip v-if="connected" :content="t('terminal.disconnect')" placement="top" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button class="terminal-footer-disconnect" :icon="SwitchButton" circle @click="disconnectActiveTab" />
          </el-tooltip>
          <el-tooltip v-else-if="canReconnect" :content="t('terminal.reconnect')" placement="top" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button class="terminal-footer-reconnect" :icon="RefreshRight" circle @click="reconnectActiveTab" />
          </el-tooltip>
        </div>
      </footer>
      <NativeDownloadList class="terminal-downloads" :jobs="terminalDownloadJobs" />
    </div>
    <div
      v-if="tabMenu.visible"
      class="terminal-tab-menu"
      :style="{ left: `${tabMenu.x}px`, top: `${tabMenu.y}px` }"
      role="menu"
    >
      <button type="button" role="menuitem" @click="runTabAction('duplicate')">{{ t('terminal.tabDuplicate') }}</button>
      <button type="button" role="menuitem" @click="runTabAction('sftp')">
        {{ t('terminal.tabOpenSftp') }}
        <span class="terminal-tab-menu-hint">Ctrl+Alt+F</span>
      </button>
      <button type="button" role="menuitem" @click="runTabAction('close')">{{ t('terminal.tabClose') }}</button>
      <button type="button" role="menuitem" class="is-danger" @click="runTabAction('closeAll')">{{ t('terminal.tabCloseAll') }}</button>
    </div>
    <Teleport to="body">
      <div
        v-if="profileMenu.visible"
        class="sftp-context-menu profile-context-menu"
        :style="{ left: `${profileMenu.x}px`, top: `${profileMenu.y}px` }"
        role="menu"
        @contextmenu.prevent
      >
        <button type="button" role="menuitem" @click="openMenuProfileInSftp">{{ t('launcher.openSftp') }}</button>
      </div>
      <div
        v-if="sftpMenu.visible"
        class="sftp-context-menu terminal-sftp-context-menu"
        :style="{ left: `${sftpMenu.x}px`, top: `${sftpMenu.y}px` }"
        role="menu"
        @contextmenu.prevent
      >
        <template v-if="sftpSelectedEntries.length === 1">
          <button type="button" role="menuitem" @click="runSftpMenuAction('open')">
            {{ t('sftp.open') }}
          </button>
          <button
            v-if="!sftpSelectedEntries[0].is_dir"
            type="button"
            role="menuitem"
            @click="runSftpMenuAction('openText')"
          >
            {{ t('sftp.editWithNotepad') }}
          </button>
        </template>
        <button v-if="sftpHasDownloadableSelection" type="button" role="menuitem" @click="runSftpMenuAction('download')">
          {{ t('sftp.download') }}
        </button>
        <span v-if="sftpSelectedEntries.length === 1 || sftpHasDownloadableSelection" class="sftp-context-separator" />
        <button type="button" role="menuitem" @click="runSftpMenuAction('newFile')">{{ t('sftp.newFile') }}</button>
        <button type="button" role="menuitem" @click="runSftpMenuAction('newFolder')">{{ t('sftp.newFolder') }}</button>
        <button type="button" role="menuitem" @click="runSftpMenuAction('uploadFiles')">{{ t('sftp.uploadFile') }}</button>
        <button type="button" role="menuitem" @click="runSftpMenuAction('uploadFolder')">{{ t('sftp.uploadFolder') }}</button>
        <template v-if="sftpSelectedEntries.length === 1">
          <button type="button" role="menuitem" @click="runSftpMenuAction('rename')">{{ t('sftp.rename') }}</button>
          <button type="button" role="menuitem" @click="runSftpMenuAction('copyPath')">{{ t('sftp.copyPath') }}</button>
        </template>
        <template v-if="sftpSelectedEntries.length > 0 && sftpCompressFormats.length > 0">
          <span class="sftp-context-separator" />
          <div class="sftp-submenu-parent" role="menuitem" tabindex="0">
            <span>{{ t('sftp.compress') }}</span>
            <span aria-hidden="true">›</span>
            <div class="sftp-context-menu sftp-submenu" role="menu">
              <button
                v-for="fmt in sftpCompressFormats"
                :key="fmt"
                type="button"
                role="menuitem"
                @click="runSftpCompress(fmt)"
              >
                {{ t('sftp.compressAs', { format: fmt }) }}
              </button>
            </div>
          </div>
        </template>
        <button v-if="sftpCanExtractSelection" type="button" role="menuitem" @click="runSftpMenuAction('extract')">
          {{ t('sftp.extract') }}
        </button>
        <template v-if="sftpSelectedEntries.length > 0">
          <span class="sftp-context-separator" />
          <button
            type="button"
            role="menuitem"
            class="is-danger"
            @click="runSftpMenuAction('delete')"
          >
            {{ sftpSelectedEntries.length > 1 ? t('terminal.sftpDeleteCount', { count: sftpSelectedEntries.length }) : t('sftp.delete') }}
          </button>
        </template>
      </div>
      <div
        v-if="termContextMenu.visible"
        class="sftp-context-menu terminal-context-menu"
        :style="{ left: `${termContextMenu.x}px`, top: `${termContextMenu.y}px` }"
        role="menu"
        @contextmenu.prevent
      >
        <button type="button" role="menuitem" :disabled="!termContextMenu.hasSelection" @click="runTerminalContextAction('copy')">{{ t('terminal.ctxCopy') }}</button>
        <button type="button" role="menuitem" :disabled="!connected" @click="runTerminalContextAction('paste')">{{ t('terminal.ctxPaste') }}</button>
        <button type="button" role="menuitem" @click="runTerminalContextAction('selectAll')">{{ t('terminal.ctxSelectAll') }}</button>
        <span class="sftp-context-separator" />
        <button type="button" role="menuitem" @click="runTerminalContextAction('search')">{{ t('terminal.ctxSearch') }}</button>
        <button type="button" role="menuitem" @click="runTerminalContextAction('clear')">{{ t('terminal.ctxClear') }}</button>
        <span class="sftp-context-separator" />
        <button type="button" role="menuitem" :disabled="!activeTab" @click="runTerminalContextAction('duplicate')">{{ t('terminal.ctxDuplicateTab') }}</button>
      </div>
    </Teleport>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  ArrowDown,
  ArrowRight,
  ArrowUp,
  Back,
  Close,
  Connection,
  Delete,
  Document,
  DocumentAdd,
  Download,
  FolderAdd,
  FolderOpened,
  Hide,
  House,
  Link,
  Minus,
  Plus,
  Refresh,
  RefreshRight,
  Search,
  Setting,
  SwitchButton,
  Tickets,
  Upload,
  UploadFilled,
  View
} from '@element-plus/icons-vue'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon } from '@xterm/addon-search'
import { WebglAddon } from '@xterm/addon-webgl'
import '@xterm/xterm/css/xterm.css'
import { api, APIError, formatBytes, joinPath, parentPath, postJSON, withLauncherToken, type FileEntry, type Profile, type ShellOpenResponse } from '../api'
import { appEvents } from '../appEvents'
import { trimPathInput } from '../pathInput'
import { confirmHostKey, hostKeyFromError } from '../hostKey'
import { acknowledgeFrameDisposal } from '../frameDisposal'
import {
  authorizeUploadOverwrite,
  collectDropUploadEntries,
  filesToUploadEntries,
  hasFileDrag,
  normalizeUploadEntries,
  snapshotUploadFileConflicts,
  type UploadEntry
} from '../uploadEntries'
import { t } from '../i18n'
import { onProfilesChanged } from '../profileEvents'
import { isTerminalDirectory, terminalUploadDirectory } from '../terminalDirectory'
import NativeDownloadList from '../NativeDownloadList.vue'
import { dragOutFiles, nativeDragHost, subscribeNativeDragJobs, type NativeDragJob } from '../nativeDrag'
import { downloadActive, nativeDownloads } from '../nativeDownloads'
import { notifyDownloadBatch } from '../downloadNotifications'
import {
  isTauriRuntime,
  pickTauriDownloadTargets,
  probeTauriTerminalSessions,
  uploadFormViaTauri,
  type TauriDownloadSource,
} from '../tauriBridge'

const props = defineProps<{ active: boolean }>()
const terminalDownloadJobs = computed(() => nativeDownloads.jobs.value.filter(job => downloadActive(job) || job.state === 'failed').slice(0, 20))

const TERMINAL_PROFILE_KEY = 'chemssh-launcher.terminal-profile'
const TERMINAL_TABS_KEY = 'chemssh-launcher.terminal-tabs.v1'
const SIDEBAR_WIDTH_KEY = 'chemssh-launcher.terminal-sidebar-width'
const SERVER_HEIGHT_KEY = 'chemssh-launcher.terminal-server-height'
const SERVER_COLLAPSED_KEY = 'chemssh-launcher.terminal-server-collapsed'
const SFTP_SYNC_KEY = 'chemssh-launcher.terminal-sftp-sync'
const SFTP_SORT_KEY = 'chemssh-launcher.terminal-sftp-sort'
const SFTP_SHOW_HIDDEN_KEY = 'chemssh-launcher.sftp-show-hidden'
const TERMINAL_SNIPPETS_KEY = 'chemssh-launcher.terminal-snippets'
const SIDEBAR_WIDTH_DEFAULT = 280
const SIDEBAR_WIDTH_MIN = 172
const SIDEBAR_WIDTH_MAX = 640
const SERVER_HEIGHT_DEFAULT = 180
const SERVER_HEIGHT_MIN = 84
const SFTP_HEIGHT_MIN = 148
const ARCHIVE_EXT_RE = /\.(tar\.zst|tzst|tar\.gz|tgz|tar\.xz|txz|tar|zip|7z)$/i
const VALID_NAME_RE = /^[^/\\]+$/

type TerminalStatus = 'idle' | 'connecting' | 'connected' | 'error'
type TabAction = 'duplicate' | 'sftp' | 'close' | 'closeAll'

// Same limit the SFTP page applies before it opens a cached, auto-synced copy.
const REMOTE_OPEN_SYNC_MAX_BYTES = 100 * 1024 * 1024
const OPEN_SYNC_POLL_INTERVAL = 1500
const SFTP_HISTORY_LIMIT = 20
const SFTP_EXTERNAL_DOWNLOAD_MIME = 'application/octet-stream'

interface OpenSyncEvent {
  seq: number
  session: string
  remote_path: string
  local_path: string
  status: 'done' | 'error'
  error?: string
}

// Per-tab sidebar SFTP browser. It stays closed until the user opens it, so a
// new terminal never dials an extra SFTP channel on its own.
interface TerminalSftpPanel {
  open: boolean
  sync: boolean
  path: string
  loadedPath: string
  // Previous directories, most recent first, mirroring the SFTP page's
  // back-history dropdown.
  history: string[]
  entries: FileEntry[]
  selectedPaths: string[]
  anchorPath: string
  archiveFormats: string[]
  archiveToolsLoaded: boolean
  loading: boolean
  error: string
  dropActive: boolean
  seq: number
}

interface TerminalTab {
  id: string
  profileID: string
  status: TerminalStatus
  cwd: string
  // Directory the shell sat in when the session dropped, so a reconnect can
  // `cd` back into it instead of landing in the remote home.
  resumePath: string
  // Only a tab that already reached the server offers reconnect; a brand new
  // tab still starts from the server list.
  wasConnected: boolean
  x11Enabled: boolean
  x11Error: string
  uploading: boolean
  uploadPercent: number
  hasActivity: boolean
  sftp: TerminalSftpPanel
}

interface TerminalRuntime {
  term: Terminal
  fitAddon: FitAddon
  searchAddon: SearchAddon
  webglAddon: WebglAddon | null
  webglUnavailable: boolean
  sessionID: string
  outputStop: (() => void) | null
  pendingInput: string
  inputFlushing: boolean
  resizeTimer: number | null
  resizeRunning: boolean
  resizePending: boolean
  lastCols: number
  lastRows: number
  controlBuffer: string
  zmodemProbe: string
  altScreen: boolean
  zmodemIntercepted: boolean
  sftpSessionID: string
  sftpProfileID: string
  sftpReleasePending: boolean
  sftpGeneration: number
  shellGeneration: number
  sftpConnectPromise: { profileID: string; shellID: string; promise: Promise<string> } | null
  // Remote paths opened for local editing; the backend keeps watching them and
  // uploading edits, so this session must outlive a collapsed sidebar panel.
  sftpSyncedFiles: Set<string>
  pendingCd: string
  disposed: boolean
}

const profiles = ref<Profile[]>([])
const refreshingProfiles = ref(false)
let profileSyncSeq = 0
let unsubscribeProfileEvents: (() => void) | null = null
const tabs = ref<TerminalTab[]>([])
const activeTabID = ref('')
const selectedProfileID = ref('')
const dropActive = ref(false)
const stageRef = ref<HTMLElement | null>(null)
const searchVisible = ref(false)
const searchQuery = ref('')
const searchResultCount = ref(0)
const searchResultIndex = ref(-1)
const searchInputRef = ref<HTMLInputElement | null>(null)
const displaySettings = reactive({
  fontSize: 13,
  scrollback: 5000,
  fontFamily: '',
  copyOnSelect: false
})
const DEFAULT_TERMINAL_FONT_FAMILY = 'Consolas, "Cascadia Mono", "SFMono-Regular", Menlo, monospace'
const TERMINAL_FONT_OPTIONS: Array<{ value: string; label?: string; labelKey?: Parameters<typeof t>[0] }> = [
  { value: '', labelKey: 'terminal.fontDefault' },
  { value: '"Cascadia Mono", Consolas, monospace', label: 'Cascadia Mono' },
  { value: '"JetBrains Mono", Consolas, monospace', label: 'JetBrains Mono' },
  { value: '"Fira Code", Consolas, monospace', label: 'Fira Code' },
  { value: 'Consolas, monospace', label: 'Consolas' },
  { value: '"SFMono-Regular", Menlo, monospace', label: 'SF Mono / Menlo' },
]
const termContextMenu = reactive({ visible: false, x: 0, y: 0, hasSelection: false })
interface TerminalSnippet {
  id: string
  name: string
  command: string
}
const DEFAULT_SNIPPETS: TerminalSnippet[] = [
  { id: 'builtin-gpu', name: 'GPU status', command: 'nvidia-smi' },
  { id: 'builtin-squeue', name: 'Slurm queue', command: 'squeue -u $USER' },
  { id: 'builtin-disk', name: 'Disk usage', command: 'df -h' },
  { id: 'builtin-htop', name: 'Processes', command: 'top -bn1 | head -n 20' },
]
function loadSnippets(): TerminalSnippet[] {
  try {
    const raw = localStorage.getItem(TERMINAL_SNIPPETS_KEY)
    if (!raw) return [...DEFAULT_SNIPPETS]
    const parsed = JSON.parse(raw)
    if (Array.isArray(parsed)) {
      return parsed.filter(item => item && typeof item.command === 'string' && item.command.trim()).map(item => ({
        id: String(item.id || `${Date.now()}-${Math.random()}`),
        name: String(item.name || item.command),
        command: String(item.command),
      }))
    }
  } catch {
    // ignore corrupt snippets
  }
  return [...DEFAULT_SNIPPETS]
}
const snippets = ref<TerminalSnippet[]>(loadSnippets())
const newSnippetName = ref('')
const newSnippetCommand = ref('')
function persistSnippets() {
  try {
    localStorage.setItem(TERMINAL_SNIPPETS_KEY, JSON.stringify(snippets.value))
  } catch {
    // ignore storage errors
  }
}
function addSnippet() {
  const command = newSnippetCommand.value.trim()
  if (!command) return
  const name = newSnippetName.value.trim() || command.slice(0, 24)
  snippets.value.push({ id: `snip-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`, name, command })
  newSnippetName.value = ''
  newSnippetCommand.value = ''
  persistSnippets()
}
function deleteSnippet(id: string) {
  snippets.value = snippets.value.filter(item => item.id !== id)
  persistSnippets()
}
function sendSnippet(item: TerminalSnippet) {
  const tab = activeTab.value
  const runtime = runtimeFor(tab)
  if (!tab || !runtime || tab.status !== 'connected' || !runtime.sessionID) return
  runtime.pendingInput += `${item.command}\r`
  if (!runtime.pendingCd) void flushInput(tab)
  runtime.term.focus()
}
const tabMenu = reactive({ visible: false, x: 0, y: 0, tabID: '' })
const profileMenu = reactive({ visible: false, x: 0, y: 0, profileID: '' })
const tabDrag = reactive({ active: false, tabID: '', targetID: '', position: 'before' as 'before' | 'after' })
const sidebarWidth = ref(readSidebarWidth())
const sidebarResizing = ref(false)
let sidebarResizeCleanup: (() => void) | null = null
let fitRafId: number | null = null
const serverSectionCollapsed = ref(readStoredFlag(SERVER_COLLAPSED_KEY))
const sftpSyncPreferred = ref(readStoredFlag(SFTP_SYNC_KEY))
const sftpShowHidden = ref(readStoredFlag(SFTP_SHOW_HIDDEN_KEY))
const sftpFilterQuery = ref('')
const sftpListRef = ref<HTMLElement | null>(null)
const sftpScrollTop = ref(0)
const sftpViewportHeight = ref(420)
const SFTP_VIRTUAL_ROW_HEIGHT = 28
const SFTP_VIRTUAL_OVERSCAN = 10

const TERMINAL_FONT_MIN = 10
const TERMINAL_FONT_MAX = 24
const SCROLLBACK_OPTIONS = [1000, 5000, 10000, 20000, 50000]
const SEARCH_OPTIONS = {
  decorations: {
    matchBackground: '#1f3b4d',
    matchBorder: '#2b5a75',
    matchOverviewRuler: '#7dd3fc',
    activeMatchBackground: '#2c6e91',
    activeMatchBorder: '#7dd3fc',
    activeMatchColorOverviewRuler: '#7dd3fc'
  }
}

const runtimes = new Map<string, TerminalRuntime>()
const hosts = new Map<string, HTMLElement>()
let lastProfileID = localStorage.getItem(TERMINAL_PROFILE_KEY) || ''
let resizeObserver: ResizeObserver | null = null
let settingsSaveTimer: number | null = null
interface DisplaySettingsPatch {
  terminal_font_size?: number
  terminal_scrollback?: number
  terminal_font_family?: string
  terminal_copy_on_select?: boolean
}
let pendingDisplaySettings: DisplaySettingsPatch = {}
let displaySettingsSave: Promise<void> = Promise.resolve()
let tabSeq = 0
let viewDisposed = false
const pendingTerminalWork = new Set<Promise<unknown>>()
let frameCleanup: Promise<void> | null = null

function trackTerminalOpening<T>(promise: Promise<T>): Promise<T> {
  pendingTerminalWork.add(promise)
  void promise.then(() => pendingTerminalWork.delete(promise), () => pendingTerminalWork.delete(promise))
  return promise
}

function closeTerminalFrame() {
  if (frameCleanup) return frameCleanup
  persistTerminalTabs()
  viewDisposed = true
  frameCleanup = (async () => {
    await Promise.all([...tabs.value].map(tab => shutdownTab(tab)))
    await Promise.allSettled([...pendingTerminalWork])
  })()
  return frameCleanup
}
// Own cursor into the backend's edited-file upload log; each page polls the
// same global log with its own sequence, so the SFTP page is unaffected.
let lastOpenSyncSeq = 0
let openSyncPolling = false
let openSyncPollTimer: number | undefined

const ZMODEM_SIGNATURES = [
  'rz waiting to receive',
  '**b00000000000000',
  '**b0100',
  '**\x18b00000000000000',
  '**\x18b0100'
]

const remoteProfiles = computed(() => profiles.value.filter(profile => profile.kind !== 'local'))
const menuProfile = computed(() => profiles.value.find(profile => profile.id === profileMenu.profileID) || null)
const activeTab = computed(() => tabs.value.find(tab => tab.id === activeTabID.value) || null)
const activeProfile = computed(() => remoteProfiles.value.find(profile => profile.id === activeTab.value?.profileID) || null)
const connectionAddress = computed(() => activeProfile.value ? profileSessionURL(activeProfile.value) : '')
const connected = computed(() => activeTab.value?.status === 'connected')
const statusKind = computed<TerminalStatus>(() => activeTab.value?.status || 'idle')
const canReconnect = computed(() => {
  const tab = activeTab.value
  if (!tab || !tab.profileID) return false
  if (tab.status === 'connected' || tab.status === 'connecting') return false
  return true
})
const uploading = computed(() => activeTab.value?.uploading || false)
const uploadPercent = computed(() => activeTab.value?.uploadPercent || 0)
const uploadTargetLabel = computed(() => t('terminal.currentDirectory'))
const sftpPanelOpen = computed(() => Boolean(activeTab.value?.sftp.open))
const sftpPanelAvailable = computed(() => activeTab.value?.status === 'connected')
const sftpSyncOn = computed(() => Boolean(activeTab.value?.sftp.open && activeTab.value?.sftp.sync))
const sftpPanelLoading = computed(() => Boolean(activeTab.value?.sftp.loading))
const sftpPanelError = computed(() => activeTab.value?.sftp.error || '')
const sftpEntries = computed(() => activeTab.value?.sftp.entries || [])
const sftpCanGoBack = computed(() => Boolean(activeTab.value?.sftp.history.length))
const sftpDropActive = computed(() => Boolean(activeTab.value?.sftp.dropActive))
const sftpParentPath = computed(() => {
  const tab = activeTab.value
  if (!tab?.sftp.open) return ''
  const current = tab.sftp.loadedPath || tab.sftp.path
  if (!current) return ''
  const parent = parentPath(current, 'remote')
  return parent && parent !== current ? parent : ''
})
const sidebarEl = ref<HTMLElement | null>(null)
const sftpFileInput = ref<HTMLInputElement | null>(null)
const sftpFolderInput = ref<HTMLInputElement | null>(null)
const serverSectionHeight = ref<number>(loadSavedServerHeight())
const sftpMenu = reactive({ visible: false, x: 0, y: 0 })

function loadSavedServerHeight(): number {
  try {
    const raw = Number(localStorage.getItem(SERVER_HEIGHT_KEY))
    if (Number.isFinite(raw) && raw >= SERVER_HEIGHT_MIN) return Math.round(raw)
  } catch {
    // ignore storage failures
  }
  return SERVER_HEIGHT_DEFAULT
}

const serverSectionStyle = computed(() => {
  if (serverSectionCollapsed.value || !sftpPanelOpen.value) return undefined
  return { flex: `0 0 ${serverSectionHeight.value}px` }
})

const SFTP_COLS_KEY = 'chemssh-launcher:terminal-sftp-cols'
const SFTP_DEFAULT_SIZE_COL = 56
const SFTP_DEFAULT_TIME_COL = 84
const SFTP_MIN_NAME_COL = 56
const SFTP_MIN_SIZE_COL = 28
const SFTP_MAX_SIZE_COL = 140
const SFTP_MIN_TIME_COL = 36
const SFTP_MAX_TIME_COL = 160

const sftpColumnsRef = ref<HTMLElement | null>(null)
const sftpSizeColWidth = ref(SFTP_DEFAULT_SIZE_COL)
const sftpTimeColWidth = ref(SFTP_DEFAULT_TIME_COL)
const sftpColResizing = ref<'name-size' | 'size-time' | null>(null)
let sftpColResizeCleanup: (() => void) | null = null

;(function loadSavedSftpColWidths() {
  try {
    const raw = localStorage.getItem(SFTP_COLS_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw) as { size?: number; time?: number }
    if (typeof parsed.size === 'number' && Number.isFinite(parsed.size)) {
      sftpSizeColWidth.value = Math.min(SFTP_MAX_SIZE_COL, Math.max(SFTP_MIN_SIZE_COL, Math.round(parsed.size)))
    }
    if (typeof parsed.time === 'number' && Number.isFinite(parsed.time)) {
      sftpTimeColWidth.value = Math.min(SFTP_MAX_TIME_COL, Math.max(SFTP_MIN_TIME_COL, Math.round(parsed.time)))
    }
  } catch {
    // ignore invalid stored column widths
  }
})()

const sftpBodyStyle = computed(() => ({
  '--terminal-sftp-size-col': `${sftpSizeColWidth.value}px`,
  '--terminal-sftp-time-col': `${sftpTimeColWidth.value}px`,
}))

function persistSftpColWidths() {
  try {
    localStorage.setItem(SFTP_COLS_KEY, JSON.stringify({
      size: sftpSizeColWidth.value,
      time: sftpTimeColWidth.value,
    }))
  } catch {
    // ignore storage failures
  }
}

function resetSftpColWidths() {
  sftpSizeColWidth.value = SFTP_DEFAULT_SIZE_COL
  sftpTimeColWidth.value = SFTP_DEFAULT_TIME_COL
  persistSftpColWidths()
}

function stopSftpColResize() {
  if (sftpColResizeCleanup) {
    sftpColResizeCleanup()
    sftpColResizeCleanup = null
  }
  sftpColResizing.value = null
}

function startSftpColResize(handle: 'name-size' | 'size-time', event: MouseEvent) {
  stopSftpColResize()
  const startX = event.clientX
  const startSize = sftpSizeColWidth.value
  const startTime = sftpTimeColWidth.value
  const totalWidth = sftpColumnsRef.value?.clientWidth || 260
  // Reserve padding (14px) + 2 column gaps (12px) + minimum name column width.
  const maxRightCols = Math.max(SFTP_MIN_SIZE_COL + SFTP_MIN_TIME_COL, totalWidth - 26 - SFTP_MIN_NAME_COL)

  sftpColResizing.value = handle
  document.body.style.cursor = 'col-resize'
  document.body.style.userSelect = 'none'

  const onMove = (moveEvent: MouseEvent) => {
    const dx = moveEvent.clientX - startX
    if (handle === 'name-size') {
      // Dragging right widens the name column by shrinking size first, then time.
      if (dx >= 0) {
        const nextSize = Math.max(SFTP_MIN_SIZE_COL, Math.round(startSize - dx))
        const overflow = Math.max(0, Math.round(dx - (startSize - nextSize)))
        const nextTime = Math.max(SFTP_MIN_TIME_COL, startTime - overflow)
        sftpSizeColWidth.value = nextSize
        sftpTimeColWidth.value = nextTime
      } else {
        const maxSize = Math.min(SFTP_MAX_SIZE_COL, Math.max(SFTP_MIN_SIZE_COL, maxRightCols - startTime))
        sftpSizeColWidth.value = Math.min(maxSize, Math.max(SFTP_MIN_SIZE_COL, Math.round(startSize - dx)))
        sftpTimeColWidth.value = startTime
      }
    } else {
      // Dragging between size and time redistributes width between those two columns.
      const combined = startSize + startTime
      const minSize = Math.max(SFTP_MIN_SIZE_COL, combined - SFTP_MAX_TIME_COL)
      const maxSize = Math.min(SFTP_MAX_SIZE_COL, combined - SFTP_MIN_TIME_COL)
      const nextSize = Math.min(maxSize, Math.max(minSize, Math.round(startSize + dx)))
      const nextTime = Math.min(SFTP_MAX_TIME_COL, Math.max(SFTP_MIN_TIME_COL, combined - nextSize))
      sftpSizeColWidth.value = nextSize
      sftpTimeColWidth.value = nextTime
    }
  }

  const onUp = () => {
    stopSftpColResize()
    persistSftpColWidths()
  }

  window.addEventListener('mousemove', onMove)
  window.addEventListener('mouseup', onUp)
  sftpColResizeCleanup = () => {
    window.removeEventListener('mousemove', onMove)
    window.removeEventListener('mouseup', onUp)
    document.body.style.cursor = ''
    document.body.style.userSelect = ''
  }
}

type SftpSortField = 'name' | 'size' | 'mod_time'
const sftpSortBy = ref<SftpSortField>('name')
const sftpSortDir = ref<'asc' | 'desc'>('asc')

;(function loadSavedSftpSort() {
  try {
    const raw = localStorage.getItem(SFTP_SORT_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw) as { by?: string; dir?: string }
    if (parsed.by === 'name' || parsed.by === 'size' || parsed.by === 'mod_time') {
      sftpSortBy.value = parsed.by
    }
    if (parsed.dir === 'asc' || parsed.dir === 'desc') {
      sftpSortDir.value = parsed.dir
    }
  } catch {
    // ignore invalid stored sort preference
  }
})()

function toggleSftpSort(field: SftpSortField) {
  if (sftpSortBy.value === field) {
    sftpSortDir.value = sftpSortDir.value === 'asc' ? 'desc' : 'asc'
  } else {
    sftpSortBy.value = field
    sftpSortDir.value = field === 'name' ? 'asc' : 'desc'
  }
  try {
    localStorage.setItem(SFTP_SORT_KEY, JSON.stringify({ by: sftpSortBy.value, dir: sftpSortDir.value }))
  } catch {
    // ignore storage failures
  }
}

function parseEntryTime(raw?: string): number {
  if (!raw) return 0
  const ts = Date.parse(raw)
  return Number.isFinite(ts) ? ts : 0
}

function formatSftpTime(raw?: string): string {
  if (!raw) return ''
  const date = new Date(raw)
  if (Number.isNaN(date.getTime())) return ''
  const pad = (n: number) => String(n).padStart(2, '0')
  const now = new Date()
  if (date.getFullYear() === now.getFullYear()) {
    return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
  }
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

const sortedSftpEntries = computed<FileEntry[]>(() => {
  let entries = sftpEntries.value
  if (!sftpShowHidden.value) {
    entries = entries.filter(entry => !entry.name.startsWith('.'))
  }
  const filter = sftpFilterQuery.value.trim().toLowerCase()
  if (filter) {
    entries = entries.filter(entry => entry.name.toLowerCase().includes(filter))
  }
  const field = sftpSortBy.value
  const factor = sftpSortDir.value === 'asc' ? 1 : -1
  return [...entries].sort((left, right) => {
    if (left.is_dir !== right.is_dir) return left.is_dir ? -1 : 1
    let cmp = 0
    if (field === 'size') {
      cmp = (left.size || 0) - (right.size || 0)
    } else if (field === 'mod_time') {
      cmp = parseEntryTime(left.mod_time) - parseEntryTime(right.mod_time)
    } else {
      cmp = left.name.localeCompare(right.name)
    }
    if (cmp !== 0) return cmp * factor
    return left.name.localeCompare(right.name)
  })
})

const sftpVirtualRange = computed(() => {
  const total = sortedSftpEntries.value.length
  if (total <= 120) return { start: 0, end: total }
  const start = Math.max(0, Math.floor(sftpScrollTop.value / SFTP_VIRTUAL_ROW_HEIGHT) - SFTP_VIRTUAL_OVERSCAN)
  const visibleCount = Math.ceil(Math.max(240, sftpViewportHeight.value) / SFTP_VIRTUAL_ROW_HEIGHT) + SFTP_VIRTUAL_OVERSCAN * 2
  const end = Math.min(total, start + visibleCount)
  return { start, end }
})

const virtualSftpEntries = computed(() => {
  const list = sortedSftpEntries.value
  const { start, end } = sftpVirtualRange.value
  const slice: Array<{ entry: FileEntry; index: number }> = []
  for (let i = start; i < end; i += 1) {
    slice.push({ entry: list[i], index: i })
  }
  return slice
})

const sftpTopSpacer = computed(() => sftpVirtualRange.value.start * SFTP_VIRTUAL_ROW_HEIGHT)
const sftpBottomSpacer = computed(() =>
  Math.max(0, sortedSftpEntries.value.length - sftpVirtualRange.value.end) * SFTP_VIRTUAL_ROW_HEIGHT
)

function handleSftpListScroll() {
  const el = sftpListRef.value
  if (!el) return
  sftpScrollTop.value = el.scrollTop
  if (el.clientHeight > 0) sftpViewportHeight.value = el.clientHeight
}

function toggleSftpHidden() {
  sftpShowHidden.value = !sftpShowHidden.value
  persistFlag(SFTP_SHOW_HIDDEN_KEY, sftpShowHidden.value)
  if (!sftpShowHidden.value && activeTab.value) {
    const tab = activeTab.value
    const visibleSet = new Set(sortedSftpEntries.value.map(entry => sftpEntryPath(tab, entry)))
    tab.sftp.selectedPaths = tab.sftp.selectedPaths.filter(path => visibleSet.has(path))
    if (tab.sftp.anchorPath && !visibleSet.has(tab.sftp.anchorPath)) {
      tab.sftp.anchorPath = tab.sftp.selectedPaths[0] || ''
    }
  }
}

function goSftpHome() {
  const tab = activeTab.value
  if (!tab || !tab.sftp.open) return
  void navigateSftpPanel(tab, '.')
}

const sftpSelectedEntries = computed<FileEntry[]>(() => {
  const tab = activeTab.value
  if (!tab?.sftp.open || tab.sftp.selectedPaths.length === 0) return []
  const selectedSet = new Set(tab.sftp.selectedPaths)
  return sortedSftpEntries.value.filter(entry => selectedSet.has(sftpEntryPath(tab, entry)))
})

const sftpHasDownloadableSelection = computed(() =>
  sftpSelectedEntries.value.some(entry => !entry.is_dir)
)

const sftpCompressFormats = computed(() => activeTab.value?.sftp.archiveFormats || [])

const sftpCanExtractSelection = computed(() => {
  if (sftpSelectedEntries.value.length !== 1) return false
  const entry = sftpSelectedEntries.value[0]
  return !entry.is_dir && ARCHIVE_EXT_RE.test(entry.name)
})

const sftpStatsText = computed(() => {
  const entries = sortedSftpEntries.value
  const totalCount = entries.length
  const selected = sftpSelectedEntries.value
  if (selected.length > 0) {
    const fileSize = selected.reduce((sum, entry) => sum + (entry.is_dir ? 0 : entry.size || 0), 0)
    const sizePart = fileSize > 0 ? ` · ${formatBytes(fileSize)}` : ''
    return t('terminal.sftpStatsSelected', { selected: selected.length, total: totalCount }) + sizePart
  }
  const totalBytes = entries.reduce((sum, entry) => sum + (entry.is_dir ? 0 : entry.size || 0), 0)
  const sizePart = totalBytes > 0 ? ` · ${formatBytes(totalBytes)}` : ''
  return t('terminal.sftpStatsTotal', { total: totalCount }) + sizePart
})

const sftpPathInput = computed({
  get: () => activeTab.value?.sftp.path || '',
  set: value => {
    const tab = activeTab.value
    if (tab) tab.sftp.path = trimPathInput(value)
  }
})
const statusText = computed(() => {
  switch (statusKind.value) {
    case 'connecting':
      return t('terminal.connecting')
    case 'connected':
      return t('terminal.connected')
    case 'error':
      return t('terminal.statusError')
    default:
      return t('terminal.notConnected')
  }
})
const searchStatus = computed(() => {
  if (!searchVisible.value || !searchQuery.value) return ''
  if (searchResultCount.value <= 0) return t('terminal.searchNoMatch')
  const current = Math.min(Math.max(searchResultIndex.value + 1, 1), searchResultCount.value)
  return t('terminal.searchResults', { current, total: searchResultCount.value })
})

function persistProfile(value: string) {
  try {
    localStorage.setItem(TERMINAL_PROFILE_KEY, value)
  } catch {
    // Selection persistence is best-effort.
  }
}

function profileSessionURL(profile: Profile) {
  const host = profile.ssh_host || '?'
  const user = profile.ssh_user ? `${profile.ssh_user}@` : ''
  const port = profile.ssh_port ? `:${profile.ssh_port}` : ''
  return `ssh://${user}${host}${port}`
}

function profileMeta(profile: Profile) {
  const target = `${profile.ssh_user || '?'}@${profile.ssh_host || '?'}`
  return profile.ssh_port && profile.ssh_port !== 22 ? `${target}:${profile.ssh_port}` : target
}

function profileSessionTitle(profile: Profile) {
  return `${profile.name || profile.ssh_host || profile.id} — ${profileMeta(profile)}\n${t('terminal.sessionHint')}`
}

function profileHasOpenTab(profileID: string) {
  return tabs.value.some(tab => tab.profileID === profileID && (tab.status === 'connected' || tab.status === 'connecting'))
}

function profileIsConnected(profileID: string) {
  return tabs.value.some(tab => tab.profileID === profileID && tab.status === 'connected')
}

function selectProfile(profile: Profile) {
  selectedProfileID.value = profile.id
  lastProfileID = profile.id
  persistProfile(profile.id)
}

function readStoredFlag(key: string) {
  try {
    return localStorage.getItem(key) === '1'
  } catch {
    return false
  }
}

function persistFlag(key: string, enabled: boolean) {
  try {
    localStorage.setItem(key, enabled ? '1' : '0')
  } catch {
    // Sidebar preferences are best-effort.
  }
}

function readSidebarWidth() {
  try {
    const stored = Number(localStorage.getItem(SIDEBAR_WIDTH_KEY))
    if (Number.isFinite(stored) && stored >= SIDEBAR_WIDTH_MIN && stored <= SIDEBAR_WIDTH_MAX) return Math.round(stored)
  } catch {
    // Fall through to the default width.
  }
  return SIDEBAR_WIDTH_DEFAULT
}

function toggleServerSection() {
  serverSectionCollapsed.value = !serverSectionCollapsed.value
  persistFlag(SERVER_COLLAPSED_KEY, serverSectionCollapsed.value)
}

function beginSidebarResize(event: MouseEvent) {
  if (sidebarResizeCleanup) {
    sidebarResizeCleanup()
    sidebarResizeCleanup = null
  }
  const startX = event.clientX
  const startWidth = sidebarWidth.value
  let pendingWidth = startWidth
  let moveRafId: number | null = null
  const previousCursor = document.body.style.cursor
  sidebarResizing.value = true
  document.body.style.cursor = 'col-resize'
  document.body.style.userSelect = 'none'

  const flushWidth = () => {
    moveRafId = null
    if (sidebarWidth.value !== pendingWidth) {
      sidebarWidth.value = pendingWidth
    }
  }

  const handleMove = (move: MouseEvent) => {
    const next = Math.round(
      Math.min(SIDEBAR_WIDTH_MAX, Math.max(SIDEBAR_WIDTH_MIN, startWidth + move.clientX - startX))
    )
    pendingWidth = next
    if (moveRafId === null) {
      moveRafId = window.requestAnimationFrame(flushWidth)
    }
  }

  const finish = () => {
    if (moveRafId !== null) {
      window.cancelAnimationFrame(moveRafId)
      moveRafId = null
    }
    sidebarWidth.value = pendingWidth
    window.removeEventListener('mousemove', handleMove)
    window.removeEventListener('mouseup', finish)
    window.removeEventListener('blur', finish)
    sidebarResizeCleanup = null
    sidebarResizing.value = false
    document.body.style.cursor = previousCursor
    document.body.style.userSelect = ''
    try {
      localStorage.setItem(SIDEBAR_WIDTH_KEY, String(sidebarWidth.value))
    } catch {
      // Width persistence is best-effort.
    }
    void nextTick(() => {
      fitTerminal(activeTab.value)
    })
  }

  sidebarResizeCleanup = () => {
    if (moveRafId !== null) {
      window.cancelAnimationFrame(moveRafId)
      moveRafId = null
    }
    window.removeEventListener('mousemove', handleMove)
    window.removeEventListener('mouseup', finish)
    window.removeEventListener('blur', finish)
    sidebarResizing.value = false
    document.body.style.cursor = previousCursor
    document.body.style.userSelect = ''
  }

  window.addEventListener('mousemove', handleMove)
  window.addEventListener('mouseup', finish)
  window.addEventListener('blur', finish)
}

function beginServerSplitResize(event: MouseEvent) {
  const sidebar = sidebarEl.value
  const startY = event.clientY
  const startHeight = serverSectionHeight.value
  const totalHeight = sidebar?.clientHeight || 600
  const maxHeight = Math.max(SERVER_HEIGHT_MIN, totalHeight - SFTP_HEIGHT_MIN)
  const previousCursor = document.body.style.cursor
  document.body.style.cursor = 'row-resize'
  document.body.style.userSelect = 'none'
  const handleMove = (move: MouseEvent) => {
    const next = Math.min(maxHeight, Math.max(SERVER_HEIGHT_MIN, startHeight + move.clientY - startY))
    serverSectionHeight.value = Math.round(next)
  }
  const handleUp = () => {
    window.removeEventListener('mousemove', handleMove)
    window.removeEventListener('mouseup', handleUp)
    document.body.style.cursor = previousCursor
    document.body.style.userSelect = ''
    try {
      localStorage.setItem(SERVER_HEIGHT_KEY, String(serverSectionHeight.value))
    } catch {
      // Height persistence is best-effort.
    }
  }
  window.addEventListener('mousemove', handleMove)
  window.addEventListener('mouseup', handleUp)
}

function emptySftpPanel(): TerminalSftpPanel {
  return {
    open: false,
    sync: sftpSyncPreferred.value,
    path: '',
    loadedPath: '',
    history: [],
    entries: [],
    selectedPaths: [],
    anchorPath: '',
    archiveFormats: [],
    archiveToolsLoaded: false,
    loading: false,
    error: '',
    dropActive: false,
    seq: 0
  }
}

// Clears the browser contents when the shell session goes away; the panel keeps
// its open/sync state so reconnecting restores the same place.
function resetSftpPanelData(tab: TerminalTab) {
  tab.sftp.entries = []
  tab.sftp.selectedPaths = []
  tab.sftp.anchorPath = ''
  tab.sftp.archiveFormats = []
  tab.sftp.archiveToolsLoaded = false
  tab.sftp.error = ''
  tab.sftp.loading = false
  tab.sftp.loadedPath = ''
  tab.sftp.seq += 1
}

function sftpEntryPath(tab: TerminalTab, entry: FileEntry): string {
  return entry.path || joinPath(tab.sftp.loadedPath || '.', entry.name, 'remote')
}

function isSftpEntrySelected(entry: FileEntry): boolean {
  const tab = activeTab.value
  if (!tab) return false
  return tab.sftp.selectedPaths.includes(sftpEntryPath(tab, entry))
}

function clearSftpSelection() {
  const tab = activeTab.value
  if (!tab) return
  tab.sftp.selectedPaths = []
  tab.sftp.anchorPath = ''
}

function handleSftpEntryClick(entry: FileEntry, index: number, event: MouseEvent) {
  closeSftpContextMenu()
  const tab = activeTab.value
  if (!tab) return
  const path = sftpEntryPath(tab, entry)
  const entries = sortedSftpEntries.value
  if (event.shiftKey && tab.sftp.anchorPath) {
    const anchorIdx = entries.findIndex(item => sftpEntryPath(tab, item) === tab.sftp.anchorPath)
    if (anchorIdx >= 0) {
      const from = Math.min(anchorIdx, index)
      const to = Math.max(anchorIdx, index)
      tab.sftp.selectedPaths = entries.slice(from, to + 1).map(item => sftpEntryPath(tab, item))
      return
    }
  }
  if (event.ctrlKey || event.metaKey) {
    const exists = tab.sftp.selectedPaths.includes(path)
    tab.sftp.selectedPaths = exists
      ? tab.sftp.selectedPaths.filter(item => item !== path)
      : [...tab.sftp.selectedPaths, path]
    tab.sftp.anchorPath = path
    return
  }
  tab.sftp.selectedPaths = [path]
  tab.sftp.anchorPath = path
}

function handleSftpListKeydown(event: KeyboardEvent) {
  const tab = activeTab.value
  if (!tab?.sftp.open) return
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'a') {
    event.preventDefault()
    tab.sftp.selectedPaths = sortedSftpEntries.value.map(item => sftpEntryPath(tab, item))
    tab.sftp.anchorPath = tab.sftp.selectedPaths[0] || ''
    return
  }
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    const list = sortedSftpEntries.value
    if (!list.length) return
    event.preventDefault()
    const currentPath = tab.sftp.selectedPaths[tab.sftp.selectedPaths.length - 1] || tab.sftp.anchorPath
    const currentIdx = list.findIndex(item => sftpEntryPath(tab, item) === currentPath)
    const nextIdx = event.key === 'ArrowDown'
      ? Math.min(list.length - 1, currentIdx < 0 ? 0 : currentIdx + 1)
      : Math.max(0, currentIdx < 0 ? list.length - 1 : currentIdx - 1)
    const nextPath = sftpEntryPath(tab, list[nextIdx])
    tab.sftp.selectedPaths = [nextPath]
    tab.sftp.anchorPath = nextPath
    const el = sftpListRef.value
    if (el) {
      const top = nextIdx * SFTP_VIRTUAL_ROW_HEIGHT
      if (top < el.scrollTop) el.scrollTop = top
      else if (top + SFTP_VIRTUAL_ROW_HEIGHT > el.scrollTop + el.clientHeight) {
        el.scrollTop = Math.max(0, top + SFTP_VIRTUAL_ROW_HEIGHT - el.clientHeight)
      }
      sftpScrollTop.value = el.scrollTop
    }
    return
  }
  if (event.key === 'F2' && sftpSelectedEntries.value.length === 1) {
    event.preventDefault()
    void renameSftpSelection()
    return
  }
  if (event.key === 'Backspace' && sftpParentPath.value) {
    event.preventDefault()
    openSftpParent()
    return
  }
  if (event.key === 'Escape') {
    event.preventDefault()
    clearSftpSelection()
    closeSftpContextMenu()
    return
  }
  if (event.key === 'Delete' && sftpSelectedEntries.value.length > 0) {
    event.preventDefault()
    void deleteSftpSelection()
    return
  }
  if (event.key === 'Enter' && sftpSelectedEntries.value.length === 1) {
    event.preventDefault()
    openSftpEntry(sftpSelectedEntries.value[0])
  }
}

async function ensureSftpArchiveFormats(tab: TerminalTab) {
  if (tab.sftp.archiveToolsLoaded) return
  try {
    const sessionID = await connectSftp(tab)
    const tools = await api<{
      tar?: boolean
      zstd?: boolean
      gzip?: boolean
      xz?: boolean
      zip?: boolean
      seven_zip?: boolean
      formats?: string[]
    }>(`/api/sftp/archive-tools?session=${encodeURIComponent(sessionID)}`)
    if (Array.isArray(tools.formats)) {
      tab.sftp.archiveFormats = tools.formats
    } else {
      const fmts: string[] = []
      if (tools.tar && tools.zstd) fmts.push('tar.zst')
      if (tools.tar && tools.gzip) fmts.push('tar.gz')
      if (tools.tar && tools.xz) fmts.push('tar.xz')
      if (tools.tar) fmts.push('tar')
      if (tools.zip) fmts.push('zip')
      if (tools.seven_zip) fmts.push('7z')
      tab.sftp.archiveFormats = fmts
    }
    tab.sftp.archiveToolsLoaded = true
  } catch {
    // Non-fatal: leave formats empty when probe fails.
  }
}

function clampTerminalMenuToViewport(
  menu: { visible: boolean; x: number; y: number },
  selector: string,
  anchorX: number,
  anchorY: number
) {
  void nextTick(() => {
    if (!menu.visible) return
    const el = document.querySelector<HTMLElement>(selector)
    if (!el) return
    const rect = el.getBoundingClientRect()
    menu.x = Math.max(8, Math.min(anchorX, window.innerWidth - rect.width - 8))
    menu.y = Math.max(8, Math.min(anchorY, window.innerHeight - rect.height - 8))
  })
}

function openSftpContextMenu(entry: FileEntry | null, event: MouseEvent) {
  const tab = activeTab.value
  if (!tab?.sftp.open || tab.status !== 'connected') return
  closeProfileMenu()
  tabMenu.visible = false
  if (entry) {
    const path = sftpEntryPath(tab, entry)
    if (!tab.sftp.selectedPaths.includes(path)) {
      tab.sftp.selectedPaths = [path]
      tab.sftp.anchorPath = path
    }
  } else {
    clearSftpSelection()
  }
  const anchorX = event.clientX
  const anchorY = event.clientY
  sftpMenu.x = Math.max(8, Math.min(anchorX, window.innerWidth - 204))
  sftpMenu.y = Math.max(8, Math.min(anchorY, window.innerHeight - 400))
  sftpMenu.visible = true
  clampTerminalMenuToViewport(sftpMenu, '.terminal-sftp-context-menu', anchorX, anchorY)
  void ensureSftpArchiveFormats(tab).then(() => {
    clampTerminalMenuToViewport(sftpMenu, '.terminal-sftp-context-menu', anchorX, anchorY)
  })
}

function closeSftpContextMenu() {
  if (!sftpMenu.visible) return
  sftpMenu.visible = false
}

function handleSftpMenuDismiss(event: Event) {
  if (!sftpMenu.visible) return
  const target = event.target
  if (target instanceof HTMLElement && target.closest('.terminal-sftp-context-menu')) return
  closeSftpContextMenu()
}

function handleSftpMenuKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') closeSftpContextMenu()
}

function handleSftpMenuScroll(event: Event) {
  if (!sftpMenu.visible) return
  const target = event.target
  if (target instanceof HTMLElement && target.closest('.terminal-sftp-context-menu')) return
  closeSftpContextMenu()
}

const sftpPickerTargets = new WeakMap<HTMLInputElement, { tab: TerminalTab; shellID: string; dir: string | null }>()

function triggerSftpUpload(kind: 'files' | 'folder') {
  closeSftpContextMenu()
  const tab = activeTab.value
  const shellID = runtimeFor(tab)?.sessionID
  const input = kind === 'folder' ? sftpFolderInput.value : sftpFileInput.value
  if (!tab?.sftp.open || tab.status !== 'connected' || !shellID || !input) return
  const dir = tab.sftp.loadedPath || tab.sftp.path || null
  sftpPickerTargets.set(input, { tab, shellID, dir })
  input.click()
}

async function handleSftpUploadInput(_kind: 'files' | 'folder', event: Event) {
  const input = event.target as HTMLInputElement | null
  if (!input) return
  const files = Array.from(input.files || [])
  const target = sftpPickerTargets.get(input)
  sftpPickerTargets.delete(input)
  input.value = ''
  if (!files.length || !target) return
  const { tab, shellID, dir } = target
  if (tab.status !== 'connected' || runtimeFor(tab)?.sessionID !== shellID) {
    ElMessage.warning(t('terminal.connectFirst'))
    return
  }
  await uploadEntriesToDir(tab, filesToUploadEntries(files), dir)
  if (tab.sftp.open && runtimeFor(tab)?.sessionID === shellID) {
    void loadSftpPanel(tab, tab.sftp.loadedPath || tab.sftp.path || '.')
  }
}

async function downloadSftpSelection() {
  closeSftpContextMenu()
  const tab = activeTab.value
  if (!tab?.sftp.open) return
  const files = sftpSelectedEntries.value.filter(entry => !entry.is_dir)
  if (files.length === 0) return
  try {
    if (isTauriRuntime()) {
      await queueTerminalDownloads(tab, files.map(entry => ({ path: sftpEntryPath(tab, entry), name: entry.name, size: entry.size })))
      return
    }
    const sessionID = await connectSftp(tab)
    for (const entry of files) {
      const path = sftpEntryPath(tab, entry)
      window.open(
        `/api/sftp/download?session=${encodeURIComponent(sessionID)}&path=${encodeURIComponent(path)}`,
        '_blank',
        'noopener'
      )
    }
  } catch (error) {
    ElMessage.error(errorMessage(error))
  }
}

async function createSftpFile() {
  closeSftpContextMenu()
  const tab = activeTab.value
  if (!tab?.sftp.open || tab.status !== 'connected') return
  let promptResult: { value: string }
  try {
    promptResult = await ElMessageBox.prompt(t('terminal.sftpNewFilePrompt'), t('sftp.newFile'), {
      inputPattern: VALID_NAME_RE,
      inputErrorMessage: t('sftp.nameInvalid'),
      confirmButtonText: t('sftp.ok'),
      cancelButtonText: t('sftp.cancel')
    })
  } catch {
    return
  }
  const name = promptResult.value.trim()
  if (!name) return
  try {
    const sessionID = await connectSftp(tab)
    const dir = tab.sftp.loadedPath || tab.sftp.path || '.'
    await postJSON('/api/sftp/create-file', { session: sessionID, path: joinPath(dir, name, 'remote') })
    await loadSftpPanel(tab, dir)
  } catch (error) {
    ElMessage.error(errorMessage(error))
  }
}

async function createSftpFolder() {
  closeSftpContextMenu()
  const tab = activeTab.value
  if (!tab?.sftp.open || tab.status !== 'connected') return
  let promptResult: { value: string }
  try {
    promptResult = await ElMessageBox.prompt(t('terminal.sftpNewFolderPrompt'), t('sftp.newFolder'), {
      inputPattern: VALID_NAME_RE,
      inputErrorMessage: t('sftp.nameInvalid'),
      confirmButtonText: t('sftp.ok'),
      cancelButtonText: t('sftp.cancel')
    })
  } catch {
    return
  }
  const name = promptResult.value.trim()
  if (!name) return
  try {
    const sessionID = await connectSftp(tab)
    const dir = tab.sftp.loadedPath || tab.sftp.path || '.'
    await postJSON('/api/sftp/mkdir', { session: sessionID, path: joinPath(dir, name, 'remote') })
    await loadSftpPanel(tab, dir)
  } catch (error) {
    ElMessage.error(errorMessage(error))
  }
}

async function renameSftpSelection() {
  closeSftpContextMenu()
  const tab = activeTab.value
  const entry = sftpSelectedEntries.value[0]
  if (!tab?.sftp.open || !entry) return
  let promptResult: { value: string }
  try {
    promptResult = await ElMessageBox.prompt(t('sftp.renamePrompt'), t('sftp.renameTitle', { name: entry.name }), {
      inputValue: entry.name,
      inputPattern: VALID_NAME_RE,
      inputErrorMessage: t('sftp.nameInvalid'),
      confirmButtonText: t('sftp.ok'),
      cancelButtonText: t('sftp.cancel')
    })
  } catch {
    return
  }
  const name = promptResult.value.trim()
  if (!name || name === entry.name) return
  try {
    const sessionID = await connectSftp(tab)
    const oldPath = sftpEntryPath(tab, entry)
    const newPath = joinPath(parentPath(oldPath, 'remote'), name, 'remote')
    await postJSON('/api/sftp/rename', { session: sessionID, path: oldPath, new_path: newPath })
    await loadSftpPanel(tab, tab.sftp.loadedPath || tab.sftp.path || '.')
  } catch (error) {
    ElMessage.error(errorMessage(error))
  }
}

async function copySftpSelectionPath() {
  closeSftpContextMenu()
  const tab = activeTab.value
  const entry = sftpSelectedEntries.value[0]
  if (!tab?.sftp.open || !entry) return
  const path = sftpEntryPath(tab, entry)
  try {
    await navigator.clipboard.writeText(path)
    ElMessage.success(t('sftp.pathCopied'))
  } catch {
    ElMessage.error(t('sftp.pathCopyFailed'))
  }
}

async function deleteSftpSelection() {
  closeSftpContextMenu()
  const tab = activeTab.value
  const selected = [...sftpSelectedEntries.value]
  if (!tab?.sftp.open || selected.length === 0) return
  try {
    await ElMessageBox.confirm(t('sftp.deleteConfirmSimple', { count: selected.length }), t('sftp.delete'), {
      type: 'warning',
      confirmButtonText: t('sftp.delete'),
      cancelButtonText: t('sftp.cancel')
    })
  } catch {
    return
  }
  try {
    const sessionID = await connectSftp(tab)
    for (const entry of selected) {
      await postJSON('/api/sftp/delete', {
        session: sessionID,
        path: sftpEntryPath(tab, entry),
        is_dir: entry.is_dir
      })
    }
    clearSftpSelection()
    await loadSftpPanel(tab, tab.sftp.loadedPath || tab.sftp.path || '.')
  } catch (error) {
    ElMessage.error(errorMessage(error))
  }
}

interface SidebarMovePayload {
  tabID: string
  session: string
  paths: string[]
}

const SIDEBAR_MOVE_MARKER = 'chemssh-terminal-sftp-move'
const SIDEBAR_MOVE_MIME = 'application/x-chemssh-terminal-sftp-move'

const sftpArchiveTasks = ref<{ id: number; tabID: string; label: string }[]>([])
let nextSftpArchiveTaskID = 0
const sftpNativeDragJobs = ref<NativeDragJob[]>([])
let unsubscribeSftpNativeDragJobs: (() => void) | undefined
const nativeSidebarDragSupported = ref(nativeDragHost() !== null)
const sidebarNativeDragActive = ref(false)
const sidebarNativeDragPaths = ref<Set<string>>(new Set())
const sidebarDragPayload = ref<SidebarMovePayload | null>(null)
const sftpFolderDropTarget = ref('')
let sidebarNativeDragSettled = false
let sidebarPressTimer: number | null = null
let sidebarPressCleanup: (() => void) | null = null

const SIDEBAR_DRAG_THRESHOLD = 4
const SIDEBAR_LONG_PRESS_MS = 430

function normalizeRemoteComparablePath(path: string): string {
  const normalized = path.replace(/\/+$/, '')
  return normalized || '/'
}

function isRemotePathInside(path: string, parent: string): boolean {
  const p = normalizeRemoteComparablePath(path)
  const dir = normalizeRemoteComparablePath(parent)
  return p === dir || p.startsWith(dir === '/' ? '/' : `${dir}/`)
}

function isSftpFolderDropTarget(targetPath: string): boolean {
  if (!sftpFolderDropTarget.value || !targetPath) return false
  return normalizeRemoteComparablePath(sftpFolderDropTarget.value) === normalizeRemoteComparablePath(targetPath)
}

function isValidSidebarMoveTarget(tab: TerminalTab, payload: SidebarMovePayload | null, targetDir: string): boolean {
  if (!payload || payload.tabID !== tab.id || payload.paths.length === 0 || !targetDir) return false
  const targetNorm = normalizeRemoteComparablePath(targetDir)
  const byPath = new Map(tab.sftp.entries.map(item => [normalizeRemoteComparablePath(sftpEntryPath(tab, item)), item]))
  return payload.paths.every(src => {
    const srcNorm = normalizeRemoteComparablePath(src)
    if (srcNorm === targetNorm) return false
    const entry = byPath.get(srcNorm)
    if (entry?.is_dir && isRemotePathInside(targetNorm, srcNorm)) return false
    return true
  })
}

function parseSidebarMovePayload(event: DragEvent): SidebarMovePayload | null {
  const raw = event.dataTransfer?.getData(SIDEBAR_MOVE_MIME) || event.dataTransfer?.getData('text/plain') || ''
  if (raw && raw.includes(SIDEBAR_MOVE_MARKER)) {
    try {
      const parsed = JSON.parse(raw) as { chemssh?: string; tabID?: string; session?: string; paths?: string[] }
      if (parsed.chemssh === SIDEBAR_MOVE_MARKER && parsed.tabID && Array.isArray(parsed.paths) && parsed.paths.length > 0) {
        return { tabID: parsed.tabID, session: parsed.session || '', paths: parsed.paths }
      }
    } catch {
      // fall through to in-memory payload
    }
  }
  return sidebarDragPayload.value
}

function finishSftpSidebarDrag() {
  if (!sidebarNativeDragActive.value) {
    sidebarDragPayload.value = null
  }
  sftpFolderDropTarget.value = ''
}

function handleSftpTargetDragOver(targetDir: string, event: DragEvent) {
  const tab = activeTab.value
  const payload = sidebarDragPayload.value
  if (!tab || !payload) return
  if (!isValidSidebarMoveTarget(tab, payload, targetDir)) {
    if (isSftpFolderDropTarget(targetDir)) sftpFolderDropTarget.value = ''
    return
  }
  event.preventDefault()
  event.stopPropagation()
  tab.sftp.dropActive = false
  sftpFolderDropTarget.value = targetDir
  if (event.dataTransfer) {
    const allowed = (event.dataTransfer.effectAllowed || '').toLowerCase()
    event.dataTransfer.dropEffect =
      sidebarNativeDragActive.value || (allowed && !allowed.includes('move') && allowed !== 'all' && allowed !== 'uninitialized')
        ? 'copy'
        : 'move'
  }
}

function handleSftpTargetDragLeave(targetDir: string, event: DragEvent) {
  if (!isSftpFolderDropTarget(targetDir)) return
  const row = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const related = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (row && related && row.contains(related)) return
  sftpFolderDropTarget.value = ''
}

async function handleSftpTargetDrop(targetDir: string, targetLabel: string, event: DragEvent) {
  const tab = activeTab.value
  const payload = parseSidebarMovePayload(event)
  if (!tab || !payload) return
  if (!isValidSidebarMoveTarget(tab, payload, targetDir)) return
  event.preventDefault()
  event.stopPropagation()
  sftpFolderDropTarget.value = ''
  tab.sftp.dropActive = false
  if (sidebarNativeDragActive.value) {
    sidebarNativeDragSettled = true
  } else {
    sidebarDragPayload.value = null
  }
  await moveSftpSidebarEntries(tab, payload.paths, targetDir, targetLabel)
}

async function moveSftpSidebarEntries(tab: TerminalTab, sourcePaths: string[], targetDir: string, targetLabel: string) {
  const targetNorm = normalizeRemoteComparablePath(targetDir)
  const byPath = new Map(tab.sftp.entries.map(item => [normalizeRemoteComparablePath(sftpEntryPath(tab, item)), item]))
  const entries = sourcePaths
    .map(path => byPath.get(normalizeRemoteComparablePath(path)))
    .filter((entry): entry is FileEntry => Boolean(entry))
    .filter(entry => {
      const srcNorm = normalizeRemoteComparablePath(sftpEntryPath(tab, entry))
      if (srcNorm === targetNorm) return false
      return !(entry.is_dir && isRemotePathInside(targetNorm, srcNorm))
    })
  if (entries.length === 0) return

  try {
    const sessionID = await connectSftp(tab)
    const listing = await api<{ entries?: FileEntry[] }>(
      `/api/sftp/list?session=${encodeURIComponent(sessionID)}&path=${encodeURIComponent(targetDir)}`
    )
    const existingNames = new Set((listing.entries || []).map(item => item.name))
    const conflicts: string[] = []
    const movable: FileEntry[] = []
    for (const entry of entries) {
      if (existingNames.has(entry.name)) {
        conflicts.push(entry.name)
      } else {
        movable.push(entry)
      }
    }
    if (conflicts.length > 0) {
      const names = conflicts.slice(0, 5).join(', ') + (conflicts.length > 5 ? ' …' : '')
      ElMessage.warning(t('terminal.sftpMoveConflict', { target: targetLabel, names }))
    }
    let moved = 0
    for (const entry of movable) {
      const oldPath = sftpEntryPath(tab, entry)
      const newPath = joinPath(targetDir, entry.name, 'remote')
      await postJSON('/api/sftp/rename', { session: sessionID, path: oldPath, new_path: newPath })
      moved += 1
    }
    if (moved > 0) {
      clearSftpSelection()
      ElMessage.success(t('terminal.sftpMoved', { count: moved, target: targetLabel }))
      await loadSftpPanel(tab, tab.sftp.loadedPath || tab.sftp.path || '.')
    }
  } catch (error) {
    ElMessage.error(errorMessage(error))
  }
}

function beginSftpArchiveTask(tabID: string, label: string) {
  const id = ++nextSftpArchiveTaskID
  sftpArchiveTasks.value = [...sftpArchiveTasks.value, { id, tabID, label }]
  return () => {
    sftpArchiveTasks.value = sftpArchiveTasks.value.filter(item => item.id !== id)
  }
}

const sftpSidebarActivityText = computed(() => {
  const tab = activeTab.value
  if (!tab) return ''
  const archiveTasks = sftpArchiveTasks.value.filter(item => item.tabID === tab.id)
  if (archiveTasks.length > 0) {
    const head = archiveTasks[0].label
    return archiveTasks.length > 1 ? `${head} (+${archiveTasks.length - 1})` : head
  }
  const sessionID = runtimeFor(tab)?.sftpSessionID || ''
  if (!sessionID) return ''
  const dragJob = sftpNativeDragJobs.value.find(
    job => job.session === sessionID && (job.state === 'accepted' || job.state === 'caching' || job.state === 'delivering')
  )
  if (!dragJob) return ''
  if (dragJob.state === 'delivering') return t('terminal.sftpDragDelivering')
  const total = dragJob.total || 0
  const loaded = dragJob.loaded || 0
  const percent = total > 0 ? Math.min(100, Math.round((loaded / total) * 100)) : 0
  return t('terminal.sftpDragCaching', { percent })
})

function isSftpEntryDraggingOut(entry: FileEntry): boolean {
  const tab = activeTab.value
  if (!tab || !sidebarNativeDragActive.value) return false
  return sidebarNativeDragPaths.value.has(sftpEntryPath(tab, entry))
}

function clearSidebarPressTracking() {
  if (sidebarPressTimer !== null) {
    window.clearTimeout(sidebarPressTimer)
    sidebarPressTimer = null
  }
  sidebarPressCleanup?.()
  sidebarPressCleanup = null
}

function beginSftpEntryPress(entry: FileEntry, event: MouseEvent) {
  clearSidebarPressTracking()
  if (!nativeSidebarDragSupported.value || sidebarNativeDragActive.value) return
  if (event.ctrlKey || event.metaKey || event.shiftKey) return
  const tab = activeTab.value
  if (!tab?.sftp.open) return
  const sessionID = runtimeFor(tab)?.sftpSessionID || ''
  if (!sessionID) return

  const startX = event.clientX
  const startY = event.clientY
  const launch = () => {
    clearSidebarPressTracking()
    startNativeSidebarDrag(tab, sessionID, entry)
  }
  const onMove = (move: MouseEvent) => {
    if ((move.buttons & 1) === 0) {
      clearSidebarPressTracking()
      return
    }
    const dx = move.clientX - startX
    const dy = move.clientY - startY
    if (dx * dx + dy * dy >= SIDEBAR_DRAG_THRESHOLD * SIDEBAR_DRAG_THRESHOLD) {
      launch()
    }
  }
  const onCancel = () => clearSidebarPressTracking()
  window.addEventListener('mousemove', onMove)
  window.addEventListener('mouseup', onCancel)
  window.addEventListener('blur', onCancel)
  sidebarPressCleanup = () => {
    window.removeEventListener('mousemove', onMove)
    window.removeEventListener('mouseup', onCancel)
    window.removeEventListener('blur', onCancel)
  }
  sidebarPressTimer = window.setTimeout(launch, SIDEBAR_LONG_PRESS_MS)
}

function startNativeSidebarDrag(tab: TerminalTab, sessionID: string, entry: FileEntry) {
  if (sidebarNativeDragActive.value || !nativeDragHost()) return
  const entryPath = sftpEntryPath(tab, entry)
  const paths =
    tab.sftp.selectedPaths.includes(entryPath) && sftpSelectedEntries.value.length > 0
      ? sftpSelectedEntries.value.map(item => sftpEntryPath(tab, item))
      : [entryPath]
  if (paths.length === 0) return
  if (!tab.sftp.selectedPaths.includes(entryPath)) {
    tab.sftp.selectedPaths = [entryPath]
    tab.sftp.anchorPath = entryPath
  }
  sidebarNativeDragActive.value = true
  sidebarNativeDragSettled = false
  sidebarNativeDragPaths.value = new Set(paths)
  sidebarDragPayload.value = { tabID: tab.id, session: sessionID, paths }
  const marker = JSON.stringify({ chemssh: SIDEBAR_MOVE_MARKER, tabID: tab.id, session: sessionID, paths })
  void dragOutFiles({ session: sessionID, paths, marker }, window)
    .then(result => {
      const settled = sidebarNativeDragSettled
      sidebarNativeDragActive.value = false
      sidebarNativeDragSettled = false
      sidebarNativeDragPaths.value = new Set()
      sidebarDragPayload.value = null
      sftpFolderDropTarget.value = ''
      if (!result.ok && !settled) {
        ElMessage.warning(t('sftp.dragOutRejected'))
      }
    })
    .catch((error: unknown) => {
      sidebarNativeDragActive.value = false
      sidebarNativeDragSettled = false
      sidebarNativeDragPaths.value = new Set()
      sidebarDragPayload.value = null
      sftpFolderDropTarget.value = ''
      ElMessage.error(error instanceof Error ? error.message : t('sftp.dragOutFailed'))
    })
}

async function runSftpCompress(format: string) {
  closeSftpContextMenu()
  const tab = activeTab.value
  const selected = [...sftpSelectedEntries.value]
  if (!tab?.sftp.open || selected.length === 0) return
  const cwd = tab.sftp.loadedPath || tab.sftp.path || '.'
  const fallbackName = `${selected.length === 1 ? selected[0].name : 'archive'}.${format}`
  const endActivity = beginSftpArchiveTask(tab.id, t('sftp.compressing', { format }))
  try {
    const sessionID = await connectSftp(tab)
    const response = await postJSON<{ archive?: string }>('/api/sftp/compress', {
      session: sessionID,
      target_directory: cwd,
      cwd,
      format,
      paths: selected.map(item => item.path || joinPath(cwd, item.name, 'remote')),
      entries: selected.map(item => item.name)
    })
    ElMessage.success(t('terminal.sftpCompressed', { name: response?.archive || fallbackName }))
    await loadSftpPanel(tab, cwd)
  } catch (error) {
    ElMessage.error(errorMessage(error))
  } finally {
    endActivity()
  }
}

async function extractSftpSelection() {
  closeSftpContextMenu()
  const tab = activeTab.value
  const entry = sftpSelectedEntries.value[0]
  if (!tab?.sftp.open || !entry || entry.is_dir) return
  const cwd = tab.sftp.loadedPath || tab.sftp.path || '.'
  const endActivity = beginSftpArchiveTask(tab.id, t('sftp.extracting', { name: entry.name }))
  try {
    const sessionID = await connectSftp(tab)
    await postJSON('/api/sftp/extract', {
      session: sessionID,
      cwd,
      archive_name: entry.name,
      dest_dir: cwd
    })
    ElMessage.success(t('terminal.sftpExtracted', { name: entry.name }))
    await loadSftpPanel(tab, cwd)
  } catch (error) {
    ElMessage.error(errorMessage(error))
  } finally {
    endActivity()
  }
}

function runSftpMenuAction(
  action: 'open' | 'openText' | 'download' | 'newFile' | 'newFolder' | 'uploadFiles' | 'uploadFolder' | 'rename' | 'copyPath' | 'extract' | 'delete'
) {
  closeSftpContextMenu()
  switch (action) {
    case 'open':
      if (sftpSelectedEntries.value[0]) openSftpEntry(sftpSelectedEntries.value[0])
      break
    case 'openText':
      if (sftpSelectedEntries.value[0]) openSftpEntryText(sftpSelectedEntries.value[0])
      break
    case 'download':
      void downloadSftpSelection()
      break
    case 'newFile':
      void createSftpFile()
      break
    case 'newFolder':
      void createSftpFolder()
      break
    case 'uploadFiles':
      triggerSftpUpload('files')
      break
    case 'uploadFolder':
      triggerSftpUpload('folder')
      break
    case 'rename':
      void renameSftpSelection()
      break
    case 'copyPath':
      void copySftpSelectionPath()
      break
    case 'extract':
      void extractSftpSelection()
      break
    case 'delete':
      void deleteSftpSelection()
      break
  }
}

function sortSftpEntries(entries: FileEntry[]) {
  return [...entries].sort((left, right) => {
    if (left.is_dir !== right.is_dir) return left.is_dir ? -1 : 1
    return left.name.localeCompare(right.name)
  })
}

// Relative input (".", "..", "user/data") is resolved through the server so
// the panel always shows an absolute path that the shell can `cd` into.
async function resolveSftpPanelPath(sessionID: string, target: string) {
  if (target.startsWith('/')) return target
  const resolved = await api<{ path?: string }>(
    `/api/sftp/realpath?session=${encodeURIComponent(sessionID)}&path=${encodeURIComponent(target)}`
  ).catch(() => null)
  const value = resolved?.path?.trim() || ''
  return value.startsWith('/') ? value : target
}

// `recordHistory: false` is used when the new path is itself a history entry,
// matching the SFTP page: going back does not push the directory you left.
async function loadSftpPanel(
  tab: TerminalTab,
  path?: string,
  options: { recordHistory?: boolean } = {}
) {
  const state = tab.sftp
  if (!state.open) return ''
  if (tab.status !== 'connected') {
    resetSftpPanelData(tab)
    return ''
  }
  const requested = (path ?? state.path) || tab.cwd || '.'
  state.path = requested
  const seq = state.seq + 1
  state.seq = seq
  state.loading = true
  state.error = ''
  try {
    const sessionID = await connectSftp(tab)
    const target = await resolveSftpPanelPath(sessionID, requested)
    if (state.seq !== seq || !state.open || !runtimeFor(tab)) return ''
    state.path = target
    const data = await api<{ path: string; entries: FileEntry[] }>(
      `/api/sftp/list?session=${encodeURIComponent(sessionID)}&path=${encodeURIComponent(target)}`
    )
    if (state.seq !== seq || !state.open || !runtimeFor(tab)) return ''
    const previous = state.loadedPath
    state.path = data.path || target
    state.loadedPath = state.path
    if (previous && previous !== state.loadedPath) {
      sftpFilterQuery.value = ''
      sftpScrollTop.value = 0
      if (sftpListRef.value) sftpListRef.value.scrollTop = 0
    }
    state.entries = sortSftpEntries(data.entries || [])
    const validPaths = new Set(state.entries.map(item => sftpEntryPath(tab, item)))
    state.selectedPaths = state.selectedPaths.filter(item => validPaths.has(item))
    if (!validPaths.has(state.anchorPath)) state.anchorPath = state.selectedPaths[0] || ''
    if (options.recordHistory !== false && previous && previous !== state.loadedPath) {
      state.history = [previous, ...state.history.filter(item => item !== previous)].slice(0, SFTP_HISTORY_LIMIT)
    }
    return state.loadedPath
  } catch (error) {
    if (state.seq !== seq || !state.open || !runtimeFor(tab)) return ''
    state.entries = []
    state.error = errorMessage(error)
    return ''
  } finally {
    if (state.seq === seq) state.loading = false
  }
}

function toggleSftpSection() {
  const tab = activeTab.value
  if (!tab) return
  const open = !tab.sftp.open
  tab.sftp.open = open
  if (!open) {
    resetSftpPanelData(tab)
    tab.sftp.path = ''
    tab.sftp.history = []
    tab.sftp.dropActive = false
    // Closing the browser frees the extra SFTP channel; uploads reconnect on
    // demand, and an in-flight upload delays the release until it finishes.
    releaseSftpIfIdle(tab)
    return
  }
  tab.sftp.path = tab.cwd || tab.sftp.path || '.'
  void loadSftpPanel(tab, tab.sftp.path)
}

function toggleSftpSync() {
  const tab = activeTab.value
  if (!tab || !tab.sftp.open) return
  tab.sftp.sync = !tab.sftp.sync
  sftpSyncPreferred.value = tab.sftp.sync
  persistFlag(SFTP_SYNC_KEY, tab.sftp.sync)
  // Enabling sync treats the shell as the source of truth.
  if (tab.sftp.sync && tab.cwd && tab.cwd !== tab.sftp.loadedPath) void loadSftpPanel(tab, tab.cwd)
}

function refreshSftpPanel() {
  const tab = activeTab.value
  if (!tab || !tab.sftp.open) return
  void loadSftpPanel(tab, tab.sftp.loadedPath || tab.sftp.path || tab.cwd || '.')
}

function goSftpPath() {
  const tab = activeTab.value
  if (!tab || !tab.sftp.open) return
  const path = tab.sftp.path
  tab.sftp.path = path
  void navigateSftpPanel(tab, path || tab.cwd || '.')
}

function goSftpBack() {
  const tab = activeTab.value
  if (!tab || !tab.sftp.open) return
  const path = tab.sftp.history[0]
  if (!path) return
  tab.sftp.history = tab.sftp.history.slice(1)
  void navigateSftpPanel(tab, path, { recordHistory: false })
}

function openSftpParent() {
  const tab = activeTab.value
  if (!tab || !tab.sftp.open) return
  const current = tab.sftp.loadedPath || tab.sftp.path
  const parent = parentPath(current || '/', 'remote')
  if (!parent || parent === current) return
  void navigateSftpPanel(tab, parent)
}

function openSftpEntry(entry: FileEntry) {
  const tab = activeTab.value
  if (!tab || !tab.sftp.open) return
  const path = entry.path || joinPath(tab.sftp.loadedPath || '.', entry.name, 'remote')
  if (entry.is_dir) {
    void navigateSftpPanel(tab, path)
    return
  }
  void openSftpFile(tab, entry, path, false)
}

function openSftpEntryText(entry: FileEntry) {
  const tab = activeTab.value
  if (!tab || !tab.sftp.open || entry.is_dir) return
  const path = entry.path || joinPath(tab.sftp.loadedPath || '.', entry.name, 'remote')
  void openSftpFile(tab, entry, path, true)
}

// Mirrors the SFTP page's Open / Edit with Notepad actions: cache the file
// locally, hand it to the OS file association or text editor, and let the
// backend watch it and upload every change back while the session stays connected.
async function openSftpFile(tab: TerminalTab, entry: FileEntry, path: string, asText = false) {
  if (entry.size > REMOTE_OPEN_SYNC_MAX_BYTES) {
    ElMessage.warning(t('sftp.openTooLarge'))
    return
  }
  try {
    const sessionID = await connectSftp(tab)
    const endpoint = asText ? '/api/sftp/open-text' : '/api/sftp/open'
    await postJSON<{ path: string }>(endpoint, { session: sessionID, path })
    runtimeFor(tab)?.sftpSyncedFiles.add(path)
  } catch (error) {
    ElMessage.error(t('terminal.sftpOpenFailed', { error: errorMessage(error) }))
  }
}

// Mirrors the SFTP page's row drag: Chromium turns a DownloadURL payload into a
// real OS file drag, so the row can be dropped on Explorer or the desktop.
function startSftpEntryDrag(entry: FileEntry, event: DragEvent) {
  const tab = activeTab.value
  if (!tab || !event.dataTransfer) return
  if (sidebarNativeDragActive.value) {
    event.preventDefault()
    return
  }
  const path = sftpEntryPath(tab, entry)
  const paths =
    tab.sftp.selectedPaths.includes(path) && sftpSelectedEntries.value.length > 0
      ? sftpSelectedEntries.value.map(item => sftpEntryPath(tab, item))
      : [path]
  const sessionID = runtimeFor(tab)?.sftpSessionID || ''
  sidebarDragPayload.value = { tabID: tab.id, session: sessionID, paths }
  event.dataTransfer.effectAllowed = 'copyMove'
  event.dataTransfer.setData(
    SIDEBAR_MOVE_MIME,
    JSON.stringify({ chemssh: SIDEBAR_MOVE_MARKER, tabID: tab.id, session: sessionID, paths })
  )
  event.dataTransfer.setData('text/plain', paths.join('\n'))
  if (isTauriRuntime() || !sessionID || paths.length !== 1 || entry.is_dir) return
  const url = `${window.location.origin}/api/sftp/download?session=${encodeURIComponent(sessionID)}&path=${encodeURIComponent(path)}`
  event.dataTransfer.setData(
    'DownloadURL',
    `${SFTP_EXTERNAL_DOWNLOAD_MIME}:${sanitizeSftpDownloadName(entry.name)}:${url}`
  )
}

// DownloadURL is colon-delimited, so ':' and path separators would corrupt it.
function sanitizeSftpDownloadName(name: string) {
  return name.replace(/[:\\/]/g, '_').replace(/[\u0000-\u001f]/g, '').trim() || 'download'
}

function handleSftpDragEnter(event: DragEvent) {
  if (sidebarNativeDragActive.value || sidebarDragPayload.value || !hasFileDrag(event)) return
  event.preventDefault()
  const tab = activeTab.value
  if (tab?.sftp.open) tab.sftp.dropActive = true
}

function handleSftpDragOver(event: DragEvent) {
  if (sidebarNativeDragActive.value || sidebarDragPayload.value || !hasFileDrag(event)) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy'
  const tab = activeTab.value
  if (tab?.sftp.open) tab.sftp.dropActive = true
}

function handleSftpDragLeave(event: DragEvent) {
  const tab = activeTab.value
  if (!tab?.sftp.dropActive) return
  const target = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const related = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (target && related && target.contains(related)) return
  tab.sftp.dropActive = false
}

// Files dropped on the browser upload into the directory it is showing.
async function handleSftpDrop(event: DragEvent) {
  if (sidebarNativeDragActive.value || sidebarDragPayload.value || !hasFileDrag(event)) return
  event.preventDefault()
  const tab = activeTab.value
  if (!tab?.sftp.open) return
  tab.sftp.dropActive = false
  if (tab.status !== 'connected') {
    ElMessage.warning(t('terminal.sftpNeedsTerminal'))
    return
  }
  const dir = tab.sftp.loadedPath || tab.sftp.path || null
  const shellID = runtimeFor(tab)?.sessionID
  try {
    const entries = await collectDropUploadEntries(event)
    if (!shellID || runtimeFor(tab)?.sessionID !== shellID || tab.status !== 'connected') {
      throw new Error(t('terminal.connectFirst'))
    }
    await uploadEntriesToDir(tab, entries, dir)
    if (dir) void loadSftpPanel(tab, dir)
  } catch (error) {
    if (error === 'cancel' || error === 'close') return
    ElMessage.error(`${t('terminal.uploadFailed')}: ${errorMessage(error)}`)
  }
}

// The backend reports each edited-file upload here; refresh the directory that
// holds the file so sizes and timestamps stay truthful.
async function pollOpenSyncEvents() {
  if (openSyncPolling || viewDisposed) return
  // Without an SFTP channel there is nothing this page could have opened.
  const hasChannel = [...runtimes.values()].some(
    runtime => !runtime.disposed && (runtime.sftpSessionID !== '' || runtime.sftpSyncedFiles.size > 0)
  )
  if (!hasChannel) return
  openSyncPolling = true
  try {
    const result = await api<{ events: OpenSyncEvent[] }>(
      `/api/sftp/open-sync-events?after=${lastOpenSyncSeq}`
    )
    const events = Array.isArray(result.events) ? result.events : []
    for (const event of events) {
      lastOpenSyncSeq = Math.max(lastOpenSyncSeq, event.seq || 0)
      if (!event.session) continue
      const tab = tabs.value.find(item => {
        if (!item.sftp.open) return false
        return runtimeFor(item)?.sftpSessionID === event.session
      })
      if (!tab) continue
      if (event.status !== 'done') {
        ElMessage.error(t('sftp.openSyncFailed', { path: event.remote_path, error: event.error || '' }))
        continue
      }
      const parent = parentPath(event.remote_path, 'remote')
      const current = tab.sftp.loadedPath
      if (!current || current === parent) void loadSftpPanel(tab, current || tab.sftp.path)
    }
  } catch {
    // Polling stays quiet while the backend restarts or the session is gone.
  } finally {
    openSyncPolling = false
  }
}

// A user navigation in the sidebar browser drives the shell when syncing.
async function navigateSftpPanel(tab: TerminalTab, path: string, options: { recordHistory?: boolean } = {}) {
  const resolved = await loadSftpPanel(tab, path, options)
  if (!resolved || !tab.sftp.open || !tab.sftp.sync) return
  applySftpPathToTerminal(tab, resolved)
}

function applySftpPathToTerminal(tab: TerminalTab, path: string) {
  if (!path || tab.status !== 'connected') return
  if (tab.cwd === path) return
  const runtime = runtimeFor(tab)
  if (!runtime?.sessionID) return
  tab.cwd = path
  if (runtime.pendingCd) {
    runtime.pendingCd = path
    return
  }
  runtime.pendingInput = `cd ${quoteShellPath(path)}\r${runtime.pendingInput}`
  void flushInput(tab)
}

// A "connect this server" request means the user wants a session, not just the
// page: focus a live session, resume a tab that is still open, and only create a
// tab when the profile has none.
async function connectProfile(profileID: string) {
  if (!profileID) return
  if (!remoteProfiles.value.some(profile => profile.id === profileID)) {
    await syncProfilesFromLauncher()
  }
  if (!remoteProfiles.value.some(profile => profile.id === profileID)) return
  const live = tabs.value.find(tab => tab.profileID === profileID && tab.status === 'connected')
  if (live) {
    await activateTab(live.id)
    return
  }
  const reusable = tabs.value.find(tab => tab.profileID === profileID && tab.status !== 'connecting')
  if (reusable) {
    await activateTab(reusable.id)
    await connect(reusable)
    return
  }
  const blankIdle = tabs.value.find(tab => tab.status === 'idle' && !tab.profileID)
  if (blankIdle) {
    blankIdle.profileID = profileID
    lastProfileID = profileID
    persistProfile(profileID)
    await activateTab(blankIdle.id)
    await connect(blankIdle)
    return
  }
  const tab = await createTab(profileID)
  await connect(tab)
}

// The launcher reuses an already-open terminal page, whose mount hook never runs
// again, so it asks for the session over a message instead.
function handleHostMessage(event: MessageEvent) {
  if (window.parent === window || event.source !== window.parent || event.origin !== window.location.origin) return
  const data = event.data || {}
  if (data.type === 'chemssh-shell:dispose-tab' && event.ports[0]) {
    acknowledgeFrameDisposal(event.ports[0], closeTerminalFrame)
    return
  }
  if (viewDisposed || data.type !== 'chemssh-launcher:terminal-connect') return
  void connectProfile(String(data.profile || ''))
}

async function openProfileSession(profile: Profile) {
  selectProfile(profile)
  // A double-click always opens a fresh session, even when the same server
  // already has a connected tab: jumping to that tab looked like the click was
  // ignored. Only a blank, never-connected tab is filled in so the initial
  // placeholder does not linger next to a new session.
  const current = activeTab.value
  if (current && current.status === 'idle' && !current.wasConnected && !runtimeFor(current)?.sessionID) {
    current.profileID = profile.id
    lastProfileID = profile.id
    persistProfile(profile.id)
    await nextTick()
    await connect(current)
    return
  }
  const tab = await createTab(profile.id)
  await connect(tab)
}

function profileName(profileID: string) {
  const profile = profiles.value.find(item => item.id === profileID)
  return profile?.name || profile?.ssh_host || profileID || 'SSH'
}

function pathBasename(path: string) {
  const trimmed = path.replace(/[\\/]+$/, '')
  if (!trimmed) return ''
  return trimmed.slice(Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\')) + 1)
}

function tabLabel(tab: TerminalTab) {
  const name = profileName(tab.profileID)
  const dir = pathBasename(tab.cwd)
  return dir ? `${name}:${dir}` : name
}

function tabTitle(tab: TerminalTab) {
  const name = profileName(tab.profileID)
  return tab.cwd ? `${name} — ${tab.cwd}` : name
}

function errorMessage(error: unknown) {
  if (error instanceof APIError) return error.message
  if (error instanceof Error) return error.message
  return String(error)
}

async function responseError(res: Response) {
  const text = await res.text().catch(() => '')
  try {
    const data = JSON.parse(text) as { error?: string }
    if (data.error) return data.error
  } catch {
    // Fall back to the raw body below.
  }
  return text || `HTTP ${res.status}`
}

function runtimeFor(tab: TerminalTab | null) {
  if (!tab) return null
  const runtime = runtimes.get(tab.id)
  return runtime && !runtime.disposed ? runtime : null
}

function setTabHost(id: string, el: unknown) {
  if (el instanceof HTMLElement) hosts.set(id, el)
  else hosts.delete(id)
}

function terminalSize(tab: TerminalTab) {
  const runtime = runtimeFor(tab)
  if (!runtime) return { cols: 80, rows: 24 }
  // The rendered grid is the only trustworthy source: FitAddon reports a
  // placeholder size for a host that is not laid out (hidden tab), which
  // would resize the remote PTY to a few columns while the grid stays wide.
  return { cols: runtime.term.cols, rows: runtime.term.rows }
}

function writeNotice(tab: TerminalTab, text: string, freshLine = true) {
  runtimeFor(tab)?.term.write(`${freshLine ? '\r\n' : ''}\x1b[90m${text}\x1b[0m\r\n`)
}

// Modes a dropped remote program can leave behind: attributes, scroll region,
// origin mode, autowrap, hidden cursor, application cursor keys, mouse
// reporting, bracketed paste and insert mode. The new shell turns back on
// whatever it needs.
const RESUME_MODE_RESET =
  '\x1b[0m\x1b[r\x1b[?6l\x1b[?7h\x1b[?25h\x1b[?1l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[4l'

// xterm restores the DECSC cursor on `CSI ? 1049 l` unconditionally, and that
// saved position is the top row once the scrollback grew or nothing was saved
// yet. Sending it outside the alternate screen parked the cursor over the old
// output, so the new prompt overwrote it: only leave the alternate screen when
// the terminal is actually in it.
//
// Whatever the dead session left the cursor on, the resume path then parks it
// on a fresh line after the last line of history, so nothing can overwrite the
// log that a reconnect is supposed to preserve. `resume` queues the first
// notice, which must follow the parking step.
function prepareResumeTerminal(term: Terminal, resume: () => void) {
  const park = () => {
    term.write(RESUME_MODE_RESET)
    parkResumeCursor(term)
    resume()
  }
  // The buffer API still describes the alternate screen until the queued
  // sequence is parsed, so the parking step has to wait for it.
  if (term.buffer.active.type === 'alternate') term.write('\x1b[?1049l', park)
  else park()
}

function parkResumeCursor(term: Terminal) {
  if (term.rows < 1) return
  const buffer = term.buffer.active
  // Viewport scroll position has to match the buffer end first: `CSI H` is
  // relative to the viewport, not to the scrollback.
  term.scrollToBottom()
  let row = term.rows - 1
  while (row > 0) {
    const line = buffer.getLine(buffer.baseY + row)
    if (line && line.translateToString(true).trim() !== '') break
    row -= 1
  }
  // Column 1 of the last row that carries text, then a newline: it lands on an
  // empty row, or scrolls the buffer when that row is already the bottom one.
  term.write(`\x1b[${row + 1};1H\r\n`)
}

function resetStreamState(tab: TerminalTab) {
  // Remember where the shell was: a reconnect (and a failed connect retry)
  // continues in that directory instead of the remote home.
  if (tab.cwd) tab.resumePath = tab.cwd
  tab.cwd = ''
  const runtime = runtimeFor(tab)
  if (!runtime) return
  runtime.controlBuffer = ''
  runtime.zmodemProbe = ''
  runtime.zmodemIntercepted = false
}

function setCurrentDir(tab: TerminalTab, value: string) {
  const path = value
  if (!isTerminalDirectory(path)) return
  const changed = tab.cwd !== path
  tab.cwd = path
  if (!changed) return
  // Sync only ever runs terminal -> sidebar here; the sidebar sends its own
  // `cd` through applySftpPathToTerminal, so the two cannot ping-pong: each
  // side ignores a path it is already showing.
  if (!tab.sftp.open || !tab.sftp.sync) return
  if ((tab.sftp.loadedPath || tab.sftp.path) === path) return
  void loadSftpPanel(tab, path)
}

function parseOsc7Cwd(body: string) {
  const value = body.slice(2)
  if (!value.startsWith('file://')) return ''
  try {
    return decodeURIComponent(new URL(value).pathname)
  } catch {
    return ''
  }
}

function handleOsc(tab: TerminalTab, body: string) {
  if (body.startsWith('633;P;Cwd=')) {
    setCurrentDir(tab, body.slice('633;P;Cwd='.length))
    return ''
  }
  if (body.startsWith('7;file://')) {
    const path = parseOsc7Cwd(body)
    if (path) {
      setCurrentDir(tab, path)
      return ''
    }
  }
  if (body.startsWith('777;chemssh-transfer;')) {
    handleTransferMarker(tab, body.slice('777;chemssh-transfer;'.length))
    return ''
  }
  return `\x1b]${body}\x07`
}

function filterZmodem(tab: TerminalTab, text: string) {
  const runtime = runtimeFor(tab)
  if (!runtime || runtime.zmodemIntercepted) return text
  if (
    text.length > 256 &&
    !text.includes('**') &&
    !text.includes('rz') &&
    !text.includes('RZ') &&
    !runtime.zmodemProbe.includes('**') &&
    !runtime.zmodemProbe.includes('rz')
  ) {
    runtime.zmodemProbe = text.slice(-96).toLowerCase()
    return text
  }
  const probe = (runtime.zmodemProbe + text).toLowerCase()
  runtime.zmodemProbe = probe.slice(-96)
  const signature = ZMODEM_SIGNATURES.find(item => probe.includes(item))
  if (!signature) return text
  runtime.zmodemIntercepted = true
  void interceptNativeZmodem(tab, signature)
  const index = text.toLowerCase().indexOf(signature)
  return index < 0 ? '' : text.slice(0, index)
}

// `top`, `clear` and other screen-owning tools erase the display before they
// draw: `CSI 2 J` wipes the visible rows and `CSI 3 J` wipes the scrollback.
// xterm would honour both, dropping text this tab is supposed to keep, so the
// visible rows are moved into the scrollback first and a scrollback wipe is
// ignored. `CSI J` alone is left alone: readline emits it while editing a line.
const ERASE_DISPLAY = /\x1b\[(?:2J|3J)|\x1b\[\?(?:1049|1047|47)[hl]/g

function preserveHistory(tab: TerminalTab, text: string) {
  if (
    !text.includes('\x1b[') ||
    (!text.includes('2J') &&
      !text.includes('3J') &&
      !text.includes('1049') &&
      !text.includes('1047') &&
      !text.includes('47'))
  ) {
    return text
  }
  const runtime = runtimeFor(tab)
  if (!runtime) return text
  let out = ''
  let index = 0
  let touched = false
  // The buffer type is only updated after write() runs, so the alternate-screen
  // state is tracked across chunks here; vim sends "?1049h" and "2J" together.
  let alt = runtime.altScreen
  for (const match of text.matchAll(ERASE_DISPLAY)) {
    touched = true
    const at = match.index ?? 0
    out += text.slice(index, at)
    index = at + match[0].length
    if (match[0].includes('?')) {
      alt = match[0].endsWith('h')
      out += match[0]
      continue
    }
    // No remote program may throw away this tab's scrollback.
    if (match[0].endsWith('3J')) {
      if (alt) out += match[0]
      continue
    }
    if (!alt) out += screenIntoScrollback(runtime.term)
    out += match[0]
  }
  runtime.altScreen = alt
  return touched ? out + text.slice(index) : text
}

// Scrolls the visible screen into the scrollback and homes the cursor, which is
// where a program expects to be after erasing the display; the erase that the
// caller appends then only clears blank rows.
function screenIntoScrollback(term: Terminal) {
  const buffer = term.buffer.active
  if (buffer.type !== 'normal' || term.rows < 1) return ''
  term.scrollToBottom()
  let used = 0
  for (let row = term.rows - 1; row >= 0; row -= 1) {
    const line = buffer.getLine(buffer.baseY + row)
    if (line && line.translateToString(true).trim() !== '') {
      used = row + 1
      break
    }
  }
  if (used === 0) return ''
  return `\x1b[${term.rows};1H${'\r\n'.repeat(used)}\x1b[H`
}

function consumeTerminalOutput(tab: TerminalTab, data: string) {
  const runtime = runtimeFor(tab)
  if (!runtime) return
  if (!runtime.controlBuffer && !data.includes('\x1b]') && !data.endsWith('\x1b')) {
    if (!data) return
    const filtered = filterZmodem(tab, data)
    if (filtered) {
      if (tab.id !== activeTabID.value) tab.hasActivity = true
      runtime.term.write(preserveHistory(tab, filtered))
    }
    return
  }
  const text = runtime.controlBuffer + data
  runtime.controlBuffer = ''
  let visible = ''
  let index = 0
  while (index < text.length) {
    const start = text.indexOf('\x1b]', index)
    if (start < 0) {
      const tail = text.slice(index)
      if (tail.endsWith('\x1b')) {
        visible += tail.slice(0, -1)
        runtime.controlBuffer = '\x1b'
      } else {
        visible += tail
      }
      break
    }
    visible += text.slice(index, start)
    const rest = text.slice(start)
    const bel = rest.indexOf('\x07')
    const st = rest.indexOf('\x1b\\')
    let end = -1
    let terminatorLength = 1
    if (bel >= 0 && (st < 0 || bel < st)) {
      end = bel
    } else if (st >= 0) {
      end = st
      terminatorLength = 2
    }
    if (end < 0) {
      runtime.controlBuffer = rest
      break
    }
    visible += handleOsc(tab, rest.slice(2, end))
    index = start + end + terminatorLength
  }
  if (runtime.controlBuffer.length > 65536) {
    visible += runtime.controlBuffer
    runtime.controlBuffer = ''
  }
  if (!visible) return
  const filtered = filterZmodem(tab, visible)
  if (filtered) {
    if (tab.id !== activeTabID.value) tab.hasActivity = true
    runtime.term.write(preserveHistory(tab, filtered))
  }
}

function fitTerminal(tab: TerminalTab | null) {
  if (!props.active || !tab || tab.id !== activeTabID.value) return
  if (sidebarResizing.value) return
  const runtime = runtimeFor(tab)
  const host = hosts.get(tab.id)
  if (!runtime || !host) return
  if (host.clientWidth <= 0 || host.clientHeight <= 0) return
  try {
    const proposed = runtime.fitAddon.proposeDimensions()
    if (!proposed || proposed.cols !== runtime.term.cols || proposed.rows !== runtime.term.rows) {
      runtime.fitAddon.fit()
    }
    // fit() only emits onResize when the grid changed, so a PTY that drifted
    // out of sync would otherwise stay wrong until the next window resize.
    if (runtime.term.cols !== runtime.lastCols || runtime.term.rows !== runtime.lastRows) {
      scheduleResize(tab)
    }
  } catch {
    // The terminal can be transiently unmeasurable while the view is switching.
  }
}

function scheduleFitActiveTerminal() {
  if (sidebarResizing.value || fitRafId !== null) return
  fitRafId = window.requestAnimationFrame(() => {
    fitRafId = null
    if (!sidebarResizing.value) fitTerminal(activeTab.value)
  })
}

async function loadDisplaySettings() {
  try {
    const settings = await api<{
      terminal_font_size?: number
      terminal_scrollback?: number
      terminal_font_family?: string
      terminal_copy_on_select?: boolean
    }>('/api/ui-settings')
    if (typeof settings.terminal_font_size === 'number') displaySettings.fontSize = settings.terminal_font_size
    if (typeof settings.terminal_scrollback === 'number') displaySettings.scrollback = settings.terminal_scrollback
    if (typeof settings.terminal_font_family === 'string') displaySettings.fontFamily = settings.terminal_font_family
    if (typeof settings.terminal_copy_on_select === 'boolean') displaySettings.copyOnSelect = settings.terminal_copy_on_select
  } catch {
    // Local defaults keep the terminal usable if the settings endpoint is unavailable.
  }
}

function flushDisplaySettings() {
  if (settingsSaveTimer !== null) window.clearTimeout(settingsSaveTimer)
  settingsSaveTimer = null
  const patch = pendingDisplaySettings
  pendingDisplaySettings = {}
  if (Object.keys(patch).length === 0) return
  // Serialize this window's changes; PATCH only the touched fields so other
  // windows can edit independent options without losing either update.
  displaySettingsSave = displaySettingsSave.then(async () => {
    await api('/api/ui-settings', { method: 'PATCH', body: JSON.stringify(patch) })
  }).catch(() => {
    if (!viewDisposed) ElMessage.error(t('terminal.settingsSaveFailed'))
  })
}

function persistDisplaySettings(patch: DisplaySettingsPatch) {
  Object.assign(pendingDisplaySettings, patch)
  if (settingsSaveTimer !== null) window.clearTimeout(settingsSaveTimer)
  settingsSaveTimer = window.setTimeout(flushDisplaySettings, 300)
}

function applyDisplaySettings() {
  const effectiveFont = displaySettings.fontFamily || DEFAULT_TERMINAL_FONT_FAMILY
  for (const runtime of runtimes.values()) {
    if (runtime.disposed) continue
    runtime.term.options.fontSize = displaySettings.fontSize
    runtime.term.options.scrollback = displaySettings.scrollback
    runtime.term.options.fontFamily = effectiveFont
  }
  fitTerminal(activeTab.value)
  if (searchVisible.value) runSearch(false)
}

function applyFontFamily() {
  applyDisplaySettings()
  persistDisplaySettings({ terminal_font_family: displaySettings.fontFamily })
}

function persistCopyOnSelect() {
  persistDisplaySettings({ terminal_copy_on_select: displaySettings.copyOnSelect })
}

function resetFontSize() {
  if (displaySettings.fontSize === 13) return
  displaySettings.fontSize = 13
  applyDisplaySettings()
  persistDisplaySettings({ terminal_font_size: displaySettings.fontSize })
}

function closeTermContextMenu() {
  termContextMenu.visible = false
}

function handleTerminalMouseDown(event: MouseEvent) {
  if (event.button !== 1) return
  const target = event.target
  if (target instanceof HTMLElement && target.closest('.terminal-search')) return
  event.preventDefault()
  event.stopPropagation()
  closeTermContextMenu()
  const runtime = runtimeFor(activeTab.value)
  if (!runtime) return
  if (connected.value) {
    navigator.clipboard.readText().then(text => {
      if (text) runtime.term.paste(text)
    }).catch(() => undefined)
  }
  runtime.term.focus()
}

function handleTerminalAuxClick(event: MouseEvent) {
  if (event.button !== 1) return
  const target = event.target
  if (target instanceof HTMLElement && target.closest('.terminal-search')) return
  event.preventDefault()
  event.stopPropagation()
}

function handleTerminalContextMenu(event: MouseEvent) {
  const runtime = runtimeFor(activeTab.value)
  if (!runtime) return
  const selection = runtime.term.getSelection() || String(window.getSelection() || '')
  const anchorX = event.clientX
  const anchorY = event.clientY
  termContextMenu.x = Math.max(8, Math.min(anchorX, window.innerWidth - 184))
  termContextMenu.y = Math.max(8, Math.min(anchorY, window.innerHeight - 240))
  termContextMenu.hasSelection = Boolean(selection)
  termContextMenu.visible = true
  clampTerminalMenuToViewport(termContextMenu, '.terminal-context-menu', anchorX, anchorY)
}

function runTerminalContextAction(action: 'copy' | 'paste' | 'selectAll' | 'clear' | 'search' | 'duplicate') {
  closeTermContextMenu()
  const runtime = runtimeFor(activeTab.value)
  if (!runtime) return
  switch (action) {
    case 'copy': {
      const text = runtime.term.getSelection() || String(window.getSelection() || '')
      if (text) void copyTextToClipboard(text)
      break
    }
    case 'paste':
      navigator.clipboard.readText().then(text => {
        if (text) runtime.term.paste(text)
      }).catch(() => undefined)
      break
    case 'selectAll':
      runtime.term.selectAll()
      break
    case 'clear':
      clearActiveTab()
      break
    case 'search':
      openSearch()
      break
    case 'duplicate':
      if (activeTab.value) void duplicateTab(activeTab.value)
      break
  }
  runtime.term.focus()
}

function handleTerminalWheel(event: WheelEvent) {
  if (!(event.ctrlKey || event.metaKey)) return
  event.preventDefault()
  adjustFontSize(event.deltaY < 0 ? 1 : -1)
}

function handleTermMenuDismiss(event: MouseEvent) {
  if (!termContextMenu.visible) return
  const target = event.target
  if (target instanceof HTMLElement && target.closest('.terminal-context-menu')) return
  closeTermContextMenu()
}

function adjustFontSize(delta: number) {
  const next = Math.min(TERMINAL_FONT_MAX, Math.max(TERMINAL_FONT_MIN, displaySettings.fontSize + delta))
  if (next === displaySettings.fontSize) return
  displaySettings.fontSize = next
  applyDisplaySettings()
  persistDisplaySettings({ terminal_font_size: displaySettings.fontSize })
}

function applyScrollback() {
  applyDisplaySettings()
  persistDisplaySettings({ terminal_scrollback: displaySettings.scrollback })
}

function openSearch() {
  if (!activeTab.value) return
  searchVisible.value = true
  void nextTick(() => {
    searchInputRef.value?.focus()
    searchInputRef.value?.select()
    runSearch(false)
  })
}

function closeSearch(focusTerminal = true) {
  runtimeFor(activeTab.value)?.searchAddon.clearDecorations()
  searchVisible.value = false
  searchQuery.value = ''
  searchResultCount.value = 0
  searchResultIndex.value = -1
  if (focusTerminal) runtimeFor(activeTab.value)?.term.focus()
}

function toggleSearch() {
  if (searchVisible.value) closeSearch()
  else openSearch()
}

function runSearch(backwards: boolean) {
  const runtime = runtimeFor(activeTab.value)
  if (!runtime) return
  const query = searchQuery.value
  if (!query) {
    runtime.searchAddon.clearDecorations()
    searchResultCount.value = 0
    searchResultIndex.value = -1
    return
  }
  if (backwards) runtime.searchAddon.findPrevious(query, SEARCH_OPTIONS)
  else runtime.searchAddon.findNext(query, SEARCH_OPTIONS)
}

function handleTerminalShortcut(event: KeyboardEvent) {
  if (!props.active) return
  if (document.querySelector('.lumen-command-palette')) return
  // AltGr arrives as Ctrl+Alt on Windows, so it must not fire the SFTP shortcut.
  if ((event.ctrlKey || event.metaKey) && event.altKey && !event.shiftKey && !event.getModifierState?.('AltGraph') && event.key.toLowerCase() === 'f') {
    if (!activeTab.value) return
    event.preventDefault()
    event.stopPropagation()
    openTabInSftp(activeTab.value, true)
    return
  }
  if ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'f') {
    if (!activeTab.value) return
    event.preventDefault()
    event.stopPropagation()
    openSearch()
    return
  }
  if (event.key === 'Escape' && searchVisible.value) {
    event.preventDefault()
    event.stopPropagation()
    closeSearch()
    return
  }
  if (event.key === 'Escape' && termContextMenu.visible) {
    event.preventDefault()
    closeTermContextMenu()
    return
  }
  const mod = event.ctrlKey || event.metaKey
  if (mod && !event.altKey && !event.shiftKey) {
    if (event.key.toLowerCase() === 's') {
      const target = event.target
      if (!(target instanceof HTMLElement && target.closest('.xterm'))) {
        event.preventDefault()
      }
      return
    }
    if (event.key === '=' || event.key === '+') {
      event.preventDefault()
      adjustFontSize(1)
      return
    }
    if (event.key === '-') {
      event.preventDefault()
      adjustFontSize(-1)
      return
    }
    if (event.key === '0') {
      event.preventDefault()
      resetFontSize()
      return
    }
    if (event.key === 'PageUp' || event.key === 'PageDown') {
      if (tabs.value.length > 1) {
        event.preventDefault()
        const idx = tabs.value.findIndex(item => item.id === activeTabID.value)
        const delta = event.key === 'PageDown' ? 1 : -1
        const next = tabs.value[(Math.max(0, idx) + delta + tabs.value.length) % tabs.value.length]
        if (next) void activateTab(next.id)
      }
      return
    }
  }
  if (mod && event.shiftKey && !event.altKey && event.key.toLowerCase() === 't') {
    event.preventDefault()
    event.stopPropagation()
    void createTab()
    return
  }
}

async function loadProfiles() {
  try {
    profiles.value = await api<Profile[]>('/api/profiles')
  } catch {
    profiles.value = []
  }
}

// A save on the launcher page broadcasts to every open page, so the sidebar
// picks up renamed, added or removed servers without the refresh button. A
// failed background refresh keeps the current list instead of blanking it.
async function syncProfilesFromLauncher() {
  const seq = ++profileSyncSeq
  try {
    const next = await api<Profile[]>('/api/profiles')
    if (seq !== profileSyncSeq || viewDisposed) return
    profiles.value = next
    if (selectedProfileID.value && !next.some(profile => profile.id === selectedProfileID.value)) {
      selectedProfileID.value = ''
    }
  } catch {
    // Leave the last known list in place; the manual refresh reports errors.
  }
}

// Manual refresh for the server sidebar: profiles can be added, renamed or
// deleted on the launcher page while this view stays mounted.
async function refreshProfiles() {
  if (refreshingProfiles.value) return
  refreshingProfiles.value = true
  try {
    await loadProfiles()
    if (selectedProfileID.value && !profiles.value.some(profile => profile.id === selectedProfileID.value)) {
      selectedProfileID.value = ''
    }
  } finally {
    window.setTimeout(() => {
      refreshingProfiles.value = false
    }, 320)
  }
}

// xterm 6 smooth-scrolls its own scrollbar on wheel input, which fights the
// alternate screen (vim, less): the viewport has nothing to scroll there, so
// the wheel is turned into cursor keys instead and never reaches xterm.
function installAltScreenWheel(term: Terminal, host: HTMLElement) {
  let accum = 0
  host.addEventListener('wheel', event => {
    if (term.buffer.active.type !== 'alternate') return
    if (host.querySelector('.xterm.enable-mouse-events')) return
    event.preventDefault()
    event.stopPropagation()
    const unit = event.deltaMode === 1 ? 1 : event.deltaMode === 2 ? term.rows : 40
    accum += (event.deltaY / unit) * (event.deltaMode === 0 ? 1 : 1)
    const steps = Math.trunc(accum)
    if (steps === 0) return
    accum -= steps
    const app = term.modes.applicationCursorKeysMode
    const key = steps < 0 ? (app ? '\x1bOA' : '\x1b[A') : (app ? '\x1bOB' : '\x1b[B')
    term.input(key.repeat(Math.min(Math.abs(steps), 10)), true)
  }, { capture: true, passive: false })
}

async function copyTextToClipboard(text: string) {
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    return
  } catch {
    // Fall back to the legacy command below when the async API is denied.
  }
  const area = document.createElement('textarea')
  area.value = text
  area.style.position = 'fixed'
  area.style.opacity = '0'
  document.body.appendChild(area)
  area.select()
  try {
    document.execCommand('copy')
  } finally {
    area.remove()
  }
}

// Ctrl+Shift+C copies and Ctrl+Shift+V pastes, as in the Go launcher; returning
// false keeps xterm from sending ^C / ^V to the shell.
function handleTerminalClipboardKey(term: Terminal, event: KeyboardEvent) {
  if (event.type !== 'keydown') return true
  if (!(event.ctrlKey || event.metaKey) || !event.shiftKey || event.altKey) return true
  const key = event.key.toLowerCase()
  if (key === 'c' || event.code === 'KeyC') {
    event.preventDefault()
    event.stopPropagation()
    void copyTextToClipboard(term.getSelection() || String(window.getSelection() || ''))
    return false
  }
  if (key === 'v' || event.code === 'KeyV') {
    event.preventDefault()
    event.stopPropagation()
    navigator.clipboard.readText().then(text => {
      if (text) term.paste(text)
    }).catch(() => undefined)
    return false
  }
  return true
}

let hardwareWebglChecked: boolean | null = null

function isHardwareWebglAvailable(): boolean {
  if (hardwareWebglChecked !== null) return hardwareWebglChecked
  if (typeof document === 'undefined') {
    hardwareWebglChecked = false
    return false
  }
  try {
    const canvas = document.createElement('canvas')
    const gl = canvas.getContext('webgl2') as WebGL2RenderingContext | null
    if (!gl) {
      hardwareWebglChecked = false
      return false
    }
    const debugInfo = gl.getExtension('WEBGL_debug_renderer_info')
    const renderer = String(
      debugInfo ? gl.getParameter(debugInfo.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER),
    ).toLowerCase()
    const isSoftware =
      renderer.includes('swiftshader') ||
      renderer.includes('microsoft basic render') ||
      renderer.includes('llvmpipe') ||
      renderer.includes('software')
    hardwareWebglChecked = !isSoftware
  } catch {
    hardwareWebglChecked = false
  }
  return hardwareWebglChecked
}

function resolveTerminalThemeBackground(host: HTMLElement): string {
  return host.closest('.lumen-window') ? '#1e1e20' : '#0b1218'
}

function attachWebglRenderer(runtime: TerminalRuntime, tab?: TerminalTab) {
  if (runtime.webglAddon || runtime.webglUnavailable || runtime.disposed) return
  if (!isHardwareWebglAvailable()) {
    runtime.webglUnavailable = true
    return
  }
  try {
    const addon = new WebglAddon()
    addon.onContextLoss(() => {
      try {
        addon.dispose()
      } catch {
        // ignore context-loss disposal errors
      }
      if (runtime.webglAddon === addon) runtime.webglAddon = null
    })
    runtime.term.loadAddon(addon)
    runtime.webglAddon = addon
    window.requestAnimationFrame(() => fitTerminal(tab ?? activeTab.value))
  } catch {
    runtime.webglUnavailable = true
  }
}

async function ensureRuntime(tab: TerminalTab) {
  const existing = runtimeFor(tab)
  if (existing) return existing
  await nextTick()
  if (viewDisposed) return null
  const host = hosts.get(tab.id)
  if (!host) return null
  const themeBg = resolveTerminalThemeBackground(host)
  const term = new Terminal({
    allowProposedApi: true,
    cursorBlink: true,
    fontFamily: displaySettings.fontFamily || DEFAULT_TERMINAL_FONT_FAMILY,
    fontSize: displaySettings.fontSize,
    lineHeight: 1.2,
    scrollback: displaySettings.scrollback,
    theme: {
      background: themeBg,
      foreground: '#d7e6ee',
      cursor: '#7dd3fc',
      cursorAccent: themeBg,
      selectionBackground: 'rgba(125, 211, 252, 0.28)',
      black: '#0f1a22',
      brightBlack: '#5a7382'
    }
  })
  const fitAddon = new FitAddon()
  term.loadAddon(fitAddon)
  const searchAddon = new SearchAddon()
  term.loadAddon(searchAddon)
  term.open(host)
  const runtime: TerminalRuntime = {
    term,
    fitAddon,
    searchAddon,
    webglAddon: null,
    webglUnavailable: false,
    sessionID: '',
    outputStop: null,
    pendingInput: '',
    inputFlushing: false,
    resizeTimer: null,
    resizeRunning: false,
    resizePending: false,
    lastCols: 0,
    lastRows: 0,
    controlBuffer: '',
    zmodemProbe: '',
    altScreen: false,
    zmodemIntercepted: false,
    sftpSessionID: '',
    sftpProfileID: '',
    sftpReleasePending: false,
    sftpGeneration: 0,
    shellGeneration: 0,
    sftpConnectPromise: null,
    sftpSyncedFiles: new Set<string>(),
    pendingCd: '',
    disposed: false
  }
  runtimes.set(tab.id, runtime)
  term.onData(data => {
    if (tab.status !== 'connected' || !runtime.sessionID) return
    runtime.pendingInput += data
    // A queued cd has to reach the shell before anything typed while the
    // session was still starting, otherwise the keys prepend the command.
    if (runtime.pendingCd) return
    void flushInput(tab)
  })
  term.onResize(() => scheduleResize(tab))
  term.buffer.onBufferChange(buffer => {
    const alt = buffer.type === 'alternate'
    runtime.altScreen = alt
    host.classList.toggle('is-alt-screen', alt)
    if (!alt) term.scrollToBottom()
  })
  installAltScreenWheel(term, host)
  term.onSelectionChange(() => {
    if (!displaySettings.copyOnSelect) return
    const selected = term.getSelection()
    if (selected) void copyTextToClipboard(selected)
  })
  term.attachCustomKeyEventHandler(event => handleTerminalClipboardKey(term, event))
  searchAddon.onDidChangeResults(result => {
    if (tab.id !== activeTabID.value) return
    searchResultCount.value = result.resultCount
    searchResultIndex.value = result.resultIndex
  })
  attachWebglRenderer(runtime, tab)
  writeNotice(tab, t('terminal.welcome'))
  fitTerminal(tab)
  return runtime
}

interface StoredTerminalTab {
  profileID: string
  resumePath?: string
  sftpOpen?: boolean
  sftpPath?: string
}

interface StoredTerminalWorkspace {
  tabs: StoredTerminalTab[]
  activeIndex: number
}

let terminalTabsHydrated = false
let terminalTabsSaveTimer: number | null = null

function persistTerminalTabs() {
  if (!terminalTabsHydrated) return
  if (terminalTabsSaveTimer !== null) {
    window.clearTimeout(terminalTabsSaveTimer)
    terminalTabsSaveTimer = null
  }
  const savedTabs: StoredTerminalTab[] = tabs.value
    .filter(tab => Boolean(tab.profileID))
    .slice(0, 20)
    .map(tab => {
      const dir = (tab.cwd || tab.resumePath || '').trim()
      const sftpPath = (tab.sftp.path || '').trim()
      return {
        profileID: tab.profileID,
        ...(dir.startsWith('/') ? { resumePath: dir } : {}),
        ...(tab.sftp.open ? { sftpOpen: true } : {}),
        ...(sftpPath && sftpPath !== '.' ? { sftpPath } : {}),
      }
    })
  const activeIdx = Math.max(0, tabs.value.findIndex(tab => tab.id === activeTabID.value))
  const payload: StoredTerminalWorkspace = {
    tabs: savedTabs,
    activeIndex: Math.min(activeIdx, Math.max(0, savedTabs.length - 1)),
  }
  try {
    localStorage.setItem(TERMINAL_TABS_KEY, JSON.stringify(payload))
  } catch {
    // ignore storage errors
  }
}

function schedulePersistTerminalTabs() {
  if (!terminalTabsHydrated) return
  if (terminalTabsSaveTimer !== null) window.clearTimeout(terminalTabsSaveTimer)
  terminalTabsSaveTimer = window.setTimeout(() => {
    terminalTabsSaveTimer = null
    persistTerminalTabs()
  }, 150)
}

function readStoredTerminalTabs(): StoredTerminalWorkspace | null {
  try {
    const raw = localStorage.getItem(TERMINAL_TABS_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<StoredTerminalWorkspace> | null
    if (!parsed || !Array.isArray(parsed.tabs)) return null
    const validProfileIDs = new Set(remoteProfiles.value.map(p => p.id))
    const restored: StoredTerminalTab[] = []
    for (const item of parsed.tabs.slice(0, 20)) {
      if (!item || typeof item.profileID !== 'string' || !validProfileIDs.has(item.profileID)) continue
      restored.push({
        profileID: item.profileID,
        resumePath: typeof item.resumePath === 'string' && item.resumePath.startsWith('/') ? item.resumePath : '',
        sftpOpen: item.sftpOpen === true,
        sftpPath: typeof item.sftpPath === 'string' ? item.sftpPath : '',
      })
    }
    if (!restored.length) return null
    const rawIdx = typeof parsed.activeIndex === 'number' && Number.isFinite(parsed.activeIndex) ? Math.floor(parsed.activeIndex) : 0
    return {
      tabs: restored,
      activeIndex: Math.max(0, Math.min(rawIdx, restored.length - 1)),
    }
  } catch {
    return null
  }
}

async function restoreTerminalTabs(): Promise<boolean> {
  const stored = readStoredTerminalTabs()
  if (!stored) return false
  for (const item of stored.tabs) {
    tabSeq += 1
    const sftp = emptySftpPanel()
    if (item.sftpOpen) sftp.open = true
    if (item.sftpPath) sftp.path = item.sftpPath
    const tab = reactive<TerminalTab>({
      id: `terminal-tab-${Date.now()}-${tabSeq}`,
      profileID: item.profileID,
      status: 'idle',
      cwd: '',
      resumePath: item.resumePath || '',
      wasConnected: false,
      x11Enabled: false,
      x11Error: '',
      uploading: false,
      uploadPercent: 0,
      hasActivity: false,
      sftp,
    })
    tabs.value.push(tab)
  }
  const active = tabs.value[stored.activeIndex] || tabs.value[0]
  if (active) {
    activeTabID.value = active.id
    if (active.profileID) {
      lastProfileID = active.profileID
      selectedProfileID.value = active.profileID
    }
    await ensureRuntime(active)
    await nextTick()
    fitTerminal(active)
  }
  return tabs.value.length > 0
}

watch(
  () => ({
    active: activeTabID.value,
    tabs: tabs.value.map(tab => ({
      id: tab.id,
      profileID: tab.profileID,
      dir: tab.cwd || tab.resumePath,
      sftpOpen: tab.sftp.open,
      sftpPath: tab.sftp.path,
    })),
  }),
  () => schedulePersistTerminalTabs(),
  { deep: true }
)

async function createTab(profileID = lastProfileID || remoteProfiles.value[0]?.id || '') {
  if (profileID) {
    lastProfileID = profileID
    persistProfile(profileID)
    selectedProfileID.value = profileID
  }
  tabSeq += 1
  const tab = reactive<TerminalTab>({
    id: `terminal-tab-${Date.now()}-${tabSeq}`,
    profileID,
    status: 'idle',
    cwd: '',
    resumePath: '',
    wasConnected: false,
    x11Enabled: false,
    x11Error: '',
    uploading: false,
    uploadPercent: 0,
    hasActivity: false,
    sftp: emptySftpPanel()
  })
  tabs.value.push(tab)
  activeTabID.value = tab.id
  tabMenu.visible = false
  await ensureRuntime(tab)
  await nextTick()
  fitTerminal(tab)
  runtimeFor(tab)?.term.focus()
  return tab
}

async function activateTab(id: string) {
  const tab = tabs.value.find(item => item.id === id)
  if (tab) tab.hasActivity = false
  if (tab?.profileID) selectedProfileID.value = tab.profileID
  if (activeTabID.value === id) return
  if (searchVisible.value) closeSearch(false)
  activeTabID.value = id
  tabMenu.visible = false
  dropActive.value = false
  await nextTick()
  if (tab && !runtimeFor(tab)) {
    await ensureRuntime(tab)
    await nextTick()
  }
  const activeRuntime = runtimeFor(activeTab.value)
  if (activeRuntime) attachWebglRenderer(activeRuntime, activeTab.value ?? undefined)
  fitTerminal(activeTab.value)
  if (tab?.sftp.open && !tab.sftp.entries.length && tab.status === 'connected' && !tab.sftp.loading) {
    void loadSftpPanel(tab, tab.sftp.path || tab.cwd || '.')
  }
  activeRuntime?.term.focus()
}

async function shutdownTab(tab: TerminalTab) {
  const runtime = runtimes.get(tab.id)
  if (!runtime) return
  await disconnect(tab, true)
  const sftpID = runtime.sftpSessionID
  runtime.sftpSessionID = ''
  runtime.sftpProfileID = ''
  if (sftpID) void disconnectSftpWhenDownloadsFinish(sftpID)
  runtime.disposed = true
  if (runtime.resizeTimer !== null) window.clearTimeout(runtime.resizeTimer)
  try {
    runtime.webglAddon?.dispose()
  } catch {
    // ignore WebGL disposal errors on torn-down view
  }
  runtime.webglAddon = null
  runtime.term.dispose()
  runtimes.delete(tab.id)
  hosts.delete(tab.id)
}

async function closeTab(id: string) {
  const index = tabs.value.findIndex(tab => tab.id === id)
  if (index < 0) return
  if (activeTabID.value === id && searchVisible.value) closeSearch(false)
  const [tab] = tabs.value.splice(index, 1)
  if (activeTabID.value === id) {
    const next = tabs.value[Math.min(index, tabs.value.length - 1)] || null
    activeTabID.value = next?.id || ''
    if (next) {
      await nextTick()
      fitTerminal(next)
      runtimeFor(next)?.term.focus()
    }
  }
  await shutdownTab(tab)
}

async function closeAllTabs() {
  if (searchVisible.value) closeSearch(false)
  const all = [...tabs.value]
  tabs.value = []
  activeTabID.value = ''
  tabMenu.visible = false
  await Promise.all(all.map(tab => shutdownTab(tab)))
}

async function duplicateTab(tab: TerminalTab) {
  const targetDir = tab.status === 'connected' ? tab.cwd : ''
  const duplicate = await createTab(tab.profileID || lastProfileID)
  if (duplicate.profileID) await connect(duplicate, targetDir)
}

function isTabDragging(tabID: string) {
  return tabDrag.active && tabDrag.tabID === tabID
}

function isTabDropTarget(tabID: string, position: 'before' | 'after') {
  return tabDrag.active && tabDrag.targetID === tabID && tabDrag.position === position
}

function startTabDrag(tabID: string, event: DragEvent) {
  if (!event.dataTransfer) return
  event.stopPropagation()
  tabDrag.active = true
  tabDrag.tabID = tabID
  tabDrag.targetID = ''
  event.dataTransfer.effectAllowed = 'move'
  event.dataTransfer.setData('text/plain', tabID)
  dropActive.value = false
}

function handleTabDragOver(tabID: string, event: DragEvent) {
  if (!tabDrag.active || tabDrag.tabID === tabID) return
  event.preventDefault()
  event.stopPropagation()
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
  tabDrag.targetID = tabID
  tabDrag.position = event.clientX < rect.left + rect.width / 2 ? 'before' : 'after'
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
}

function handleTabDragLeave(tabID: string, event: DragEvent) {
  if (!tabDrag.active || tabDrag.targetID !== tabID) return
  const current = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const related = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (current && related && current.contains(related)) return
  tabDrag.targetID = ''
}

function handleTabDrop(tabID: string) {
  if (!tabDrag.active || tabDrag.tabID === tabID) return
  const fromIndex = tabs.value.findIndex(tab => tab.id === tabDrag.tabID)
  if (fromIndex < 0) return
  const position = tabDrag.position
  const [moved] = tabs.value.splice(fromIndex, 1)
  let targetIndex = tabs.value.findIndex(tab => tab.id === tabID)
  if (targetIndex < 0) {
    tabs.value.push(moved)
  } else {
    if (position === 'after') targetIndex += 1
    tabs.value.splice(targetIndex, 0, moved)
  }
  finishTabDrag()
}

function finishTabDrag() {
  tabDrag.active = false
  tabDrag.tabID = ''
  tabDrag.targetID = ''
}

function openTabMenu(tab: TerminalTab, event: MouseEvent) {
  const menuWidth = 190
  const menuHeight = 168
  closeProfileMenu()
  tabMenu.tabID = tab.id
  tabMenu.x = Math.min(event.clientX, Math.max(8, window.innerWidth - menuWidth - 8))
  tabMenu.y = Math.min(event.clientY, Math.max(8, window.innerHeight - menuHeight - 8))
  tabMenu.visible = true
}

function runTabAction(action: TabAction) {
  const tab = tabs.value.find(item => item.id === tabMenu.tabID) || null
  tabMenu.visible = false
  if (action === 'duplicate') {
    if (tab) void duplicateTab(tab)
    return
  }
  if (action === 'sftp') {
    if (tab) openTabInSftp(tab)
    return
  }
  if (action === 'close') {
    if (tab) void closeTab(tab.id)
    return
  }
  void closeAllTabs()
}

function handleTabMenuDismiss(event: Event) {
  if (!tabMenu.visible) return
  if (event instanceof MouseEvent && event.button === 2) return
  tabMenu.visible = false
}

function handleTabMenuKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') tabMenu.visible = false
}

function openProfileMenu(profile: Profile, event: MouseEvent) {
  const menuWidth = 190
  const menuHeight = 56
  selectProfile(profile)
  tabMenu.visible = false
  profileMenu.profileID = profile.id
  profileMenu.x = Math.min(event.clientX, Math.max(8, window.innerWidth - menuWidth - 8))
  profileMenu.y = Math.min(event.clientY, Math.max(8, window.innerHeight - menuHeight - 8))
  profileMenu.visible = true
}

function closeProfileMenu() {
  closeSftpContextMenu()
  if (!profileMenu.visible) return
  profileMenu.visible = false
  profileMenu.profileID = ''
}

function handleProfileMenuDismiss(event: Event) {
  if (!profileMenu.visible) return
  if (event instanceof MouseEvent && event.button === 2) return
  const target = event.target
  if (target instanceof HTMLElement && target.closest('.profile-context-menu')) return
  closeProfileMenu()
}

function handleProfileMenuKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') closeProfileMenu()
}

function openProfileInSftp(profile: Profile, path = '', forceNew = false) {
  if (!profile.id || profile.kind === 'local') return
  const name = (profile.name || profile.ssh_host || '').trim()
  const targetPath = path.trim()
  if (window.parent && window.parent !== window) {
    window.parent.postMessage({ type: 'chemssh-launcher:open-sftp', profile: profile.id, name, path: targetPath, forceNew }, window.location.origin)
    return
  }
  const params = new URLSearchParams({ profile: profile.id })
  if (name) params.set('name', name)
  if (targetPath) params.set('path', targetPath)
  window.open(`/sftp?${params.toString()}`, '_blank')
}

// The server sidebar knows nothing about a terminal, so it opens the remote
// home directory. A terminal tab hands its tracked working directory over so
// the SFTP tab lands in exactly the directory the shell is sitting in.
// `forceNew` keeps the Ctrl+Alt+F shortcut additive: it appends a tab even
// when one already shows that directory, instead of focusing the existing one.
function openTabInSftp(tab: TerminalTab, forceNew = false) {
  const profile = profiles.value.find(item => item.id === tab.profileID)
  if (!profile) return
  openProfileInSftp(profile, tab.status === 'connected' ? tab.cwd : '', forceNew)
}

function openMenuProfileInSftp() {
  const profile = menuProfile.value
  closeProfileMenu()
  if (profile) openProfileInSftp(profile)
}

async function openShell(tab: TerminalTab, isCurrent: () => boolean) {
  const size = terminalSize(tab)
  const payload = { profile_id: tab.profileID, cols: size.cols, rows: size.rows }
  let opened: ShellOpenResponse
  try {
    opened = await postJSON<ShellOpenResponse>('/api/session/shell/open', payload)
  } catch (error) {
    const hostKey = hostKeyFromError(error)
    if (!hostKey || !isCurrent()) throw error
    const trust = await confirmHostKey(hostKey)
    if (!isCurrent()) throw new Error(t('terminal.connectFirst'))
    opened = await postJSON<ShellOpenResponse>('/api/session/shell/open', { ...payload, ...trust })
  }
  return { id: opened.id, proxyError: opened.proxy_error || '', x11Enabled: opened.x11_enabled === true, x11Error: opened.x11_error || '', ...size }
}

async function connectSftp(tab: TerminalTab) {
  const runtime = runtimeFor(tab)
  const shellID = runtime?.sessionID
  const profileID = tab.profileID
  if (viewDisposed || !runtime || !shellID || tab.status !== 'connected') {
    throw new Error(t('terminal.connectFirst'))
  }
  if (runtime.sftpSessionID && runtime.sftpProfileID === profileID) return runtime.sftpSessionID
  const current = runtime.sftpConnectPromise
  if (current?.profileID === profileID && current.shellID === shellID) return current.promise
  // Invalidate all previous dials before yielding; an obsolete, successful
  // response must close the channel rather than associate it with this tab.
  void disconnectSftp(tab)
  const generation = runtime.sftpGeneration
  const isCurrent = () => !viewDisposed && runtimeFor(tab) === runtime &&
    tab.profileID === profileID && runtime.sessionID === shellID &&
    runtime.sftpGeneration === generation && tab.status === 'connected'
  const pending = (async () => {
    const payload = { id: profileID, terminal_session_id: shellID }
    let session: { id: string }
    try {
      session = await postJSON<{ id: string }>('/api/sftp/connect', payload)
    } catch (error) {
      const hostKey = hostKeyFromError(error)
      if (!hostKey || !isCurrent()) throw error
      const trust = await confirmHostKey(hostKey)
      if (!isCurrent()) throw new Error(t('terminal.connectFirst'))
      session = await postJSON<{ id: string }>('/api/sftp/connect', { ...payload, ...trust })
    }
    if (!isCurrent()) {
      await postJSON('/api/sftp/disconnect', { session: session.id }).catch(() => undefined)
      throw new Error(t('terminal.connectFirst'))
    }
    runtime.sftpSessionID = session.id
    runtime.sftpProfileID = profileID
    runtime.sftpReleasePending = false
    return session.id
  })()
  runtime.sftpConnectPromise = { profileID, shellID, promise: pending }
  return trackTerminalOpening(pending).finally(() => {
    if (runtime.sftpConnectPromise?.promise === pending) runtime.sftpConnectPromise = null
  })
}

function disconnectSftp(tab: TerminalTab): Promise<unknown> {
  const runtime = runtimeFor(tab)
  if (!runtime) return Promise.resolve()
  const id = runtime.sftpSessionID
  runtime.sftpGeneration += 1
  runtime.sftpConnectPromise = null
  runtime.sftpSessionID = ''
  runtime.sftpProfileID = ''
  runtime.sftpSyncedFiles.clear()
  return id ? disconnectSftpWhenDownloadsFinish(id) : Promise.resolve()
}

function disconnectSftpWhenDownloadsFinish(id: string) {
  return trackTerminalOpening(nativeDownloads.waitForSession(id).then(() => postJSON('/api/sftp/disconnect', { session: id })).catch(() => undefined))
}

function releaseSftpIfIdle(tab: TerminalTab) {
  const runtime = runtimeFor(tab)
  // Locally opened files are watched through this channel; dropping it would
  // silently stop uploading their edits, so it lives until the tab closes.
  if (runtime && runtime.sftpSyncedFiles.size > 0) return
  if (tab.uploading) {
    if (runtime) runtime.sftpReleasePending = true
    return
  }
  void disconnectSftp(tab)
}

function uploadForm(form: FormData, onProgress?: (loaded: number) => void) {
  if (isTauriRuntime()) {
    return uploadFormViaTauri(form, loaded => onProgress?.(loaded))
  }
  return new Promise<void>((resolve, reject) => {
    const xhr = new XMLHttpRequest()
    xhr.open('POST', '/api/sftp/upload')
    withLauncherToken().forEach((value, key) => xhr.setRequestHeader(key, value))
    if (onProgress) {
      xhr.upload.onprogress = event => {
        if (event.lengthComputable) onProgress(event.loaded)
      }
    }
    xhr.onload = () => {
      let message = ''
      try {
        message = (JSON.parse(xhr.responseText || '{}') as { error?: string }).error || ''
      } catch {
        // Non-JSON error bodies fall back to the status code below.
      }
      if (xhr.status >= 200 && xhr.status < 300) resolve()
      else reject(new Error(message || `HTTP ${xhr.status}`))
    }
    xhr.onerror = () => reject(new Error(t('terminal.uploadFailed')))
    xhr.send(form)
  })
}

async function resolveUploadDir(tab: TerminalTab, target?: string | null) {
  if (target != null) {
    if (isTerminalDirectory(target)) return target
    throw new Error(t('terminal.uploadDirectoryUnknown'))
  }
  const runtime = runtimeFor(tab)
  const shellID = runtime?.sessionID
  if (!shellID) throw new Error(t('terminal.connectFirst'))
  const path = await terminalUploadDirectory(tab.cwd, () => api<{ path?: string }>(
    `/api/session/shell/cwd?id=${encodeURIComponent(shellID)}`
  ), t('terminal.uploadDirectoryUnknown'))
  // A reconnect must not upload a stale drop through the replacement session.
  if (runtimeFor(tab) !== runtime || runtime.sessionID !== shellID || tab.status !== 'connected') {
    throw new Error(t('terminal.connectFirst'))
  }
  setCurrentDir(tab, path)
  return path
}

async function resolveUploadConflicts(sessionID: string, targetDir: string, entries: UploadEntry[]) {
  // An unreadable destination is not proof of absence. Fail closed rather
  // than sending uploads without checking whether the files exist.
  const list = (path: string) => api<{ entries: FileEntry[] }>(
    `/api/sftp/list?session=${encodeURIComponent(sessionID)}&path=${encodeURIComponent(path)}`
  )
  const rootEntries = (await list(targetDir)).entries
  const existing = await snapshotUploadFileConflicts(entries.map(entry => entry.relativePath), rootEntries,
    async path => (await list(joinPath(targetDir, path, 'remote'))).entries)
  if (!existing.size) return entries.map(entry => ({ entry, overwrite: false }))
  const conflicts = [...existing]
  const names = conflicts.slice(0, 5).join(', ') + (conflicts.length > 5 ? ` … (${conflicts.length})` : '')
  try {
    await ElMessageBox.confirm(
      t('terminal.overwriteBody', { dir: targetDir, names }),
      t('terminal.overwriteTitle'),
      {
        type: 'warning',
        confirmButtonText: t('terminal.overwrite'),
        cancelButtonText: t('terminal.skipExisting'),
        distinguishCancelAndClose: true
      }
    )
    return entries.map(entry => ({ entry, overwrite: existing.has(entry.relativePath) }))
  } catch (action) {
    if (action !== 'cancel') throw action
    const kept = entries.filter(entry => !existing.has(entry.relativePath))
    if (!kept.length) ElMessage.info(t('terminal.uploadSkippedAll'))
    return kept.map(entry => ({ entry, overwrite: false }))
  }
}

async function uploadEntriesToDir(tab: TerminalTab, entries: UploadEntry[], target: string | null) {
  if (tab.uploading) {
    ElMessage.info(t('terminal.uploadBusy'))
    return
  }
  const runtime = runtimeFor(tab)
  if (!runtime) return
  const shellID = runtime.sessionID
  tab.uploading = true
  tab.uploadPercent = 0
  runtime.sftpReleasePending = false
  try {
    const normalized = normalizeUploadEntries(entries)
    if (normalized.collisions.length > 0) {
      ElMessage.error(t('sftp.uploadPathCollision', { name: normalized.collisions[0] }))
      return
    }
    if (normalized.invalidCount > 0) {
      ElMessage.warning(t('terminal.unsafePathsSkipped', { count: normalized.invalidCount }))
    }
    if (normalized.renamedCount > 0) {
      ElMessage.info(t('terminal.pathsNormalized', { count: normalized.renamedCount }))
    }
    if (!normalized.entries.length) {
      ElMessage.warning(t('terminal.noDroppedFiles'))
      return
    }
    const targetDir = await resolveUploadDir(tab, target)
    const sessionID = await connectSftp(tab)
    const accepted = await resolveUploadConflicts(sessionID, targetDir, normalized.entries)
    if (!accepted.length) return
    if (runtimeFor(tab) !== runtime || runtime.sessionID !== shellID || tab.status !== 'connected') {
      throw new Error(t('terminal.connectFirst'))
    }
    ElMessage.info(t('terminal.uploadStarted', { count: accepted.length, dir: targetDir }))
    const totalBytes = accepted.reduce((sum, { entry }) => sum + entry.file.size, 0) || 1
    let sentBytes = 0
    let uploadedCount = 0
    for (const { entry, overwrite } of accepted) {
      if (runtimeFor(tab) !== runtime || runtime.sessionID !== shellID || runtime.sftpSessionID !== sessionID) {
        throw new Error(t('terminal.connectFirst'))
      }
      const form = new FormData()
      form.append('session', sessionID)
      form.append('path', targetDir)
      form.append('relative_path', entry.relativePath)
      if (overwrite) authorizeUploadOverwrite(form, joinPath(targetDir, entry.relativePath, 'remote'))
      form.append('file', entry.file)
      const entryStart = sentBytes
      await uploadForm(form, loaded => {
        const done = Math.min(entryStart + loaded, totalBytes)
        tab.uploadPercent = Math.floor((done / totalBytes) * 100)
      })
      sentBytes = entryStart + entry.file.size
      tab.uploadPercent = Math.floor((sentBytes / totalBytes) * 100)
      uploadedCount += 1
    }
    ElMessage.success(t('terminal.uploadDone', { count: uploadedCount, dir: targetDir }))
  } catch (error) {
    if (error === 'cancel' || error === 'close') return
    if (!runtimeFor(tab)) return
    ElMessage.error(`${t('terminal.uploadFailed')}: ${errorMessage(error)}`)
  } finally {
    tab.uploading = false
    tab.uploadPercent = 0
    const live = runtimeFor(tab)
    // A release requested while uploading is honored here: either the shell
    // disconnected or the sidebar browser was collapsed mid-transfer.
    if (live?.sftpReleasePending && (tab.status !== 'connected' || !tab.sftp.open)) {
      live.sftpReleasePending = false
      await disconnectSftp(tab)
    }
  }
}

async function uploadDroppedFiles(tab: TerminalTab, event: DragEvent) {
  try {
    // Capture both the owning shell and its directory before directory traversal
    // or SFTP connection setup yields to another tab or a later `cd`.
    const shellID = runtimeFor(tab)?.sessionID
    const [entries, targetDir] = await Promise.all([
      collectDropUploadEntries(event),
      resolveUploadDir(tab)
    ])
    if (tab.status !== 'connected' || runtimeFor(tab)?.sessionID !== shellID) {
      throw new Error(t('terminal.connectFirst'))
    }
    await uploadEntriesToDir(tab, entries, targetDir)
  } catch (error) {
    if (error === 'cancel' || error === 'close') return
    if (!runtimeFor(tab)) return
    ElMessage.error(`${t('terminal.uploadFailed')}: ${errorMessage(error)}`)
  }
}

function pickTransferFiles() {
  return new Promise<File[]>(resolve => {
    const input = document.createElement('input')
    input.type = 'file'
    input.multiple = true
    input.style.position = 'fixed'
    input.style.left = '-9999px'
    input.style.top = '-9999px'
    let settled = false
    const finish = (files: File[]) => {
      if (settled) return
      settled = true
      window.removeEventListener('focus', handleFocus)
      input.remove()
      resolve(files)
    }
    const handleFocus = () => {
      window.setTimeout(() => {
        if (!settled && (!input.files || input.files.length === 0)) finish([])
      }, 350)
    }
    input.addEventListener('change', () => finish(Array.from(input.files ?? [])))
    input.addEventListener('cancel', () => finish([]))
    window.addEventListener('focus', handleFocus)
    document.body.appendChild(input)
    input.click()
  })
}

type ShellTransfer = {
  direction: 'upload' | 'download'
  cwd: string
  argv: string[]
}

function decodeMarkerField(value: string) {
  if (!value) return ''
  try {
    const padded = value + '='.repeat((4 - (value.length % 4)) % 4)
    const binary = atob(padded)
    const bytes = Uint8Array.from(binary, char => char.charCodeAt(0))
    return new TextDecoder().decode(bytes)
  } catch {
    return ''
  }
}

function parseTransferMarker(raw: string): ShellTransfer | null {
  const parts = raw.split('|')
  if (parts[0] !== 'v1' || (parts[1] !== 'upload' && parts[1] !== 'download')) return null
  return {
    direction: parts[1] === 'upload' ? 'upload' : 'download',
    cwd: decodeMarkerField(parts[2] || ''),
    argv: parts.slice(3).map(decodeMarkerField)
  }
}

function handleTransferMarker(tab: TerminalTab, raw: string) {
  const transfer = parseTransferMarker(raw)
  if (!transfer) return
  if (transfer.direction === 'upload') {
    void pickAndUploadFromShell(tab, transfer.cwd)
    return
  }
  void downloadFromShell(tab, transfer.cwd, transfer.argv)
}

async function pickAndUploadManually() {
  const tab = activeTab.value
  if (!tab || tab.status !== 'connected') {
    ElMessage.warning(t('terminal.connectFirst'))
    return
  }
  if (tab.uploading) {
    ElMessage.info(t('terminal.uploadBusy'))
    return
  }
  const shellID = runtimeFor(tab)?.sessionID
  const files = await pickTransferFiles()
  if (!shellID || tab.status !== 'connected' || runtimeFor(tab)?.sessionID !== shellID) return
  if (!files.length) {
    ElMessage.info(t('terminal.transferCancelled'))
    return
  }
  await uploadEntriesToDir(tab, filesToUploadEntries(files), null)
}

async function pickAndUploadFromShell(tab: TerminalTab, cwd: string) {
  if (tab.uploading) {
    ElMessage.info(t('terminal.uploadBusy'))
    return
  }
  const shellID = runtimeFor(tab)?.sessionID
  const files = await pickTransferFiles()
  if (!shellID || tab.status !== 'connected' || runtimeFor(tab)?.sessionID !== shellID) return
  if (!files.length) {
    ElMessage.info(t('terminal.transferCancelled'))
    return
  }
  await uploadEntriesToDir(tab, filesToUploadEntries(files), cwd || null)
}

function downloadPathsFromArgv(cwd: string, argv: string[]) {
  const candidates: string[] = []
  let skipNext = false
  let endOptions = false
  for (const raw of argv) {
    const arg = raw.replace(/[\r\n]+$/, '')
    if (!arg) continue
    if (endOptions) {
      candidates.push(arg)
      continue
    }
    if (skipNext) {
      skipNext = false
      continue
    }
    if (arg === '--') {
      endOptions = true
      continue
    }
    if (arg === '-i' || arg === '--input-command') {
      skipNext = true
      continue
    }
    if (arg.startsWith('-')) continue
    candidates.push(arg)
  }
  return candidates.map(path => {
    if (path.startsWith('/')) return path
    if (!cwd || cwd === '.') return path
    return `${cwd.replace(/\/+$/, '')}/${path.replace(/^\/+/, '')}`
  })
}

async function queueTerminalDownloads(tab: TerminalTab, sources: readonly TauriDownloadSource[]) {
  const targets = await pickTauriDownloadTargets(sources)
  if (!targets) return
  const sessionId = await connectSftp(tab)
  const runtime = runtimeFor(tab)
  if (!runtime || runtime.disposed || runtime.sftpSessionID !== sessionId) return
  notifyDownloadBatch(nativeDownloads.enqueue({ sessionId, sourceName: tabTitle(tab), sources, targets }), targets)
}

async function downloadFromShell(tab: TerminalTab, cwd: string, argv: string[]) {
  const paths = downloadPathsFromArgv(cwd, argv)
  if (!paths.length) {
    ElMessage.warning(t('terminal.transferNoFiles'))
    return
  }
  try {
    if (isTauriRuntime()) {
      await queueTerminalDownloads(tab, paths.map(path => ({ path })))
      return
    }
    const sessionID = await connectSftp(tab)
    for (const remotePath of paths) {
      const res = await fetch(
        `/api/sftp/download?session=${encodeURIComponent(sessionID)}&path=${encodeURIComponent(remotePath)}`,
        { headers: withLauncherToken() }
      )
      if (!res.ok) throw new Error(await responseError(res))
      const blob = await res.blob()
      const url = URL.createObjectURL(blob)
      const link = document.createElement('a')
      link.href = url
      link.download = remotePath.split('/').filter(Boolean).pop() || 'download'
      document.body.appendChild(link)
      link.click()
      link.remove()
      window.setTimeout(() => URL.revokeObjectURL(url), 1000)
      if (paths.length > 1) await new Promise<void>(resolve => window.setTimeout(resolve, 300))
    }
    ElMessage.success(t('terminal.transferDownloadStarted', { count: paths.length }))
  } catch (error) {
    ElMessage.error(`${t('terminal.transferFailed')}: ${errorMessage(error)}`)
  }
}

function sendTrackedInput(tab: TerminalTab, data: string) {
  const runtime = runtimeFor(tab)
  if (!runtime?.sessionID) return
  appEvents.sendTerminalInput(runtime.sessionID, data)
}

async function sendRawInput(tab: TerminalTab, data: string) {
  sendTrackedInput(tab, data)
}

function quoteShellPath(path: string) {
  return `'${path.replace(/'/g, `'\\''`)}'`
}

async function interceptNativeZmodem(tab: TerminalTab, signature: string) {
  await sendRawInput(tab, '\x03').catch(() => undefined)
  if (signature.includes('rz waiting')) {
    ElMessage.warning(t('terminal.nativeRzIntercepted'))
    window.setTimeout(() => {
      void pickAndUploadFromShell(tab, tab.cwd)
    }, 400)
    return
  }
  ElMessage.warning(t('terminal.nativeSzIntercepted'))
}

function handleFileDragEnter(event: DragEvent) {
  if (sidebarNativeDragActive.value || sidebarDragPayload.value || !hasFileDrag(event)) return
  event.preventDefault()
  dropActive.value = true
}

function handleFileDragOver(event: DragEvent) {
  if (sidebarNativeDragActive.value || sidebarDragPayload.value || !hasFileDrag(event)) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy'
  dropActive.value = true
}

function handleFileDragLeave(event: DragEvent) {
  if (!dropActive.value) return
  const target = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const related = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (target && related && target.contains(related)) return
  dropActive.value = false
}

async function handleFileDrop(event: DragEvent) {
  if (sidebarNativeDragActive.value || sidebarDragPayload.value || !hasFileDrag(event)) return
  event.preventDefault()
  dropActive.value = false
  const tab = activeTab.value
  if (!tab || tab.status !== 'connected') {
    ElMessage.warning(t('terminal.connectFirst'))
    return
  }
  if (tab.uploading) {
    ElMessage.info(t('terminal.uploadBusy'))
    return
  }
  await uploadDroppedFiles(tab, event)
}

async function connect(tab: TerminalTab, cdPath = '', options: { resume?: boolean } = {}) {
  const canDial = () => !viewDisposed && tab.status !== 'connecting' && tab.status !== 'connected'
  if (!canDial()) return
  if (!tab.profileID) {
    ElMessage.warning(t('terminal.selectProfile'))
    return
  }
  const runtime = await ensureRuntime(tab)
  if (!runtime || !canDial()) return
  const generation = ++runtime.shellGeneration
  const profileID = tab.profileID
  const isCurrent = () => !viewDisposed && runtimeFor(tab) === runtime &&
    runtime.shellGeneration === generation && tab.profileID === profileID && tab.status === 'connecting'
  const profile = profiles.value.find(item => item.id === tab.profileID)
  const label = profile?.name || profile?.ssh_host || ''
  const resume = options.resume === true
  tab.status = 'connecting'
  tab.x11Enabled = false
  tab.x11Error = ''
  resetStreamState(tab)
  resetSftpPanelData(tab)
  if (resume) {
    // Reconnect keeps the scrollback: seeing what the session printed before
    // it dropped is the whole point.
    prepareResumeTerminal(runtime.term, () => {
      writeNotice(tab, t('terminal.reconnectingProfile', { name: label }), false)
    })
  } else {
    runtime.term.reset()
    writeNotice(tab, t('terminal.connectingProfile', { name: label }))
  }
  await nextTick()
  fitTerminal(tab)
  try {
    if (!isCurrent()) return
    const opened = await trackTerminalOpening(openShell(tab, isCurrent).then(async result => {
      if (isCurrent()) return result
      await postJSON('/api/session/shell/close', { id: result.id }).catch(() => undefined)
      return null
    }))
    if (!opened) return
    if (!isCurrent()) {
      await postJSON('/api/session/shell/close', { id: opened.id }).catch(() => undefined)
      return
    }
    runtime.sessionID = opened.id
    tab.status = 'connected'
    tab.wasConnected = true
    tab.x11Enabled = opened.x11Enabled
    tab.x11Error = opened.x11Error
    void nextTick().then(() => fitTerminal(tab))
    if (opened.x11Error) writeNotice(tab, t('terminal.x11Degraded', { error: opened.x11Error }))
    else if (opened.x11Enabled) writeNotice(tab, t('terminal.x11Ready'))
    if (opened.proxyError) writeNotice(tab, t('terminal.proxyDegraded', { error: opened.proxyError }))
    runtime.lastCols = opened.cols
    runtime.lastRows = opened.rows
    if (cdPath.startsWith('/')) {
      tab.cwd = cdPath
      runtime.pendingCd = cdPath
    }
    void sendResize(tab)
    attachTerminalOutput(tab, opened.id)
    if (tab.sftp.open) void loadSftpPanel(tab, tab.cwd || tab.sftp.path || '.')
    runtime.term.focus()
  } catch (error) {
    if (!isCurrent()) return
    if (error === 'cancel' || error === 'close') {
      tab.status = 'idle'
      writeNotice(tab, t('terminal.hostKeyCancelled'))
      return
    }
    tab.status = 'error'
    writeNotice(tab, `${t('terminal.connectFailed')}: ${errorMessage(error)}`)
  }
}

function handleSessionEnded(tab: TerminalTab, id: string, autoReconnectOnWake: boolean) {
  const runtime = runtimeFor(tab)
  if (!runtime || runtime.disposed || tab.status !== 'connected' || runtime.sessionID !== id) return
  tab.status = 'idle'
  runtime.sessionID = ''
  runtime.pendingInput = ''
  runtime.outputStop?.()
  runtime.outputStop = null
  resetStreamState(tab)
  resetSftpPanelData(tab)
  writeNotice(tab, t('terminal.sessionEnded'))
  void disconnectSftp(tab)
  if (autoReconnectOnWake && tab.wasConnected && navigator.onLine !== false) {
    window.setTimeout(() => {
      if (!viewDisposed && !runtime.disposed && tab.status === 'idle') {
        void reconnect(tab)
      }
    }, 600)
  }
}

// The desktop uses a binary output socket with IPC replay. Browser mode uses
// the multiplexed app events channel.
function attachTerminalOutput(tab: TerminalTab, id: string) {
  const runtime = runtimeFor(tab)
  if (!runtime) return
  runtime.outputStop?.()
  let sentCd = false
  let decoder = new TextDecoder()
  runtime.outputStop = appEvents.watchTerminal(id, {
    onData: bytes => {
      if (!sentCd) {
        sentCd = true
        if (runtime.pendingCd) {
          const dir = runtime.pendingCd
          runtime.pendingCd = ''
          runtime.pendingInput = `cd ${quoteShellPath(dir)}\r${runtime.pendingInput}`
          void flushInput(tab)
        }
      }
      consumeTerminalOutput(tab, decoder.decode(bytes, { stream: true }))
    },
    onGap: () => {
      decoder = new TextDecoder()
      runtime.controlBuffer = ''
      writeNotice(tab, t('terminal.outputGap'))
    },
    onExit: () => {
      const recentWake = Date.now() - lastWakeDetectedAt < 15000
      handleSessionEnded(tab, id, recentWake)
    }
  })
}

async function disconnect(tab: TerminalTab, quiet: boolean) {
  const runtime = runtimeFor(tab)
  if (!runtime) return
  const id = runtime.sessionID
  runtime.shellGeneration += 1
  const sftpClose = disconnectSftp(tab)
  runtime.sessionID = ''
  runtime.pendingCd = ''
  tab.status = 'idle'
  runtime.pendingInput = ''
  dropActive.value = false
  resetStreamState(tab)
  resetSftpPanelData(tab)
  if (runtime.resizeTimer !== null) {
    window.clearTimeout(runtime.resizeTimer)
    runtime.resizeTimer = null
  }
  if (runtime.outputStop) {
    runtime.outputStop()
    runtime.outputStop = null
  }
  if (id) {
    await postJSON('/api/session/shell/close', { id }).catch(() => undefined)
  }
  // Keep native downloads running on normal disconnect; iframe shutdown
  // separately waits for the recorded cleanup.
  void sftpClose
  if (!quiet) writeNotice(tab, t('terminal.disconnected'))
}

function disconnectActiveTab() {
  if (activeTab.value) void disconnect(activeTab.value, false)
}

// Reuses the same tab, terminal buffer and scrollback: the dropped session is
// replaced by a fresh SSH shell that continues in the last known directory.
async function reconnect(tab: TerminalTab) {
  if (tab.status === 'connecting' || tab.status === 'connected') return
  const dir = (tab.resumePath || tab.cwd).trim()
  await connect(tab, dir.startsWith('/') ? dir : '', { resume: tab.wasConnected })
}

function reconnectActiveTab() {
  if (activeTab.value) void reconnect(activeTab.value)
}

function clearActiveTab() {
  const tab = activeTab.value
  if (!tab) return
  const runtime = runtimeFor(tab)
  runtime?.searchAddon.clearDecorations()
  runtime?.term.clear()
  searchResultCount.value = 0
  searchResultIndex.value = -1
}

function activateCurrentTerminal() {
  if (activeTab.value) runtimeFor(activeTab.value)?.term.focus()
}

async function flushInput(tab: TerminalTab) {
  const runtime = runtimeFor(tab)
  if (!runtime || runtime.inputFlushing) return
  runtime.inputFlushing = true
  try {
    while (runtime.pendingInput && runtime.sessionID) {
      const chunk = runtime.pendingInput
      runtime.pendingInput = ''
      sendTrackedInput(tab, chunk)
    }
  } finally {
    runtime.inputFlushing = false
  }
}

async function sendResize(tab: TerminalTab) {
  const runtime = runtimeFor(tab)
  if (!runtime || tab.status !== 'connected' || !runtime.sessionID) return
  if (runtime.resizeRunning) {
    runtime.resizePending = true
    return
  }
  runtime.resizeRunning = true
  try {
    for (;;) {
      runtime.resizePending = false
      const id = runtime.sessionID
      const { cols, rows } = terminalSize(tab)
      if (cols === runtime.lastCols && rows === runtime.lastRows) return
      // Coalesce into one in-flight request so an older response can never
      // land after a newer size and leave the PTY stale.
      const ok = await postJSON('/api/session/shell/resize', { id, cols, rows })
        .then(() => true)
        .catch(() => false)
      if (!ok || runtime.sessionID !== id) return
      runtime.lastCols = cols
      runtime.lastRows = rows
      if (!runtime.resizePending) return
    }
  } finally {
    runtime.resizeRunning = false
    if (runtime.resizePending) void sendResize(tab)
  }
}

function scheduleResize(tab: TerminalTab) {
  const runtime = runtimeFor(tab)
  if (!runtime) return
  if (runtime.resizeTimer !== null) window.clearTimeout(runtime.resizeTimer)
  runtime.resizeTimer = window.setTimeout(() => {
    runtime.resizeTimer = null
    void sendResize(tab)
  }, 150)
}

watch(() => props.active, async active => {
  if (!active) return
  await loadProfiles()
  await nextTick()
  const activeRuntime = runtimeFor(activeTab.value)
  if (activeRuntime) attachWebglRenderer(activeRuntime, activeTab.value ?? undefined)
  fitTerminal(activeTab.value)
  activateCurrentTerminal()
})

const WAKE_CLOCK_POLL_MS = 3000
const WAKE_CLOCK_JUMP_MS = 12000
const WAKE_HIDDEN_THRESHOLD_MS = 10000
const WAKE_PROBE_COOLDOWN_MS = 4000
let wakeClockTimer: number | undefined
let lastWakeClockAt = Date.now()
let hiddenAt = 0
let lastWakeProbeAt = 0
let lastWakeDetectedAt = 0
let wakeProbeInFlight = false

async function probeConnectedTerminalsOnWake(autoReconnect: boolean) {
  if (viewDisposed || !isTauriRuntime() || wakeProbeInFlight) return
  const now = Date.now()
  if (now - lastWakeProbeAt < WAKE_PROBE_COOLDOWN_MS) return

  const connected: Array<{ tab: TerminalTab; id: string }> = []
  for (const tab of tabs.value) {
    if (tab.status !== 'connected') continue
    const id = runtimeFor(tab)?.sessionID
    if (id) connected.push({ tab, id })
  }
  if (!connected.length) return

  lastWakeProbeAt = now
  wakeProbeInFlight = true
  try {
    const deadIds = new Set(await probeTauriTerminalSessions(connected.map(item => item.id)))
    if (viewDisposed || deadIds.size === 0) return
    for (const { tab, id } of connected) {
      if (deadIds.has(id)) {
        handleSessionEnded(tab, id, autoReconnect)
      }
    }
  } catch {
    // Ignore transient probe errors.
  } finally {
    wakeProbeInFlight = false
  }
}

function handleTerminalVisibilityChange() {
  if (document.hidden) {
    hiddenAt = Date.now()
    return
  }
  const hiddenMs = hiddenAt > 0 ? Date.now() - hiddenAt : 0
  hiddenAt = 0
  if (hiddenMs >= WAKE_HIDDEN_THRESHOLD_MS) {
    lastWakeDetectedAt = Date.now()
    void probeConnectedTerminalsOnWake(true)
  }
}

function handleNetworkOnline() {
  lastWakeDetectedAt = Date.now()
  void probeConnectedTerminalsOnWake(true)
}

onMounted(async () => {
  window.addEventListener('message', handleHostMessage)
  const params = new URLSearchParams(window.location.search)
  const initialProfile = params.get('profile') || ''
  if (initialProfile) {
    lastProfileID = initialProfile
    persistProfile(initialProfile)
  }
  await loadDisplaySettings()
  await loadProfiles()
  if (viewDisposed) return
  const restored = await restoreTerminalTabs()
  if (viewDisposed) return
  if (!restored) {
    await createTab(initialProfile || lastProfileID || remoteProfiles.value[0]?.id || '')
  }
  terminalTabsHydrated = true
  persistTerminalTabs()
  if (stageRef.value) {
    resizeObserver = new ResizeObserver(() => scheduleFitActiveTerminal())
    resizeObserver.observe(stageRef.value)
  }
  document.addEventListener('click', handleTabMenuDismiss)
  window.addEventListener('keydown', handleTabMenuKeydown)
  window.addEventListener('scroll', handleTabMenuDismiss, true)
  document.addEventListener('click', handleProfileMenuDismiss)
  window.addEventListener('keydown', handleProfileMenuKeydown)
  window.addEventListener('scroll', handleProfileMenuDismiss, true)
  document.addEventListener('pointerdown', handleSftpMenuDismiss, true)
  document.addEventListener('click', handleTermMenuDismiss)
  window.addEventListener('keydown', handleSftpMenuKeydown)
  window.addEventListener('scroll', handleSftpMenuScroll, true)
  window.addEventListener('blur', closeSftpContextMenu)
  window.addEventListener('keydown', handleTerminalShortcut, true)
  if (window.parent && window.parent !== window) {
    window.parent.postMessage({ type: 'chemssh-terminal:ready' }, window.location.origin)
  }
  unsubscribeProfileEvents = onProfilesChanged(() => {
    void syncProfilesFromLauncher()
  })
  nativeSidebarDragSupported.value = nativeDragHost() !== null
  unsubscribeSftpNativeDragJobs = subscribeNativeDragJobs(jobs => {
    sftpNativeDragJobs.value = jobs
  })
  openSyncPollTimer = window.setInterval(() => {
    void pollOpenSyncEvents()
  }, OPEN_SYNC_POLL_INTERVAL)
  lastWakeClockAt = Date.now()
  wakeClockTimer = window.setInterval(() => {
    const now = Date.now()
    const elapsed = now - lastWakeClockAt
    lastWakeClockAt = now
    if (elapsed >= WAKE_CLOCK_JUMP_MS) {
      lastWakeDetectedAt = now
      void probeConnectedTerminalsOnWake(true)
    }
  }, WAKE_CLOCK_POLL_MS)
  document.addEventListener('visibilitychange', handleTerminalVisibilityChange)
  window.addEventListener('online', handleNetworkOnline)
  window.addEventListener('beforeunload', persistTerminalTabs)
  activateCurrentTerminal()
  // The launcher's terminal button opens this page for one server, so connect
  // right away instead of landing on a tab the user still has to start.
  if (initialProfile) await connectProfile(initialProfile)
})

onBeforeUnmount(() => {
  persistTerminalTabs()
  terminalTabsHydrated = false
  if (terminalTabsSaveTimer !== null) {
    window.clearTimeout(terminalTabsSaveTimer)
    terminalTabsSaveTimer = null
  }
  viewDisposed = true
  window.removeEventListener('beforeunload', persistTerminalTabs)
  if (openSyncPollTimer !== undefined) {
    window.clearInterval(openSyncPollTimer)
    openSyncPollTimer = undefined
  }
  if (wakeClockTimer !== undefined) {
    window.clearInterval(wakeClockTimer)
    wakeClockTimer = undefined
  }
  document.removeEventListener('visibilitychange', handleTerminalVisibilityChange)
  window.removeEventListener('online', handleNetworkOnline)
  if (fitRafId !== null) {
    window.cancelAnimationFrame(fitRafId)
    fitRafId = null
  }
  if (sidebarResizeCleanup) {
    sidebarResizeCleanup()
    sidebarResizeCleanup = null
  }
  resizeObserver?.disconnect()
  resizeObserver = null
  flushDisplaySettings()
  document.removeEventListener('click', handleTabMenuDismiss)
  window.removeEventListener('keydown', handleTabMenuKeydown)
  window.removeEventListener('scroll', handleTabMenuDismiss, true)
  document.removeEventListener('click', handleProfileMenuDismiss)
  window.removeEventListener('keydown', handleProfileMenuKeydown)
  window.removeEventListener('scroll', handleProfileMenuDismiss, true)
  document.removeEventListener('pointerdown', handleSftpMenuDismiss, true)
  document.removeEventListener('click', handleTermMenuDismiss)
  window.removeEventListener('keydown', handleSftpMenuKeydown)
  window.removeEventListener('scroll', handleSftpMenuScroll, true)
  window.removeEventListener('blur', closeSftpContextMenu)
  window.removeEventListener('keydown', handleTerminalShortcut, true)
  window.removeEventListener('message', handleHostMessage)
  unsubscribeProfileEvents?.()
  unsubscribeProfileEvents = null
  stopSftpColResize()
  clearSidebarPressTracking()
  unsubscribeSftpNativeDragJobs?.()
  unsubscribeSftpNativeDragJobs = undefined
  for (const tab of [...tabs.value]) {
    void shutdownTab(tab)
  }
  tabs.value = []
})
</script>

<style scoped>
.terminal-downloads {
  grid-row: 5;
  color: var(--el-text-color-regular);
  background: var(--el-bg-color);
}
</style>
