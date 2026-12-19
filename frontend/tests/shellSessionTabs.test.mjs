import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  chemsshProfileIDOf,
  findSessionTab,
  planSessionTabUpdate,
  recoveredSessionURL,
  sessionReloadWarning,
  sessionTargetOf
} from '../src/shellSessionTabs.ts'

const origin = 'http://tauri.localhost'

test('offline remote reload keeps the page even if SSH was reachable before the network dropped', () => {
  for (const result of ['reachable', 'unreachable', 'inactive']) {
    assert.equal(sessionReloadWarning(result, true), 'shell.reloadOffline')
  }
  assert.equal(sessionReloadWarning('local', true), null)
})

test('an online WebView still distinguishes lost SSH from inactive forwarding', () => {
  assert.equal(sessionReloadWarning('unreachable', false), 'shell.reloadUnreachable')
  assert.equal(sessionReloadWarning('inactive', false), 'shell.reloadInactive')
  assert.equal(sessionReloadWarning('reachable', false), null)
  assert.equal(sessionReloadWarning('local', false), null)
})

test('recognizes stable profile IDs across rotated proxy URLs', () => {
  assert.equal(
    chemsshProfileIDOf('http://127.0.0.1:54321/example-server/chemssh?profile_id=profile-a&launcher_open_seq=2', origin),
    'profile-a'
  )
  assert.equal(
    chemsshProfileIDOf('http://127.0.0.1:54321/example-server/chemssh?profile_id=profile-a&launcher_open_seq=3', origin),
    'profile-a'
  )
})

test('finds an existing profile tab when its new session URL changes', () => {
  const tabs = [
    { id: 'chemssh-tab', url: 'http://127.0.0.1:54321/example-server/chemssh?profile_id=profile-a&launcher_open_seq=2' },
    { id: 'other-tab', url: 'http://127.0.0.1:54321/example-server/chemssh?profile_id=profile-b&launcher_open_seq=1' }
  ]

  const existing = findSessionTab(
    tabs,
    'http://127.0.0.1:54321/example-server/chemssh?profile_id=profile-a&launcher_open_seq=3',
    'profile-a',
    origin
  )

  assert.equal(existing?.id, 'chemssh-tab')
})

test('matches a waiting profile tab and resolves its target URL', () => {
  const target = 'http://127.0.0.1:54321/example-server/chemssh?profile_id=profile-a&launcher_open_seq=2'
  const waitingURL = new URL('/chemssh-wait', origin)
  waitingURL.searchParams.set('profile_id', 'profile-a')
  waitingURL.searchParams.set('target', target)
  const tabs = [{ id: 'waiting-tab', url: waitingURL.href }]

  assert.equal(sessionTargetOf(waitingURL.href, origin), target)
  assert.equal(findSessionTab(tabs, target, 'profile-a', origin)?.id, 'waiting-tab')
})

test('auto-reconnect never re-creates a previously closed ChemSSH tab', () => {
  const tabs = [
    { id: 'launcher', url: `${origin}/` },
    { id: 'chemssh-a', url: 'http://127.0.0.1:54321/server-a/chemssh?profile_id=profile-a&launcher_open_seq=1' }
  ]
  const targetB = 'http://127.0.0.1:54321/server-b/chemssh?profile_id=profile-b&launcher_open_seq=4'

  assert.deepEqual(
    planSessionTabUpdate(tabs, 'chemssh-a', targetB, 'profile-b', origin, true),
    { type: 'ignore' }
  )
  assert.deepEqual(
    planSessionTabUpdate(tabs, 'chemssh-a', targetB, 'profile-b', origin, false),
    { type: 'create' }
  )
})

test('auto-reconnect only keeps foreground focus for the already active tab', () => {
  const tabs = [
    { id: 'terminal', url: `${origin}/terminal` },
    { id: 'chemssh-a', url: 'http://127.0.0.1:54321/server-a/chemssh?profile_id=profile-a&launcher_open_seq=1' }
  ]
  const targetA = 'http://127.0.0.1:54321/server-a/chemssh?profile_id=profile-a&launcher_open_seq=5'

  // Already active: update and keep foreground.
  assert.deepEqual(
    planSessionTabUpdate(tabs, 'chemssh-a', targetA, 'profile-a', origin, true),
    { type: 'reuse', id: 'chemssh-a', navigate: true, activate: true }
  )
  // Background tab: refresh silently without stealing focus from terminal.
  assert.deepEqual(
    planSessionTabUpdate(tabs, 'terminal', targetA, 'profile-a', origin, true),
    { type: 'reuse', id: 'chemssh-a', navigate: true, activate: false }
  )
})

test('recovered session URL updates an existing tab after wake', () => {
  const oldURL = 'http://127.0.0.1:54321/server-a/chemssh?profile_id=profile-a&launcher_open_seq=2'
  const status = {
    profile_id: 'profile-a', name: 'server-a', open_seq: 3, open_browser: true,
    auto_reconnected: true, running: true, forwarding: true, phase: 'ready',
    url: 'http://127.0.0.1:54321/server-a/chemssh?profile_id=profile-a&launcher_open_seq=3'
  }
  assert.equal(recoveredSessionURL(oldURL, status, origin), status.url)
  assert.equal(recoveredSessionURL(status.url, status, origin), '')
})

test('normal status changes do not refresh a ChemSSH tab without reconnect', () => {
  const oldURL = 'http://127.0.0.1:54321/server-a/chemssh?profile_id=profile-a&launcher_open_seq=2'
  assert.equal(recoveredSessionURL(oldURL, {
    profile_id: 'profile-a', name: 'server-a', open_seq: 3, open_browser: true,
    auto_reconnected: false, running: true, forwarding: true, phase: 'ready',
    url: 'http://127.0.0.1:54321/server-a/chemssh?profile_id=profile-a&launcher_open_seq=3'
  }, origin), '')
})
