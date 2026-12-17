import assert from 'node:assert/strict'
import { test } from 'node:test'
import { chemsshProfileIDOf, findSessionTab, sessionTargetOf } from '../src/shellSessionTabs.ts'

const origin = 'http://tauri.localhost'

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
