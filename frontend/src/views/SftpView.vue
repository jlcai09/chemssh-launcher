<template>
  <section ref="sftpRoot" class="sftp-view">
    <div class="sftp-workspace">
      <section
        v-for="paneName in paneNames"
        :key="paneName"
        class="xftp-pane"
        :class="{
          'is-drop-active': panes[paneName].dropActive,
          'is-tab-drop-pane': isTabDragOverPane(paneName)
        }"
        @mousedown.capture="setFocusedPane(paneName)"
        @focusin.capture="setFocusedPane(paneName)"
        @dragenter="handleDragEnter(paneName, $event)"
        @dragover="handleDragOver(paneName, $event)"
        @dragleave="handleDragLeave(paneName, $event)"
        @drop="handleDrop(paneName, $event)"
      >
        <div
          class="xftp-tabs"
          @dragover="handleTabStripDragOver(paneName, $event)"
          @drop.prevent.stop="handleTabStripDrop(paneName)"
        >
          <button
            v-for="tab in panes[paneName].tabs"
            :key="tab.id"
            class="xftp-tab"
            :class="{
              active: tab.id === panes[paneName].active,
              'is-tab-dragging': isTabDragging(paneName, tab.id),
              'is-tab-drop-before': isTabDropTarget(paneName, tab.id, 'before'),
              'is-tab-drop-after': isTabDropTarget(paneName, tab.id, 'after')
            }"
            type="button"
            draggable="true"
            :title="tabTitle(tab)"
            @click="activateTab(paneName, tab.id)"
            @dblclick="duplicateTab(paneName, tab)"
            @contextmenu.prevent="openTabContextMenu(paneName, tab.id, $event)"
            @dragstart="startTabDrag(paneName, tab.id, $event)"
            @dragover="handleTabDragOver(paneName, tab.id, $event)"
            @dragleave="handleTabDragLeave(paneName, tab.id, $event)"
            @drop.prevent.stop="handleTabDrop(paneName, tab.id)"
            @dragend="finishTabDrag"
          >
            <el-icon v-if="tab.kind === 'local'"><FolderOpened /></el-icon>
            <span
              v-else
              class="xftp-tab-connection"
              :class="tab.connecting ? 'is-connecting' : tab.session && !tab.disconnected ? 'is-connected' : 'is-disconnected'"
            />
            <span>{{ tabLabel(tab) }}</span>
            <span class="xftp-tab-close" role="button" tabindex="-1" @click.stop="closeTab(paneName, tab.id)">
              <el-icon><Close /></el-icon>
            </span>
          </button>

          <el-popover
            v-model:visible="panes[paneName].newMenuOpen"
            trigger="click"
            placement="bottom-start"
            popper-class="xftp-new-popover"
            transition="xftp-new-fade"
            :width="300"
          >
            <template #reference>
              <el-button class="xftp-add-tab" :icon="Plus" circle />
            </template>
            <div class="xftp-new-menu" role="menu">
              <button type="button" class="xftp-new-item" role="menuitem" @click="openLocalTab(paneName, home)">
                <span class="xftp-new-item-icon"><el-icon><FolderOpened /></el-icon></span>
                <span class="xftp-new-item-text">
                  <span class="xftp-new-item-name">{{ t('sftp.local') }}</span>
                  <span class="xftp-new-item-meta" :title="home">{{ home }}</span>
                </span>
              </button>
              <div class="xftp-new-group">
                <span>{{ t('sftp.savedServers') }}</span>
                <el-tooltip :content="t('sftp.refreshServers')" placement="top" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                  <button
                    type="button"
                    class="xftp-new-refresh"
                    :class="{ 'is-refreshing': refreshingSavedProfiles }"
                    :disabled="refreshingSavedProfiles"
                    :aria-label="t('sftp.refreshServers')"
                    @click.stop="refreshSavedProfiles"
                  >
                    <el-icon><Refresh /></el-icon>
                  </button>
                </el-tooltip>
              </div>
              <template v-if="remoteProfiles.length">
                <button
                  v-for="profile in remoteProfiles"
                  :key="profile.id"
                  type="button"
                  class="xftp-new-item"
                  role="menuitem"
                  :title="`${profile.ssh_user ? `${profile.ssh_user}@` : ''}${profile.ssh_host || ''}`"
                  @click="openRemoteTab(paneName, profile, '.')"
                >
                  <span class="xftp-new-item-icon"><el-icon><Connection /></el-icon></span>
                  <span class="xftp-new-item-text">
                    <span class="xftp-new-item-name">{{ profile.name || profile.ssh_host }}</span>
                    <span class="xftp-new-item-meta">{{ profile.ssh_user ? `${profile.ssh_user}@${profile.ssh_host}` : profile.ssh_host }}</span>
                  </span>
                </button>
              </template>
              <div v-else class="xftp-new-empty">{{ t('sftp.noSavedServers') }}</div>
            </div>
          </el-popover>
        </div>

        <div class="path-bar">
          <el-input
            v-if="pathEditing[paneName]"
            :ref="(el: unknown) => setPathInputRef(paneName, el)"
            class="path-input"
            :model-value="activeTab(paneName)?.path || ''"
            @update:model-value="setPath(paneName, String($event))"
            @keydown.enter="commitPathEdit(paneName)"
            @keydown.esc="cancelPathEdit(paneName)"
            @change="normalizePathEdit(paneName)"
            @blur="normalizePathEdit(paneName)"
          />
          <div
            v-else
            class="sftp-breadcrumb-bar"
            :title="activeTab(paneName)?.path || ''"
            @click.self="beginPathEdit(paneName)"
          >
            <template v-for="(crumb, idx) in pathBreadcrumbs(paneName)" :key="crumb.path + ':' + idx">
              <span v-if="idx > 0" class="sftp-breadcrumb-sep" aria-hidden="true">/</span>
              <button
                type="button"
                class="sftp-breadcrumb-seg"
                :class="{ 'is-last': idx === pathBreadcrumbs(paneName).length - 1 }"
                @click="navigateBreadcrumb(paneName, crumb.path)"
              >
                {{ crumb.label }}
              </button>
            </template>
          </div>
          <button
            type="button"
            class="sftp-breadcrumb-edit"
            :title="t('sftp.editPath')"
            :aria-label="t('sftp.editPath')"
            @mousedown.prevent
            @click.stop="beginPathEdit(paneName)"
          >
            <el-icon><Edit /></el-icon>
          </button>
          <div class="sftp-filter-wrap">
            <el-icon class="sftp-filter-icon"><Search /></el-icon>
            <input
              :ref="(el: unknown) => setFilterInputRef(paneName, el)"
              v-model="paneFilters[paneName]"
              class="sftp-filter-input"
              type="text"
              spellcheck="false"
              autocomplete="off"
              :placeholder="t('sftp.filterPlaceholder')"
              @keydown.esc.stop="paneFilters[paneName] = ''"
            />
            <button
              v-if="paneFilters[paneName]"
              type="button"
              class="sftp-filter-clear"
              :aria-label="t('launcher.logFilterClear')"
              @click="paneFilters[paneName] = ''"
            >
              <el-icon><Close /></el-icon>
            </button>
          </div>
        </div>

        <div class="file-toolbar">
          <el-tooltip :content="t('sftp.refresh')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="Refresh" circle @click="loadTab(paneName)" />
          </el-tooltip>
          <div class="toolbar-history-control">
            <el-tooltip :content="t('sftp.back')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
              <el-button :icon="Back" circle :disabled="!canGoBack(paneName)" @click="goBack(paneName)" />
            </el-tooltip>
            <el-dropdown trigger="click" :disabled="historyEntries(paneName).length === 0" @command="handleHistoryCommand(paneName, $event)">
              <button
                class="toolbar-history-menu-button"
                type="button"
                :disabled="historyEntries(paneName).length === 0"
                :aria-label="t('sftp.history')"
              >
                <el-icon><CaretBottom /></el-icon>
              </button>
              <template #dropdown>
                <el-dropdown-menu>
                  <el-dropdown-item v-for="entry in historyEntries(paneName)" :key="entry.path" :command="entry.path">
                    <span class="toolbar-history-entry" :title="entry.path">{{ entry.label }}</span>
                  </el-dropdown-item>
                </el-dropdown-menu>
              </template>
            </el-dropdown>
          </div>
          <div class="toolbar-menu">
            <el-button :icon="Plus" circle aria-haspopup="menu" @click.prevent />
            <div class="toolbar-submenu" role="menu">
              <el-tooltip :content="t('sftp.newFile')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <button class="toolbar-submenu-button" type="button" role="menuitem" :aria-label="t('sftp.newFile')" @click="createFile(paneName)">
                  <el-icon><DocumentAdd /></el-icon>
                </button>
              </el-tooltip>
              <el-tooltip :content="t('sftp.newFolder')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <button class="toolbar-submenu-button" type="button" role="menuitem" :aria-label="t('sftp.newFolder')" @click="createFolder(paneName)">
                  <el-icon><FolderAdd /></el-icon>
                </button>
              </el-tooltip>
            </div>
          </div>
          <el-tooltip :content="t('sftp.home')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="House" circle :disabled="!activeTab(paneName)" @click="goHome(paneName)" />
          </el-tooltip>
          <el-popover placement="bottom-start" :width="280" trigger="click" popper-class="sftp-bookmarks-popover">
            <template #reference>
              <el-button
                :icon="Star"
                circle
                :type="isCurrentPathBookmarked(paneName) ? 'primary' : 'default'"
                :title="t('sftp.bookmarks')"
                :disabled="!activeTab(paneName)"
              />
            </template>
            <div class="sftp-bookmarks-panel">
              <div class="sftp-bookmarks-head">
                <strong>{{ t('sftp.bookmarks') }}</strong>
                <el-button size="small" text type="primary" @click="toggleCurrentBookmark(paneName)">
                  {{ isCurrentPathBookmarked(paneName) ? t('sftp.bookmarkRemove') : t('sftp.bookmarkAdd') }}
                </el-button>
              </div>
              <div v-if="paneBookmarks(paneName).length" class="sftp-bookmarks-list">
                <div v-for="bm in paneBookmarks(paneName)" :key="bm" class="sftp-bookmark-row">
                  <button type="button" class="sftp-bookmark-jump" :title="bm" @click="jumpToBookmark(paneName, bm)">
                    <el-icon><FolderOpened /></el-icon>
                    <span>{{ bm }}</span>
                  </button>
                  <button type="button" class="sftp-bookmark-del" :title="t('sftp.bookmarkRemove')" @click="removeBookmark(paneName, bm)">
                    <el-icon><Close /></el-icon>
                  </button>
                </div>
              </div>
              <div v-else class="sftp-bookmarks-empty">{{ t('sftp.bookmarksEmpty') }}</div>
            </div>
          </el-popover>
          <el-tooltip :content="activeTab(paneName)?.showHidden ? t('sftp.hideDotfiles') : t('sftp.showDotfiles')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button
              :icon="activeTab(paneName)?.showHidden ? View : Hide"
              circle
              :type="activeTab(paneName)?.showHidden ? 'primary' : 'default'"
              @click="toggleHidden(paneName)"
            />
          </el-tooltip>
          <span class="muted">{{ paneLabel(paneName) }}</span>
          <div class="toolbar-spacer" />
          <div class="toolbar-menu">
            <el-button :icon="Upload" circle :disabled="activeTab(paneName)?.kind !== 'remote'" aria-haspopup="menu" @click.prevent />
            <div class="toolbar-submenu" role="menu">
              <el-tooltip :content="t('sftp.uploadFile')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <button class="toolbar-submenu-button" type="button" role="menuitem" :disabled="activeTab(paneName)?.kind !== 'remote'" @click="pickUpload(paneName, 'file')">
                  <el-icon><Upload /></el-icon>
                </button>
              </el-tooltip>
              <el-tooltip :content="t('sftp.uploadFolder')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
                <button class="toolbar-submenu-button" type="button" role="menuitem" :disabled="activeTab(paneName)?.kind !== 'remote'" @click="pickUpload(paneName, 'folder')">
                  <el-icon><FolderOpened /></el-icon>
                </button>
              </el-tooltip>
            </div>
          </div>
          <el-tooltip :content="t('sftp.download')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="Download" circle :disabled="!canDownload(paneName)" @click="downloadSelected(paneName)" />
          </el-tooltip>
          <el-tooltip :content="t('sftp.rename')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="Edit" circle :disabled="selectedEntries(paneName).length !== 1" @click="renameSelected(paneName)" />
          </el-tooltip>
          <el-tooltip :content="t('sftp.deleteSelected')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="Delete" circle type="danger" :disabled="selectedEntries(paneName).length === 0" @click="deleteSelected(paneName)" />
          </el-tooltip>
          <input :ref="el => setUploadInput(paneName, 'file', el)" class="hidden-input" type="file" multiple @change="handleUploadInput(paneName, $event)" />
          <input
            :ref="el => setUploadInput(paneName, 'folder', el)"
            class="hidden-input"
            type="file"
            multiple
            webkitdirectory
            directory
            @change="handleUploadInput(paneName, $event)"
          />
        </div>

          <div
            :ref="el => setTreeRef(paneName, el)"
            class="file-tree"
            :class="{ 'is-column-resizing': isColumnResizing(paneName) }"
            :style="columnStyle(paneName)"
            @contextmenu.prevent="openBlankContextMenu(paneName, $event)"
          >
          <div class="file-list-header" role="row">
            <span role="columnheader" />
            <span class="file-header-cell" role="columnheader" :aria-sort="sortAria(paneName, 'name')">
              <button class="file-sort-button" type="button" :class="{ 'is-active': panes[paneName].sortKey === 'name' }" :title="sortTitle(paneName, 'name')" @click="toggleSort(paneName, 'name')">
                <span>{{ t('sftp.name') }}</span>
                <span class="sort-icon-wrap">
                  <el-icon v-if="panes[paneName].sortKey === 'name'">
                    <CaretTop v-if="panes[paneName].sortDirection === 'asc'" />
                    <CaretBottom v-else />
                  </el-icon>
                </span>
              </button>
            </span>
            <button
              class="file-column-resizer file-column-resizer-name-size"
              type="button"
              role="separator"
              :aria-label="t('sftp.resizeNameSize')"
              tabindex="0"
              @pointerdown="startColumnResize(paneName, 'name-size', $event)"
              @dblclick="resetColumnWidths(paneName)"
            />
            <span class="file-header-cell file-header-size" role="columnheader" :aria-sort="sortAria(paneName, 'size')">
              <button class="file-sort-button" type="button" :class="{ 'is-active': panes[paneName].sortKey === 'size' }" :title="sortTitle(paneName, 'size')" @click="toggleSort(paneName, 'size')">
                <span>{{ t('sftp.size') }}</span>
                <span class="sort-icon-wrap">
                  <el-icon v-if="panes[paneName].sortKey === 'size'">
                    <CaretTop v-if="panes[paneName].sortDirection === 'asc'" />
                    <CaretBottom v-else />
                  </el-icon>
                </span>
              </button>
            </span>
            <button
              class="file-column-resizer file-column-resizer-size-time"
              type="button"
              role="separator"
              :aria-label="t('sftp.resizeSizeModified')"
              tabindex="0"
              @pointerdown="startColumnResize(paneName, 'size-time', $event)"
              @dblclick="resetColumnWidths(paneName)"
            />
            <span class="file-header-cell" role="columnheader" :aria-sort="sortAria(paneName, 'mtime')">
              <button class="file-sort-button" type="button" :class="{ 'is-active': panes[paneName].sortKey === 'mtime' }" :title="sortTitle(paneName, 'mtime')" @click="toggleSort(paneName, 'mtime')">
                <span>{{ t('sftp.modified') }}</span>
                <span class="sort-icon-wrap">
                  <el-icon v-if="panes[paneName].sortKey === 'mtime'">
                    <CaretTop v-if="panes[paneName].sortDirection === 'asc'" />
                    <CaretBottom v-else />
                  </el-icon>
                </span>
              </button>
            </span>
          </div>
          <div
            :ref="el => setBodyRef(paneName, el)"
            class="file-list-body"
            role="rowgroup"
            @scroll="handleBodyScroll(paneName)"
            @mousedown.left="beginBlankSelect(paneName, $event)"
          >
            <div v-if="!activeTab(paneName)" class="empty-state compact">{{ t('sftp.noTabs') }}</div>
            <div v-else-if="activeTab(paneName)?.disconnected" class="empty-state compact sftp-disconnected" role="status" @mousedown.stop>
              <span>{{ t('sftp.serverUnreachable') }}</span>
              <el-button size="small" :icon="Refresh" :loading="activeTab(paneName)?.loading" @click.stop="loadTab(paneName)">
                {{ t('sftp.retry') }}
              </el-button>
            </div>
            <template v-else>
              <div
                v-if="parentDirectoryEntry(paneName)"
                class="file-row file-parent-row is-directory"
                :class="{ 'is-move-drop-target': isParentDropTarget(paneName) }"
                role="row"
                tabindex="0"
                draggable="false"
                @mousedown.left.stop
                @click.prevent="handleParentRowClick(paneName, $event)"
                @keydown.enter.prevent="openParentDirectory(paneName)"
                @dragenter="handleParentDragOver(paneName, $event)"
                @dragover="handleParentDragOver(paneName, $event)"
                @dragleave="handleParentDragLeave(paneName, $event)"
                @drop="handleParentDrop(paneName, $event)"
              >
                <span class="file-cell file-icon-cell">
                  <img
                    v-if="!parentDirectoryIconFailed(paneName)"
                    class="file-system-icon"
                    :src="parentDirectoryIconURL(paneName)"
                    alt=""
                    draggable="false"
                    @load="markParentDirectoryIconLoaded(paneName)"
                    @error="markParentDirectoryIconFailed(paneName)"
                  />
                  <el-icon v-else class="file-kind-icon"><Folder /></el-icon>
                </span>
                <span class="file-cell file-name-cell" :title="parentDirectoryEntry(paneName)?.path || '..'">..</span>
                <span class="file-column-divider file-column-divider-name-size" aria-hidden="true" />
                <span class="file-cell file-size-cell" />
                <span class="file-column-divider file-column-divider-size-time" aria-hidden="true" />
                <span class="file-cell file-time-cell" />
              </div>
              <div v-if="visibleEntries(paneName).length === 0" class="empty-state compact">
                {{ activeTab(paneName)?.loading ? t('sftp.loadingDirectory') : paneFilters[paneName].trim() ? t('sftp.filterNoMatch', { query: paneFilters[paneName].trim() }) : t('sftp.emptyDirectory') }}
              </div>
              <div class="file-list-virtual-spacer" :style="{ height: `${topSpacerHeight(paneName)}px` }" aria-hidden="true" />
              <div
                v-for="{ entry, index } in virtualRows(paneName)"
                :key="entry.path"
                :data-file-index="index"
                class="file-row"
                :class="{
                  'is-directory': entry.is_dir,
                  'is-selected': isSelected(paneName, entry),
                  'is-drag-range': isInDragRange(paneName, index, entry),
                  'is-drag-export': isDragSource(paneName, entry),
                  'is-move-drop-target': isFolderDropTarget(paneName, entry)
                }"
                role="row"
                tabindex="0"
                draggable="true"
                @mousedown.left="beginSelect(paneName, index, entry, $event)"
                @click.prevent="handleRowClick(paneName, entry, $event)"
                @contextmenu.prevent="openFileContextMenu(paneName, entry, $event)"
                @mouseenter="extendSelection(paneName, index)"
                @dragstart="startFileDrag(paneName, index, entry, $event)"
                @dragenter="handleFolderDragOver(paneName, entry, $event)"
                @dragover="handleFolderDragOver(paneName, entry, $event)"
                @dragleave="handleFolderDragLeave(paneName, entry, $event)"
                @drop="handleFolderDrop(paneName, entry, $event)"
                @dragend="finishFileDrag"
                @keydown="handleRowKeydown(paneName, index, entry, $event)"
              >
                <span class="file-cell file-icon-cell">
                  <span class="file-icon-stack">
                    <img
                      v-if="!systemIconFailed(entry)"
                      class="file-system-icon"
                      :src="fileIconURL(entry)"
                      alt=""
                      draggable="false"
                      @load="markSystemIconLoaded(entry)"
                      @error="markSystemIconFailed(entry)"
                    />
                    <el-icon v-else class="file-kind-icon"><Folder v-if="entry.is_dir" /><Document v-else /></el-icon>
                    <el-icon
                      v-if="entry.is_symlink"
                      class="file-link-badge"
                      :class="{ 'is-broken': entry.link_broken }"
                    ><Link /></el-icon>
                  </span>
                </span>
                <span class="file-cell file-name-cell" :title="entryTooltip(entry)">{{ entry.name }}</span>
                <span class="file-column-divider file-column-divider-name-size" aria-hidden="true" />
                <span class="file-cell file-size-cell">{{ entry.is_dir ? '' : formatBytes(entry.size) }}</span>
                <span class="file-column-divider file-column-divider-size-time" aria-hidden="true" />
                <span class="file-cell file-time-cell">{{ formatDate(entry.mod_time) }}</span>
              </div>
              <div class="file-list-virtual-spacer" :style="{ height: `${bottomSpacerHeight(paneName)}px` }" aria-hidden="true" />
            </template>
          </div>
          <div
            v-if="panes[paneName].scrollState.showVertical"
            class="file-floating-scrollbar is-vertical"
            aria-hidden="true"
            @pointerdown="handleScrollbarTrackPointerDown(paneName, 'vertical', $event)"
          >
            <div
              class="file-floating-scrollbar-thumb"
              :style="{
                height: `${panes[paneName].scrollState.verticalThumbSize}px`,
                transform: `translateY(${panes[paneName].scrollState.verticalThumbOffset}px)`
              }"
              @pointerdown.stop="startScrollbarThumbDrag(paneName, 'vertical', $event)"
            />
          </div>
          <div
            v-if="panes[paneName].scrollState.showHorizontal"
            class="file-floating-scrollbar is-horizontal"
            aria-hidden="true"
            @pointerdown="handleScrollbarTrackPointerDown(paneName, 'horizontal', $event)"
          >
            <div
              class="file-floating-scrollbar-thumb"
              :style="{
                width: `${panes[paneName].scrollState.horizontalThumbSize}px`,
                transform: `translateX(${panes[paneName].scrollState.horizontalThumbOffset}px)`
              }"
              @pointerdown.stop="startScrollbarThumbDrag(paneName, 'horizontal', $event)"
            />
          </div>
          <div class="sftp-file-status" role="status">
            <span class="sftp-file-status-text">{{ paneStatusText(paneName) }}</span>
            <span
              v-if="paneArchiveTasks[paneName].length"
              class="sftp-activity-badge"
              :title="paneArchiveTasks[paneName][0].label"
            >
              <span class="sftp-activity-spinner" aria-hidden="true" />
              <span class="sftp-activity-text">{{ paneArchiveTasks[paneName][0].label }}</span>
              <span v-if="paneArchiveTasks[paneName].length > 1" class="sftp-activity-count">
                +{{ paneArchiveTasks[paneName].length - 1 }}
              </span>
            </span>
          </div>
          </div>

        <div
          v-if="isCurrentDirectoryDropActive(paneName)"
          class="canvas-file-drop-actions sftp-current-drop-actions"
          aria-live="polite"
          @dragleave.stop="handleCurrentDirectoryDropLeave(paneName, $event)"
        >
          <div
            class="canvas-file-drop-overlay"
            @dragenter.stop.prevent="handleCurrentDirectoryDropOver(paneName, $event)"
            @dragover.stop.prevent="handleCurrentDirectoryDropOver(paneName, $event)"
            @drop.stop.prevent="handleCurrentDirectoryDrop(paneName, $event)"
          >
            <el-icon><Upload /></el-icon>
            <span>{{ t('sftp.dropToCurrent') }}</span>
          </div>
        </div>

        <div v-else-if="panes[paneName].dropActive && folderDropTarget?.pane !== paneName" class="canvas-file-drop-overlay is-upload-overlay">
          <el-icon><Upload /></el-icon>
          <span>{{ dropHint(paneName) }}</span>
        </div>
      </section>
    </div>

    <section class="transfer-panel" :class="{ 'has-native-downloads': transferPanelMode === 'transfers' && downloadJobs.length }">
      <div class="logs-title">
        <div>
          <h2>{{ t('sftp.transferPanel') }}</h2>
          <p>{{ transferPanelMode === 'transfers' ? activeTransferSummary : t('sftp.rawLogs') }}</p>
        </div>
        <div class="header-actions">
          <el-segmented v-model="transferPanelMode" :options="transferPanelOptions" />
          <el-tooltip :content="t('sftp.refreshBoth')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="Refresh" circle @click="refreshAll" />
          </el-tooltip>
          <el-tooltip :content="t('sftp.clearLogs')" placement="bottom" popper-class="chemssh-passive-tooltip" :enterable="false" :show-after="500">
            <el-button :icon="Delete" circle @click="clearTransferPanel" />
          </el-tooltip>
        </div>
      </div>
      <NativeDownloadList v-if="transferPanelMode === 'transfers'" :jobs="downloadJobs" />
      <div v-if="transferPanelMode === 'transfers'" class="transfer-list-shell">
        <div
          :ref="setTransferListRef"
          class="transfer-list"
          @scroll="updateTransferScrollbars"
        >
          <div class="transfer-row transfer-row-header" role="row">
            <span>{{ t('sftp.name') }}</span>
            <span>{{ t('sftp.status') }}</span>
            <span>{{ t('sftp.progress') }}</span>
            <span>{{ t('sftp.size') }}</span>
            <span>{{ t('sftp.sourcePath') }}</span>
            <span>&lt;-&gt;</span>
            <span>{{ t('sftp.targetPath') }}</span>
            <span>{{ t('sftp.speed') }}</span>
            <span>{{ t('sftp.eta') }}</span>
            <span>{{ t('sftp.elapsed') }}</span>
          </div>
          <div v-if="transferItems.length === 0 && downloadJobs.length === 0" class="transfer-empty">{{ t('sftp.emptyTransfers') }}</div>
          <div
            v-for="item in visibleTransferItems"
            :key="item.id"
            class="transfer-row"
            :class="[`is-${item.status}`, { 'is-group': item.isGroup, 'is-child': item.parentID, 'is-paused': item.paused, 'is-selected': isTransferSelected(item) }]"
            role="row"
            @mousedown.left="selectTransferRow(item, $event)"
            @contextmenu.prevent="openTransferContextMenu(item, $event)"
          >
            <div class="transfer-name-cell">
              <button
                v-if="item.isGroup"
                class="transfer-toggle"
                type="button"
                :aria-label="item.expanded ? t('sftp.collapseFolderTransfer') : t('sftp.expandFolderTransfer')"
                @click.stop="toggleTransferGroup(item)"
              >
                <el-icon><ArrowDown v-if="item.expanded" /><ArrowRight v-else /></el-icon>
              </button>
              <span v-else class="transfer-toggle-placeholder" />
              <strong :title="item.name">{{ item.name }}</strong>
              <span v-if="item.isGroup" class="transfer-group-summary">{{ transferGroupSummary(item) }}</span>
            </div>
            <span class="transfer-status" :title="item.error || transferStatusLabel(item)">
              <i
                class="status-dot"
                :class="item.paused ? 'is-paused' : item.retrying ? 'is-retrying' : `is-${item.status}`"
                aria-hidden="true"
              />
              {{ transferStatusLabel(item) }}
            </span>
            <div class="transfer-progress-cell">
              <el-progress :percentage="transferPercent(item)" :show-text="false" :status="item.status === 'error' ? 'exception' : item.status === 'done' ? 'success' : item.retrying ? 'warning' : undefined" />
              <span>{{ transferPercentText(item) }}</span>
            </div>
            <span>{{ formatBytes(item.loaded) || '0 B' }} / {{ item.total ? formatBytes(item.total) : t('sftp.unknownSize') }}</span>
            <span :title="`${transferEndpointLabel(item.sourceName)}: ${item.sourcePath}`">{{ transferEndpointLabel(item.sourceName) }}: {{ item.sourcePath }}</span>
            <span class="transfer-arrow-cell">→</span>
            <span :title="`${transferEndpointLabel(item.targetName)}: ${item.targetPath}`">{{ transferEndpointLabel(item.targetName) }}: {{ item.targetPath }}</span>
            <span>{{ transferSpeed(item) }}</span>
            <span>{{ transferEta(item) }}</span>
            <span>{{ transferElapsed(item) }}</span>
          </div>
        </div>
        <div
          v-if="transferScrollState.showVertical"
          class="file-floating-scrollbar transfer-floating-scrollbar is-vertical"
          aria-hidden="true"
          @pointerdown="handleTransferScrollbarTrackPointerDown('vertical', $event)"
        >
          <div
            class="file-floating-scrollbar-thumb"
            :style="{ height: `${transferScrollState.verticalThumbSize}px`, transform: `translateY(${transferScrollState.verticalThumbOffset}px)` }"
            @pointerdown.stop="startTransferScrollbarThumbDrag('vertical', $event)"
          />
        </div>
        <div
          v-if="transferScrollState.showHorizontal"
          class="file-floating-scrollbar transfer-floating-scrollbar is-horizontal"
          aria-hidden="true"
          @pointerdown="handleTransferScrollbarTrackPointerDown('horizontal', $event)"
        >
          <div
            class="file-floating-scrollbar-thumb"
            :style="{ width: `${transferScrollState.horizontalThumbSize}px`, transform: `translateX(${transferScrollState.horizontalThumbOffset}px)` }"
            @pointerdown.stop="startTransferScrollbarThumbDrag('horizontal', $event)"
          />
        </div>
      </div>
      <pre v-else ref="transferLogRef" @scroll="transferLogScroller.onScroll">{{ transferLogs.join('\n') }}</pre>
    </section>

    <Teleport to="body">
      <div v-if="contextMenu.visible && contextMenu.blank" class="sftp-context-menu" :class="{ 'opens-left': contextMenu.opensLeft }" :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }" role="menu">
        <button type="button" role="menuitem" @click="runBlankAction('selectAll')">{{ t('sftp.selectAll') }}</button>
        <button type="button" role="menuitem" @click="runBlankAction('refresh')">{{ t('sftp.refresh') }}</button>
        <button type="button" role="menuitem" :disabled="!fileClipboard?.entries.length" @click="runBlankAction('paste')">{{ t('sftp.paste') }}</button>
        <span class="sftp-context-separator" />
        <button type="button" role="menuitem" @click="runBlankAction('copyFolderPath')">{{ t('sftp.copyFolderPath') }}</button>
        <span class="sftp-context-separator" />
        <div class="sftp-submenu-parent" role="menuitem" tabindex="0">
          <span>{{ t('sftp.new') }}</span>
          <span aria-hidden="true">›</span>
          <div class="sftp-context-menu sftp-submenu" role="menu">
            <button type="button" role="menuitem" @click="runBlankAction('newFolder')">{{ t('sftp.newFolder') }}</button>
            <button type="button" role="menuitem" @click="runBlankAction('newFile')">{{ t('sftp.newFile') }}</button>
          </div>
        </div>
      </div>

      <div v-if="contextMenu.visible && !contextMenu.blank" class="sftp-context-menu" :class="{ 'opens-left': contextMenu.opensLeft }" :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }" role="menu">
        <button type="button" role="menuitem" :disabled="!contextMenu.entry" @click="runContextAction('open')">{{ openMenuLabel }}</button>
        <button type="button" role="menuitem" :disabled="!contextMenu.entry || contextMenu.entry.is_dir" @click="runContextAction('openText')">{{ t('sftp.editWithNotepad') }}</button>
        <button type="button" role="menuitem" :disabled="!contextMenu.entry" @click="runContextAction('copyPath')">{{ t('sftp.copyPath') }}</button>
        <span class="sftp-context-separator" />
        <button type="button" role="menuitem" :disabled="!contextMenu.entry" @click="runContextAction('copy')">{{ t('sftp.copy') }}</button>
        <div v-if="menuArchiveFormats.length > 0" class="sftp-submenu-parent" role="menuitem" tabindex="0">
          <span>{{ t('sftp.compress') }}</span>
          <span aria-hidden="true">›</span>
          <div class="sftp-context-menu sftp-submenu" role="menu">
            <button
              v-for="format in menuArchiveFormats"
              :key="format"
              type="button"
              role="menuitem"
              @click="runContextAction('compress', format)"
            >{{ t('sftp.compressAs', { format }) }}</button>
          </div>
        </div>
        <button type="button" role="menuitem" :disabled="!canExtractContextEntry" @click="runContextAction('extract')">{{ t('sftp.extract') }}</button>
        <button type="button" role="menuitem" :disabled="!contextMenu.entry" @click="runContextAction('rename')">{{ t('sftp.rename') }}</button>
        <button type="button" role="menuitem" class="is-danger" :disabled="!contextMenu.entry" @click="runContextAction('delete')">{{ t('sftp.delete') }}</button>
      </div>
    </Teleport>

    <Teleport to="body">
      <div v-if="transferContextMenu.visible" class="sftp-context-menu" :style="{ left: `${transferContextMenu.x}px`, top: `${transferContextMenu.y}px` }" role="menu">
        <button type="button" role="menuitem" :disabled="!canPauseTransfer(transferContextMenu.item)" @click="runTransferContextAction('pause')">{{ t('sftp.pause') }}</button>
        <button type="button" role="menuitem" :disabled="!canResumeTransfer(transferContextMenu.item)" @click="runTransferContextAction('resume')">{{ t('sftp.resume') }}</button>
        <button type="button" role="menuitem" :disabled="!canRetryTransfer(transferContextMenu.item)" @click="runTransferContextAction('retry')">{{ t('sftp.retry') }}</button>
        <span class="sftp-context-separator" />
        <button type="button" role="menuitem" class="is-danger" :disabled="!canCancelTransfer(transferContextMenu.item)" @click="runTransferContextAction('cancel')">{{ t('sftp.cancel') }}</button>
      </div>
    </Teleport>

    <Teleport to="body">
      <div v-if="tabContextMenu.visible" class="sftp-context-menu" :style="{ left: `${tabContextMenu.x}px`, top: `${tabContextMenu.y}px` }" role="menu">
        <button type="button" role="menuitem" @click="runTabContextAction('duplicate')">{{ t('sftp.duplicateTab') }}</button>
        <button type="button" role="menuitem" @click="runTabContextAction('close')">{{ t('sftp.closeTab') }}</button>
        <button type="button" role="menuitem" class="is-danger" @click="runTabContextAction('closeAll')">{{ t('sftp.closeAllTabs') }}</button>
      </div>
    </Teleport>

    <Teleport to="body">
      <div v-if="conflictDialog.visible" class="upload-conflict-backdrop">
        <div class="upload-conflict-dialog" role="dialog" aria-modal="true">
          <div class="upload-conflict-title">{{ t('sftp.conflictTitle') }}</div>
          <p>{{ t('sftp.conflictBody', { name: conflictDialog.name }) }}</p>
          <label class="upload-conflict-apply">
            <input v-model="conflictDialog.applyAll" type="checkbox" />
            <span>{{ t('sftp.conflictApplyAll') }}</span>
          </label>
          <div class="upload-conflict-actions">
            <el-button v-if="conflictDialog.allowOverwrite" type="primary" @click="chooseConflict('overwrite')">{{ t('sftp.overwrite') }}</el-button>
            <el-button @click="chooseConflict('skip')">{{ t('sftp.skip') }}</el-button>
            <el-button @click="chooseConflict('suffix')">{{ t('sftp.addSuffix') }}</el-button>
            <el-button @click="chooseConflict('cancel')">{{ t('sftp.cancel') }}</el-button>
          </div>
        </div>
      </div>
    </Teleport>
  </section>
</template>

<script setup lang="ts">
import { computed, markRaw, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  ArrowDown,
  ArrowRight,
  Back,
  CaretBottom,
  CaretTop,
  Close,
  Connection,
  Delete,
  Document,
  DocumentAdd,
  Download,
  Edit,
  Folder,
  FolderAdd,
  FolderOpened,
  Hide,
  House,
  Link,
  Plus,
  Refresh,
  Search,
  Star,
  Upload,
  View
} from '@element-plus/icons-vue'
import { APIError, api, baseName, formatBytes, formatDate, joinPath, launcherToken, launcherTokenHeader, parentPath, postJSON, type FileEntry, type Profile } from '../api'
import { canExtractName, type ArchiveFormat, type ArchiveTools } from '../archive'
import { createAutoScroll } from '../autoScroll'
import { planCopyRoots, type CopyRoot } from '../copyPlan'
import { confirmHostKey, hostKeyFromError } from '../hostKey'
import { acknowledgeFrameDisposal } from '../frameDisposal'
import {
  authorizeUploadOverwrite,
  collectDropUploadEntries,
  filesToUploadEntries,
  isSafeUploadRelativePath,
  normalizeUploadRelativePath,
  normalizeUploadEntries,
  setUploadDropEffect,
  snapshotUploadFileConflicts,
  type UploadConflictAction,
  type UploadConflictResolution,
  type UploadEntry
} from '../uploadEntries'
import { trimPathInput } from '../pathInput'
import { usesWindowsPaths } from '../filePaths'
import {
  FILE_ROW_SLOT_HEIGHT,
  VIRTUAL_ROW_OVERSCAN,
  computeRowMetricsUpdate,
  computeScrollIntoViewTop,
  computeSpacerHeights,
  computeVirtualRange
} from '../sftpVirtualScroll'
import { locale, t } from '../i18n'
import { appEvents } from '../appEvents'
import { getTauriTransferProgress, isTauriRuntime, pickTauriDownloadTargets, tauriFileIconURL, uploadFormViaTauri } from '../tauriBridge'
import NativeDownloadList from '../NativeDownloadList.vue'
import { downloadActive, nativeDownloads } from '../nativeDownloads'
import { notifyDownloadBatch } from '../downloadNotifications'

import { isTransferCancellation, runWithUploadConcurrency, TransferCancelledError, waitForTransferProgress, type TransferProgressSnapshot } from '../transferProgress'
import { cancelNativeDragJob, controlNativeDragJob, dragOutFiles, mergeNativeDragRows, nativeDragCanControl, nativeDragHost, nativeDragTransfer, nativeDragTransferRoots, nativeDragTransferUpdates, retainTransferHistory, subscribeNativeDragJobs, type NativeDragJob } from '../nativeDrag'
import { onProfilesChanged } from '../profileEvents'

const downloadJobs = nativeDownloads.jobs

type PaneName = 'left' | 'right'
type TabKind = 'local' | 'remote'
type ColumnResizeTarget = 'name-size' | 'size-time'
type ScrollbarAxis = 'vertical' | 'horizontal'
type TransferPanelMode = 'transfers' | 'logs'
type TransferStatus = 'running' | 'done' | 'error'
type SortKey = 'name' | 'size' | 'mtime'
type SortDirection = 'asc' | 'desc'

interface FileTab {
  id: string
  kind: TabKind
  title: string
  path: string
  loadedPath: string
  entries: FileEntry[]
  selected: FileEntry[]
  loading: boolean
  showHidden: boolean
  anchorPath: string
  history: string[]
  session?: string
  profileID?: string
  profileName?: string
  // /api/sftp/connect is still in flight. A list request now would carry an
  // empty session, so directory changes are parked in pendingPath instead.
  connecting?: boolean
  disconnected?: boolean
  pendingPath?: string
}

interface PaneState {
  tabs: FileTab[]
  active: string
  newMenuOpen: boolean
  dropActive: boolean
  treeRef: HTMLElement | null
  bodyRef: HTMLElement | null
  bodyScrollTop: number
  bodyViewportHeight: number
  rowSlotHeight: number
  parentRowSlotHeight: number
  sizeColumnWidth: number
  timeColumnWidth: number
  sortKey: SortKey
  sortDirection: SortDirection
  scrollState: ScrollState
  // Path of the row the keyboard operates on; empty until a row gets focus.
  focusedPath: string
}

interface ScrollState {
  showVertical: boolean
  showHorizontal: boolean
  verticalThumbSize: number
  verticalThumbOffset: number
  horizontalThumbSize: number
  horizontalThumbOffset: number
}

interface VirtualFileRow {
  entry: FileEntry
  index: number
}

interface DragPayload {
  pane: PaneName
  tabID: string
  paths: string[]
}

// A native drag carries CF_HDROP for the desktop and CF_UNICODETEXT for our own
// panes, because text is the only extra format Chromium forwards back into the
// page. Seeing the marker turns a drop into an internal transfer instead of an
// upload of the staged copies.
interface NativeDragMarker extends DragPayload {
  chemssh: string
}

interface ConflictDialogState {
  visible: boolean
  name: string
  applyAll: boolean
  allowOverwrite: boolean
  resolve: ((resolution: UploadConflictResolution) => void) | null
}

interface ContextMenuState {
  visible: boolean
  x: number
  y: number
  pane: PaneName | null
  entry: FileEntry | null
  // `blank` marks the directory-level menu opened on empty space; `entry` is
  // null in that mode.
  blank: boolean
  // Nested menus open to the left when the menu sits near the right edge.
  opensLeft: boolean
}

interface TransferContextMenuState {
  visible: boolean
  x: number
  y: number
  item: TransferItem | null
}

interface TabContextMenuState {
  visible: boolean
  x: number
  y: number
  pane: PaneName | null
  tabID: string
}

interface TabDragState {
  active: boolean
  pane: PaneName
  tabID: string
  targetPane: PaneName
  targetID: string
  position: 'before' | 'after'
  overPane: PaneName
}

interface RelativeTransfer<T> {
  payload: T
  relativePath: string
  displayPath: string
  rootName: string
  isDir: boolean
  overwrite?: boolean
}

interface TransferItem {
  id: string
  name: string
  kind: 'file' | 'folder'
  sourceName: string
  targetName: string
  sourcePath: string
  targetPath: string
  loaded: number
  total: number
  startedAt: number
  endedAt: number | null
  speedEndedAt?: number | null
  pausedMs?: number
  status: TransferStatus
  error: string
  paused?: boolean
  committing?: boolean
  controlPending?: boolean
  cancelled?: boolean
  retrying?: boolean
  attempt?: number
  maxAttempts?: number
  retry?: () => Promise<void>
  parentID?: string
  isGroup?: boolean
  expanded?: boolean
  enumerating?: boolean
  // serverSide marks a copy the remote host performs itself; it has no byte
  // progress and cannot be paused, resumed or cancelled.
  serverSide?: boolean
  nativeDragID?: string
  nativeDragOwnerID?: string
  nativeDragState?: NativeDragJob['state']
}

interface ServerCopySupport {
  supported: boolean
  reason?: string
}

interface ServerCopyResponse extends ServerCopySupport {
  results?: { source_path: string; target_path: string; ok: boolean; error?: string }[]
}

interface OpenSyncEvent {
  seq: number
  session: string
  remote_path: string
  local_path: string
  status: 'done' | 'error'
  error?: string
}

interface ScrollbarDragState {
  pane: PaneName
  axis: ScrollbarAxis
  pointerId: number
  startClient: number
  startScroll: number
  maxScroll: number
  maxThumbOffset: number
}

interface TransferScrollbarDragState {
  axis: ScrollbarAxis
  pointerId: number
  startClient: number
  startScroll: number
  maxScroll: number
  maxThumbOffset: number
}

const paneNames = ['left', 'right'] as const
const appDragType = 'application/x-chemssh-launcher-file-transfer'
const nativeDragMarker = 'chemssh-launcher-file-transfer'
const externalDownloadMime = 'application/octet-stream'
const safeNamePattern = /^[^/\\]+$/
const LONG_PRESS_MS = 430
const SELECT_DRAG_THRESHOLD = 4
const ROW_DOUBLE_CLICK_MS = 500
const ROW_DOUBLE_CLICK_DISTANCE = 6
const REMOTE_OPEN_SYNC_MAX_BYTES = 100 * 1024 * 1024
const DEFAULT_SIZE_COLUMN_WIDTH = 88
const DEFAULT_TIME_COLUMN_WIDTH = 152
const MIN_NAME_COLUMN_WIDTH = 160
const MIN_SIZE_COLUMN_WIDTH = 64
const MAX_SIZE_COLUMN_WIDTH = 168
const MIN_TIME_COLUMN_WIDTH = 112
const MAX_TIME_COLUMN_WIDTH = 260
const FILE_ICON_COLUMN_WIDTH = 34
const FILE_COLUMN_RESIZER_WIDTH = 10
const FLOATING_SCROLLBAR_MIN_THUMB = 36
const TRANSFER_CONTROL_TIMEOUT_MS = 8000
const UPLOAD_CONCURRENCY = 3
const DIRECTORY_HISTORY_LIMIT = 20
const TRANSFER_MAX_DEPTH = 64
const transferPanelOptions = computed(() => [
  { label: t('sftp.transfer'), value: 'transfers' },
  { label: t('sftp.logs'), value: 'logs' }
])
const profiles = ref<Profile[]>([])
const remoteProfiles = computed(() => profiles.value.filter(profile => profile.kind !== 'local'))
const refreshingSavedProfiles = ref(false)
const home = ref('.')
let profileSyncSeq = 0
let unsubscribeProfileEvents: (() => void) | null = null

// A save on the launcher page broadcasts to every open page, so the new-tab
// menu picks up renamed, added or removed servers without the refresh button.
// A failed background refresh keeps the current list instead of blanking it.
async function syncSavedProfilesFromLauncher() {
  const seq = ++profileSyncSeq
  try {
    const next = await api<Profile[]>('/api/profiles')
    if (seq !== profileSyncSeq) return
    profiles.value = next
  } catch {
    // Leave the last known list in place; the manual refresh reports errors.
  }
}

// Manual refresh for the new-tab menu: profiles can be added, renamed or
// deleted on the launcher page while this tab stays open.
async function refreshSavedProfiles() {
  if (refreshingSavedProfiles.value) return
  refreshingSavedProfiles.value = true
  try {
    profiles.value = await api<Profile[]>('/api/profiles')
  } catch (error) {
    ElMessage.error(error instanceof Error ? error.message : t('sftp.refreshServersFailed'))
  } finally {
    window.setTimeout(() => {
      refreshingSavedProfiles.value = false
    }, 240)
  }
}
const transferLogs = ref<string[]>([])
const transferItems = ref<TransferItem[]>([])
const transferPanelMode = ref<TransferPanelMode>('transfers')
const transferListRef = ref<HTMLElement | null>(null)
const transferLogRef = ref<HTMLElement | null>(null)
const transferLogScroller = createAutoScroll(() => transferLogRef.value)
const selectedTransferIDs = ref(new Set<string>())
const transferAnchorID = ref('')
const failedSystemIconKeys = ref(new Set<string>())
const transferScrollState = ref<ScrollState>({
  showVertical: false,
  showHorizontal: false,
  verticalThumbSize: FLOATING_SCROLLBAR_MIN_THUMB,
  verticalThumbOffset: 0,
  horizontalThumbSize: FLOATING_SCROLLBAR_MIN_THUMB,
  horizontalThumbOffset: 0
})
type UploadKind = 'file' | 'folder'

const uploadInputs: Record<PaneName, Partial<Record<UploadKind, HTMLInputElement>>> = {
  left: {},
  right: {}
}
const dragging = ref<DragPayload | null>(null)
const sftpRoot = ref<HTMLElement | null>(null)
const focusedPane = ref<PaneName>('left')
const folderDropTarget = ref<{ pane: PaneName; path: string } | null>(null)
const activeColumnResize = ref<{ pane: PaneName; target: ColumnResizeTarget } | null>(null)
const rangeDragPane = ref<PaneName | null>(null)
const rangeDragAnchor = ref<number | null>(null)
const rangeDragOver = ref<number | null>(null)
const blankDragPane = ref<PaneName | null>(null)
const blankDragPathSet = ref(new Set<string>())
const exportDragPathSet = ref(new Set<string>())
const exportDragArmed = ref(false)
const exportDragActive = ref(false)
const nativeDragJobs = ref<NativeDragJob[]>([])
// Revision ordering and explicit clears are separate: a missing active row must
// remain recoverable, while a cleared terminal task must not reappear.
const nativeTransferRevisions = new Map<string, number>()
const clearedNativeTransfers = new Set<string>()
let unsubscribeNativeDragJobs: (() => void) | undefined
function canCancelNativeDragJob(job: NativeDragJob) { return nativeDragCanControl(job.state) }
function syncNativeDragTransfers(jobs: NativeDragJob[]) {
  nativeDragJobs.value = jobs
  let inserted = false
  for (const job of nativeDragTransferUpdates(jobs, nativeTransferRevisions, clearedNativeTransfers)) {
    const owned = transferItems.value.filter(item => item.nativeDragOwnerID === job.id || item.nativeDragID === job.id)
    if (owned.length === 0) inserted = true
    const expandedByID = new Map(owned.filter(item => item.isGroup).map(item => [item.id, Boolean(item.expanded)]))
    const tab = paneNames.flatMap(pane => panes[pane].tabs).find(tab => tab.session === job.session)
    const roots = nativeDragTransferRoots(job)
    const rows: TransferItem[] = []
    const projection = nativeDragTransfer(job)
    for (const root of roots) {
      const rootID = `native-drag:${job.id}:${encodeURIComponent(root.key)}`
      const common = {
        name: root.name,
        kind: root.kind,
        sourceName: transferEndpointName(tab),
        targetName: t('sftp.local'),
        sourcePath: root.path,
        targetPath: t('sftp.dragDropTarget'),
        loaded: root.loaded,
        total: root.total,
        startedAt: projection.startedAt,
        endedAt: projection.endedAt,
        speedEndedAt: projection.speedEndedAt,
        pausedMs: projection.pausedMs,
        status: root.status,
        error: root.error || job.error || '',
        paused: Boolean(job.paused),
        cancelled: projection.cancelled,
        nativeDragOwnerID: job.id
      }
      rows.push({
        id: rootID,
        ...common,
        nativeDragID: job.id,
        nativeDragState: job.state,
        ...(root.group ? { isGroup: true, expanded: expandedByID.get(rootID) ?? false } : {})
      })
      for (const child of root.children) {
        rows.push({
          id: `${rootID}:file:${encodeURIComponent(child.key)}`,
          name: child.name,
          kind: child.kind,
          sourceName: common.sourceName,
          targetName: common.targetName,
          sourcePath: child.path,
          targetPath: common.targetPath,
          loaded: child.loaded,
          total: child.total,
          startedAt: projection.startedAt,
          endedAt: child.status === 'running' ? null : (projection.speedEndedAt || job.endedAt || Date.now()),
          speedEndedAt: child.status === 'running' ? null : (projection.speedEndedAt || job.endedAt || Date.now()),
          pausedMs: projection.pausedMs,
          status: child.status,
          error: child.error,
          paused: Boolean(job.paused) && child.status === 'running',
          cancelled: projection.cancelled,
          parentID: rootID,
          nativeDragOwnerID: job.id
        })
      }
    }
    transferItems.value = mergeNativeDragRows(transferItems.value, job.id, rows)
  }
  transferItems.value = retainTransferHistory(transferItems.value)
  if (inserted) transferPanelMode.value = 'transfers'
  nextTick(updateTransferScrollbars)
}
async function cancelDragJob(job: NativeDragJob) {
  try { await cancelNativeDragJob(job.id) }
  catch (error) { ElMessage.error(error instanceof Error ? error.message : t('sftp.dragOutFailed')) }
}
function handleNativeDragEscape(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.repeat || event.defaultPrevented || exportDragActive.value) return
  if (isEditableTarget(event.target) || document.querySelector('.el-overlay, .upload-conflict-backdrop')) return
  if (!sftpRoot.value?.getClientRects().length) return
  const job = nativeDragJobs.value.find(canCancelNativeDragJob)
  if (job) { event.preventDefault(); void cancelDragJob(job) }
}
// Set while a native drag-out is in flight, so a drop back inside the launcher
// can still be recognised if the text marker does not survive the round trip.
let pendingNativeDrag: { payload: DragPayload } | null = null
let nativeDragSettled = false
const conflictDialog = ref<ConflictDialogState>({
  visible: false,
  name: '',
  applyAll: false,
  allowOverwrite: true,
  resolve: null
})
const conflictQueue: { name: string; allowOverwrite: boolean; resolve: (result: UploadConflictResolution) => void }[] = []
const contextMenu = ref<ContextMenuState>({
  visible: false,
  x: 0,
  y: 0,
  pane: null,
  entry: null,
  blank: false,
  opensLeft: false
})

// Files copied from a pane, so they can be pasted after switching directories.
interface FileClipboard {
  kind: TabKind
  session?: string
  profileName?: string
  path: string
  entries: FileEntry[]
}
const fileClipboard = ref<FileClipboard | null>(null)

// Archive capabilities per host: "local" for the local pane, the SFTP session id
// for a remote one. Probed once per host and refreshed by the backend TTL.
const archiveToolsByKey = ref<Record<string, ArchiveTools>>({})
const transferContextMenu = ref<TransferContextMenuState>({
  visible: false,
  x: 0,
  y: 0,
  item: null
})
const tabContextMenu = ref<TabContextMenuState>({
  visible: false,
  x: 0,
  y: 0,
  pane: null,
  tabID: ''
})
const openMenuLabel = computed(() => {
  const pane = contextMenu.value.pane
  const entry = contextMenu.value.entry
  if (!pane || !entry || !isSelected(pane, entry)) return t('sftp.open')
  const count = selectedEntries(pane).filter(item => !item.is_dir).length
  return count > 1 ? `${t('sftp.open')} (${count})` : t('sftp.open')
})
const tabDrag = reactive<TabDragState>({
  active: false,
  pane: 'left',
  tabID: '',
  targetPane: 'left',
  targetID: '',
  position: 'before',
  overPane: 'left'
})

const panes = reactive<Record<PaneName, PaneState>>({
  left: makePane(),
  right: makePane()
})

let columnResizeStartX = 0
let columnResizeStartSize = 0
let columnResizeStartTime = 0
let previousBodyCursor = ''
let previousBodyUserSelect = ''
let pressPane: PaneName | null = null
let pressIndex: number | null = null
let pressStartX = 0
let pressStartY = 0
let longPressTimer: number | null = null
type RowClickGesture = { time: number; x: number; y: number }
const lastRowClicks: Record<PaneName, RowClickGesture | null> = { left: null, right: null }
let pendingSelectionCollapse: { pane: PaneName; path: string } | null = null
let blankDragStartX = 0
let blankDragStartY = 0
let blankDragCurrentX = 0
let blankDragCurrentY = 0
let lastOpenSyncSeq = 0
let openSyncPollTimer: number | undefined
let openSyncPolling = false
let scrollResizeObserver: ResizeObserver | null = null
let activeScrollbarDrag: ScrollbarDragState | null = null
let activeTransferScrollbarDrag: TransferScrollbarDragState | null = null
const deletingPanes = new Set<PaneName>()
const inspectingPanes = new Set<PaneName>()

const activeTransferSummary = computed(() => {
  const running = transferItems.value.filter(item => item.status === 'running').length + downloadJobs.value.filter(downloadActive).length
  if (running > 0) return t('sftp.runningSummary', { count: running })
  const done = transferItems.value.filter(item => item.status === 'done').length + downloadJobs.value.filter(job => job.state === 'saved').length
  const failed = transferItems.value.filter(item => item.status === 'error').length + downloadJobs.value.filter(job => job.state === 'failed').length
  if (done || failed) return t('sftp.doneFailedSummary', { done, failed })
  return t('sftp.waitingTransfers')
})

const visibleTransferItems = computed(() => {
  const topLevel: TransferItem[] = []
  const childrenByParent = new Map<string, TransferItem[]>()
  for (const item of transferItems.value) {
    if (!item.parentID) {
      topLevel.push(item)
      continue
    }
    const children = childrenByParent.get(item.parentID)
    if (children) children.push(item)
    else childrenByParent.set(item.parentID, [item])
  }
  const visible: TransferItem[] = []
  for (const item of topLevel) {
    visible.push(item)
    if (item.isGroup && item.expanded) {
      visible.push(...(childrenByParent.get(item.id) || []))
    }
  }
  return visible
})

const visibleEntriesByPane = computed<Record<PaneName, FileEntry[]>>(() => ({
  left: visibleEntriesForPane('left'),
  right: visibleEntriesForPane('right')
}))

const fileNameCollator = computed(() => new Intl.Collator(locale.value === 'zh' ? 'zh-CN' : 'en-US', {
  numeric: true,
  sensitivity: 'base'
}))

function makePane(): PaneState {
  return {
    tabs: [],
    active: '',
    newMenuOpen: false,
    dropActive: false,
    treeRef: null,
    bodyRef: null,
    bodyScrollTop: 0,
    bodyViewportHeight: 0,
    rowSlotHeight: FILE_ROW_SLOT_HEIGHT,
    parentRowSlotHeight: FILE_ROW_SLOT_HEIGHT,
    sizeColumnWidth: DEFAULT_SIZE_COLUMN_WIDTH,
    timeColumnWidth: DEFAULT_TIME_COLUMN_WIDTH,
    sortKey: 'name',
    sortDirection: 'asc',
    scrollState: {
      showVertical: false,
      showHorizontal: false,
      verticalThumbSize: FLOATING_SCROLLBAR_MIN_THUMB,
      verticalThumbOffset: 0,
      horizontalThumbSize: FLOATING_SCROLLBAR_MIN_THUMB,
      horizontalThumbOffset: 0
    },
    focusedPath: ''
  }
}

function newID() {
  return crypto.randomUUID ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(16).slice(2)}`
}

function activeTab(paneName: PaneName) {
  const pane = panes[paneName]
  return pane.tabs.find(tab => tab.id === pane.active) || pane.tabs[0]
}

function tabByID(paneName: PaneName, tabID: string) {
  return panes[paneName].tabs.find(tab => tab.id === tabID)
}

// A tab can be dragged to the other pane while an async operation is pending,
// so completion handlers must look it up across panes, not in the origin pane.
function locateTab(tabID: string): { pane: PaneName; tab: FileTab } | null {
  for (const paneName of paneNames) {
    const tab = tabByID(paneName, tabID)
    if (tab) return { pane: paneName, tab }
  }
  return null
}

function activateTab(paneName: PaneName, tabID: string) {
  clearPaneGestures(paneName)
  panes[paneName].active = tabID
  nextTick(() => {
    measureRowMetrics(paneName)
    updateVirtualMetrics(paneName)
  })
}

function setFocusedPane(paneName: PaneName) {
  focusedPane.value = paneName
}

const SFTP_SHOW_HIDDEN_KEY = 'chemssh-launcher.sftp-show-hidden'
const SFTP_BOOKMARKS_KEY = 'chemssh-launcher.sftp-bookmarks'
const SFTP_WORKSPACE_KEY = 'chemssh-launcher.sftp-workspace.v1'

interface StoredSftpTab {
  kind: TabKind
  path: string
  profileID?: string
}

interface StoredSftpPane {
  tabs: StoredSftpTab[]
  activeIndex: number
}

interface StoredSftpWorkspace {
  left: StoredSftpPane
  right: StoredSftpPane
}

let workspaceHydrated = false
let workspaceSaveTimer: number | null = null
let viewDisposed = false
const pendingRemoteDials = new Set<Promise<void>>()
const pendingSftpCloses = new Set<Promise<unknown>>()
let frameCleanup: Promise<void> | null = null

function closeSftpFrame() {
  if (frameCleanup) return frameCleanup
  persistSftpWorkspace()
  viewDisposed = true
  cancelConflicts()
  for (const id of queuedTransferWakers.keys()) signalTransferReady(id)
  frameCleanup = (async () => {
    for (const paneName of paneNames) {
      for (const tab of panes[paneName].tabs) {
        if (tab.kind !== 'remote' || !tab.session) continue
        const sessionID = tab.session
        tab.session = undefined
        void disconnectAfterDownloads(sessionID)
      }
    }
    await Promise.allSettled([...pendingRemoteDials])
    await Promise.allSettled([...pendingSftpCloses])
  })()
  return frameCleanup
}
const connectingRemoteTabIDs = new Set<string>()

function persistSftpWorkspace() {
  if (!workspaceHydrated) return
  if (workspaceSaveTimer !== null) {
    window.clearTimeout(workspaceSaveTimer)
    workspaceSaveTimer = null
  }
  const serializePane = (paneName: PaneName): StoredSftpPane => {
    const pane = panes[paneName]
    const savedTabs: StoredSftpTab[] = pane.tabs.slice(0, 20).map(tab => ({
      kind: tab.kind,
      path: (tab.loadedPath || tab.path || (tab.kind === 'remote' ? '.' : home.value)).trim() || (tab.kind === 'remote' ? '.' : home.value),
      ...(tab.kind === 'remote' && tab.profileID ? { profileID: tab.profileID } : {}),
    }))
    const activeIdx = Math.max(0, pane.tabs.findIndex(tab => tab.id === pane.active))
    return {
      tabs: savedTabs,
      activeIndex: Math.min(activeIdx, Math.max(0, savedTabs.length - 1)),
    }
  }
  const payload: StoredSftpWorkspace = {
    left: serializePane('left'),
    right: serializePane('right'),
  }
  try {
    localStorage.setItem(SFTP_WORKSPACE_KEY, JSON.stringify(payload))
  } catch {
    // ignore storage errors
  }
}

function schedulePersistSftpWorkspace() {
  if (!workspaceHydrated) return
  if (workspaceSaveTimer !== null) window.clearTimeout(workspaceSaveTimer)
  workspaceSaveTimer = window.setTimeout(() => {
    workspaceSaveTimer = null
    persistSftpWorkspace()
  }, 150)
}

function readStoredSftpWorkspace(): StoredSftpWorkspace | null {
  try {
    const raw = localStorage.getItem(SFTP_WORKSPACE_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<StoredSftpWorkspace> | null
    if (!parsed || typeof parsed !== 'object') return null
    const validRemoteIDs = new Set(remoteProfiles.value.map(profile => profile.id))
    const parsePane = (input: unknown): StoredSftpPane => {
      const pane = input as Partial<StoredSftpPane> | null
      if (!pane || !Array.isArray(pane.tabs)) return { tabs: [], activeIndex: 0 }
      const tabs: StoredSftpTab[] = []
      for (const item of pane.tabs.slice(0, 20)) {
        if (!item || typeof item !== 'object') continue
        const kind = item.kind === 'remote' ? 'remote' : item.kind === 'local' ? 'local' : null
        if (!kind) continue
        if (kind === 'remote') {
          if (typeof item.profileID !== 'string' || !validRemoteIDs.has(item.profileID)) continue
          tabs.push({
            kind: 'remote',
            profileID: item.profileID,
            path: typeof item.path === 'string' && item.path.trim() ? item.path.trim() : '.',
          })
        } else {
          tabs.push({
            kind: 'local',
            path: typeof item.path === 'string' && item.path.trim() ? item.path.trim() : home.value,
          })
        }
      }
      const rawIdx = typeof pane.activeIndex === 'number' && Number.isFinite(pane.activeIndex) ? Math.floor(pane.activeIndex) : 0
      return {
        tabs,
        activeIndex: Math.max(0, Math.min(rawIdx, Math.max(0, tabs.length - 1))),
      }
    }
    const left = parsePane(parsed.left)
    const right = parsePane(parsed.right)
    if (!left.tabs.length && !right.tabs.length) return null
    return { left, right }
  } catch {
    return null
  }
}

watch(
  () => paneNames.map(paneName => ({
    active: panes[paneName].active,
    tabs: panes[paneName].tabs.map(tab => ({
      id: tab.id,
      kind: tab.kind,
      path: tab.loadedPath || tab.path,
      profileID: tab.profileID || '',
    })),
  })),
  () => schedulePersistSftpWorkspace(),
  { deep: true }
)

function readStoredShowHidden(): boolean {
  try {
    return localStorage.getItem(SFTP_SHOW_HIDDEN_KEY) === '1'
  } catch {
    return false
  }
}

function writeStoredShowHidden(enabled: boolean) {
  try {
    localStorage.setItem(SFTP_SHOW_HIDDEN_KEY, enabled ? '1' : '0')
  } catch {
    // ignore storage failures
  }
}

function loadStoredBookmarks(): Record<string, string[]> {
  try {
    const raw = localStorage.getItem(SFTP_BOOKMARKS_KEY)
    if (!raw) return {}
    const parsed = JSON.parse(raw)
    if (parsed && typeof parsed === 'object') return parsed as Record<string, string[]>
  } catch {
    // ignore corrupt bookmarks
  }
  return {}
}

const bookmarksByTarget = reactive<Record<string, string[]>>(loadStoredBookmarks())
const pathEditing = reactive<Record<PaneName, boolean>>({ left: false, right: false })
const paneFilters = reactive<Record<PaneName, string>>({ left: '', right: '' })
const pathInputRefs: Record<PaneName, any> = { left: null, right: null }
const filterInputRefs: Record<PaneName, HTMLInputElement | null> = { left: null, right: null }

function setPathInputRef(paneName: PaneName, el: unknown) {
  pathInputRefs[paneName] = el || null
}

function setFilterInputRef(paneName: PaneName, el: unknown) {
  filterInputRefs[paneName] = el instanceof HTMLInputElement ? el : null
}

function bookmarkTargetKey(tab: FileTab | undefined): string {
  if (!tab) return ''
  return tab.kind === 'local' ? 'local' : `remote:${tab.profileID || tab.profileName || 'unknown'}`
}

function persistBookmarks() {
  try {
    localStorage.setItem(SFTP_BOOKMARKS_KEY, JSON.stringify({ ...bookmarksByTarget }))
  } catch {
    // ignore storage failures
  }
}

function paneBookmarks(paneName: PaneName): string[] {
  const key = bookmarkTargetKey(activeTab(paneName))
  return key ? (bookmarksByTarget[key] || []) : []
}

function isCurrentPathBookmarked(paneName: PaneName): boolean {
  const tab = activeTab(paneName)
  if (!tab) return false
  const current = (tab.loadedPath || tab.path || '').trim()
  if (!current) return false
  return paneBookmarks(paneName).includes(current)
}

function toggleCurrentBookmark(paneName: PaneName) {
  const tab = activeTab(paneName)
  const key = bookmarkTargetKey(tab)
  if (!tab || !key) return
  const current = (tab.loadedPath || tab.path || '').trim()
  if (!current) return
  const list = bookmarksByTarget[key] ? [...bookmarksByTarget[key]] : []
  const idx = list.indexOf(current)
  if (idx >= 0) {
    list.splice(idx, 1)
  } else {
    list.unshift(current)
  }
  bookmarksByTarget[key] = list.slice(0, 30)
  persistBookmarks()
}

function removeBookmark(paneName: PaneName, path: string) {
  const key = bookmarkTargetKey(activeTab(paneName))
  if (!key || !bookmarksByTarget[key]) return
  bookmarksByTarget[key] = bookmarksByTarget[key].filter(item => item !== path)
  persistBookmarks()
}

function jumpToBookmark(paneName: PaneName, path: string) {
  setPath(paneName, path)
  void goPath(paneName)
}

function goHome(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return
  setPath(paneName, tab.kind === 'local' ? (home.value || '.') : '.')
  void goPath(paneName)
}

function pathBreadcrumbs(paneName: PaneName): Array<{ label: string; path: string }> {
  const tab = activeTab(paneName)
  const raw = (tab?.path || '').trim()
  if (!raw) return []
  const isWinDrive = tab?.kind === 'local' && /^[A-Za-z]:/.test(raw)
  if (isWinDrive) {
    const normalized = raw.replace(/\//g, '\\')
    const drive = normalized.slice(0, 2)
    const rest = normalized.slice(2).split('\\').filter(Boolean)
    const crumbs: Array<{ label: string; path: string }> = [{ label: `${drive}\\`, path: `${drive}\\` }]
    let acc = `${drive}\\`
    for (const part of rest) {
      acc = acc.endsWith('\\') ? `${acc}${part}` : `${acc}\\${part}`
      crumbs.push({ label: part, path: acc })
    }
    return crumbs
  }
  if (raw.startsWith('/')) {
    const parts = raw.split('/').filter(Boolean)
    const crumbs: Array<{ label: string; path: string }> = [{ label: '/', path: '/' }]
    let acc = ''
    for (const part of parts) {
      acc += `/${part}`
      crumbs.push({ label: part, path: acc })
    }
    return crumbs
  }
  const parts = raw.split('/').filter(Boolean)
  const crumbs: Array<{ label: string; path: string }> = []
  let acc = ''
  for (const part of parts) {
    acc = acc ? `${acc}/${part}` : part
    crumbs.push({ label: part, path: acc })
  }
  return crumbs.length ? crumbs : [{ label: raw, path: raw }]
}

function navigateBreadcrumb(paneName: PaneName, path: string) {
  const tab = activeTab(paneName)
  if (!tab || tab.path === path) return
  setPath(paneName, path)
  void goPath(paneName)
}

function beginPathEdit(paneName: PaneName) {
  if (!activeTab(paneName)) return
  pathEditing[paneName] = true
  void nextTick(() => {
    const comp = pathInputRefs[paneName]
    comp?.focus?.()
    comp?.select?.()
  })
}

function commitPathEdit(paneName: PaneName) {
  normalizePathEdit(paneName)
  void goPath(paneName)
}

function normalizePathEdit(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (tab) tab.path = trimPathInput(tab.path)
  pathEditing[paneName] = false
}

function cancelPathEdit(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (tab) tab.path = tab.loadedPath || tab.path
  pathEditing[paneName] = false
}

function localTab(path: string): FileTab {
  return {
    id: newID(),
    kind: 'local',
    title: `${t('sftp.local')}:${baseName(path) || path}`,
    path,
    loadedPath: path,
    entries: [],
    selected: [],
    loading: false,
    showHidden: readStoredShowHidden(),
    anchorPath: '',
    history: []
  }
}

function pendingRemoteTab(profile: Profile, path: string): FileTab {
  const initialPath = path || '.'
  return {
    id: newID(),
    kind: 'remote',
    title: `${profile.name || t('sftp.remote')}:${baseName(initialPath, 'remote') || initialPath}`,
    path: initialPath,
    loadedPath: initialPath,
    entries: [],
    selected: [],
    loading: true,
    showHidden: readStoredShowHidden(),
    anchorPath: '',
    history: [],
    profileID: profile.id,
    profileName: profile.name || profile.ssh_host,
    connecting: true
  }
}

function tabTitle(tab: FileTab) {
  if (tab.kind === 'local') return tab.path
  const title = [tab.profileName || t('sftp.remote'), tab.path].join(' ')
  return tab.disconnected ? title + ' — ' + t('sftp.serverUnreachable') : title
}

function tabLabel(tab: FileTab) {
  const name = baseName(tab.path, tab.kind) || tab.path
  if (tab.kind === 'local') return `${t('sftp.local')}:${name}`
  return `${tab.profileName || t('sftp.remote')}:${name}`
}

function paneLabel(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return ''
  const count = tab.selected.length
  const base = tab.kind === 'remote'
    ? t('sftp.paneRemote', { name: tab.profileName || t('sftp.remote') })
    : t('sftp.paneLocal')
  return count > 0 ? `${base}${t('sftp.selectedSuffix', { count })}` : base
}

function transferEndpointName(tab: FileTab | null | undefined) {
  if (!tab) return t('sftp.unknown')
  return tab.kind === 'remote' ? (tab.profileName || tab.profileID || t('sftp.remoteServer')) : t('sftp.local')
}

function transferEndpointLabel(name: string) {
  if (name === '本地' || name === 'Local') return t('sftp.local')
  if (name === '远程服务器' || name === 'Remote server') return t('sftp.remoteServer')
  if (name === '未知' || name === 'Unknown') return t('sftp.unknown')
  return name
}

function setUploadInput(paneName: PaneName, kind: UploadKind, el: unknown) {
  if (el instanceof HTMLInputElement) uploadInputs[paneName][kind] = el
}

function setTreeRef(paneName: PaneName, el: unknown) {
  const nextEl = el instanceof HTMLElement ? el : null
  if (panes[paneName].treeRef === nextEl) return
  panes[paneName].treeRef = nextEl
  observeScrollElement(nextEl)
}

function setBodyRef(paneName: PaneName, el: unknown) {
  const nextEl = el instanceof HTMLElement ? el : null
  if (panes[paneName].bodyRef === nextEl) return
  panes[paneName].bodyRef = nextEl
  observeScrollElement(nextEl)
  nextTick(() => {
    measureRowMetrics(paneName)
    updateVirtualMetrics(paneName)
  })
}

function setTransferListRef(el: unknown) {
  const nextEl = el instanceof HTMLElement ? el : null
  if (transferListRef.value === nextEl) return
  transferListRef.value = nextEl
  observeScrollElement(nextEl)
  nextTick(updateTransferScrollbars)
}

function observeScrollElement(el: HTMLElement | null) {
  if (!el || !scrollResizeObserver) return
  scrollResizeObserver.observe(el)
}

function log(message: string) {
  transferLogs.value.push(`${new Date().toLocaleTimeString()}  ${message}`)
  if (transferLogs.value.length > 200) transferLogs.value = transferLogs.value.slice(-200)
  nextTick(() => transferLogScroller.scrollToBottom())
}

function createTransferItem(input: Pick<TransferItem, 'name' | 'kind' | 'sourceName' | 'targetName' | 'sourcePath' | 'targetPath' | 'total'> & Partial<Pick<TransferItem, 'parentID' | 'isGroup' | 'expanded' | 'retry' | 'serverSide'>>) {
  const item: TransferItem = {
    id: newID(),
    ...input,
    loaded: 0,
    startedAt: Date.now(),
    endedAt: null,
    status: 'running',
    error: '',
    paused: false,
    cancelled: false,
    retrying: false,
    attempt: 0,
    maxAttempts: 0
  }
  transferItems.value.unshift(item)
  transferItems.value = retainTransferHistory(transferItems.value)
  transferPanelMode.value = 'transfers'
  nextTick(updateTransferScrollbars)
  return transferItems.value.find(current => current.id === item.id) || item
}

function updateTransferItem(item: TransferItem, loaded: number, total = item.total) {
  const target = currentTransferItem(item)
  target.loaded = Math.max(0, loaded)
  target.total = Math.max(total || 0, target.loaded)
  if (target.parentID) syncTransferGroup(target.parentID)
  touchTransferItems()
  nextTick(updateTransferScrollbars)
}

function finishTransferItem(item: TransferItem, status: TransferStatus, error = '') {
  const target = currentTransferItem(item)
  target.status = status
  target.error = error
  target.endedAt = Date.now()
  target.paused = false
  target.committing = false
  target.retrying = false
  signalTransferReady(target.id)
  target.attempt = 0
  if (status === 'error' && (error === t('sftp.transferCancelled') || isTransferCancellation(new Error(error)))) {
    target.cancelled = true
  }
  if (status === 'done' && target.total > 0) target.loaded = target.total
  if (target.parentID) syncTransferGroup(target.parentID)
  touchTransferItems()
  nextTick(updateTransferScrollbars)
}

function restartTransferItem(item: TransferItem) {
  const target = currentTransferItem(item)
  target.status = 'running'
  target.error = ''
  target.cancelled = false
  target.paused = false
  target.retrying = false
  target.attempt = 0
  target.endedAt = null
  target.startedAt = Date.now()
  if (target.parentID) syncTransferGroup(target.parentID)
  touchTransferItems()
}

function currentTransferItem(item: TransferItem) {
  return transferItems.value.find(current => current.id === item.id) || item
}

function touchTransferItems() {
  transferItems.value = [...transferItems.value]
}

function syncTransferGroup(groupID: string) {
  const group = transferItems.value.find(item => item.id === groupID)
  if (!group || group.nativeDragID) return
  const children = transferItems.value.filter(item => item.parentID === groupID)
  if (children.length === 0) return
  group.total = children.reduce((sum, item) => sum + item.total, 0)
  group.loaded = children.reduce((sum, item) => sum + item.loaded, 0)
  group.status = group.enumerating || children.some(item => item.status === 'running') ? 'running' : children.some(item => item.status === 'error') ? 'error' : 'done'
  group.paused = group.status === 'running' && children.some(item => item.paused)
  group.retrying = group.status === 'running' && children.some(item => item.retrying)
  group.attempt = Math.max(0, ...children.filter(item => item.retrying).map(item => item.attempt || 0))
  group.maxAttempts = Math.max(0, ...children.filter(item => item.retrying).map(item => item.maxAttempts || 0))
  group.cancelled = children.every(item => item.cancelled)
  group.error = children.find(item => item.error)?.error || ''
  group.endedAt = group.status === 'running' ? null : Math.max(...children.map(item => item.endedAt || item.startedAt))
}

function toggleTransferGroup(item: TransferItem) {
  if (!item.isGroup) return
  item.expanded = !item.expanded
  nextTick(updateTransferScrollbars)
}

function transferGroupSummary(item: TransferItem) {
  if (!item.isGroup) return ''
  const children = transferItems.value.filter(child => child.parentID === item.id)
  if (children.length === 0) return ''
  const done = children.filter(child => child.status === 'done').length
  const failed = children.filter(child => child.status === 'error').length
  if (failed) return t('sftp.folderSummaryFailed', { done, total: children.length, failed })
  return t('sftp.folderSummary', { done, total: children.length })
}

function isTransferSelected(item: TransferItem) {
  return selectedTransferIDs.value.has(item.id)
}

function selectTransferRow(item: TransferItem, event: MouseEvent) {
  const visible = visibleTransferItems.value
  const currentIndex = visible.findIndex(entry => entry.id === item.id)
  if (event.shiftKey && transferAnchorID.value) {
    const anchorIndex = visible.findIndex(entry => entry.id === transferAnchorID.value)
    const start = anchorIndex >= 0 ? anchorIndex : currentIndex
    const from = Math.min(start, currentIndex)
    const to = Math.max(start, currentIndex)
    selectedTransferIDs.value = new Set(visible.slice(from, to + 1).map(entry => entry.id))
    return
  }
  if (event.ctrlKey || event.metaKey) {
    const next = new Set(selectedTransferIDs.value)
    if (next.has(item.id)) next.delete(item.id)
    else next.add(item.id)
    selectedTransferIDs.value = next
    transferAnchorID.value = item.id
    return
  }
  selectedTransferIDs.value = new Set([item.id])
  transferAnchorID.value = item.id
}

function selectedTransferTargets(item: TransferItem | null) {
  if (!item) return []
  if (!selectedTransferIDs.value.has(item.id)) return [item]
  return visibleTransferItems.value.filter(entry => selectedTransferIDs.value.has(entry.id))
}

function clearTransferPanel() {
  if (transferPanelMode.value === 'logs') {
    transferLogs.value = []
    nextTick(() => transferLogScroller.scrollToBottom(true))
    return
  }
  nativeDownloads.clearFinished()
  for (const item of transferItems.value) {
    if (item.status !== 'running' && item.nativeDragID) clearedNativeTransfers.add(item.nativeDragID)
  }
  transferItems.value = transferItems.value.filter(item => item.status === 'running')
  selectedTransferIDs.value = new Set([...selectedTransferIDs.value].filter(id => transferItems.value.some(item => item.id === id)))
}

function runningTransferCount() {
  // Native jobs are counted directly by the host close interceptor. Do not
  // duplicate them in the HTTP counter, which can outlive this page.
  return transferItems.value.filter(item => item.status === 'running' && !item.isGroup && !item.nativeDragOwnerID && !item.nativeDragID).length
}

const runningCount = computed(() => runningTransferCount())

watch(runningCount, count => {
  postJSON('/api/transfer-count', { count }).catch(() => undefined)
})

watch(transferPanelMode, mode => {
  if (mode === 'logs') nextTick(() => transferLogScroller.scrollToBottom(true))
  else nextTick(updateTransferScrollbars)
})

function handleBeforeUnload(event: BeforeUnloadEvent) {
  persistSftpWorkspace()
  const running = transferItems.value.filter(item => item.status === 'running' && !item.isGroup && !item.nativeDragOwnerID).length
  if (running <= 0) return
  const message = t('sftp.closeDuringTransfer', { count: running })
  event.preventDefault()
  event.returnValue = message
  return message
}

function transferPercent(item: TransferItem) {
  if (item.status === 'done') return 100
  if (!item.total) return item.loaded > 0 ? 100 : 0
  return Math.min(99, Math.floor((item.loaded / item.total) * 100))
}

function transferPercentText(item: TransferItem) {
  if (item.status === 'done') return '100%'
  if (!item.total) return item.loaded > 0 ? '100%' : '0%'
  const precise = (item.loaded / item.total) * 100
  if (precise >= 99) return '99%'
  if (precise >= 1) return `${Math.floor(precise)}%`
  // A large transfer can sit below 1% for minutes; rounding to 0% makes the
  // row look stalled even though bytes are moving.
  return precise > 0 ? `${precise.toFixed(2)}%` : '0%'
}

function transferStatusLabel(item: TransferItem) {
  if (item.status === 'done') return t('sftp.statusDone')
  if (item.cancelled) return t('sftp.statusCancelled')
  if (item.status === 'error') return t('sftp.statusError')
  if (item.enumerating) return t('sftp.statusEnumerating')
  if (item.serverSide) return t('sftp.statusServerCopy')
  if (item.paused) return t('sftp.statusPaused')
  if (item.nativeDragState) return t(`sftp.dragJob.${item.nativeDragState}`)
  if (item.retrying) return transferRetryLabel(item)
  return t('sftp.statusRunning')
}

function transferRetryLabel(item: TransferItem) {
  return t('sftp.statusRetrying', { attempt: item.attempt || 1, max: item.maxAttempts || 0 })
}

function transferActiveElapsed(item: TransferItem, forSpeed = false) {
  const end = forSpeed
    ? (item.speedEndedAt ?? item.endedAt ?? Date.now())
    : (item.endedAt ?? Date.now())
  const pausedMs = Math.max(0, item.pausedMs || 0)
  return Math.max(0.001, (end - item.startedAt - pausedMs) / 1000)
}

function transferSpeed(item: TransferItem) {
  if (item.nativeDragState === 'delivering') return '—'
  if (item.paused) return t('sftp.statusPaused')
  if (item.retrying) return t('sftp.waitingData')
  if (item.loaded <= 0) return t('sftp.waitingData')
  const elapsed = transferActiveElapsed(item, true)
  const formatted = formatBytes(item.loaded / elapsed)
  return formatted ? `${formatted}/s` : t('sftp.waitingData')
}

function transferElapsed(item: TransferItem) {
  return formatDuration(transferActiveElapsed(item, false))
}

function transferEta(item: TransferItem) {
  if (item.nativeDragState === 'delivering') return t('sftp.waitingEstimate')
  if (item.paused) return t('sftp.statusPaused')
  if (item.retrying) return t('sftp.waitingEstimate')
  if (item.status !== 'running') return t('sftp.seconds', { seconds: 0 })
  if (!item.total || item.loaded <= 0) return t('sftp.waitingEstimate')
  const elapsed = transferActiveElapsed(item, true)
  const speed = item.loaded / elapsed
  if (speed <= 0) return t('sftp.waitingEstimate')
  return formatDuration((item.total - item.loaded) / speed)
}

function formatDuration(seconds: number) {
  const total = Math.max(0, Math.round(seconds))
  const minutes = Math.floor(total / 60)
  const rest = total % 60
  if (minutes <= 0) return t('sftp.seconds', { seconds: rest })
  const hours = Math.floor(minutes / 60)
  const mins = minutes % 60
  if (hours <= 0) return t('sftp.minutesSeconds', { minutes, seconds: rest })
  return t('sftp.hoursMinutes', { hours, minutes: mins })
}

async function withHostKey<T>(path: string, payload: Record<string, unknown>) {
  try {
    return await postJSON<T>(path, payload)
  } catch (error) {
    const hostKey = hostKeyFromError(error)
    if (!hostKey) throw error
    if (viewDisposed) throw 'cancel'
    const trust = await confirmHostKey(hostKey)
    if (viewDisposed) throw 'cancel'
    return await postJSON<T>(path, { ...payload, ...trust })
  }
}

function visibleEntries(paneName: PaneName) {
  return visibleEntriesByPane.value[paneName]
}

function visibleEntriesForPane(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return []
  let entries = tab.showHidden ? tab.entries : tab.entries.filter(entry => !entry.name.startsWith('.'))
  const filter = paneFilters[paneName].trim().toLowerCase()
  if (filter) {
    entries = entries.filter(entry => entry.name.toLowerCase().includes(filter))
  }
  return sortEntries(paneName, entries)
}

function rawFileEntries(entries: FileEntry[] | undefined): FileEntry[] {
  return markRaw(Array.isArray(entries) ? entries : [])
}

function parentSlotHeight(paneName: PaneName) {
  return parentDirectoryEntry(paneName) ? panes[paneName].parentRowSlotHeight : 0
}

function measureRowMetrics(paneName: PaneName) {
  const pane = panes[paneName]
  const body = pane.bodyRef
  if (!body || body.clientHeight <= 0) return

  const rows = body.querySelectorAll<HTMLElement>('.file-row:not(.file-parent-row)')
  const first = rows[0]
  const rowStyle = first ? getComputedStyle(first) : null
  const firstRowHeight = first ? first.getBoundingClientRect().height : 0
  const firstRowMarginTop = rowStyle ? parseFloat(rowStyle.marginTop) || 0 : 0
  const firstRowMarginBottom = rowStyle ? parseFloat(rowStyle.marginBottom) || 0 : 0
  const measuredRowStep = first && rows.length > 1
    ? rows[1].getBoundingClientRect().top - first.getBoundingClientRect().top
    : 0

  const parent = body.querySelector<HTMLElement>('.file-parent-row')
  const parentStyle = parent ? getComputedStyle(parent) : null
  const next = computeRowMetricsUpdate(
    { rowSlotHeight: pane.rowSlotHeight, parentRowSlotHeight: pane.parentRowSlotHeight },
    {
      bodyClientHeight: body.clientHeight,
      firstRowHeight,
      firstRowMarginTop,
      firstRowMarginBottom,
      measuredRowStep,
      hasParentRow: Boolean(parent),
      parentHeight: parent ? parent.getBoundingClientRect().height : 0,
      parentMarginTop: parentStyle ? parseFloat(parentStyle.marginTop) || 0 : 0,
      parentMarginBottom: parentStyle ? parseFloat(parentStyle.marginBottom) || 0 : 0,
      hasOrdinaryRow: Boolean(first)
    }
  )
  if (pane.rowSlotHeight !== next.rowSlotHeight) pane.rowSlotHeight = next.rowSlotHeight
  if (pane.parentRowSlotHeight !== next.parentRowSlotHeight) pane.parentRowSlotHeight = next.parentRowSlotHeight
}

function virtualRange(paneName: PaneName) {
  const pane = panes[paneName]
  return computeVirtualRange({
    count: visibleEntries(paneName).length,
    rowSlotHeight: pane.rowSlotHeight,
    parentSlotHeight: parentSlotHeight(paneName),
    scrollTop: pane.bodyScrollTop,
    viewportHeight: pane.bodyViewportHeight || pane.bodyRef?.clientHeight || 0,
    overscan: VIRTUAL_ROW_OVERSCAN
  })
}

function virtualRows(paneName: PaneName): VirtualFileRow[] {
  const entries = visibleEntries(paneName)
  const range = virtualRange(paneName)
  return entries.slice(range.start, range.end).map((entry, offset) => ({
    entry,
    index: range.start + offset
  }))
}

function topSpacerHeight(paneName: PaneName) {
  const count = visibleEntries(paneName).length
  const range = virtualRange(paneName)
  return computeSpacerHeights(count, range, panes[paneName].rowSlotHeight).top
}

function bottomSpacerHeight(paneName: PaneName) {
  const count = visibleEntries(paneName).length
  const range = virtualRange(paneName)
  return computeSpacerHeights(count, range, panes[paneName].rowSlotHeight).bottom
}

function sortEntries(paneName: PaneName, entries: FileEntry[]) {
  const pane = panes[paneName]
  return [...entries].sort((a, b) => {
    const typeCompare = entryTypeRank(a) - entryTypeRank(b)
    if (typeCompare !== 0) return typeCompare
    const result = compareEntries(paneName, a, b)
    return pane.sortDirection === 'asc' ? result : -result
  })
}

function entryTypeRank(entry: FileEntry) {
  return entry.is_dir ? 0 : 1
}

function fileIconSourceName(entry: FileEntry) {
  if (entry.is_dir) return 'folder'
  // A link usually has no extension of its own; the target decides the icon.
  return entry.link_target || entry.name || entry.path
}

function fileIconURL(entry: FileEntry) {
  if (isTauriRuntime()) {
    return tauriFileIconURL(fileIconSourceName(entry), entry.is_dir, 16)
  }
  const params = new URLSearchParams({
    name: fileIconSourceName(entry),
    is_dir: entry.is_dir ? '1' : '0',
    size: '16'
  })
  return `/api/file-icon?${params.toString()}`
}

function entryTooltip(entry: FileEntry) {
  if (!entry.is_symlink) return entry.path
  if (entry.link_broken) {
    return entry.link_target
      ? t('sftp.linkTargetMissingWithTarget', { path: entry.path, target: entry.link_target })
      : t('sftp.linkTargetMissing', { path: entry.path })
  }
  return entry.link_target
    ? t('sftp.symlinkTo', { path: entry.path, target: entry.link_target })
    : t('sftp.symlink', { path: entry.path })
}

function parentDirectoryIconURL(paneName: PaneName) {
  return fileIconURL(parentDirectoryEntry(paneName) || {
    name: '..',
    path: '..',
    is_dir: true,
    size: 0,
    mode: '',
    mod_time: ''
  })
}

function systemIconFailed(entry: FileEntry) {
  return failedSystemIconKeys.value.has(systemIconKey(entry))
}

function markSystemIconFailed(entry: FileEntry) {
  failedSystemIconKeys.value = new Set([...failedSystemIconKeys.value, systemIconKey(entry)])
}

function markSystemIconLoaded(entry: FileEntry) {
  clearSystemIconFailure(systemIconKey(entry))
}

function parentDirectoryIconFailed(paneName: PaneName) {
  const entry = parentDirectoryEntry(paneName)
  return entry ? systemIconFailed(entry) : false
}

function markParentDirectoryIconLoaded(paneName: PaneName) {
  const entry = parentDirectoryEntry(paneName)
  if (entry) markSystemIconLoaded(entry)
}

function markParentDirectoryIconFailed(paneName: PaneName) {
  const entry = parentDirectoryEntry(paneName)
  if (entry) markSystemIconFailed(entry)
}

function systemIconKey(entry: FileEntry) {
  if (entry.is_dir) return 'dir'
  const pathKey = (entry.path || entry.name || '').trim().toLowerCase()
  return `${iconExtension(fileIconSourceName(entry))}:${pathKey}`
}

function iconExtension(value: string) {
  const clean = (value || '').trim().toLowerCase()
  const lastSlash = Math.max(clean.lastIndexOf('/'), clean.lastIndexOf('\\'))
  const base = lastSlash >= 0 ? clean.slice(lastSlash + 1) : clean
  const dot = base.lastIndexOf('.')
  return dot >= 0 ? base.slice(dot) : 'file'
}

function clearSystemIconFailure(key: string) {
  if (!failedSystemIconKeys.value.has(key)) return
  const next = new Set(failedSystemIconKeys.value)
  next.delete(key)
  failedSystemIconKeys.value = next
}

function compareEntries(paneName: PaneName, a: FileEntry, b: FileEntry) {
  const key = panes[paneName].sortKey
  let result = 0
  if (key === 'name') {
    result = nameCompare(a.name, b.name)
  } else if (key === 'size') {
    result = (a.is_dir ? -1 : a.size ?? -1) - (b.is_dir ? -1 : b.size ?? -1)
  } else {
    result = timestamp(a.mod_time) - timestamp(b.mod_time)
  }
  return result === 0 ? nameCompare(a.name, b.name) : result
}

function nameCompare(a: string, b: string) {
  return fileNameCollator.value.compare(a, b)
}

function timestamp(value: string) {
  const time = new Date(value).getTime()
  return Number.isNaN(time) ? 0 : time
}

function sortAria(paneName: PaneName, key: SortKey) {
  const pane = panes[paneName]
  if (pane.sortKey !== key) return 'none'
  return pane.sortDirection === 'asc' ? 'ascending' : 'descending'
}

function sortTitle(paneName: PaneName, key: SortKey) {
  const field = key === 'name' ? t('sftp.name') : key === 'size' ? t('sftp.size') : t('sftp.modified')
  const pane = panes[paneName]
  if (pane.sortKey !== key) return t('sftp.sortBy', { field })
  const direction = pane.sortDirection === 'asc' ? t('sftp.sortAscending') : t('sftp.sortDescending')
  return t('sftp.sortByDirection', { field, direction })
}

function toggleSort(paneName: PaneName, key: SortKey) {
  const pane = panes[paneName]
  if (pane.sortKey === key) {
    pane.sortDirection = pane.sortDirection === 'asc' ? 'desc' : 'asc'
  } else {
    pane.sortKey = key
    pane.sortDirection = 'asc'
  }
  nextTick(() => updateVirtualMetrics(paneName))
}

function selectedEntries(paneName: PaneName) {
  const tab = activeTab(paneName)
  const filter = paneFilters[paneName].trim().toLowerCase()
  return tab?.selected.filter(entry => (tab.showHidden || !entry.name.startsWith('.')) &&
    (!filter || entry.name.toLowerCase().includes(filter))) || []
}

watch(() => [paneFilters.left, paneFilters.right], () => {
  for (const paneName of paneNames) {
    const tab = activeTab(paneName)
    if (!tab) continue
    tab.selected = selectedEntries(paneName)
    if (!tab.selected.some(entry => entry.path === tab.anchorPath)) tab.anchorPath = ''
  }
})

function isSelected(paneName: PaneName, entry: FileEntry) {
  return selectedEntries(paneName).some(item => item.path === entry.path)
}

// Footer summary: the selection when there is one, otherwise the whole listing.
function paneStatusText(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return ''
  const selected = tab.selected
  const items = selected.length > 0 ? selected : visibleEntries(paneName)
  const bytes = items.reduce((total, entry) => total + (entry.is_dir ? 0 : (entry.size ?? 0)), 0)
  const key = selected.length > 0 ? 'sftp.statusSelected' : 'sftp.statusDirectory'
  return t(key, { count: items.length, size: formatBytes(bytes) })
}

function isDragSource(paneName: PaneName, entry: FileEntry) {
  return Boolean(
    (dragging.value?.pane === paneName && dragging.value.paths.includes(entry.path)) ||
    exportDragPathSet.value.has(entry.path)
  )
}

function columnStyle(paneName: PaneName) {
  const pane = panes[paneName]
  return {
    '--file-size-col': `${pane.sizeColumnWidth}px`,
    '--file-time-col': `${pane.timeColumnWidth}px`
  }
}

function isColumnResizing(paneName: PaneName) {
  return activeColumnResize.value?.pane === paneName
}

function updateVirtualMetrics(paneName: PaneName) {
  const pane = panes[paneName]
  const body = pane.bodyRef
  if (!body) return
  pane.bodyScrollTop = body.scrollTop
  pane.bodyViewportHeight = body.clientHeight
  updateScrollbars(paneName)
}

function handleBodyScroll(paneName: PaneName) {
  updateVirtualMetrics(paneName)
}

function clamp(value: number, min: number, max: number) {
  if (max < min) return min
  return Math.min(Math.max(value, min), max)
}

function scrollStateForElement(body: HTMLElement) {
  const showVertical = body.scrollHeight > body.clientHeight + 1
  const showHorizontal = body.scrollWidth > body.clientWidth + 1
  const verticalTrack = Math.max(0, body.clientHeight - (showHorizontal ? 12 : 0))
  const horizontalTrack = Math.max(0, body.clientWidth - (showVertical ? 12 : 0))
  const maxScrollTop = Math.max(0, body.scrollHeight - body.clientHeight)
  const maxScrollLeft = Math.max(0, body.scrollWidth - body.clientWidth)
  const verticalThumbSize = showVertical
    ? clamp((body.clientHeight / body.scrollHeight) * verticalTrack, FLOATING_SCROLLBAR_MIN_THUMB, verticalTrack)
    : FLOATING_SCROLLBAR_MIN_THUMB
  const horizontalThumbSize = showHorizontal
    ? clamp((body.clientWidth / body.scrollWidth) * horizontalTrack, FLOATING_SCROLLBAR_MIN_THUMB, horizontalTrack)
    : FLOATING_SCROLLBAR_MIN_THUMB
  const verticalMaxOffset = Math.max(0, verticalTrack - verticalThumbSize)
  const horizontalMaxOffset = Math.max(0, horizontalTrack - horizontalThumbSize)

  return {
    showVertical,
    showHorizontal,
    verticalThumbSize,
    verticalThumbOffset: maxScrollTop <= 0 ? 0 : (body.scrollTop / maxScrollTop) * verticalMaxOffset,
    horizontalThumbSize,
    horizontalThumbOffset: maxScrollLeft <= 0 ? 0 : (body.scrollLeft / maxScrollLeft) * horizontalMaxOffset
  } satisfies ScrollState
}

function isSameScrollState(current: ScrollState, nextState: ScrollState) {
  return (
    current.showVertical === nextState.showVertical &&
    current.showHorizontal === nextState.showHorizontal &&
    Math.abs(current.verticalThumbSize - nextState.verticalThumbSize) < 0.5 &&
    Math.abs(current.verticalThumbOffset - nextState.verticalThumbOffset) < 0.5 &&
    Math.abs(current.horizontalThumbSize - nextState.horizontalThumbSize) < 0.5 &&
    Math.abs(current.horizontalThumbOffset - nextState.horizontalThumbOffset) < 0.5
  )
}

function updateScrollbars(paneName: PaneName) {
  const body = panes[paneName].bodyRef
  if (!body) return
  const nextState = scrollStateForElement(body)
  const current = panes[paneName].scrollState
  if (isSameScrollState(current, nextState)) return
  panes[paneName].scrollState = nextState
}

function updateTransferScrollbars() {
  const body = transferListRef.value
  if (!body) return
  const nextState = scrollStateForElement(body)
  if (isSameScrollState(transferScrollState.value, nextState)) return
  transferScrollState.value = nextState
}

function startScrollbarThumbDrag(paneName: PaneName, axis: ScrollbarAxis, event: PointerEvent) {
  const body = panes[paneName].bodyRef
  if (!body) return
  event.preventDefault()
  const scrollState = panes[paneName].scrollState
  const trackLength = axis === 'vertical'
    ? Math.max(0, body.clientHeight - (scrollState.showHorizontal ? 12 : 0))
    : Math.max(0, body.clientWidth - (scrollState.showVertical ? 12 : 0))
  const thumbSize = axis === 'vertical' ? scrollState.verticalThumbSize : scrollState.horizontalThumbSize
  activeScrollbarDrag = {
    pane: paneName,
    axis,
    pointerId: event.pointerId,
    startClient: axis === 'vertical' ? event.clientY : event.clientX,
    startScroll: axis === 'vertical' ? body.scrollTop : body.scrollLeft,
    maxScroll: axis === 'vertical' ? Math.max(0, body.scrollHeight - body.clientHeight) : Math.max(0, body.scrollWidth - body.clientWidth),
    maxThumbOffset: Math.max(0, trackLength - thumbSize)
  }
  const target = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  target?.setPointerCapture(event.pointerId)
  window.addEventListener('pointermove', handleScrollbarThumbMove)
  window.addEventListener('pointerup', stopScrollbarThumbDrag, { once: true })
  window.addEventListener('pointercancel', stopScrollbarThumbDrag, { once: true })
}

function handleScrollbarThumbMove(event: PointerEvent) {
  const drag = activeScrollbarDrag
  if (!drag || event.pointerId !== drag.pointerId) return
  const body = panes[drag.pane].bodyRef
  if (!body) return
  event.preventDefault()
  const client = drag.axis === 'vertical' ? event.clientY : event.clientX
  const delta = client - drag.startClient
  const scrollDelta = drag.maxThumbOffset <= 0 ? 0 : (delta / drag.maxThumbOffset) * drag.maxScroll
  if (drag.axis === 'vertical') body.scrollTop = drag.startScroll + scrollDelta
  else body.scrollLeft = drag.startScroll + scrollDelta
  updateVirtualMetrics(drag.pane)
}

function stopScrollbarThumbDrag() {
  activeScrollbarDrag = null
  window.removeEventListener('pointermove', handleScrollbarThumbMove)
  window.removeEventListener('pointerup', stopScrollbarThumbDrag)
  window.removeEventListener('pointercancel', stopScrollbarThumbDrag)
}

function handleScrollbarTrackPointerDown(paneName: PaneName, axis: ScrollbarAxis, event: PointerEvent) {
  const body = panes[paneName].bodyRef
  if (!body || !(event.target instanceof HTMLElement) || event.target.classList.contains('file-floating-scrollbar-thumb')) return
  event.preventDefault()
  const rect = event.currentTarget instanceof HTMLElement ? event.currentTarget.getBoundingClientRect() : null
  if (!rect) return
  if (axis === 'vertical') {
    const ratio = clamp((event.clientY - rect.top) / rect.height, 0, 1)
    body.scrollTop = ratio * Math.max(0, body.scrollHeight - body.clientHeight)
  } else {
    const ratio = clamp((event.clientX - rect.left) / rect.width, 0, 1)
    body.scrollLeft = ratio * Math.max(0, body.scrollWidth - body.clientWidth)
  }
  updateVirtualMetrics(paneName)
}

function startTransferScrollbarThumbDrag(axis: ScrollbarAxis, event: PointerEvent) {
  const body = transferListRef.value
  if (!body) return
  event.preventDefault()
  const state = transferScrollState.value
  const trackLength = axis === 'vertical'
    ? Math.max(0, body.clientHeight - (state.showHorizontal ? 12 : 0))
    : Math.max(0, body.clientWidth - (state.showVertical ? 12 : 0))
  const thumbSize = axis === 'vertical' ? state.verticalThumbSize : state.horizontalThumbSize
  activeTransferScrollbarDrag = {
    axis,
    pointerId: event.pointerId,
    startClient: axis === 'vertical' ? event.clientY : event.clientX,
    startScroll: axis === 'vertical' ? body.scrollTop : body.scrollLeft,
    maxScroll: axis === 'vertical' ? Math.max(0, body.scrollHeight - body.clientHeight) : Math.max(0, body.scrollWidth - body.clientWidth),
    maxThumbOffset: Math.max(0, trackLength - thumbSize)
  }
  const target = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  target?.setPointerCapture(event.pointerId)
  window.addEventListener('pointermove', handleTransferScrollbarThumbMove)
  window.addEventListener('pointerup', stopTransferScrollbarThumbDrag, { once: true })
  window.addEventListener('pointercancel', stopTransferScrollbarThumbDrag, { once: true })
}

function handleTransferScrollbarThumbMove(event: PointerEvent) {
  const drag = activeTransferScrollbarDrag
  const body = transferListRef.value
  if (!drag || !body || event.pointerId !== drag.pointerId) return
  event.preventDefault()
  const client = drag.axis === 'vertical' ? event.clientY : event.clientX
  const delta = client - drag.startClient
  const scrollDelta = drag.maxThumbOffset <= 0 ? 0 : (delta / drag.maxThumbOffset) * drag.maxScroll
  if (drag.axis === 'vertical') body.scrollTop = drag.startScroll + scrollDelta
  else body.scrollLeft = drag.startScroll + scrollDelta
  updateTransferScrollbars()
}

function stopTransferScrollbarThumbDrag() {
  activeTransferScrollbarDrag = null
  window.removeEventListener('pointermove', handleTransferScrollbarThumbMove)
  window.removeEventListener('pointerup', stopTransferScrollbarThumbDrag)
  window.removeEventListener('pointercancel', stopTransferScrollbarThumbDrag)
}

function handleTransferScrollbarTrackPointerDown(axis: ScrollbarAxis, event: PointerEvent) {
  const body = transferListRef.value
  if (!body || !(event.target instanceof HTMLElement) || event.target.classList.contains('file-floating-scrollbar-thumb')) return
  event.preventDefault()
  const rect = event.currentTarget instanceof HTMLElement ? event.currentTarget.getBoundingClientRect() : null
  if (!rect) return
  if (axis === 'vertical') {
    const ratio = clamp((event.clientY - rect.top) / rect.height, 0, 1)
    body.scrollTop = ratio * Math.max(0, body.scrollHeight - body.clientHeight)
  } else {
    const ratio = clamp((event.clientX - rect.left) / rect.width, 0, 1)
    body.scrollLeft = ratio * Math.max(0, body.scrollWidth - body.clientWidth)
  }
  updateTransferScrollbars()
}

function maxSizeColumnWidth(paneName: PaneName) {
  const pane = panes[paneName]
  const width = pane.treeRef?.getBoundingClientRect().width ?? 0
  if (width <= 0) return MAX_SIZE_COLUMN_WIDTH
  const reserved = FILE_ICON_COLUMN_WIDTH + FILE_COLUMN_RESIZER_WIDTH * 2 + MIN_NAME_COLUMN_WIDTH + pane.timeColumnWidth
  return Math.min(MAX_SIZE_COLUMN_WIDTH, Math.max(MIN_SIZE_COLUMN_WIDTH, width - reserved))
}

function startColumnResize(paneName: PaneName, target: ColumnResizeTarget, event: PointerEvent) {
  event.preventDefault()
  event.stopPropagation()
  const pane = panes[paneName]
  activeColumnResize.value = { pane: paneName, target }
  columnResizeStartX = event.clientX
  columnResizeStartSize = pane.sizeColumnWidth
  columnResizeStartTime = pane.timeColumnWidth
  previousBodyCursor = document.body.style.cursor
  previousBodyUserSelect = document.body.style.userSelect
  document.body.style.cursor = 'col-resize'
  document.body.style.userSelect = 'none'
  window.addEventListener('pointermove', handleColumnResizeMove)
  window.addEventListener('pointerup', stopColumnResize, { once: true })
  window.addEventListener('pointercancel', stopColumnResize, { once: true })
}

function handleColumnResizeMove(event: PointerEvent) {
  const active = activeColumnResize.value
  if (!active) return
  const pane = panes[active.pane]
  const delta = event.clientX - columnResizeStartX

  if (active.target === 'name-size') {
    pane.sizeColumnWidth = clamp(columnResizeStartSize - delta, MIN_SIZE_COLUMN_WIDTH, maxSizeColumnWidth(active.pane))
    return
  }

  const combinedWidth = columnResizeStartSize + columnResizeStartTime
  const minSize = Math.max(MIN_SIZE_COLUMN_WIDTH, combinedWidth - MAX_TIME_COLUMN_WIDTH)
  const maxSize = Math.min(MAX_SIZE_COLUMN_WIDTH, combinedWidth - MIN_TIME_COLUMN_WIDTH, maxSizeColumnWidth(active.pane))
  const nextSize = clamp(columnResizeStartSize + delta, minSize, maxSize)
  pane.sizeColumnWidth = nextSize
  pane.timeColumnWidth = clamp(combinedWidth - nextSize, MIN_TIME_COLUMN_WIDTH, MAX_TIME_COLUMN_WIDTH)
}

function stopColumnResize() {
  if (!activeColumnResize.value) return
  activeColumnResize.value = null
  document.body.style.cursor = previousBodyCursor
  document.body.style.userSelect = previousBodyUserSelect
  window.removeEventListener('pointermove', handleColumnResizeMove)
  window.removeEventListener('pointerup', stopColumnResize)
  window.removeEventListener('pointercancel', stopColumnResize)
}

function resetColumnWidths(paneName: PaneName) {
  panes[paneName].sizeColumnWidth = DEFAULT_SIZE_COLUMN_WIDTH
  panes[paneName].timeColumnWidth = DEFAULT_TIME_COLUMN_WIDTH
}

function toggleHidden(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return
  tab.showHidden = !tab.showHidden
  writeStoredShowHidden(tab.showHidden)
  if (!tab.showHidden) {
    tab.selected = tab.selected.filter(entry => !entry.name.startsWith('.'))
    if (tab.anchorPath && !visibleEntries(paneName).some(entry => entry.path === tab.anchorPath)) tab.anchorPath = ''
  }
  nextTick(() => updateVirtualMetrics(paneName))
}

async function openLocalTab(paneName: PaneName, path: string) {
  const pane = panes[paneName]
  const tab = localTab(path)
  pane.tabs.push(tab)
  pane.active = tab.id
  pane.newMenuOpen = false
  await loadTab(paneName, tabByID(paneName, tab.id))
}

function connectRemoteTab(tabID: string, profile: Profile, options: { silent?: boolean } = {}) {
  const pending = connectRemoteTabImpl(tabID, profile, options)
  pendingRemoteDials.add(pending)
  void pending.then(() => pendingRemoteDials.delete(pending), () => pendingRemoteDials.delete(pending))
  return pending
}

async function connectRemoteTabImpl(tabID: string, profile: Profile, options: { silent?: boolean }) {
  if (viewDisposed || connectingRemoteTabIDs.has(tabID)) return
  const initial = locateTab(tabID)
  if (!initial || initial.tab.session) return
  connectingRemoteTabIDs.add(tabID)
  initial.tab.connecting = true
  initial.tab.loading = true
  initial.tab.title = tabLabel(initial.tab)
  log(t('sftp.logConnecting', { name: profile.name || profile.ssh_host }))
  try {
    const session = options.silent
      ? await postJSON<{ id: string }>('/api/sftp/connect', { id: profile.id })
      : await withHostKey<{ id: string }>('/api/sftp/connect', { id: profile.id })
    const located = locateTab(tabID)
    if (viewDisposed || !located) {
      await postJSON('/api/sftp/disconnect', { session: session.id }).catch(() => undefined)
      return
    }
    located.tab.session = session.id
    located.tab.disconnected = false
    located.tab.connecting = false
    if (located.tab.pendingPath) {
      located.tab.path = located.tab.pendingPath
      located.tab.pendingPath = ''
    }
    await loadTab(located.pane, located.tab, options.silent ? { silent: true, fallbackPath: '.' } : {})
  } catch (error) {
    if (viewDisposed) return
    const located = locateTab(tabID)
    if (located) {
      located.tab.connecting = false
      located.tab.disconnected = true
      located.tab.pendingPath = ''
      located.tab.loading = false
      if (!options.silent) {
        located.tab.title = t('sftp.connectionFailed', { name: profile.name || t('sftp.remote') })
      }
    }
    if (!options.silent) {
      ElMessage.error((error as Error).message)
    }
    log(t('sftp.logFailed', { error: (error as Error).message }))
  } finally {
    connectingRemoteTabIDs.delete(tabID)
  }
}

async function openRemoteTab(paneName: PaneName, profile: Profile, path: string) {
  const pane = panes[paneName]
  const tab = pendingRemoteTab(profile, path)
  pane.tabs.push(tab)
  pane.active = tab.id
  pane.newMenuOpen = false
  await connectRemoteTab(tab.id, profile)
}

// A server profile launched from the launcher reuses this page: focus the pane
// tab that already holds the session, otherwise append one to the right pane.
// `requestedPath` comes from a terminal tab and lands the tab in the directory
// that shell is in; an empty value keeps the remote home directory behaviour.
// `forceNew` comes from the Ctrl+Alt+F shortcut: it always appends a tab, even
// when one for the same profile and directory is already open.
async function openProfileTab(profileID: string, requestedPath = '', forceNew = false) {
  if (!profileID) return
  const profile = remoteProfiles.value.find(item => item.id === profileID)
  if (!profile) {
    ElMessage.warning(t('sftp.profileNotFound'))
    return
  }
  const targetPath = requestedPath.trim()
  // A terminal tab passes the directory its shell sits in and expects an SFTP
  // tab there (the Xshell behaviour), so a tab for the same profile only
  // answers the request when it already shows that directory; otherwise the
  // request appends a tab instead of moving the one the user is browsing.
  const matchesRequest = (tab: FileTab) => {
    if (tab.kind !== 'remote' || tab.profileID !== profileID) return false
    if (!targetPath) return true
    return (tab.loadedPath || tab.path) === targetPath
  }
  if (!forceNew) {
    for (const paneName of paneNames) {
      const existing = panes[paneName].tabs.find(matchesRequest)
      if (existing) {
        activateTab(paneName, existing.id)
        return
      }
    }
  }
  await openRemoteTab('right', profile, targetPath || '.')
  await nextTick()
  updateVirtualMetrics('right')
}

function handleShellMessage(event: MessageEvent) {
  if (window.parent === window || event.source !== window.parent || event.origin !== window.location.origin) return
  const data = event.data as { type?: string; profile?: unknown; path?: unknown; forceNew?: unknown } | null
  if (data?.type === 'chemssh-shell:dispose-tab' && event.ports[0]) {
    acknowledgeFrameDisposal(event.ports[0], closeSftpFrame)
    return
  }
  if (viewDisposed || !data || data.type !== 'chemssh-sftp:open-profile') return
  void openProfileTab(String(data.profile || ''), String(data.path || ''), data.forceNew === true)
}

async function closeTab(paneName: PaneName, tabID: string) {
  clearPaneGestures(paneName)
  const pane = panes[paneName]
  const index = pane.tabs.findIndex(item => item.id === tabID)
  if (index < 0) return
  const [tab] = pane.tabs.splice(index, 1)
  if (pane.active === tabID) {
    const next = pane.tabs[Math.min(index, pane.tabs.length - 1)] || null
    pane.active = next?.id || ''
  }
  closeTabContextMenu()
  if (tab.kind === 'remote' && tab.session) disconnectAfterDownloads(tab.session)
  await nextTick()
  measureRowMetrics(paneName)
  updateVirtualMetrics(paneName)
}

function disconnectAfterDownloads(sessionId: string) {
  const pending = nativeDownloads.waitForSession(sessionId)
    .then(() => postJSON('/api/sftp/disconnect', { session: sessionId })).catch(() => undefined)
  pendingSftpCloses.add(pending)
  void pending.then(() => pendingSftpCloses.delete(pending))
  return pending
}

async function closeAllTabs(paneName: PaneName) {
  const pane = panes[paneName]
  const closing = pane.tabs.splice(0, pane.tabs.length)
  pane.active = ''
  pane.newMenuOpen = false
  pane.dropActive = false
  closeTabContextMenu()
  for (const tab of closing) {
    if (tab.kind === 'remote' && tab.session) disconnectAfterDownloads(tab.session)
  }
  await nextTick()
  updateVirtualMetrics(paneName)
}

async function duplicateTab(paneName: PaneName, tab: FileTab) {
  if (tab.kind === 'local') {
    await openLocalTab(paneName, tab.path || tab.loadedPath)
    return
  }
  const profile = remoteProfiles.value.find(item => item.id === tab.profileID)
  if (!profile) {
    ElMessage.warning(t('sftp.profileNotFound'))
    return
  }
  await openRemoteTab(paneName, profile, tab.path || tab.loadedPath || '.')
}

function openTabContextMenu(paneName: PaneName, tabID: string, event: MouseEvent) {
  event.preventDefault()
  event.stopPropagation()
  closeContextMenu()
  const menuWidth = 176
  const menuHeight = 116
  tabContextMenu.value = {
    visible: true,
    x: Math.min(event.clientX, Math.max(8, window.innerWidth - menuWidth - 8)),
    y: Math.min(event.clientY, Math.max(8, window.innerHeight - menuHeight - 8)),
    pane: paneName,
    tabID
  }
}

function closeTabContextMenu() {
  if (!tabContextMenu.value.visible) return
  tabContextMenu.value = { visible: false, x: 0, y: 0, pane: null, tabID: '' }
}

async function runTabContextAction(action: 'duplicate' | 'close' | 'closeAll') {
  const paneName = tabContextMenu.value.pane
  const tabID = tabContextMenu.value.tabID
  closeTabContextMenu()
  if (!paneName) return
  if (action === 'closeAll') {
    await closeAllTabs(paneName)
    return
  }
  const tab = tabByID(paneName, tabID)
  if (!tab) return
  if (action === 'duplicate') {
    await duplicateTab(paneName, tab)
    return
  }
  await closeTab(paneName, tabID)
}

function isTabDragging(paneName: PaneName, tabID: string) {
  return tabDrag.active && tabDrag.pane === paneName && tabDrag.tabID === tabID
}

function isTabDragOverPane(paneName: PaneName) {
  return tabDrag.active && tabDrag.pane !== paneName && tabDrag.overPane === paneName
}

function isTabDropTarget(paneName: PaneName, tabID: string, position: 'before' | 'after') {
  return tabDrag.active && tabDrag.targetPane === paneName && tabDrag.targetID === tabID && tabDrag.position === position
}

function startTabDrag(paneName: PaneName, tabID: string, event: DragEvent) {
  if (!event.dataTransfer) return
  event.stopPropagation()
  tabDrag.active = true
  tabDrag.pane = paneName
  tabDrag.tabID = tabID
  tabDrag.targetPane = paneName
  tabDrag.targetID = ''
  tabDrag.overPane = paneName
  event.dataTransfer.effectAllowed = 'move'
  event.dataTransfer.setData('text/plain', tabID)
  panes[paneName].dropActive = false
}

function handleTabDragOver(paneName: PaneName, tabID: string, event: DragEvent) {
  if (!tabDrag.active) return
  event.preventDefault()
  event.stopPropagation()
  tabDrag.targetPane = paneName
  tabDrag.overPane = paneName
  if (tabDrag.pane === paneName && tabDrag.tabID === tabID) return
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
  tabDrag.targetID = tabID
  tabDrag.position = event.clientX < rect.left + rect.width / 2 ? 'before' : 'after'
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
}

function handleTabDragLeave(paneName: PaneName, tabID: string, event: DragEvent) {
  if (!tabDrag.active || tabDrag.targetPane !== paneName || tabDrag.targetID !== tabID) return
  const current = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const related = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (current && related && current.contains(related)) return
  tabDrag.targetID = ''
}

function handleTabStripDragOver(paneName: PaneName, event: DragEvent) {
  if (!tabDrag.active) return
  event.preventDefault()
  tabDrag.targetPane = paneName
  tabDrag.overPane = paneName
  tabDrag.targetID = ''
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
}

async function handleTabDrop(paneName: PaneName, tabID: string) {
  if (!tabDrag.active) return
  if (tabDrag.pane === paneName && tabDrag.tabID === tabID) return
  await moveTab(tabDrag.pane, tabDrag.tabID, paneName, tabID, tabDrag.position)
}

async function handleTabStripDrop(paneName: PaneName) {
  if (!tabDrag.active || tabDrag.targetID) return
  await moveTab(tabDrag.pane, tabDrag.tabID, paneName, '', 'after')
}

async function dropTabOnPane(paneName: PaneName) {
  if (!tabDrag.active || tabDrag.pane === paneName) return
  await moveTab(tabDrag.pane, tabDrag.tabID, paneName, '', 'after')
}

async function moveTab(
  sourcePane: PaneName,
  tabID: string,
  targetPane: PaneName,
  targetTabID: string,
  position: 'before' | 'after'
) {
  clearPaneGestures(sourcePane)
  if (targetPane !== sourcePane) clearPaneGestures(targetPane)
  const source = panes[sourcePane]
  const fromIndex = source.tabs.findIndex(tab => tab.id === tabID)
  if (fromIndex < 0) return
  const [moved] = source.tabs.splice(fromIndex, 1)
  const target = panes[targetPane]
  let targetIndex = targetTabID ? target.tabs.findIndex(tab => tab.id === targetTabID) : -1
  if (targetIndex < 0) {
    target.tabs.push(moved)
  } else {
    if (position === 'after') targetIndex += 1
    target.tabs.splice(targetIndex, 0, moved)
  }
  target.active = moved.id
  if (sourcePane !== targetPane && source.active === tabID) {
    const nextIndex = Math.min(fromIndex, source.tabs.length - 1)
    source.active = nextIndex >= 0 ? source.tabs[nextIndex].id : ''
  }
  finishTabDrag()
  await nextTick()
  measureRowMetrics(targetPane)
  updateVirtualMetrics(targetPane)
  if (sourcePane !== targetPane) {
    measureRowMetrics(sourcePane)
    updateVirtualMetrics(sourcePane)
  }
}

function finishTabDrag() {
  tabDrag.active = false
  tabDrag.tabID = ''
  tabDrag.targetID = ''
  tabDrag.overPane = tabDrag.pane
}

function isAbsoluteTabPath(path: string, kind: TabKind) {
  if (!path) return false
  if (path.startsWith('/')) return true
  return kind === 'local' && (/^[A-Za-z]:[\\/]/.test(path) || path.startsWith('\\\\'))
}

// Resolve '.' and other relative inputs before listing so the path bar and every
// entry path stay absolute from the first load onward.
async function resolveTabPath(tab: FileTab, path: string) {
  // The Tauri list adapter already resolves relative paths.
  if (isTauriRuntime()) return path
  if (tab.kind !== 'remote' || isAbsoluteTabPath(path, tab.kind) || !path.trim() || !tab.session) return path
  const resolved = await api<{ path: string }>(
    `/api/sftp/realpath?session=${encodeURIComponent(tab.session)}&path=${encodeURIComponent(path)}`
  ).catch(error => {
    if (error instanceof APIError && error.transportLost) throw error
    return null
  })
  return resolved?.path?.trim() || path
}

const tabLoadSequence = new WeakMap<FileTab, number>()

async function loadTab(
  paneName: PaneName,
  tab = activeTab(paneName),
  options: { recordHistory?: boolean; retried?: boolean; silent?: boolean; fallbackPath?: string } = {}
) {
  if (!tab) return
  // The tab is still dialing. Listing without a session fails and used to look
  // like the connection itself failed, so keep the request until connectRemoteTab
  // binds the session and applies it. If the tab previously failed to connect
  // (e.g. background restore while offline), refreshing triggers a reconnect.
  if (tab.kind === 'remote' && !tab.session) {
    if (tab.connecting || connectingRemoteTabIDs.has(tab.id)) {
      tab.pendingPath = tab.path
      return
    }
    const profile = remoteProfiles.value.find(item => item.id === tab.profileID)
    if (profile) {
      await connectRemoteTab(tab.id, profile)
    }
    return
  }
  const sequence = (tabLoadSequence.get(tab) ?? 0) + 1
  tabLoadSequence.set(tab, sequence)
  const isLatest = () => !viewDisposed && tabLoadSequence.get(tab) === sequence && locateTab(tab.id)?.tab === tab
  const activePaneForTab = (): PaneName | null => {
    const located = locateTab(tab.id)
    if (!located || located.tab !== tab) return null
    return activeTab(located.pane) === tab ? located.pane : null
  }
  const previousPath = tab.loadedPath || tab.path
  tab.loading = true
  tab.selected = []
  tab.anchorPath = ''
  const initialActivePane = activePaneForTab()
  if (initialActivePane) panes[initialActivePane].focusedPath = ''
  try {
    const resolvedPath = await resolveTabPath(tab, tab.path)
    if (!isLatest()) return
    tab.path = resolvedPath
    // 进入新目录时立刻清空旧列表，避免加载期间仍显示上一级内容；
    // 同一路径的刷新保留旧行，防止新建/删除后闪烁。
    if (resolvedPath !== tab.loadedPath) {
      const targetPane = activePaneForTab()
      if (targetPane) paneFilters[targetPane] = ''
      tab.entries = rawFileEntries([])
      if (targetPane) {
        const body = panes[targetPane].bodyRef
        if (body) {
          body.scrollTop = 0
          panes[targetPane].bodyScrollTop = 0
        }
      }
    }
    const data = tab.kind === 'local'
      ? await api<{ path: string; entries: FileEntry[] }>(`/api/local/list?path=${encodeURIComponent(tab.path)}`)
      : await api<{ path: string; entries: FileEntry[] }>(`/api/sftp/list?session=${encodeURIComponent(tab.session || '')}&path=${encodeURIComponent(tab.path)}`)
    if (!isLatest()) return
    const nextPath = data.path || tab.path
    tab.disconnected = false
    tab.path = nextPath
    tab.loadedPath = nextPath
    tab.entries = rawFileEntries(data.entries)
    tab.selected = []
    tab.anchorPath = ''
    if (options.recordHistory) recordDirectoryHistory(tab, previousPath, nextPath)
    tab.title = tabLabel(tab)
    clearSystemIconFailure('dir')
    void ensureArchiveTools(tab)
  } catch (error) {
    if (!isLatest()) return
    const transportLost = error instanceof APIError && error.transportLost
    if (tab.kind === 'remote') tab.disconnected = transportLost
    // Tauri already retries a broken transport inside run_with_reconnect.
    if (transportLost && !isTauriRuntime() && tab.kind === 'remote' && tab.session && !options.retried) {
      try {
        await postJSON('/api/sftp/reconnect', { session: tab.session })
        if (!isLatest()) return
        await loadTab(paneName, tab, { ...options, retried: true })
        return
      } catch {
        // 重连失败，按原始错误提示
      }
    }
    if (!isLatest()) return
    if (!transportLost && options.fallbackPath && tab.path !== options.fallbackPath && !options.retried) {
      tab.path = options.fallbackPath
      await loadTab(paneName, tab, { ...options, retried: true, fallbackPath: undefined })
      return
    }
    if (!options.silent) {
      ElMessage.error((error as Error).message)
    }
    log(t('sftp.logFailed', { error: (error as Error).message }))
  } finally {
    if (isLatest()) {
      tab.loading = false
      const targetPane = activePaneForTab()
      if (targetPane) {
        nextTick(() => {
          if (viewDisposed) return
          measureRowMetrics(targetPane)
          updateVirtualMetrics(targetPane)
        })
      }
    }
  }
}

function setPath(paneName: PaneName, path: string) {
  const tab = activeTab(paneName)
  if (tab) tab.path = path
}

async function goPath(paneName: PaneName) {
  await loadTab(paneName, activeTab(paneName), { recordHistory: true })
}

async function openParentDirectory(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return
  const current = tab.path || tab.loadedPath
  const parent = parentPath(current, tab.kind)
  if (!parent || parent === current) return
  tab.path = parent
  await loadTab(paneName, tab, { recordHistory: true })
}

function parentDirectoryEntry(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return null
  const current = tab.path || tab.loadedPath
  const parent = parentPath(current, tab.kind)
  if (!parent || parent === current) return null
  return {
    name: '..',
    path: parent,
    is_dir: true,
    size: 0,
    mode: '',
    mod_time: ''
  } satisfies FileEntry
}

function canGoBack(paneName: PaneName) {
  return Boolean(activeTab(paneName)?.history.length)
}

function historyEntries(paneName: PaneName) {
  return (activeTab(paneName)?.history || []).map(path => ({ path, label: path }))
}

async function goBack(paneName: PaneName) {
  const tab = activeTab(paneName)
  const path = tab?.history[0]
  if (!tab || !path) return
  tab.history = tab.history.slice(1)
  tab.path = path
  await loadTab(paneName, tab)
}

async function openHistoryPath(paneName: PaneName, path: string) {
  const tab = activeTab(paneName)
  if (!tab || !path) return
  tab.history = tab.history.filter(item => item !== path)
  tab.path = path
  await loadTab(paneName, tab)
}

function handleHistoryCommand(paneName: PaneName, command: string | number | boolean) {
  void openHistoryPath(paneName, String(command))
}

function recordDirectoryHistory(tab: FileTab, previousPath: string, nextPath: string) {
  if (!previousPath || previousPath === nextPath) return
  tab.history = [previousPath, ...tab.history.filter(path => path !== previousPath)].slice(0, DIRECTORY_HISTORY_LIMIT)
}

function clearPaneGestures(paneName: PaneName) {
  lastRowClicks[paneName] = null
  if (pendingSelectionCollapse?.pane === paneName) pendingSelectionCollapse = null
}

function clearAllPaneGestures() {
  for (const paneName of paneNames) clearPaneGestures(paneName)
}

function consumeRowDoubleClick(paneName: PaneName, event: MouseEvent) {
  const now = performance.now()
  const last = lastRowClicks[paneName]
  const isDouble = Boolean(
    last &&
      now - last.time <= ROW_DOUBLE_CLICK_MS &&
      Math.abs(event.clientX - last.x) <= ROW_DOUBLE_CLICK_DISTANCE &&
      Math.abs(event.clientY - last.y) <= ROW_DOUBLE_CLICK_DISTANCE
  )
  lastRowClicks[paneName] = isDouble ? null : { time: now, x: event.clientX, y: event.clientY }
  return isDouble
}

function handleRowClick(paneName: PaneName, entry: FileEntry, event: MouseEvent) {
  if (event.button !== 0) return
  if (!consumeRowDoubleClick(paneName, event)) {
    const pending = pendingSelectionCollapse
    pendingSelectionCollapse = null
    if (!pending || pending.pane !== paneName || pending.path !== entry.path) return
    const tab = activeTab(paneName)
    if (!tab) return
    tab.selected = [entry]
    tab.anchorPath = entry.path
    return
  }
  pendingSelectionCollapse = null
  void openEntry(paneName, entry)
}

function handleParentRowClick(paneName: PaneName, event: MouseEvent) {
  if (event.button !== 0) return
  if (!consumeRowDoubleClick(paneName, event)) return
  void openParentDirectory(paneName)
}

function beginSelect(paneName: PaneName, index: number, entry: FileEntry, event: MouseEvent) {
  const tab = activeTab(paneName)
  if (!tab) return
  event.stopPropagation()
  finishFileDrag()
  pendingSelectionCollapse = null
  focusedPane.value = paneName
  panes[paneName].focusedPath = entry.path
  const items = visibleEntries(paneName)
  if (event.shiftKey) {
    event.preventDefault()
    const anchorIndex = Math.max(0, items.findIndex(item => item.path === (tab.anchorPath || tab.selected[0]?.path || entry.path)))
    selectRange(paneName, anchorIndex, index)
    return
  }
  if (event.ctrlKey || event.metaKey) {
    event.preventDefault()
    if (isSelected(paneName, entry)) {
      tab.selected = tab.selected.filter(item => item.path !== entry.path)
    } else {
      tab.selected = [...tab.selected, entry]
    }
    tab.anchorPath = entry.path
    return
  }
  if (isSelected(paneName, entry) && tab.selected.length > 1) {
    // Delay collapsing until mouseup, because a drag that starts here must keep
    // the whole selection.
    pendingSelectionCollapse = { pane: paneName, path: entry.path }
    tab.anchorPath = entry.path
    startLongPress(paneName, index, event)
    return
  }
  tab.selected = [entry]
  tab.anchorPath = entry.path
  startLongPress(paneName, index, event)
}

function selectRange(paneName: PaneName, start: number, end: number) {
  const tab = activeTab(paneName)
  if (!tab) return
  const items = visibleEntries(paneName)
  const from = Math.min(start, end)
  const to = Math.max(start, end)
  tab.selected = items.slice(from, to + 1)
  tab.anchorPath = items[start]?.path || items[end]?.path || ''
}

function focusRow(paneName: PaneName, index: number) {
  const entry = visibleEntries(paneName)[index]
  if (!entry) return
  panes[paneName].focusedPath = entry.path
  scrollRowIntoView(paneName, index)
  void nextTick(() => {
    const body = panes[paneName].bodyRef
    const row = body?.querySelector<HTMLElement>(`.file-row[data-file-index="${index}"]`)
    row?.focus()
  })
}

function scrollRowIntoView(paneName: PaneName, index: number) {
  const pane = panes[paneName]
  const body = pane.bodyRef
  if (!body) return
  const nextScrollTop = computeScrollIntoViewTop({
    index,
    rowSlotHeight: pane.rowSlotHeight,
    parentSlotHeight: parentSlotHeight(paneName),
    scrollTop: body.scrollTop,
    viewportHeight: body.clientHeight
  })
  if (nextScrollTop !== null) {
    body.scrollTop = nextScrollTop
  }
  updateVirtualMetrics(paneName)
}

function toggleSelectionAt(paneName: PaneName, index: number) {
  const tab = activeTab(paneName)
  const entry = visibleEntries(paneName)[index]
  if (!tab || !entry) return
  tab.selected = isSelected(paneName, entry)
    ? tab.selected.filter(item => item.path !== entry.path)
    : [...tab.selected, entry]
  tab.anchorPath = entry.path
}

function selectAllEntries(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return
  const items = visibleEntries(paneName)
  tab.selected = [...items]
  tab.anchorPath = items[0]?.path || ''
}

function clearPaneSelection(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (!tab) return
  tab.selected = []
  tab.anchorPath = ''
  panes[paneName].focusedPath = ''
}

function moveRowFocus(paneName: PaneName, nextIndex: number, event: KeyboardEvent) {
  event.preventDefault()
  const items = visibleEntries(paneName)
  const tab = activeTab(paneName)
  if (!tab || items.length === 0) return
  const next = Math.min(Math.max(nextIndex, 0), items.length - 1)
  focusRow(paneName, next)
  if (event.shiftKey) {
    const anchorIndex = Math.max(
      0,
      items.findIndex(item => item.path === (tab.anchorPath || tab.selected[0]?.path || items[next].path))
    )
    selectRange(paneName, anchorIndex, next)
    return
  }
  if (event.ctrlKey || event.metaKey) return
  tab.selected = [items[next]]
  tab.anchorPath = items[next].path
}

function handleRowKeydown(paneName: PaneName, index: number, entry: FileEntry, event: KeyboardEvent) {
  focusedPane.value = paneName
  panes[paneName].focusedPath = entry.path
  const key = event.key

  if ((event.ctrlKey || event.metaKey) && key.toLowerCase() === 'a') {
    event.preventDefault()
    selectAllEntries(paneName)
    return
  }
  if (key === 'ArrowDown') {
    moveRowFocus(paneName, index + 1, event)
  } else if (key === 'ArrowUp') {
    moveRowFocus(paneName, index - 1, event)
  } else if (key === 'Home') {
    moveRowFocus(paneName, 0, event)
  } else if (key === 'End') {
    moveRowFocus(paneName, visibleEntries(paneName).length - 1, event)
  } else if (key === 'PageDown') {
    moveRowFocus(paneName, index + 10, event)
  } else if (key === 'PageUp') {
    moveRowFocus(paneName, index - 10, event)
  } else if (key === ' ') {
    event.preventDefault()
    toggleSelectionAt(paneName, index)
  } else if (key === 'Escape') {
    event.preventDefault()
    clearPaneSelection(paneName)
  } else if (key === 'Enter') {
    event.preventDefault()
    void openEntry(paneName, entry)
  }
}

// A press is ambiguous until it is either held or moved: holding still arms a
// file drag, moving first turns the gesture into a row-range selection. Rows are
// draggable, so the range selection has to win dragstart before the timer fires.
function startLongPress(paneName: PaneName, index: number, event: MouseEvent) {
  cancelLongPress()
  pressPane = paneName
  pressIndex = index
  pressStartX = event.clientX
  pressStartY = event.clientY
  longPressTimer = window.setTimeout(() => armFileDrag(paneName, index), LONG_PRESS_MS)
  window.addEventListener('mousemove', handlePressMove)
}

function cancelLongPress() {
  if (longPressTimer !== null) {
    window.clearTimeout(longPressTimer)
    longPressTimer = null
  }
}

function resetPressState() {
  cancelLongPress()
  pressPane = null
  pressIndex = null
  window.removeEventListener('mousemove', handlePressMove)
}

function handlePressMove(event: MouseEvent) {
  if (pressPane === null || pressIndex === null || exportDragArmed.value) return
  // Once the gesture is a range selection, mouseenter owns the moving end.
  if (rangeDragPane.value === pressPane) return
  if (Math.abs(event.clientX - pressStartX) < SELECT_DRAG_THRESHOLD && Math.abs(event.clientY - pressStartY) < SELECT_DRAG_THRESHOLD) return
  cancelLongPress()
  rangeDragPane.value = pressPane
  rangeDragAnchor.value = pressIndex
  rangeDragOver.value = pressIndex
}

function armFileDrag(paneName: PaneName, index: number) {
  const items = dragItemsForIndex(paneName, index)
  exportDragPathSet.value = new Set(items.map(item => item.path))
  exportDragArmed.value = items.length > 0
  rangeDragPane.value = null
  rangeDragAnchor.value = null
  rangeDragOver.value = null
  // Remote multi-entry drags are handed to the host here, while the button is
  // still down: WebView2 starts a native OLE drag reliably only from a host call
  // made during a real press. A cancelled HTML5 dragstart cannot start one.
  const tab = activeTab(paneName)
  if (tab && items.length > 0 && canDragOutNatively(tab, items)) {
    startNativeFileDrag(tab, paneName, items.map(item => item.path))
  }
}

function dragItemsForIndex(paneName: PaneName, index: number) {
  const tab = activeTab(paneName)
  const item = visibleEntries(paneName)[index]
  if (!tab || !item) return []
  if (tab.selected.some(selected => selected.path === item.path) && tab.selected.length > 0) {
    const selected = new Set(tab.selected.map(entry => entry.path))
    return visibleEntries(paneName).filter(entry => selected.has(entry.path))
  }
  return [item]
}

function extendSelection(paneName: PaneName, index: number) {
  if (pressPane === paneName && pressIndex !== null && !exportDragArmed.value && rangeDragPane.value === null && index !== pressIndex) {
    cancelLongPress()
    rangeDragPane.value = paneName
    rangeDragAnchor.value = pressIndex
    rangeDragOver.value = pressIndex
  }
  if (rangeDragPane.value !== paneName || rangeDragAnchor.value === null) return
  rangeDragOver.value = index
  selectRange(paneName, rangeDragAnchor.value, index)
}

function beginBlankSelect(paneName: PaneName, event: MouseEvent) {
  const target = event.target
  if (target instanceof Element && target.closest('.file-row')) return
  clearPaneGestures(paneName)
  event.preventDefault()
  resetPressState()
  blankDragPane.value = paneName
  blankDragStartX = event.clientX
  blankDragStartY = event.clientY
  blankDragCurrentX = event.clientX
  blankDragCurrentY = event.clientY
  updateBlankDragSelection()
  window.addEventListener('mousemove', handleBlankDragMove)
}

function handleBlankDragMove(event: MouseEvent) {
  if (!blankDragPane.value) return
  event.preventDefault()
  blankDragCurrentX = event.clientX
  blankDragCurrentY = event.clientY
  updateBlankDragSelection()
}

function updateBlankDragSelection() {
  const paneName = blankDragPane.value
  if (!paneName) return
  const tab = activeTab(paneName)
  if (!tab) return
  const left = Math.min(blankDragStartX, blankDragCurrentX)
  const right = Math.max(blankDragStartX, blankDragCurrentX)
  const top = Math.min(blankDragStartY, blankDragCurrentY)
  const bottom = Math.max(blankDragStartY, blankDragCurrentY)
  const selectedPaths = new Set<string>()
  const selectedItems: FileEntry[] = []
  const items = visibleEntries(paneName)

  const body = panes[paneName].bodyRef
  if (body && items.length > 0) {
    // Hit-test rendered rows so selection follows the theme's real row height.
    body.querySelectorAll<HTMLElement>('.file-row[data-file-index]').forEach(row => {
      const rect = row.getBoundingClientRect()
      if (rect.right <= left || rect.left >= right || rect.bottom <= top || rect.top >= bottom) return
      const entry = items[Number(row.dataset.fileIndex)]
      if (!entry) return
      selectedPaths.add(entry.path)
      selectedItems.push(entry)
    })
  }

  blankDragPathSet.value = selectedPaths
  tab.selected = selectedItems
  tab.anchorPath = tab.selected[0]?.path || ''
}

function finishSelection() {
  if (blankDragPane.value) {
    window.removeEventListener('mousemove', handleBlankDragMove)
  }
  rangeDragPane.value = null
  rangeDragAnchor.value = null
  rangeDragOver.value = null
  blankDragPane.value = null
  blankDragPathSet.value = new Set()
  if (!exportDragActive.value) finishFileDrag()
  resetPressState()
}

function isInDragRange(paneName: PaneName, index: number, entry: FileEntry) {
  if (blankDragPane.value === paneName && blankDragPathSet.value.has(entry.path)) return true
  if (rangeDragPane.value !== paneName || rangeDragAnchor.value === null || rangeDragOver.value === null) return false
  const from = Math.min(rangeDragAnchor.value, rangeDragOver.value)
  const to = Math.max(rangeDragAnchor.value, rangeDragOver.value)
  return index >= from && index <= to
}

function openFileContextMenu(paneName: PaneName, entry: FileEntry, event: MouseEvent) {
  const tab = activeTab(paneName)
  if (!tab) return
  event.preventDefault()
  event.stopPropagation()
  closeTransferContextMenu()
  closeTabContextMenu()
  if (!isSelected(paneName, entry)) {
    tab.selected = [entry]
    tab.anchorPath = entry.path
  }
  void ensureArchiveTools(tab)
  resetPressState()
  const menuWidth = 210
  const menuHeight = 220
  contextMenu.value = {
    visible: true,
    x: Math.min(event.clientX, Math.max(8, window.innerWidth - menuWidth - 8)),
    y: Math.min(event.clientY, Math.max(8, window.innerHeight - menuHeight - 8)),
    pane: paneName,
    entry,
    blank: false,
    opensLeft: event.clientX > window.innerWidth - 420
  }
}

// Right-clicking the empty area of a pane opens the directory-level menu
// instead of the browser's own menu.
function openBlankContextMenu(paneName: PaneName, event: MouseEvent) {
  const target = event.target
  if (target instanceof Element && target.closest('.file-row')) return
  event.preventDefault()
  event.stopPropagation()
  focusedPane.value = paneName
  closeTransferContextMenu()
  closeTabContextMenu()
  resetPressState()
  const menuWidth = 210
  const menuHeight = 240
  contextMenu.value = {
    visible: true,
    x: Math.min(event.clientX, Math.max(8, window.innerWidth - menuWidth - 8)),
    y: Math.min(event.clientY, Math.max(8, window.innerHeight - menuHeight - 8)),
    pane: paneName,
    entry: null,
    blank: true,
    opensLeft: event.clientX > window.innerWidth - 420
  }
}

function closeContextMenu() {
  if (contextMenu.value.visible) {
    contextMenu.value = { visible: false, x: 0, y: 0, pane: null, entry: null, blank: false, opensLeft: false }
  }
  closeTransferContextMenu()
  closeTabContextMenu()
}

async function runContextAction(
  action: 'open' | 'openText' | 'copyPath' | 'copy' | 'compress' | 'extract' | 'rename' | 'delete',
  format?: ArchiveFormat
) {
  const paneName = contextMenu.value.pane
  const entry = contextMenu.value.entry
  closeContextMenu()
  if (!paneName || !entry) return
  if (action === 'open') {
    await openSelectedEntries(paneName, entry)
  } else if (action === 'openText') {
    await openTextFile(paneName, entry)
  } else if (action === 'copyPath') {
    await copyEntryPath(paneName, entry)
  } else if (action === 'copy') {
    const tab = activeTab(paneName)
    if (tab && !isSelected(paneName, entry)) tab.selected = [entry]
    copyEntriesToClipboard(paneName)
  } else if (action === 'compress' && format) {
    const tab = activeTab(paneName)
    if (tab && !isSelected(paneName, entry)) tab.selected = [entry]
    await compressSelection(paneName, format)
  } else if (action === 'extract') {
    await extractEntry(paneName, entry)
  } else if (action === 'rename') {
    await renameEntry(paneName, entry)
  } else if (action === 'delete') {
    const tab = activeTab(paneName)
    if (tab && !isSelected(paneName, entry)) tab.selected = [entry]
    await deleteSelected(paneName)
  }
}

async function runBlankAction(action: 'selectAll' | 'refresh' | 'paste' | 'copyFolderPath' | 'newFolder' | 'newFile') {
  const paneName = contextMenu.value.pane
  closeContextMenu()
  if (!paneName) return
  const tab = activeTab(paneName)
  if (!tab) return
  if (action === 'selectAll') {
    selectAllEntries(paneName)
  } else if (action === 'refresh') {
    await loadTab(paneName)
  } else if (action === 'paste') {
    await pasteClipboard(paneName)
  } else if (action === 'copyFolderPath') {
    await writeClipboard(tab.path)
    ElMessage.success(t('sftp.pathCopied'))
  } else if (action === 'newFolder') {
    createFolder(paneName)
  } else if (action === 'newFile') {
    createFile(paneName)
  }
}

function archiveKey(tab: FileTab | null) {
  if (!tab) return ''
  return tab.kind === 'local' ? 'local' : `remote:${tab.session || ''}`
}

async function ensureArchiveTools(tab: FileTab | null) {
  const key = archiveKey(tab)
  if (!tab || !key || archiveToolsByKey.value[key]) return
  try {
    const tools = tab.kind === 'local'
      ? await api<ArchiveTools>('/api/local/archive-tools')
      : await api<ArchiveTools>(`/api/sftp/archive-tools?session=${encodeURIComponent(tab.session || '')}`)
    archiveToolsByKey.value = { ...archiveToolsByKey.value, [key]: tools }
  } catch {
    // Keep the compress submenu hidden when the probe fails.
  }
}

const menuArchiveTools = computed(() => {
  const paneName = contextMenu.value.pane
  if (!paneName) return null
  const tab = activeTab(paneName)
  return tab ? archiveToolsByKey.value[archiveKey(tab)] ?? null : null
})
const menuArchiveFormats = computed<ArchiveFormat[]>(() => menuArchiveTools.value?.formats ?? [])
const canExtractContextEntry = computed(() => {
  const entry = contextMenu.value.entry
  return Boolean(entry && !entry.is_dir && canExtractName(entry.name, menuArchiveTools.value))
})

const paneArchiveTasks = reactive<Record<PaneName, { id: number; label: string }[]>>({
  left: [],
  right: []
})
let nextArchiveTaskID = 0

function beginPaneArchiveTask(paneName: PaneName, label: string) {
  const id = ++nextArchiveTaskID
  paneArchiveTasks[paneName].push({ id, label })
  return () => {
    const list = paneArchiveTasks[paneName]
    const idx = list.findIndex(item => item.id === id)
    if (idx >= 0) list.splice(idx, 1)
  }
}

async function compressSelection(paneName: PaneName, format: ArchiveFormat) {
  const tab = activeTab(paneName)
  if (!tab) return
  const paths = selectedEntries(paneName).map(entry => entry.path)
  if (paths.length === 0) return
  const endActivity = beginPaneArchiveTask(paneName, t('sftp.compressing', { format }))
  try {
    const response = tab.kind === 'local'
      ? await postJSON<{ archive: string }>('/api/local/compress', { target_directory: tab.path, paths, format })
      : await postJSON<{ archive: string }>('/api/sftp/compress', {
        session: tab.session,
        target_directory: tab.path,
        paths,
        format
      })
    await loadTab(paneName, tab)
    ElMessage.success(t('sftp.compressed', { name: response.archive || format }))
  } catch (error) {
    ElMessage.error(`${t('sftp.archiveFailed')}: ${error instanceof Error ? error.message : String(error)}`)
  } finally {
    endActivity()
  }
}

async function extractEntry(paneName: PaneName, entry: FileEntry) {
  const tab = activeTab(paneName)
  if (!tab) return
  const endActivity = beginPaneArchiveTask(paneName, t('sftp.extracting', { name: entry.name }))
  try {
    if (tab.kind === 'local') {
      await postJSON('/api/local/extract', { path: entry.path, target_directory: tab.path })
    } else {
      await postJSON('/api/sftp/extract', { session: tab.session, path: entry.path, target_directory: tab.path })
    }
    await loadTab(paneName, tab)
    ElMessage.success(t('sftp.extracted'))
  } catch (error) {
    ElMessage.error(`${t('sftp.archiveFailed')}: ${error instanceof Error ? error.message : String(error)}`)
  } finally {
    endActivity()
  }
}

function copyEntriesToClipboard(paneName: PaneName) {
  const tab = activeTab(paneName)
  const entries = selectedEntries(paneName)
  if (!tab || entries.length === 0) return
  fileClipboard.value = {
    kind: tab.kind,
    session: tab.session,
    profileName: tab.profileName,
    path: tab.path,
    entries: [...entries]
  }
  ElMessage.success(t('sftp.copiedItems', { count: entries.length }))
}

async function pasteClipboard(paneName: PaneName) {
  const target = activeTab(paneName)
  const clip = fileClipboard.value
  if (!target || !clip || clip.entries.length === 0) return
  log(t('sftp.logPaste', { count: clip.entries.length, path: target.path }))
  try {
    await transferBetweenTabs(clipboardTab(clip), target, clip.entries, paneName, target.path)
  } catch (error) {
    ElMessage.error(error instanceof Error ? error.message : t('sftp.pasteFailed'))
  }
}

// A detached tab description: the transfer pipeline only needs the kind,
// session and profile of the tab the entries were copied from.
function clipboardTab(clip: FileClipboard): FileTab {
  return {
    id: `clipboard:${clip.path}`,
    kind: clip.kind,
    title: clip.path,
    path: clip.path,
    loadedPath: clip.path,
    entries: [],
    selected: [],
    loading: false,
    showHidden: false,
    anchorPath: '',
    history: [],
    session: clip.session,
    profileName: clip.profileName
  }
}

function openTransferContextMenu(item: TransferItem, event: MouseEvent) {
  event.preventDefault()
  event.stopPropagation()
  if (!selectedTransferIDs.value.has(item.id)) {
    selectedTransferIDs.value = new Set([item.id])
    transferAnchorID.value = item.id
  }
  const menuWidth = 180
  const menuHeight = 150
  contextMenu.value = { visible: false, x: 0, y: 0, pane: null, entry: null, blank: false, opensLeft: false }
  closeTabContextMenu()
  transferContextMenu.value = {
    visible: true,
    x: Math.min(event.clientX, Math.max(8, window.innerWidth - menuWidth - 8)),
    y: Math.min(event.clientY, Math.max(8, window.innerHeight - menuHeight - 8)),
    item
  }
}

function closeTransferContextMenu() {
  if (!transferContextMenu.value.visible) return
  transferContextMenu.value = { visible: false, x: 0, y: 0, item: null }
}

function transferControlTargets(item: TransferItem | null) {
  const roots = selectedTransferTargets(item)
  const targets: TransferItem[] = []
  for (const root of roots) {
    if (root.nativeDragOwnerID && !root.nativeDragID) continue
    if (!root.isGroup || root.nativeDragID) {
      targets.push(root)
      continue
    }
    targets.push(...transferItems.value.filter(child => child.parentID === root.id))
  }
  const seen = new Set<string>()
  const seenNativeJobs = new Set<string>()
  return targets.filter(target => {
    if (target.nativeDragOwnerID && !target.nativeDragID) return false
    if (target.nativeDragID) {
      if (seenNativeJobs.has(target.nativeDragID)) return false
      seenNativeJobs.add(target.nativeDragID)
    }
    if (seen.has(target.id)) return false
    seen.add(target.id)
    return true
  })
}

function transferCanControl(item: TransferItem) {
  if (item.nativeDragOwnerID && !item.nativeDragID) return false
  return !item.serverSide && !item.controlPending && !item.committing && (!item.nativeDragState || nativeDragCanControl(item.nativeDragState))
}

function canPauseTransfer(item: TransferItem | null) {
  return transferControlTargets(item).some(target => target.status === 'running' && !target.paused && transferCanControl(target))
}

function canResumeTransfer(item: TransferItem | null) {
  return transferControlTargets(item).some(target => target.status === 'running' && target.paused && transferCanControl(target))
}

function canCancelTransfer(item: TransferItem | null) {
  return selectedTransferTargets(item).some(target => target.enumerating && pipelineRuns.has(target.id)) ||
    transferControlTargets(item).some(target => target.status === 'running' && transferCanControl(target))
}

function canRetryTransfer(item: TransferItem | null) {
  return transferControlTargets(item).some(target => target.status === 'error' && target.retry)
}

async function runTransferContextAction(action: 'pause' | 'resume' | 'cancel' | 'retry') {
  const item = transferContextMenu.value.item
  const targets = transferControlTargets(item).filter(target => {
    if (!transferCanControl(target)) return false
    if (action === 'pause') return target.status === 'running' && !target.paused
    if (action === 'resume') return target.status === 'running' && target.paused
    if (action === 'retry') return target.status === 'error' && Boolean(target.retry)
    return target.status === 'running'
  })
  closeTransferContextMenu()
  if (action === 'retry') {
    // Sequential on purpose: parallel retries would hammer the same SSH peer
    // while the connection pool is still recovering.
    for (const target of targets) await target.retry?.()
    return
  }
  // Stop the pipeline before the request round trip so no new file starts while
  // a cancel is still being delivered over a saturated connection.
  if (action === 'cancel') {
    for (const selected of selectedTransferTargets(item)) {
      if (selected.isGroup) cancelPipelineRun(selected.id)
    }
  }
  const controlRequests: Promise<void>[] = []
  for (const target of targets) {
    if (target.nativeDragID) {
      controlRequests.push(controlNativeDragJob(target.nativeDragID, action)
        .then(() => undefined)
        .catch(error => { ElMessage.error(error instanceof Error ? error.message : t('sftp.dragOutFailed')) }))
      continue
    }
    if (!runningTransferIDs.has(target.id)) {
      // The backend has not registered this file yet. Any control is strictly
      // local until its worker claims it.
      target.paused = action === 'pause'
      if (action === 'cancel') {
        target.cancelled = true
        finishTransferItem(target, 'error', t('sftp.transferCancelled'))
      }
      signalTransferReady(target.id)
    } else {
      target.controlPending = true
      controlRequests.push(sendTransferControl(target, action))
    }
    if (target.parentID) syncTransferGroup(target.parentID)
  }
  for (const selected of selectedTransferTargets(item)) {
    if (selected.isGroup) syncTransferGroup(selected.id)
    if (selected.parentID) syncTransferGroup(selected.parentID)
  }
  touchTransferItems()
  nextTick(updateTransferScrollbars)
  await Promise.all(controlRequests)
}

const runningTransferIDs = new Set<string>()
const queuedTransferWakers = new Map<string, () => void>()

function signalTransferReady(id: string) {
  const wake = queuedTransferWakers.get(id)
  queuedTransferWakers.delete(id)
  wake?.()
}

async function waitForQueuedTransfer(item: TransferItem) {
  const current = currentTransferItem(item)
  while (!viewDisposed && current.status === 'running' && current.paused && !current.cancelled) {
    await new Promise<void>(resolve => queuedTransferWakers.set(current.id, resolve))
  }
  return !viewDisposed && current.status === 'running' && !current.cancelled
}

function applyTransferSnapshot(item: TransferItem, progress: TransferProgressSnapshot) {
  const target = currentTransferItem(item)
  target.paused = progress.paused
  target.cancelled = progress.cancelled
  target.committing = Boolean(progress.committing)
  target.retrying = Boolean(progress.retrying) && !progress.done
  target.attempt = progress.attempt || 0
  target.maxAttempts = progress.max_attempts || 0
  updateTransferItem(target, progress.loaded, progress.total || target.total)
}

// Active operations can reject a cancel during commit; render only authoritative
// snapshots, never turn a completed file into an optimistically cancelled one.
async function sendTransferControl(item: TransferItem, action: 'pause' | 'resume' | 'cancel') {
  try {
    for (let attempt = 0; attempt < 3; attempt += 1) {
      if (attempt > 0) await new Promise(resolve => window.setTimeout(resolve, 400 * attempt))
      if (currentTransferItem(item).status !== 'running') return
      const controller = new AbortController()
      const timer = window.setTimeout(() => controller.abort(), TRANSFER_CONTROL_TIMEOUT_MS)
      try {
        const progress = await api<TransferProgressSnapshot>('/api/transfer-control', {
          method: 'POST',
          body: JSON.stringify({ id: item.id, action }),
          signal: controller.signal
        })
        if (currentTransferItem(item).status === 'running' && typeof progress?.done === 'boolean') {
          applyTransferSnapshot(item, progress)
        }
        return
      } catch (error) {
        if (attempt === 2) {
          const message = error instanceof Error ? error.message : String(error)
          log(`${action} ${item.id}: ${message}`)
        }
      } finally {
        window.clearTimeout(timer)
      }
    }
  } finally {
    currentTransferItem(item).controlPending = false
    touchTransferItems()
  }
}

// "Open" acts on the whole selection: right-clicking one row of a multi-row
// selection must launch every selected file instead of only that row.
async function openSelectedEntries(paneName: PaneName, entry: FileEntry) {
  const tab = activeTab(paneName)
  const selection = tab && isSelected(paneName, entry) ? selectedEntries(paneName) : [entry]
  const files = selection.filter(item => !item.is_dir)
  if (!files.length) {
    await openEntry(paneName, entry)
    return
  }
  for (const file of files) {
    try {
      await openEntry(paneName, file)
    } catch (error) {
      ElMessage.error(`${file.name}: ${(error as Error)?.message || ''}`.trim())
    }
  }
}

async function openEntry(paneName: PaneName, entry: FileEntry) {
  const tab = activeTab(paneName)
  if (!tab) return
  if (!entry.is_dir) {
    await openFile(paneName, entry)
    return
  }
  if (entry.path === tab.path && tab.loading) return
  tab.path = entry.path
  await loadTab(paneName, tab, { recordHistory: true })
}

async function createFolder(paneName: PaneName) {
  const tab = activeTab(paneName)
  const name = await promptEntryName(t('sftp.newFolder'), t('sftp.folderName'))
  if (!tab || !name) return
  const path = joinPath(tab.path, name, tab.kind)
  try {
    if (tab.kind === 'local') {
      await postJSON('/api/local/mkdir', { path })
    } else {
      await postJSON('/api/sftp/mkdir', { session: tab.session, path })
    }
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error)
    const tip = t('sftp.createFolderFailed', { error: message })
    log(tip)
    ElMessage.error(tip)
    return
  }
  log(t('sftp.logCreateDirectory', { path }))
  await loadTab(paneName, tab)
}

async function createFile(paneName: PaneName) {
  const tab = activeTab(paneName)
  const name = await promptEntryName(t('sftp.newFile'), t('sftp.fileName'))
  if (!tab || !name) return
  const path = joinPath(tab.path, name, tab.kind)
  try {
    if (tab.kind === 'local') {
      await postJSON('/api/local/create-file', { path })
    } else {
      await postJSON('/api/sftp/create-file', { session: tab.session, path })
    }
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error)
    const tip = t('sftp.createFileFailed', { error: message })
    log(tip)
    ElMessage.error(tip)
    return
  }
  log(t('sftp.logCreateFile', { path }))
  await loadTab(paneName, tab)
}

async function promptEntryName(title: string, message: string) {
  let result: { value: string }
  try {
    result = await ElMessageBox.prompt(message, title, {
      inputPattern: safeNamePattern,
      inputErrorMessage: t('sftp.nameInvalid'),
      confirmButtonText: t('sftp.ok'),
      cancelButtonText: t('sftp.cancel')
    })
  } catch {
    return ''
  }
  return result.value.trim()
}

async function deleteSelected(paneName: PaneName) {
  if (deletingPanes.has(paneName) || inspectingPanes.has(paneName)) return
  const tab = activeTab(paneName)
  const selected = selectedEntries(paneName)
  if (!tab || selected.length === 0) {
    ElMessage.warning(t('sftp.selectFirst'))
    return
  }
  const sessionID = tab.session
  if (tab.kind === 'remote') {
    const directories = selected.filter(entry => entry.is_dir && !entry.is_symlink)
    if (directories.length > 0) {
      inspectingPanes.add(paneName)
      const summary = await inspectDeleteDirectories(tab, directories).finally(() => {
        inspectingPanes.delete(paneName)
      })
      const recursive = summary.nonEmpty.length > 0 || summary.unchecked > 0
      const emptyText = summary.empty.length > 0
        ? `<p class="delete-confirm-note">${t('sftp.emptyFolders', { count: summary.empty.length })}</p>`
        : ''
      const nonEmptyText = summary.nonEmpty.length > 0
        ? `<div class="delete-confirm-danger"><strong>${t('sftp.nonEmptyFolders', { count: summary.nonEmpty.length })}</strong><span>${t('sftp.nonEmptyFoldersNote')}</span>${deleteConfirmList(summary.nonEmpty)}</div>`
        : ''
      const unknownText = summary.unknown.length > 0
        ? `<p class="delete-confirm-note">${t('sftp.unknownFolders', { count: summary.unknown.length })}</p>`
        : ''
      const uncheckedText = summary.unchecked > 0
        ? `<p class="delete-confirm-note">${t('sftp.uncheckedFolders', { count: summary.unchecked })}</p>`
        : ''
      const title = recursive ? t('sftp.recursiveDeleteTitle') : t('sftp.deleteTitle')
      await ElMessageBox.confirm(
        `<div class="delete-confirm-content">${t('sftp.deleteSummary', { selected: selected.length, directories: directories.length })}${emptyText}${nonEmptyText}${unknownText}${uncheckedText}<p class="delete-confirm-tail">${t('sftp.deleteIrreversible')}</p></div>`,
        title,
        {
          dangerouslyUseHTMLString: true,
          type: recursive ? 'error' : 'warning',
          confirmButtonText: recursive ? t('sftp.deleteRecursive') : t('sftp.delete'),
          cancelButtonText: t('sftp.cancel'),
          confirmButtonClass: recursive ? 'el-button--danger' : undefined
        }
      )
    } else {
      const confirmation = selected.length === 1
        ? t('sftp.deleteConfirmSingle', { name: selected[0].name })
        : t('sftp.deleteConfirmSimple', { count: selected.length })
      await ElMessageBox.confirm(confirmation, t('sftp.deleteTitle'), {
        type: 'warning',
        confirmButtonText: t('sftp.delete'),
        cancelButtonText: t('sftp.cancel')
      })
    }
  }
  deletingPanes.add(paneName)
  try {
    for (const entry of selected) {
      if (viewDisposed || locateTab(tab.id)?.tab !== tab || tab.session !== sessionID) break
      if (tab.kind === 'local') {
        await postJSON('/api/local/delete', { path: entry.path })
        log(t('sftp.logTrash', { path: entry.path }))
      } else {
        await postJSON('/api/sftp/delete', { session: sessionID, path: entry.path })
        log(t('sftp.logDeleted', { path: entry.path }))
      }
    }
  } catch (error) {
    ElMessage.error((error as Error).message)
  } finally {
    deletingPanes.delete(paneName)
    await loadTab(paneName, tab)
  }
}

// A directory listing is one remote round trip carrying the whole directory, so
// checking many folders serially made the confirmation dialog take seconds.
// Match the SFTP connection pool size and only inspect a bounded prefix: the
// dialog lists four names anyway, and unchecked folders still delete recursively.
const DELETE_INSPECT_CONCURRENCY = 3
const DELETE_INSPECT_LIMIT = 16

async function inspectDeleteDirectories(tab: FileTab, directories: FileEntry[]) {
  const inspected = directories.slice(0, DELETE_INSPECT_LIMIT)
  const results = new Array<'empty' | 'nonEmpty' | 'unknown'>(inspected.length)
  let cursor = 0
  const worker = async () => {
    while (cursor < inspected.length) {
      const index = cursor
      cursor += 1
      try {
        const listing = await listTabDirectory(tab, inspected[index].path)
        results[index] = listing.entries.length > 0 ? 'nonEmpty' : 'empty'
      } catch {
        results[index] = 'unknown'
      }
    }
  }
  await Promise.all(
    Array.from({ length: Math.min(DELETE_INSPECT_CONCURRENCY, inspected.length) }, () => worker())
  )
  return {
    empty: inspected.filter((_, index) => results[index] === 'empty'),
    nonEmpty: inspected.filter((_, index) => results[index] === 'nonEmpty'),
    unknown: inspected.filter((_, index) => results[index] === 'unknown'),
    unchecked: directories.length - inspected.length
  }
}

function deleteConfirmList(entries: FileEntry[]) {
  const shown = entries.slice(0, 4).map(entry => `<li>${escapeHTML(entry.name || entry.path)}</li>`).join('')
  const more = entries.length > 4 ? `<li>${t('sftp.moreFolders', { count: entries.length - 4 })}</li>` : ''
  return `<ul>${shown}${more}</ul>`
}

function escapeHTML(value: string) {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

async function transferEntries(sourcePane: PaneName, targetPane: PaneName, entries: FileEntry[], targetPathOverride?: string) {
  const source = activeTab(sourcePane)
  const target = activeTab(targetPane)
  if (!source || !target || entries.length === 0) return
  await transferBetweenTabs(source, target, entries, targetPane, targetPathOverride)
}

async function transferBetweenTabs(
  source: FileTab,
  target: FileTab,
  entries: FileEntry[],
  targetPane: PaneName,
  targetPathOverride?: string
) {
  const targetBasePath = targetPathOverride || target.loadedPath || target.path
  const originalSource = { ...source }
  const originalTarget = { ...target }
  const counters = { invalid: 0, renamed: 0 }
  // Resolve names and consent once. A transport fallback must not reinterpret
  // the source basename, ask about another path, or carry consent to a new path.
  const roots = await resolveTransferRoots(entries, originalTarget, targetBasePath, counters)
  if (!roots) return
  if (roots.length === 0) {
    reportTransferNormalization(counters)
    return
  }
  if (!(await tryServerSideCopy(originalSource, originalTarget, roots, targetBasePath))) {
    await runTransferPipeline(originalSource, originalTarget, roots, targetPane, targetBasePath, counters)
  } else {
    reportTransferNormalization(counters)
  }
  const located = locateTab(target.id)
  if (!viewDisposed && located?.tab.session === originalTarget.session && located) {
    await loadTab(located.pane, located.tab)
  }
}

// Root names are resolved against the target's top level before enumeration so
// conflict prompts and group rows appear immediately; the tree itself is
// scanned lazily by the pipeline.
async function resolveTransferRoots(
  entries: FileEntry[],
  target: FileTab,
  targetBasePath: string,
  counters: { invalid: number; renamed: number }
): Promise<CopyRoot<FileEntry>[] | null> {
  const nameKey = (name: string) => usesWindowsPaths(targetBasePath, target.kind) ? name.toLowerCase() : name
  const listing = await listTabDirectory(target, targetBasePath)
  const candidates = entries.flatMap(entry => {
    const rootName = normalizeUploadRelativePath(entry.name)
    if (!rootName || !isSafeUploadRelativePath(rootName) || rootName.includes('/')) {
      counters.invalid += 1
      return []
    }
    if (rootName !== entry.name) counters.renamed += 1
    return [{ entry, name: rootName }]
  })
  return planCopyRoots(candidates, listing.entries, nameKey,
    name => promptConflict(joinPath(targetBasePath, name, target.kind)),
    name => new Error(t('sftp.uploadPathCollision', { name })))
}

function reportTransferNormalization(counters: { invalid: number; renamed: number }) {
  if (counters.invalid > 0) ElMessage.error(t('sftp.skippedUnsafe', { count: counters.invalid }))
  if (counters.renamed > 0) ElMessage.info(t('sftp.renamedSpaces', { count: counters.renamed }))
}

type PipelineJob =
  | { isDir: true; entry: FileEntry; relativePath: string; rootName: string; mergeExisting: boolean }
  | { isDir: false; task: RelativeTransfer<FileEntry>; item: TransferItem }

const pipelineRuns = new Map<string, () => void>()

function cancelPipelineRun(groupID: string) {
  pipelineRuns.get(groupID)?.()
}

// Files transfer as soon as enumeration discovers them; the workers share one
// queue so directory listings and copies overlap instead of scanning the whole
// tree before the first row appears. Target parents are created on demand by
// the backend write path, so only empty directories need explicit creation.
async function runTransferPipeline(
  source: FileTab,
  target: FileTab,
  roots: CopyRoot<FileEntry>[],
  targetPane: PaneName,
  targetBasePath: string,
  counters: { invalid: number; renamed: number }
) {
  const cancelledRoots = new Set<string>()
  let aborted = false
  let abortReason = ''
  const groups = new Map<string, TransferItem>()
  const rootPending = new Map<string, number>()
  const itemsByTask = new Map<RelativeTransfer<FileEntry>, TransferItem>()
  const processing = new Set<TransferItem>()
  const queue: PipelineJob[] = []
  let pending = 0
  const waiters: (() => void)[] = []
  const wake = () => { waiters.splice(0).forEach(waiter => waiter()) }
  const enqueue = (job: PipelineJob) => {
    queue.push(job)
    pending += 1
    wake()
  }
  const abortRun = (reason: string) => {
    if (aborted) return
    aborted = true
    abortReason = reason
    wake()
    abortQueuedTransfers(itemsByTask, reason, processing)
    ElMessage.error(reason)
    log(t('sftp.logFailed', { error: reason }))
  }
  const enqueueFileTask = (task: RelativeTransfer<FileEntry>, group: TransferItem | null) => {
    const item = createTransferItem({
      name: task.displayPath,
      kind: 'file',
      sourceName: transferEndpointName(source),
      targetName: transferEndpointName(target),
      sourcePath: task.payload.path,
      targetPath: joinPath(targetBasePath, task.relativePath, target.kind),
      total: task.payload.size || 0,
      parentID: group?.id
    })
    if (group) syncTransferGroup(group.id)
    itemsByTask.set(task, item)
    item.retry = () => retryFileTransfer(source, target, task, item, targetBasePath, targetPane)
    enqueue({ isDir: false, task, item })
  }

  for (const { entry, rootName, overwrite } of roots) {
    if (!entry.is_dir) {
      enqueueFileTask({ payload: entry, relativePath: rootName, displayPath: rootName, rootName, isDir: false, overwrite }, null)
      continue
    }
    const group = createTransferItem({
      name: rootName,
      kind: 'folder',
      sourceName: transferEndpointName(source),
      targetName: transferEndpointName(target),
      sourcePath: entry.path,
      targetPath: joinPath(targetBasePath, rootName, target.kind),
      total: 0,
      isGroup: true,
      expanded: false
    })
    group.enumerating = true
    groups.set(rootName, group)
    pipelineRuns.set(group.id, () => {
      cancelledRoots.add(rootName)
      wake()
    })
    rootPending.set(rootName, 1)
    enqueue({ isDir: true, entry, relativePath: rootName, rootName, mergeExisting: overwrite })
  }

  const nextJob = async (): Promise<PipelineJob | null> => {
    for (;;) {
      if (aborted || viewDisposed) return null
      const job = queue.shift()
      if (job) return job
      if (pending === 0) return null
      await new Promise<void>(resolve => waiters.push(resolve))
    }
  }

  const processDir = async (job: Extract<PipelineJob, { isDir: true }>) => {
    const group = groups.get(job.rootName) ?? null
    if (viewDisposed || cancelledRoots.has(job.rootName)) return
    if (relativeDepth(job.relativePath) >= TRANSFER_MAX_DEPTH) {
      abortRun(t('sftp.maxDepth', { max: TRANSFER_MAX_DEPTH, path: job.entry.path }))
      return
    }
    let listing: { path: string; entries: FileEntry[] }
    const key = (name: string) => usesWindowsPaths(targetBasePath, target.kind) ? name.toLowerCase() : name
    const existingChildren = new Map<string, FileEntry>()
    try {
      listing = await listTabDirectory(source, job.entry.path)
      if (job.mergeExisting) {
        const targetDir = joinPath(targetBasePath, job.relativePath, target.kind)
        for (const child of (await listTabDirectory(target, targetDir)).entries) {
          existingChildren.set(key(child.name), child)
        }
      }
    } catch (error) {
      abortRun((error as Error).message)
      return
    }
    if (cancelledRoots.has(job.rootName) || aborted || viewDisposed) return
    const childTargets = new Set<string>()
    for (const child of listing.entries) {
      const childPath = normalizeUploadRelativePath(`${job.relativePath}/${child.name}`)
      if (!childPath || !isSafeUploadRelativePath(childPath)) continue
      const targetKey = key(childPath)
      if (childTargets.has(targetKey)) {
        abortRun(t('sftp.uploadPathCollision', { name: childPath }))
        return
      }
      childTargets.add(targetKey)
    }
    let produced = 0
    const childDirs: Extract<PipelineJob, { isDir: true }>[] = []
    for (const child of listing.entries) {
      const clean = sanitizeTransferRelativePath(`${job.relativePath}/${child.name}`)
      const relativePath = normalizeUploadRelativePath(clean)
      if (!relativePath || !isSafeUploadRelativePath(relativePath)) {
        counters.invalid += 1
        continue
      }
      if (relativePath !== clean) counters.renamed += 1
      // An approved directory merge can replace known corresponding entries,
      // not an unlisted file that appears while the file is being copied.
      const targetName = relativePath.split('/').at(-1) || ''
      const existing = existingChildren.get(key(targetName))
      const overwrite = targetName === child.name && !!existing && !existing.is_symlink && existing.is_dir === child.is_dir
      if (child.is_dir) {
        rootPending.set(job.rootName, (rootPending.get(job.rootName) ?? 0) + 1)
        childDirs.push({ isDir: true, entry: child, relativePath, rootName: job.rootName, mergeExisting: overwrite })
      } else {
        enqueueFileTask({ payload: child, relativePath, displayPath: relativePath, rootName: job.rootName, isDir: false, overwrite }, group)
      }
      produced += 1
    }
    // Files jump ahead of sibling directories so the first copy starts while
    // the rest of the tree is still being listed.
    for (const childDir of childDirs) enqueue(childDir)
    if (produced === 0) {
      const targetPath = joinPath(targetBasePath, job.relativePath, target.kind)
      try {
        if (target.kind === 'local') await postJSON('/api/local/mkdir', { path: targetPath })
        else await postJSON('/api/sftp/mkdirs', { session: target.session, paths: [targetPath] })
      } catch (error) {
        abortRun((error as Error).message)
      }
    }
  }

  const processFile = async (job: Extract<PipelineJob, { isDir: false }>) => {
    const item = currentTransferItem(job.item)
    if (cancelledRoots.has(job.task.rootName) || !(await waitForQueuedTransfer(item))) {
      if (item.status === 'running') finishTransferItem(item, 'error', t('sftp.transferCancelled'))
      if (item.parentID) syncTransferGroup(item.parentID)
      return
    }
    processing.add(item)
    log(t('sftp.logTransferStart', { path: job.task.payload.path, target: item.targetPath }))
    try {
      await runFileTransfer(source, target, job.task, item, targetBasePath, false)
    } catch (error) {
      finishTransferItem(item, 'error', (error as Error).message)
      if (!item.cancelled && !isTransferCancellation(error)) abortRun((error as Error).message)
      else log(t('sftp.logTransferCancelled', { path: job.task.displayPath }))
    } finally {
      processing.delete(item)
    }
  }

  const worker = async () => {
    for (;;) {
      const job = await nextJob()
      if (!job) return
      try {
        if (job.isDir) await processDir(job)
        else await processFile(job)
      } finally {
        pending -= 1
        if (job.isDir) {
          const left = (rootPending.get(job.rootName) ?? 1) - 1
          rootPending.set(job.rootName, left)
          if (left <= 0) {
            const group = groups.get(job.rootName)
            if (group) {
              group.enumerating = false
              syncTransferGroup(group.id)
            }
          }
        }
        wake()
      }
    }
  }

  await Promise.all(Array.from({ length: UPLOAD_CONCURRENCY }, worker))

  for (const [rootName, group] of groups) {
    pipelineRuns.delete(group.id)
    group.enumerating = false
    if (group.status !== 'running') continue
    if (cancelledRoots.has(rootName) || viewDisposed) finishTransferItem(group, 'error', t('sftp.transferCancelled'))
    else if (aborted) finishTransferItem(group, 'error', abortReason)
  }
  finishEmptyTransferGroups(groups)
  reportTransferNormalization(counters)
}

// tryServerSideCopy pastes entries with the remote `cp` command when both tabs
// reach the same server. It returns true when the paste was handled here, and
// false when the caller should stream the files the usual way.
async function tryServerSideCopy(
  source: FileTab,
  target: FileTab,
  roots: CopyRoot<FileEntry>[],
  targetBasePath: string
) {
  if (source.kind !== 'remote' || target.kind !== 'remote') return false
  if (!source.session || !target.session || roots.length === 0) return false
  // The optimized path publishes only new roots; approved replacements and
  // directory merges use the exact same plan through the streamed path.
  if (roots.some(root => root.overwrite)) return false

  let support: ServerCopySupport = { supported: false }
  try {
    support = await api<ServerCopySupport>(
      `/api/sftp/server-copy-support?source=${encodeURIComponent(source.session)}&target=${encodeURIComponent(target.session)}`
    )
  } catch {
    // An unreachable probe must not block the paste; the streamed copy reports
    // the real problem.
    return false
  }
  if (!support.supported) return false

  const prepared = roots.map(({ entry, rootName: relativePath }) => ({
    entry,
    relativePath,
    targetPath: joinPath(targetBasePath, relativePath, target.kind)
  })).filter(item => item.targetPath !== item.entry.path)
  if (prepared.length === 0) return true

  const transferBySource = new Map<string, TransferItem>()
  for (const item of prepared) {
    const transfer = createTransferItem({
      name: item.relativePath,
      kind: item.entry.is_dir ? 'folder' : 'file',
      sourceName: transferEndpointName(source),
      targetName: transferEndpointName(target),
      sourcePath: item.entry.path,
      targetPath: item.targetPath,
      total: item.entry.is_dir ? 0 : item.entry.size || 0,
      serverSide: true
    })
    transferBySource.set(item.entry.path, transfer)
    log(t('sftp.logServerCopy', { path: item.entry.path, target: item.targetPath }))
  }

  const dropTransfers = () => {
    const ids = new Set([...transferBySource.values()].map(item => item.id))
    transferItems.value = transferItems.value.filter(item => !ids.has(item.id))
  }

  let response: ServerCopyResponse
  try {
    response = await postJSON<ServerCopyResponse>('/api/sftp/copy-on-server', {
      source_session: source.session,
      target_session: target.session,
      target_path: targetBasePath,
      items: prepared.map(item => ({ source_path: item.entry.path, relative_path: item.relativePath }))
    })
  } catch (error) {
    for (const transfer of transferBySource.values()) {
      finishTransferItem(transfer, 'error', (error as Error).message)
    }
    throw error
  }
  if (!response.supported) {
    // The server declined after the probe succeeded; fall back silently instead
    // of leaving failed rows the user cannot act on.
    dropTransfers()
    return false
  }

  const results = new Map((response.results || []).map(result => [result.source_path, result] as const))
  for (const item of prepared) {
    const transfer = transferBySource.get(item.entry.path)
    if (!transfer) continue
    const result = results.get(item.entry.path)
    if (result?.ok) {
      finishTransferItem(transfer, 'done')
      log(t('sftp.logServerCopyDone', { path: item.entry.path }))
      continue
    }
    finishTransferItem(transfer, 'error', result?.error || t('sftp.serverCopyFailed'))
  }
  return true
}

function finishEmptyTransferGroups(groups: Map<string, TransferItem>) {
  for (const group of groups.values()) {
    const children = transferItems.value.filter(item => item.parentID === group.id)
    if (children.length === 0 && group.status === 'running') {
      finishTransferItem(group, 'done')
    } else {
      syncTransferGroup(group.id)
    }
  }
}

async function runFileTransfer(source: FileTab, target: FileTab, task: RelativeTransfer<FileEntry>, item: TransferItem, targetBasePath: string, resume: boolean) {
  await runWithTransferProgress(item, item.id, () => transferFileTask(source, target, task, targetBasePath, item.id, resume))
  finishTransferItem(item, 'done')
  log(t('sftp.logTransferDone', { path: task.displayPath }))
}

async function retryFileTransfer(source: FileTab, target: FileTab, task: RelativeTransfer<FileEntry>, item: TransferItem, targetBasePath: string, targetPane: PaneName) {
  const current = currentTransferItem(item)
  if (current.status === 'running') return
  try {
    await postJSON('/api/transfer-control', { id: current.id, action: 'reset' })
  } catch (error) {
    // The automatic retry loop can still own this transfer id; report that
    // instead of starting a second copy of the same file.
    finishTransferItem(current, 'error', (error as Error).message)
    return
  }
  restartTransferItem(current)
  log(t('sftp.logTransferRetry', { path: current.name }))
  try {
    await runFileTransfer(source, target, task, current, targetBasePath, true)
  } catch (error) {
    finishTransferItem(current, 'error', (error as Error).message)
  }
  const located = locateTab(target.id)
  if (located?.pane === targetPane && located.tab.session === target.session) await loadTab(located.pane, located.tab)
}

function abortQueuedTransfers(items: Map<RelativeTransfer<FileEntry>, TransferItem>, reason: string, skip?: Set<TransferItem>) {
  for (const item of items.values()) {
    const current = currentTransferItem(item)
    if (skip?.has(current)) continue
    if (current.status !== 'running') continue
    finishTransferItem(current, 'error', t('sftp.transferAborted', { error: reason }))
  }
}

async function transferFileTask(source: FileTab, target: FileTab, task: RelativeTransfer<FileEntry>, targetBasePath: string, transferID: string, resume = false) {
  const overwrite = task.overwrite === true
  if (source.kind === 'local' && target.kind === 'local') {
    await postJSON('/api/local/copy', { source_path: task.payload.path, target_path: targetBasePath, relative_path: task.relativePath, transfer_id: transferID, resume, overwrite })
  } else if (source.kind === 'local' && target.kind === 'remote') {
    await postJSON('/api/sftp/upload-local', { session: target.session, path: targetBasePath, local_path: task.payload.path, relative_path: task.relativePath, transfer_id: transferID, resume, overwrite })
  } else if (source.kind === 'remote' && target.kind === 'local') {
    await postJSON('/api/sftp/download-local', { session: source.session, path: task.payload.path, local_path: targetBasePath, relative_path: task.relativePath, transfer_id: transferID, resume, overwrite })
  } else {
    await postJSON('/api/sftp/copy-remote', {
      source_session: source.session,
      source_path: task.payload.path,
      target_session: target.session,
      target_path: targetBasePath,
      relative_path: task.relativePath,
      transfer_id: transferID,
      resume,
      overwrite
    })
  }
}

async function prepareRelativeTransfers<T>(tasks: RelativeTransfer<T>[], target: FileTab, targetBasePath: string) {
  const rootEntries = (await listTabDirectory(target, targetBasePath)).entries
  const topLevelItems = new Map(rootEntries.map(entry => [entry.name, entry] as const))
  const existingFiles = await snapshotUploadFileConflicts(tasks.filter(task => !task.isDir).map(task => task.relativePath), rootEntries,
    async path => (await listTabDirectory(target, joinPath(targetBasePath, path, target.kind))).entries)
  const resolved: RelativeTransfer<T>[] = []
  let applyAllAction: UploadConflictAction | null = null
  const groups = new Map<string, RelativeTransfer<T>[]>()

  for (const task of tasks) {
    const rootName = task.relativePath.split('/')[0] || task.rootName
    const group = groups.get(rootName)
    if (group) group.push(task)
    else groups.set(rootName, [{ ...task, rootName }])
  }

  const reserved = new Set([...topLevelItems.keys(), ...groups.keys()])
  for (const [rootName, group] of groups) {
    const existing = topLevelItems.get(rootName)
    const folder = group.some(task => task.isDir || task.relativePath.includes('/'))
    let action: UploadConflictAction | null = null

    if (existing) {
      const allowOverwrite = !existing.is_symlink && existing.is_dir === folder
      const resolution: UploadConflictResolution = applyAllAction && (applyAllAction !== 'overwrite' || allowOverwrite)
        ? { action: applyAllAction, applyAll: true }
        : await promptConflict(joinPath(targetBasePath, rootName, target.kind), allowOverwrite)
      if (resolution.applyAll) applyAllAction = resolution.action
      action = resolution.action
    }

    if (action === 'cancel') return { tasks: [], cancelled: true }
    if (action === 'skip') continue

    let finalRootName = rootName
    if (action === 'suffix') {
      do { finalRootName += '.new' } while (reserved.has(finalRootName))
      reserved.add(finalRootName)
    }
    for (const task of group) {
      const suffix = task.relativePath === rootName ? '' : task.relativePath.slice(rootName.length)
      const relativePath = `${finalRootName}${suffix}`
      resolved.push({
        ...task, relativePath, displayPath: relativePath, rootName: finalRootName,
        overwrite: action === 'overwrite' && existingFiles.has(relativePath)
      })
    }
  }

  return { tasks: resolved, cancelled: false }
}

function showNextConflict() {
  if (viewDisposed || conflictDialog.value.resolve) return
  const next = conflictQueue.shift()
  if (next) conflictDialog.value = { ...next, visible: true, applyAll: false }
}

function promptConflict(name: string, allowOverwrite = true) {
  return new Promise<UploadConflictResolution>(resolve => {
    if (viewDisposed) {
      resolve({ action: 'cancel', applyAll: false })
      return
    }
    conflictQueue.push({ name, allowOverwrite, resolve })
    showNextConflict()
  })
}

function chooseConflict(action: UploadConflictAction) {
  const dialog = conflictDialog.value
  if (!dialog.resolve || (action === 'overwrite' && !dialog.allowOverwrite)) return
  conflictDialog.value = {
    visible: false,
    name: '',
    allowOverwrite: true,
    applyAll: false,
    resolve: null
  }
  dialog.resolve({ action, applyAll: dialog.applyAll })
  showNextConflict()
}

function cancelConflicts() {
  if (conflictDialog.value.resolve) chooseConflict('cancel')
  for (const pending of conflictQueue.splice(0)) pending.resolve({ action: 'cancel', applyAll: false })
}

async function listTabDirectory(tab: FileTab, path: string) {
  return tab.kind === 'local'
    ? await api<{ path: string; entries: FileEntry[] }>(`/api/local/list?path=${encodeURIComponent(path)}`)
    : await api<{ path: string; entries: FileEntry[] }>(`/api/sftp/list?session=${encodeURIComponent(tab.session || '')}&path=${encodeURIComponent(path)}`)
}

function relativeDepth(relativePath: string) {
  return splitRelativePath(relativePath).length
}

function splitRelativePath(relativePath: string) {
  return relativePath.replace(/\\/g, '/').split('/').filter(Boolean)
}

// Batch transfers pre-create their remote directory tree in one request.
// Per-file MkdirAll costs a round trip each, and concurrent uploads into a
// fresh directory would race each other.
function collectTargetDirectories(tasks: { relativePath: string; isDir?: boolean }[], targetBasePath: string) {
  const dirs = new Set<string>()
  for (const task of tasks) {
    const parts = splitRelativePath(task.relativePath)
    const limit = task.isDir ? parts.length : parts.length - 1
    for (let depth = 1; depth <= limit; depth += 1) {
      dirs.add(joinPath(targetBasePath, parts.slice(0, depth).join('/'), 'remote'))
    }
  }
  return [...dirs]
}

async function ensureRemoteDirectories(tab: FileTab, tasks: { relativePath: string; isDir?: boolean }[], targetBasePath: string) {
  if (tab.kind !== 'remote' || !tab.session) return
  const paths = collectTargetDirectories(tasks, targetBasePath)
  if (paths.length === 0) return
  await postJSON('/api/sftp/mkdirs', { session: tab.session, paths })
}

function sanitizeTransferRelativePath(relativePath: string) {
  return relativePath.split('/').filter(part => part && part !== '.' && part !== '..').join('/')
}

function uniqueSuffixedName(name: string, existing: Map<string, FileEntry>, nameKey = (value: string) => value) {
  let candidate = `${name}.new`
  while (existing.has(nameKey(candidate))) candidate = `${candidate}.new`
  return candidate
}

function canDownload(paneName: PaneName) {
  const tab = activeTab(paneName)
  if (tab?.kind !== 'remote') return false
  const selected = selectedEntries(paneName)
  return isTauriRuntime() ? selected.some(entry => !entry.is_dir) : selected.length === 1 && !selected[0].is_dir
}

function renameSelected(paneName: PaneName) {
  const entry = selectedEntries(paneName)[0]
  if (!entry) return
  return renameEntry(paneName, entry)
}

async function openFile(paneName: PaneName, entry: FileEntry) {
  const tab = activeTab(paneName)
  if (!tab || entry.is_dir) return
  if (tab.kind === 'local') {
    await postJSON('/api/local/open', { path: entry.path })
    log(t('sftp.logOpenLocal', { path: entry.path }))
    return
  }
  if (!tab.session) return
  if (rejectOversizedRemoteOpen(entry)) return
  const result = await postJSON<{ path: string }>('/api/sftp/open', { session: tab.session, path: entry.path })
  log(t('sftp.logOpenRemoteCache', { path: entry.path, cache: result.path }))
}

function rejectOversizedRemoteOpen(entry: FileEntry) {
  if (entry.size <= REMOTE_OPEN_SYNC_MAX_BYTES) return false
  ElMessage.warning(t('sftp.openTooLarge'))
  return true
}

async function openTextFile(paneName: PaneName, entry: FileEntry) {
  const tab = activeTab(paneName)
  if (!tab || entry.is_dir) return
  if (tab.kind === 'local') {
    await postJSON('/api/local/open-text', { path: entry.path })
    log(t('sftp.logEditLocal', { path: entry.path }))
    return
  }
  if (!tab.session) return
  if (rejectOversizedRemoteOpen(entry)) return
  const result = await postJSON<{ path: string }>('/api/sftp/open-text', { session: tab.session, path: entry.path })
  log(t('sftp.logEditRemoteCache', { path: entry.path, cache: result.path }))
}

async function copyEntryPath(paneName: PaneName, entry: FileEntry) {
  const tab = activeTab(paneName)
  let value = entry.path
  if (tab?.kind === 'remote' && tab.session && !value.startsWith('/')) {
    const resolved = await api<{ path: string }>(
      `/api/sftp/realpath?session=${encodeURIComponent(tab.session)}&path=${encodeURIComponent(value)}`
    ).catch(() => null)
    if (resolved?.path) value = resolved.path
  }
  await writeClipboard(value)
  ElMessage.success(t('sftp.pathCopied'))
}

async function writeClipboard(value: string) {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(value)
      return
    }
  } catch {
    // WebView2 may deny the async Clipboard API; fall back to the legacy copy command.
  }
  const input = document.createElement('textarea')
  input.value = value
  input.setAttribute('readonly', 'true')
  input.style.position = 'fixed'
  input.style.left = '-9999px'
  input.style.top = '0'
  document.body.appendChild(input)
  input.select()
  const copied = document.execCommand('copy')
  input.remove()
  if (!copied) throw new Error(t('sftp.pathCopyFailed'))
}

async function renameEntry(paneName: PaneName, entry: FileEntry) {
  const tab = activeTab(paneName)
  if (!tab) return
  const sessionID = tab.session
  let result: { value: string }
  try {
    result = await ElMessageBox.prompt(t('sftp.renamePrompt'), t('sftp.renameTitle', { name: entry.name }), {
      inputValue: entry.name,
      inputPattern: safeNamePattern,
      inputErrorMessage: t('sftp.nameInvalid'),
      confirmButtonText: t('sftp.ok'),
      cancelButtonText: t('sftp.cancel')
    })
  } catch {
    return
  }
  if (viewDisposed || locateTab(tab.id)?.tab !== tab || tab.session !== sessionID) return
  const newName = result.value.trim()
  if (!newName || newName === entry.name) return
  const newPath = joinPath(parentPath(entry.path, tab.kind), newName, tab.kind)
  if (tab.kind === 'local') {
    await postJSON('/api/local/rename', { path: entry.path, new_path: newPath })
  } else {
    await postJSON('/api/sftp/rename', { session: sessionID, path: entry.path, new_path: newPath })
  }
  log(t('sftp.logRenamed', { path: entry.path, newPath }))
  await loadTab(paneName, tab)
}

async function downloadSelected(paneName: PaneName) {
  const tab = activeTab(paneName)
  const sessionId = tab?.session
  if (!tab || !sessionId) return
  const files = selectedEntries(paneName).filter(entry => !entry.is_dir)
  if (!files.length) return
  if (isTauriRuntime()) {
    const sources = files.map(entry => ({ path: entry.path, name: entry.name, size: entry.size }))
    try {
      const targets = await pickTauriDownloadTargets(sources)
      if (!targets || locateTab(tab.id)?.tab.session !== sessionId) return
      transferPanelMode.value = 'transfers'
      notifyDownloadBatch(nativeDownloads.enqueue({ sessionId, sourceName: transferEndpointName(tab), sources, targets }), targets)
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      log(msg)
      ElMessage.error(msg)
    }
    return
  }
  const url = `/api/sftp/download?session=${encodeURIComponent(sessionId)}&path=${encodeURIComponent(files[0].path)}`
  window.open(url, '_blank', 'noopener')
}

const uploadPickerTargets = new WeakMap<HTMLInputElement, UploadTarget>()

function pickUpload(paneName: PaneName, kind: UploadKind) {
  const input = uploadInputs[paneName][kind]
  const target = captureUploadTarget(paneName)
  if (!input || !target) return
  uploadPickerTargets.set(input, target)
  input.click()
}

async function handleUploadInput(paneName: PaneName, event: Event) {
  const input = event.target as HTMLInputElement
  const files = Array.from(input.files || [])
  const target = uploadPickerTargets.get(input)
  uploadPickerTargets.delete(input)
  input.value = ''
  if (!target || !files.length) return
  try {
    await uploadEntries(paneName, filesToUploadEntries(files), target)
  } catch (error) {
    ElMessage.error(error instanceof Error ? error.message : t('sftp.uploadFailed'))
  }
}

function hasExternalFiles(event: DragEvent) {
  return Array.from(event.dataTransfer?.types || []).includes('Files')
}

function hasNativeAppDrag() {
  // Completion from the host clears this state, including cancellation. Large
  // directory staging can outlast an arbitrary timer without ending the drag.
  return pendingNativeDrag !== null
}

// A native drag exposes CF_HDROP to Chromium, so it also advertises "Files".
// The pending marker is the only way to tell it apart from a real file upload
// while the cursor is over the page, because getData() is unavailable then.
function hasAppDrag(event: DragEvent) {
  return (
    hasNativeAppDrag() ||
    dragging.value !== null ||
    Array.from(event.dataTransfer?.types || []).includes(appDragType)
  )
}

function isExternalFileDrag(event: DragEvent) {
  return hasExternalFiles(event) && !hasNativeAppDrag() && dragging.value === null
}

function resolveMoveDropEffect(event: DragEvent): 'copy' | 'move' {
  if (hasNativeAppDrag()) {
    const allowed = event.dataTransfer?.effectAllowed || ''
    if (allowed && !allowed.toLowerCase().includes('move') && allowed !== 'all' && allowed !== 'uninitialized') {
      return 'copy'
    }
  }
  return 'move'
}

function isFolderDropTarget(paneName: PaneName, entry: FileEntry) {
  return folderDropTarget.value?.pane === paneName && folderDropTarget.value.path === entry.path
}

function isCurrentDirectoryDropActive(paneName: PaneName) {
  return panes[paneName].dropActive && Boolean(dragging.value && dragging.value.pane !== paneName)
}

function startFileDrag(paneName: PaneName, index: number, entry: FileEntry, event: DragEvent) {
  clearPaneGestures(paneName)
  // The host already owns the pointer: this dragstart is Chromium's own attempt
  // to start a second drag for the same gesture, and it must not run.
  if (pendingNativeDrag) {
    event.preventDefault()
    return
  }
  const tab = activeTab(paneName)
  if (!tab || !event.dataTransfer || !exportDragArmed.value || !exportDragPathSet.value.has(entry.path)) {
    // The press moved before the long-press armed it: this gesture is the row
    // range selection, not a file drag.
    event.preventDefault()
    finishFileDrag()
    return
  }
  const items = dragItemsForIndex(paneName, index)
  if (items.length === 0) {
    event.preventDefault()
    finishFileDrag()
    return
  }
  exportDragActive.value = true
  resetPressState()
  const paths = items.map(item => item.path)
  const payload = { pane: paneName, tabID: tab.id, paths }
  dragging.value = payload
  event.dataTransfer.effectAllowed = 'copyMove'
  event.dataTransfer.setData(appDragType, JSON.stringify(payload))
  event.dataTransfer.setData('text/plain', paths.join('\n'))
  // Chromium turns a drag carrying DownloadURL into a real OS file drag: dropping
  // it on Explorer or the desktop saves the remote file locally, which is what
  // ChemSSH itself does. Only one DownloadURL is honoured, so this is the
  // single-file and browser-only path; multi-file drags were handed to the host
  // at arm time.
  const external = !isTauriRuntime() && items.length === 1 && !items[0].is_dir ? externalDownloadURL(tab, items[0]) : ''
  if (external) {
    event.dataTransfer.setData('DownloadURL', `${externalDownloadMime}:${sanitizeDownloadName(items[0].name)}:${external}`)
  }
  setDragImage(event, items)
}

function externalDownloadURL(tab: FileTab, entry: FileEntry) {
  if (tab.kind !== 'remote' || !tab.session) return ''
  const query = `session=${encodeURIComponent(tab.session)}&path=${encodeURIComponent(entry.path)}`
  return `${window.location.origin}/api/sftp/download?${query}`
}

// DownloadURL is colon-delimited, so a name containing ':' would corrupt the
// payload; path separators and control characters are invalid on Windows too.
function sanitizeDownloadName(name: string) {
  const cleaned = name.replace(/[:\\/]/g, '_').replace(/[\u0000-\u001f]/g, '').trim()
  return cleaned || 'download'
}

// The system target owns the destination; accepted jobs extract in the
// background after the pointer gesture, including a single large file.
function canDragOutNatively(tab: FileTab, items: FileEntry[]) {
  return (
    tab.kind === 'remote' &&
    Boolean(tab.session) &&
    nativeDragHost() !== null &&
    items.length > 0
  )
}

function startNativeFileDrag(tab: FileTab, paneName: PaneName, paths: string[]) {
  if (!nativeDragHost()) return
  const marker: NativeDragMarker = { chemssh: nativeDragMarker, pane: paneName, tabID: tab.id, paths }
  pendingNativeDrag = { payload: marker }
  nativeDragSettled = false
  // Keep the pane in its drag state: the host owns the pointer now, but the
  // rows and the opposite pane still have to show what will be transferred.
  exportDragActive.value = true
  dragging.value = { pane: paneName, tabID: tab.id, paths }
  void dragOutFiles(
    { session: tab.session || '', paths, marker: JSON.stringify(marker) },
    window
  )
    .then(handleNativeDragFinished)
    .catch((error: unknown) => {
      pendingNativeDrag = null
      nativeDragSettled = false
      finishFileDrag()
      ElMessage.error(error instanceof Error ? error.message : t('sftp.dragOutFailed'))
    })
}

// The marker travels as plain text, which Chromium normally hands back on drop.
// If it is dropped anyway, the staged copies arrive as ordinary files; matching
// them by name keeps a drop inside the launcher an internal transfer instead of
// uploading the copies back to the server. Files are only inspected when the
// marker is missing, because reading them makes Chromium wait for the staged
// copy list, which the host may still be building.
function takePendingNativeDrag(event: DragEvent): DragPayload | null {
  const pending = pendingNativeDrag
  if (!pending) return null
  const dropped = Array.from(event.dataTransfer?.files || []).map(file => file.name)
  if (dropped.length === 0 || dropped.length !== pending.payload.paths.length) return null
  const expected = new Set(pending.payload.paths.map(path => path.split(/[\\/]/).pop() || path))
  if (!dropped.every(name => expected.has(name))) return null
  nativeDragSettled = true
  return pending.payload
}

function nativeDropPayload(event: DragEvent): DragPayload | null {
  const marked = nativeDragMarkerPayload(event)
  if (marked) {
    nativeDragSettled = true
    return marked
  }
  return takePendingNativeDrag(event)
}

// The host reports every native drag when its OLE loop ends. The page had
// already cancelled its own drag, so this is the only signal that can clear the
// drag state and explain a refused drop.
function handleNativeDragFinished(result: { status: string; ok: boolean }) {
  const settled = nativeDragSettled
  pendingNativeDrag = null
  nativeDragSettled = false
  // The OLE loop consumed the mouse-up, so the press state has to be cleared
  // here or the next hover would look like a still-running selection gesture.
  resetPressState()
  finishFileDrag()
  log(result.status)
  if (!result.ok && !settled) ElMessage.warning(t('sftp.dragOutRejected'))
}

function nativeDragMarkerPayload(event: DragEvent): DragPayload | null {
  const text = event.dataTransfer?.getData('text/plain') || ''
  if (!text.includes(nativeDragMarker)) return null
  try {
    const parsed = JSON.parse(text) as NativeDragMarker
    if (parsed.chemssh !== nativeDragMarker) return null
    if (parsed.pane !== 'left' && parsed.pane !== 'right') return null
    if (!parsed.tabID || !Array.isArray(parsed.paths) || parsed.paths.length === 0) return null
    return { pane: parsed.pane, tabID: parsed.tabID, paths: parsed.paths }
  } catch {
    return null
  }
}

function finishFileDrag() {
  cancelLongPress()
  dragging.value = null
  folderDropTarget.value = null
  exportDragActive.value = false
  exportDragArmed.value = false
  exportDragPathSet.value = new Set()
  paneNames.forEach(paneName => {
    panes[paneName].dropActive = false
  })
}

function setDragImage(event: DragEvent, items: FileEntry[]) {
  if (!event.dataTransfer) return
  const image = document.createElement('div')
  image.className = 'file-drag-image'
  image.textContent = items.length === 1 ? items[0].name : `${items.length} files`
  document.body.appendChild(image)
  event.dataTransfer.setDragImage(image, 12, 12)
  window.setTimeout(() => image.remove(), 0)
}

function folderDragPayload(event: DragEvent) {
  const payloadText = event.dataTransfer?.getData(appDragType)
  if (payloadText) {
    try {
      return JSON.parse(payloadText) as DragPayload
    } catch {
      return null
    }
  }
  return dragging.value
}

function handleFolderDragOver(paneName: PaneName, entry: FileEntry, event: DragEvent) {
  if (!entry.is_dir || (!hasExternalFiles(event) && !hasAppDrag(event))) return
  const external = isExternalFileDrag(event)
  const payload = external ? null : folderDragPayload(event)
  const valid = external
    ? Boolean(activeTab(paneName)?.kind === 'remote')
    : isValidFolderTransferTarget(entry, payload)
  if (!valid) {
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'none'
    if (isFolderDropTarget(paneName, entry)) folderDropTarget.value = null
    return
  }

  event.preventDefault()
  event.stopPropagation()
  folderDropTarget.value = { pane: paneName, path: entry.path }
  if (event.dataTransfer) {
    event.dataTransfer.dropEffect =
      external || payload?.pane !== paneName ? 'copy' : resolveMoveDropEffect(event)
  }
}

function handleFolderDragLeave(paneName: PaneName, entry: FileEntry, event: DragEvent) {
  if (!isFolderDropTarget(paneName, entry)) return
  const row = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const related = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (row && related && row.contains(related)) return
  folderDropTarget.value = null
}

async function handleFolderDrop(paneName: PaneName, entry: FileEntry, event: DragEvent) {
  if (!entry.is_dir) return
  const marker = nativeDropPayload(event)
  if (marker) {
    event.preventDefault()
    event.stopPropagation()
    panes[paneName].dropActive = false
    folderDropTarget.value = null
    try {
      if (marker.pane === paneName) await moveEntriesToFolderPath(paneName, marker, entry.path)
      else await dropInternalFiles(paneName, JSON.stringify(marker), entry.path)
    } finally {
      finishFileDrag()
    }
    return
  }
  if (!hasExternalFiles(event) && !hasAppDrag(event)) return
  const payload = folderDragPayload(event)
  const external = isExternalFileDrag(event)
  if (!external && !isValidFolderTransferTarget(entry, payload)) return
  if (external && activeTab(paneName)?.kind !== 'remote') return

  event.preventDefault()
  event.stopPropagation()
  panes[paneName].dropActive = false
  folderDropTarget.value = null

  if (external) {
    await uploadDrop(paneName, event, entry.path)
    return
  }
  if (!payload) return
  if (payload.pane === paneName) {
    try {
      await moveEntriesToFolderPath(paneName, payload, entry.path)
    } finally {
      finishFileDrag()
    }
    return
  }
  await dropInternalFiles(paneName, JSON.stringify(payload), entry.path)
}

function isParentDropTarget(paneName: PaneName) {
  const parent = parentDirectoryEntry(paneName)
  return Boolean(parent && folderDropTarget.value?.pane === paneName && folderDropTarget.value.path === parent.path)
}

function parentMovePayload(paneName: PaneName, event: DragEvent) {
  if (isExternalFileDrag(event) || !hasAppDrag(event)) return null
  const payload = folderDragPayload(event)
  if (!payload || payload.pane !== paneName || payload.paths.length === 0) return null
  const tab = activeTab(paneName)
  if (!tab || tab.id !== payload.tabID) return null
  return payload
}

function handleParentDragOver(paneName: PaneName, event: DragEvent) {
  const payload = parentMovePayload(paneName, event)
  const parent = parentDirectoryEntry(paneName)
  if (!payload || !parent) {
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'none'
    if (isParentDropTarget(paneName)) folderDropTarget.value = null
    return
  }
  event.preventDefault()
  event.stopPropagation()
  folderDropTarget.value = { pane: paneName, path: parent.path }
  if (event.dataTransfer) event.dataTransfer.dropEffect = resolveMoveDropEffect(event)
}

function handleParentDragLeave(paneName: PaneName, event: DragEvent) {
  if (!isParentDropTarget(paneName)) return
  const row = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const related = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (row && related && row.contains(related)) return
  folderDropTarget.value = null
}

async function handleParentDrop(paneName: PaneName, event: DragEvent) {
  const payload = parentMovePayload(paneName, event)
  if (!payload) return
  event.preventDefault()
  event.stopPropagation()
  folderDropTarget.value = null
  panes[paneName].dropActive = false
  try {
    await moveEntriesToParent(paneName, payload)
  } finally {
    finishFileDrag()
  }
}

function isValidFolderTransferTarget(target: FileEntry, payload: DragPayload | null) {
  if (!target.is_dir || !payload || payload.paths.length === 0) return false
  const source = tabByID(payload.pane, payload.tabID)
  if (!source) return false
  const targetPath = normalizeComparablePath(target.path, source.kind)
  return source.entries
    .filter(entry => payload.paths.includes(entry.path))
    .every(entry => {
      const sourcePath = normalizeComparablePath(entry.path, source.kind)
      if (sourcePath === targetPath) return false
      if (entry.is_dir && isPathInside(targetPath, sourcePath)) return false
      return true
    })
}

function normalizeComparablePath(path: string, kind: TabKind) {
  const normalized = usesWindowsPaths(path, kind) ? path.replace(/\\/g, '/').toLowerCase() : path
  return normalized.replace(/\/+$/, '')
}

function isPathInside(path: string, parent: string) {
  return path === parent || path.startsWith(`${parent}/`)
}

function isValidCurrentDirectoryTransfer(targetPane: PaneName, payload: DragPayload | null) {
  if (!payload || payload.pane === targetPane || payload.paths.length === 0) return false
  const source = activeTab(payload.pane)
  const target = activeTab(targetPane)
  return Boolean(source && target && source.id === payload.tabID)
}

function handleCurrentDirectoryDropOver(paneName: PaneName, event: DragEvent) {
  if (!hasAppDrag(event)) return
  const payload = folderDragPayload(event)
  if (!isValidCurrentDirectoryTransfer(paneName, payload)) {
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'none'
    return
  }
  event.preventDefault()
  panes[paneName].dropActive = true
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy'
}

function handleCurrentDirectoryDropLeave(paneName: PaneName, event: DragEvent) {
  const target = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const related = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (target && related && target.contains(related)) return
  if (dragging.value?.pane !== paneName) panes[paneName].dropActive = false
}

async function handleCurrentDirectoryDrop(paneName: PaneName, event: DragEvent) {
  if (!hasAppDrag(event)) return
  const payload = folderDragPayload(event)
  panes[paneName].dropActive = false
  folderDropTarget.value = null
  if (!isValidCurrentDirectoryTransfer(paneName, payload)) return
  event.preventDefault()
  if (payload) await dropInternalFiles(paneName, JSON.stringify(payload))
}

function handleDragEnter(paneName: PaneName, event: DragEvent) {
  if (tabDrag.active) {
    if (tabDrag.pane !== paneName) tabDrag.overPane = paneName
    return
  }
  if (!hasExternalFiles(event) && !hasAppDrag(event)) return
  event.preventDefault()
  if (dragging.value?.pane === paneName) return
  panes[paneName].dropActive = true
}

function handleDragOver(paneName: PaneName, event: DragEvent) {
  if (tabDrag.active) {
    if (tabDrag.pane === paneName) return
    event.preventDefault()
    tabDrag.overPane = paneName
    tabDrag.targetID = ''
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
    return
  }
  if (!hasExternalFiles(event) && !hasAppDrag(event)) return
  event.preventDefault()
  setUploadDropEffect(event)
  if (dragging.value?.pane === paneName) return
  panes[paneName].dropActive = true
}

function handleDragLeave(paneName: PaneName, event: DragEvent) {
  const target = event.currentTarget as HTMLElement
  if (event.relatedTarget instanceof Node && target.contains(event.relatedTarget)) return
  panes[paneName].dropActive = false
  if (tabDrag.active && tabDrag.overPane === paneName) tabDrag.overPane = tabDrag.pane
}

async function handleDrop(paneName: PaneName, event: DragEvent) {
  if (tabDrag.active) {
    event.preventDefault()
    await dropTabOnPane(paneName)
    return
  }
  if (!hasExternalFiles(event) && !hasAppDrag(event)) return
  event.preventDefault()
  panes[paneName].dropActive = false
  const payloadText = event.dataTransfer?.getData(appDragType)
  if (payloadText) {
    try {
      await dropInternalFiles(paneName, payloadText)
    } finally {
      finishFileDrag()
    }
    return
  }
  const marker = nativeDropPayload(event)
  if (marker) {
    try {
      await dropInternalFiles(paneName, JSON.stringify(marker))
    } finally {
      finishFileDrag()
    }
    return
  }
  await uploadDrop(paneName, event)
}

async function dropInternalFiles(targetPane: PaneName, payloadText: string, targetPathOverride?: string) {
  const payload = JSON.parse(payloadText) as DragPayload
  if (payload.pane === targetPane && !targetPathOverride) return
  const source = activeTab(payload.pane)
  if (!source || source.id !== payload.tabID) return
  const entriesByPath = new Map(source.entries.map(entry => [entry.path, entry]))
  const entries = payload.paths.map(path => entriesByPath.get(path)).filter((entry): entry is FileEntry => Boolean(entry))
  await transferEntries(payload.pane, targetPane, entries, targetPathOverride)
}

async function moveEntriesToParent(paneName: PaneName, payload: DragPayload) {
  const parent = parentDirectoryEntry(paneName)
  if (!parent) return
  await moveEntriesToFolderPath(paneName, payload, parent.path)
}

async function moveEntriesToFolderPath(paneName: PaneName, payload: DragPayload, targetPath: string) {
  const tab = activeTab(paneName)
  if (!tab || tab.id !== payload.tabID) return
  if (tab.kind === 'remote' && !tab.session) return
  const targetKey = normalizeComparablePath(targetPath, tab.kind)
  const entriesByPath = new Map(tab.entries.map(entry => [entry.path, entry]))
  const entries = payload.paths
    .map(path => entriesByPath.get(path))
    .filter((entry): entry is FileEntry => Boolean(entry))
    .filter(entry => {
      const sourceKey = normalizeComparablePath(entry.path, tab.kind)
      if (sourceKey === targetKey) return false
      return !(entry.is_dir && isPathInside(targetKey, sourceKey))
    })
  if (entries.length === 0) return

  const sessionID = tab.session
  let existingItems: Map<string, FileEntry>
  try {
    const listing = await listTabDirectory(tab, targetPath)
    existingItems = new Map(listing.entries.map(entry => [entry.name, entry] as const))
  } catch (error) {
    ElMessage.error((error as Error).message)
    return
  }

  const planned: { entry: FileEntry; targetName: string }[] = []
  let applyAllAction: UploadConflictAction | null = null
  for (const entry of entries) {
    const existing = existingItems.get(entry.name) ?? null
    let targetName = entry.name
    if (existing) {
      // The destination must never be deleted before the rename succeeds.
      // Only non-replacing moves are offered until atomic replace is supported.
      const resolution: UploadConflictResolution = applyAllAction
        ? { action: applyAllAction, applyAll: true }
        : await promptConflict(entry.name, false)
      if (resolution.applyAll) applyAllAction = resolution.action
      if (resolution.action === 'cancel') return
      if (resolution.action !== 'suffix') continue
      targetName = uniqueSuffixedName(entry.name, existingItems)
    }
    existingItems.set(targetName, {
      name: targetName,
      path: joinPath(targetPath, targetName, tab.kind),
      is_dir: entry.is_dir,
      size: entry.size,
      mode: entry.mode,
      mod_time: entry.mod_time
    })
    planned.push({ entry, targetName })
  }

  let moved = 0
  for (const { entry, targetName } of planned) {
    const newPath = joinPath(targetPath, targetName, tab.kind)
    if (viewDisposed || locateTab(tab.id)?.tab !== tab || tab.session !== sessionID) break
    try {
      if (tab.kind === 'local') {
        await postJSON('/api/local/rename', { path: entry.path, new_path: newPath })
      } else {
        await postJSON('/api/sftp/rename', { session: sessionID, path: entry.path, new_path: newPath })
      }
      moved += 1
      log(t('sftp.logMoved', { path: entry.path, newPath }))
    } catch (error) {
      ElMessage.error(t('sftp.entryError', { name: entry.name, error: (error as Error).message }))
    }
  }
  if (moved > 0) await loadTab(paneName, tab)
}

interface UploadTarget {
  tab: FileTab
  sessionID: string
  targetBasePath: string
}

function captureUploadTarget(paneName: PaneName, pathOverride?: string): UploadTarget | null {
  const tab = activeTab(paneName)
  if (viewDisposed || !tab || tab.kind !== 'remote' || !tab.session) {
    ElMessage.warning(t('sftp.openRemoteFirst'))
    return null
  }
  return { tab, sessionID: tab.session, targetBasePath: pathOverride || tab.loadedPath || tab.path }
}

function uploadTargetIsLive(target: UploadTarget) {
  return !viewDisposed && locateTab(target.tab.id)?.tab.session === target.sessionID
}

async function uploadDrop(paneName: PaneName, event: DragEvent, pathOverride?: string) {
  const target = captureUploadTarget(paneName, pathOverride)
  if (!target) return
  try {
    await uploadEntries(paneName, await collectDropUploadEntries(event), target)
  } catch (error) {
    ElMessage.error(error instanceof Error ? error.message : t('sftp.uploadFailed'))
  }
}

async function uploadEntries(paneName: PaneName, entries: UploadEntry[], captured?: UploadTarget) {
  const target = captured ?? captureUploadTarget(paneName)
  if (!target) return
  if (!uploadTargetIsLive(target)) {
    ElMessage.warning(t('sftp.uploadTargetClosed'))
    return
  }
  const { tab, sessionID, targetBasePath } = target
  const normalized = normalizeUploadEntries(entries)
  if (normalized.collisions.length > 0) {
    ElMessage.error(t('sftp.uploadPathCollision', { name: normalized.collisions[0] }))
    return
  }
  if (normalized.invalidCount > 0) ElMessage.error(t('sftp.skippedUnsafe', { count: normalized.invalidCount }))
  if (normalized.renamedCount > 0) ElMessage.info(t('sftp.normalizedUploads', { count: normalized.renamedCount }))
  const tasks = normalized.entries.map(entry => ({
    payload: entry,
    relativePath: entry.relativePath,
    displayPath: entry.displayPath,
    rootName: entry.rootName,
    isDir: false
  }) satisfies RelativeTransfer<UploadEntry>)
  const prepared = await prepareRelativeTransfers(tasks, tab, targetBasePath)
  if (prepared.cancelled || prepared.tasks.length === 0) return
  if (!uploadTargetIsLive(target)) {
    ElMessage.warning(t('sftp.uploadTargetClosed'))
    return
  }
  const folderGroups = new Map<string, TransferItem>()
  const folderTotals = new Map<string, number>()
  for (const task of prepared.tasks) {
    if (!task.relativePath.includes('/')) continue
    folderTotals.set(task.rootName, (folderTotals.get(task.rootName) || 0) + (task.payload.file.size || 0))
  }
  const uploads: { task: RelativeTransfer<UploadEntry>; item: TransferItem }[] = []
  for (const task of prepared.tasks) {
    let parentID: string | undefined
    if (task.relativePath.includes('/')) {
      let group = folderGroups.get(task.rootName)
      if (!group) {
        group = createTransferItem({
          name: task.rootName,
          kind: 'folder',
          sourceName: t('sftp.local'),
          targetName: transferEndpointName(tab),
          sourcePath: task.rootName,
          targetPath: joinPath(targetBasePath, task.rootName, tab.kind),
          total: folderTotals.get(task.rootName) || 0,
          isGroup: true,
          expanded: false
        })
        folderGroups.set(task.rootName, group)
      }
      parentID = group.id
    }
    const item = createTransferItem({
      name: task.displayPath,
      kind: 'file',
      sourceName: t('sftp.local'),
      targetName: transferEndpointName(tab),
      sourcePath: task.payload.displayPath,
      targetPath: joinPath(targetBasePath, task.relativePath, tab.kind),
      total: task.payload.file.size || 0,
      parentID
    })
    if (parentID) syncTransferGroup(parentID)
    uploads.push({ task, item })
  }

  try {
    await ensureRemoteDirectories(tab, prepared.tasks, targetBasePath)
  } catch (error) {
    for (const { item } of uploads) finishTransferItem(item, 'error', (error as Error).message)
    throw error
  }

  const started = new Set<string>()
  const firstError = await runWithUploadConcurrency(uploads, UPLOAD_CONCURRENCY, async ({ task, item }) => {
    started.add(item.id)
    if (!(await waitForQueuedTransfer(item))) {
      if (item.status === 'running') finishTransferItem(item, 'error', t('sftp.transferCancelled'))
      return
    }
    if (!uploadTargetIsLive(target)) {
      const reason = t('sftp.uploadTargetClosed')
      finishTransferItem(item, 'error', reason)
      throw new Error(reason)
    }
    const form = new FormData()
    form.append('session', sessionID)
    form.append('path', targetBasePath)
    form.append('relative_path', task.relativePath)
    if (task.overwrite === true) authorizeUploadOverwrite(form, joinPath(targetBasePath, task.relativePath, 'remote'))
    form.append('file', task.payload.file)
    form.append('transfer_id', item.id)
    log(t('sftp.logUpload', { path: task.displayPath, target: targetBasePath }))
    try {
      await runWithTransferProgress(item, item.id, () => uploadForm(form))
      finishTransferItem(item, 'done')
    } catch (error) {
      if (currentTransferItem(item).cancelled || isTransferCancellation(error)) {
        const message = t('sftp.transferCancelled')
        finishTransferItem(item, 'error', message)
        log(t('sftp.logTransferCancelled', { path: task.displayPath }))
        throw new TransferCancelledError(message)
      }
      finishTransferItem(item, 'error', (error as Error).message)
      throw error
    }
  })
  if (firstError) {
    for (const { item } of uploads) {
      if (!started.has(item.id)) finishTransferItem(item, 'error', t('sftp.transferAborted', { error: (firstError as Error).message }))
    }
    throw firstError
  }
  await loadTab(paneName, tab)
}

async function runWithTransferProgress(item: TransferItem, transferID: string, action: () => Promise<void>) {
  runningTransferIDs.add(transferID)
  const waiter = waitForTransferProgress(
    handler => appEvents.watchTransfer(transferID, handler),
    progress => applyTransferSnapshot(item, progress),
    () => t('sftp.transferCancelled')
  )
  try {
    await action()
    if (isTauriRuntime()) {
      // Tauri transfer commands resolve only after the backend copy/upload/download
      // has actually finished; fetch the final snapshot instead of hanging on Channel push.
      const finalSnapshot = await getTauriTransferProgress(transferID).catch(() => null)
      if (finalSnapshot) {
        applyTransferSnapshot(item, finalSnapshot)
        if (finalSnapshot.cancelled) {
          throw new TransferCancelledError(finalSnapshot.error || t('sftp.transferCancelled'))
        }
        if (finalSnapshot.error) {
          throw new Error(finalSnapshot.error)
        }
      }
    } else {
      await waiter.done
    }
    const target = currentTransferItem(item)
    if (target.cancelled) throw new TransferCancelledError(target.error || t('sftp.transferCancelled'))
    if (target.status === 'running') updateTransferItem(target, target.total, target.total)
  } finally {
    runningTransferIDs.delete(transferID)
    waiter.stop()
  }
}

function uploadForm(form: FormData) {
  if (isTauriRuntime()) {
    return uploadFormViaTauri(form)
  }
  return new Promise<void>((resolve, reject) => {
    const xhr = new XMLHttpRequest()
    xhr.open('POST', '/api/sftp/upload')
    const token = launcherToken()
    if (token) xhr.setRequestHeader(launcherTokenHeader, token)
    xhr.onload = () => {
      const text = xhr.responseText || '{}'
      let data: any = {}
      try {
        data = JSON.parse(text)
      } catch {
        data = {}
      }
      if (xhr.status >= 200 && xhr.status < 300) {
        resolve()
      } else {
        reject(new Error(data.error || t('sftp.uploadFailed')))
      }
    }
    xhr.onerror = () => reject(new Error(t('sftp.uploadFailed')))
    xhr.send(form)
  })
}

function dropHint(paneName: PaneName) {
  if (dragging.value) return t('sftp.dropIntoWindow')
  return activeTab(paneName)?.kind === 'remote' ? t('sftp.uploadHintRemote') : t('sftp.uploadHintLocal')
}

async function refreshAll() {
  await Promise.all(paneNames.map(paneName => loadTab(paneName)))
}

async function pollOpenSyncEvents() {
  if (openSyncPolling) return
  openSyncPolling = true
  try {
    const remoteTabs = paneNames.flatMap(pane => panes[pane].tabs)
      .filter(tab => tab.kind === 'remote' && tab.session)
      .map(tab => ({ tab, sequence: tabLoadSequence.get(tab), loading: tab.loading }))
    const result = await api<{ events: OpenSyncEvent[]; connections?: Record<string, boolean> }>(`/api/sftp/open-sync-events?after=${lastOpenSyncSeq}`)
    if (viewDisposed) return
    const events = Array.isArray(result.events) ? result.events : []
    const refreshKeys = new Set<string>()
    for (const { tab, sequence, loading } of remoteTabs) {
      if (!tab.session || !result.connections) continue
      if (sequence !== tabLoadSequence.get(tab) || loading !== tab.loading) continue
      const connected = result.connections[tab.session]
      if (!connected) {
        // Only a missing session needs a new ID. An offline slot can recover in place.
        if (connected === undefined) {
          tab.session = undefined
          tabLoadSequence.set(tab, (sequence ?? 0) + 1)
          tab.loading = false
        }
        tab.disconnected = true
        tab.selected = []
      } else if (tab.disconnected && !tab.loading) {
        // Keep the warning until the recovered session can read the requested path.
        collectRemoteRefreshKeys(tab.session, refreshKeys)
      }
    }
    for (const event of events) {
      lastOpenSyncSeq = Math.max(lastOpenSyncSeq, event.seq || 0)
      if (event.status === 'done') {
        log(t('sftp.openSyncSuccess', { path: event.remote_path }))
        collectRemoteRefreshKeys(event.session, refreshKeys)
      } else {
        log(t('sftp.openSyncFailed', { path: event.remote_path, error: event.error || t('sftp.unknown') }))
      }
    }
    // A slow directory read must not block status updates for the other tabs.
    if (refreshKeys.size > 0) void refreshRemoteTabs(refreshKeys)
  } finally {
    openSyncPolling = false
  }
}

function collectRemoteRefreshKeys(session: string, refreshKeys: Set<string>) {
  if (!session) return
  paneNames.forEach(paneName => {
    panes[paneName].tabs.forEach(tab => {
      if (tab.kind === 'remote' && tab.session === session) {
        refreshKeys.add(`${paneName}:${tab.id}`)
      }
    })
  })
}

async function refreshRemoteTabs(refreshKeys: Set<string>) {
  const tasks: Promise<void>[] = []
  refreshKeys.forEach(key => {
    const [paneName, tabID] = key.split(':') as [PaneName, string]
    const tab = panes[paneName]?.tabs.find(item => item.id === tabID)
    if (tab?.kind === 'remote') tasks.push(loadTab(paneName, tab))
  })
  await Promise.all(tasks)
}

function handleContextMenuDocumentClick(event: MouseEvent) {
  const target = event.target
  if (target instanceof HTMLElement && target.closest('.sftp-context-menu')) return
  closeContextMenu()
}

function handleContextMenuKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') closeContextMenu()
}

function isEditableTarget(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) return false
  if (target.isContentEditable) return true
  return target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT'
}

function handleDeleteKey(event: KeyboardEvent) {
  if (event.repeat || event.defaultPrevented) return
  const root = sftpRoot.value
  if (!root || root.getClientRects().length === 0) return
  if (document.querySelector('.el-overlay, .upload-conflict-backdrop')) return
  const mod = event.ctrlKey || event.metaKey
  const paneName = focusedPane.value

  if (mod && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'f') {
    event.preventDefault()
    const input = filterInputRefs[paneName]
    input?.focus()
    input?.select()
    return
  }
  if (mod && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'l') {
    event.preventDefault()
    beginPathEdit(paneName)
    return
  }
  if (isEditableTarget(event.target)) return

  if (mod && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'c') {
    if (selectedEntries(paneName).length > 0) {
      event.preventDefault()
      copyEntriesToClipboard(paneName)
    }
    return
  }
  if (mod && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'v') {
    if (fileClipboard.value?.entries.length) {
      event.preventDefault()
      void pasteClipboard(paneName)
    }
    return
  }
  if (mod || event.altKey || event.shiftKey) return

  if (event.key === 'F2') {
    if (selectedEntries(paneName).length === 1) {
      event.preventDefault()
      void renameSelected(paneName)
    }
    return
  }
  if (event.key === 'F5') {
    event.preventDefault()
    void loadTab(paneName)
    return
  }
  if (event.key === 'Backspace') {
    if (parentDirectoryEntry(paneName)) {
      event.preventDefault()
      void openParentDirectory(paneName)
    }
    return
  }
  if (event.key !== 'Delete') return
  if (selectedEntries(paneName).length === 0) return
  event.preventDefault()
  closeContextMenu()
  closeTransferContextMenu()
  closeTabContextMenu()
  void deleteSelected(paneName)
}

onMounted(async () => {
  unsubscribeNativeDragJobs = subscribeNativeDragJobs(syncNativeDragTransfers)
  window.addEventListener('keydown', handleNativeDragEscape)
  const requestedParams = new URLSearchParams(window.location.search)
  const requestedProfileID = requestedParams.get('profile') || ''
  const requestedPath = requestedParams.get('path') || ''
  if (typeof ResizeObserver !== 'undefined') {
    scrollResizeObserver = new ResizeObserver(() => {
      paneNames.forEach(paneName => {
        measureRowMetrics(paneName)
        updateVirtualMetrics(paneName)
      })
      updateTransferScrollbars()
    })
    paneNames.forEach(paneName => {
      observeScrollElement(panes[paneName].treeRef)
      observeScrollElement(panes[paneName].bodyRef)
    })
    observeScrollElement(transferListRef.value)
  }
  window.addEventListener('mouseup', finishSelection)
  window.addEventListener('message', handleShellMessage)
  unsubscribeProfileEvents = onProfilesChanged(() => {
    void syncSavedProfilesFromLauncher()
  })
  document.addEventListener('click', handleContextMenuDocumentClick)
  window.addEventListener('keydown', handleContextMenuKeydown)
  window.addEventListener('keydown', handleDeleteKey)
  window.addEventListener('scroll', closeContextMenu, true)
  window.addEventListener('beforeunload', handleBeforeUnload)
  openSyncPollTimer = window.setInterval(() => {
    pollOpenSyncEvents().catch(error => {
      log(t('sftp.openSyncFailed', { path: t('sftp.unknown'), error: (error as Error).message }))
    })
  }, 1500)
  profiles.value = await api<Profile[]>('/api/profiles')
  const homeData = await api<{ path: string }>('/api/local/home')
  if (viewDisposed) return
  home.value = homeData.path || '.'
  const storedWorkspace = readStoredSftpWorkspace()
  const backgroundRemoteReconnects: Array<{ tabID: string; profile: Profile; active: boolean }> = []
  const backgroundLocalLoads: Array<{ paneName: PaneName; tab: FileTab }> = []
  paneNames.forEach(paneName => {
    const storedPane = storedWorkspace?.[paneName]
    if (storedPane && storedPane.tabs.length) {
      storedPane.tabs.forEach((item, index) => {
        if (item.kind === 'remote' && item.profileID) {
          const profile = remoteProfiles.value.find(p => p.id === item.profileID)
          if (!profile) return
          const tab = pendingRemoteTab(profile, item.path || '.')
          panes[paneName].tabs.push(tab)
          backgroundRemoteReconnects.push({
            tabID: tab.id,
            profile,
            active: index === storedPane.activeIndex,
          })
          return
        }
        const tab = localTab(item.path || home.value)
        panes[paneName].tabs.push(tab)
        if (index !== storedPane.activeIndex) {
          backgroundLocalLoads.push({ paneName, tab })
        }
      })
    }
    if (!panes[paneName].tabs.length) {
      const tab = localTab(home.value)
      panes[paneName].tabs.push(tab)
    }
    const targetIdx = storedPane
      ? Math.max(0, Math.min(storedPane.activeIndex, panes[paneName].tabs.length - 1))
      : 0
    panes[paneName].active = panes[paneName].tabs[targetIdx].id
  })
  workspaceHydrated = true
  persistSftpWorkspace()
  // Only await active local tabs so startup is never blocked by remote SSH dialing.
  await Promise.all(
    paneNames.map(paneName => {
      const tab = activeTab(paneName)
      return tab && tab.kind === 'local'
        ? loadTab(paneName, tab, { silent: true, fallbackPath: home.value })
        : Promise.resolve()
    })
  )
  await nextTick()
  paneNames.forEach(paneName => {
    measureRowMetrics(paneName)
    updateVirtualMetrics(paneName)
  })
  updateTransferScrollbars()
  if (window.parent !== window) {
    window.parent.postMessage({ type: 'chemssh-sftp:ready' }, window.location.origin)
  }
  // Load inactive local tabs and reconnect restored remote tabs in the background.
  for (const item of backgroundLocalLoads) {
    void loadTab(item.paneName, tabByID(item.paneName, item.tab.id), { silent: true, fallbackPath: home.value })
  }
  const orderedRemoteReconnects = [
    ...backgroundRemoteReconnects.filter(item => item.active),
    ...backgroundRemoteReconnects.filter(item => !item.active),
  ]
  for (const item of orderedRemoteReconnects) {
    void connectRemoteTab(item.tabID, item.profile, { silent: true })
  }
  if (requestedProfileID) void openProfileTab(requestedProfileID, requestedPath)
})

onBeforeUnmount(() => {
  persistSftpWorkspace()
  workspaceHydrated = false
  if (workspaceSaveTimer !== null) {
    window.clearTimeout(workspaceSaveTimer)
    workspaceSaveTimer = null
  }
  void closeSftpFrame()
  unsubscribeNativeDragJobs?.()
  window.removeEventListener('keydown', handleNativeDragEscape)
  stopColumnResize()
  stopScrollbarThumbDrag()
  stopTransferScrollbarThumbDrag()
  scrollResizeObserver?.disconnect()
  scrollResizeObserver = null
  window.removeEventListener('mouseup', finishSelection)
  window.removeEventListener('message', handleShellMessage)
  unsubscribeProfileEvents?.()
  unsubscribeProfileEvents = null
  document.removeEventListener('click', handleContextMenuDocumentClick)
  window.removeEventListener('keydown', handleContextMenuKeydown)
  window.removeEventListener('keydown', handleDeleteKey)
  window.removeEventListener('scroll', closeContextMenu, true)
  window.removeEventListener('beforeunload', handleBeforeUnload)
  if (openSyncPollTimer !== undefined) {
    window.clearInterval(openSyncPollTimer)
    openSyncPollTimer = undefined
  }
  window.removeEventListener('mousemove', handleBlankDragMove)
  window.removeEventListener('mousemove', handlePressMove)
  cancelLongPress()
  clearAllPaneGestures()
})
</script>

<style scoped>
.xftp-tab-connection.is-connecting {
  background: var(--el-color-warning);
}

.empty-state.compact.sftp-disconnected {
  align-content: center;
  gap: 10px;
  color: var(--lumen-red, var(--el-color-danger));
}

.transfer-panel.has-native-downloads {
  grid-template-rows: auto auto minmax(0, 1fr);
}
</style>
