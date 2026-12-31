import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  chemsshProfileIDOf,
  findSessionTab,
  isSessionPageReady,
  planSessionRecovery,
  requestSessionRecovery,
  planSessionTabUpdate,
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

const oldSession = 'http://127.0.0.1:54321/server-a/chemssh?profile_id=profile-a&launcher_auth_scope=scope-a&launcher_open_seq=2'
const resumedSession = 'http://127.0.0.1:54321/server-a/chemssh?launcher_open_seq=3&launcher_auth_scope=scope-a&profile_id=profile-a'
const readyStatus = {
  profile_id: 'profile-a', name: 'server-a', open_seq: 3, open_browser: true,
  auto_reconnected: true, running: true, forwarding: true, phase: 'ready',
  url: resumedSession
}

test('a recovered ready ChemSSH document stays mounted and gets one scoped hint per generation', () => {
  const tab = { url: oldSession, chemsshReady: true }
  assert.deepEqual(planSessionRecovery(tab, readyStatus, origin), {
    type: 'resume',
    targetOrigin: 'http://127.0.0.1:54321',
    message: {
      type: 'chemssh-launcher:session-reconnected',
      profileId: 'profile-a',
      authScope: 'scope-a',
      openSeq: 3,
      url: oldSession
    }
  })
  assert.equal(tab.url, oldSession)
  const handled = { ...tab, recoveredOpenSeq: 3 }
  assert.deepEqual(planSessionRecovery(handled, readyStatus, origin), { type: 'ignore' })
  assert.deepEqual(planSessionRecovery(handled, {
    ...readyStatus, open_seq: 4, url: resumedSession.replace('open_seq=3', 'open_seq=4')
  }, origin), {
    type: 'resume',
    targetOrigin: 'http://127.0.0.1:54321',
    message: { type: 'chemssh-launcher:session-reconnected', profileId: 'profile-a', authScope: 'scope-a', openSeq: 4, url: oldSession }
  })
})

test('recovery notification uses a private acknowledged channel to the exact loaded document', async () => {
  const tab = { url: oldSession, chemsshReady: true }
  const plan = planSessionRecovery(tab, readyStatus, origin)
  const frame = {
    postMessage(message, targetOrigin, [port]) {
      assert.equal(targetOrigin, 'http://127.0.0.1:54321')
      assert.equal(message.url, oldSession)
      assert.equal(message.openSeq, 3)
      // A stripped parent referrer is not needed to reply on a private port.
      port.postMessage(true)
      port.close()
    }
  }
  const acknowledged = await new Promise(resolve => requestSessionRecovery(frame, plan, resolve))
  assert.equal(acknowledged, true)
  assert.deepEqual(planSessionRecovery({ ...tab, recoveredOpenSeq: 3 }, readyStatus, origin), { type: 'ignore' })
})

test('unacknowledged or cancelled recovery remains retryable; a late port reply cannot acknowledge a stale iframe', async () => {
  const plan = planSessionRecovery({ url: oldSession, chemsshReady: true }, readyStatus, origin)
  let replyPort
  const frame = { postMessage(_message, _target, [port]) { replyPort = port } }
  const timedOut = await new Promise(resolve => requestSessionRecovery(frame, plan, resolve, 10))
  assert.equal(timedOut, false)
  replyPort.close()
  let calls = []
  const cancel = requestSessionRecovery(frame, plan, result => calls.push(result))
  cancel()
  replyPort.postMessage(true)
  replyPort.close()
  await new Promise(resolve => setImmediate(resolve))
  assert.deepEqual(calls, [false])
  assert.deepEqual(planSessionRecovery({ url: oldSession, chemsshReady: true }, readyStatus, origin), plan)
})

test('a changed endpoint, path, auth scope or meaningful query requires navigation', () => {
  const tab = { url: oldSession, chemsshReady: true }
  for (const next of [
    resumedSession.replace(':54321', ':54322'),
    resumedSession.replace('/server-a/', '/server-b/'),
    resumedSession.replace('scope-a', 'scope-b'),
    resumedSession + '&workspace=other',
    resumedSession + '#other-view'
  ]) {
    assert.deepEqual(planSessionRecovery(tab, { ...readyStatus, url: next }, origin), {
      type: 'navigate', url: next
    })
  }
  for (const invalid of [
    { ...readyStatus, url: resumedSession.replace('profile-a', 'profile-b') },
    { ...readyStatus, profile_id: 'profile-b' },
    { ...readyStatus, phase: 'starting' },
    { ...readyStatus, open_seq: 1 },
    { ...readyStatus, auto_reconnected: false }
  ]) {
    assert.deepEqual(planSessionRecovery(tab, invalid, origin), { type: 'ignore' })
  }
})

test('a waiting or failed-to-mount document still navigates when forwarding is ready', () => {
  assert.deepEqual(planSessionRecovery({ url: oldSession }, readyStatus, origin), {
    type: 'navigate', url: resumedSession
  })
  const wait = new URL('/chemssh-wait', origin)
  wait.searchParams.set('profile_id', 'profile-a')
  wait.searchParams.set('target', resumedSession)
  assert.deepEqual(planSessionRecovery({ url: wait.href }, { ...readyStatus, auto_reconnected: false }, origin), {
    type: 'navigate', url: resumedSession
  })
  wait.searchParams.set('target', oldSession)
  assert.deepEqual(planSessionRecovery({ url: wait.href }, readyStatus, origin), {
    type: 'navigate', url: resumedSession
  })
})

test('readiness only matches the actual loaded proxy URL and origin, not a wait page or other profile', () => {
  const iframeOrigin = 'http://127.0.0.1:54321'
  assert.equal(isSessionPageReady(oldSession, oldSession, iframeOrigin, origin), true)
  assert.equal(isSessionPageReady(oldSession, oldSession, origin, origin), false)
  assert.equal(isSessionPageReady(oldSession, resumedSession, iframeOrigin, origin), false)
  assert.equal(isSessionPageReady(oldSession, oldSession.replace('profile-a', 'profile-b'), iframeOrigin, origin), false)
  const wait = new URL('/chemssh-wait', origin)
  wait.searchParams.set('profile_id', 'profile-a')
  wait.searchParams.set('target', oldSession)
  assert.equal(isSessionPageReady(wait.href, wait.href, origin, origin), false)
})

test('explicit start still navigates a matching ready tab; background auto reconnect does not', () => {
  const tabs = [{ id: 'chemssh-a', url: oldSession, chemsshReady: true }]
  assert.deepEqual(planSessionTabUpdate(tabs, 'another-tab', resumedSession, 'profile-a', origin, false), {
    type: 'reuse', id: 'chemssh-a', navigate: true, activate: true
  })
  assert.deepEqual(planSessionTabUpdate(tabs, 'another-tab', resumedSession, 'profile-a', origin, true), {
    type: 'reuse', id: 'chemssh-a', navigate: false, activate: false
  })
})

test('outer tab stays mounted until the trusted child acknowledges cleanup completion', async () => {
  const { requestFrameDisposal, acknowledgeFrameDisposal } = await import('../src/frameDisposal.ts')
  let stop
  const work = new Promise(resolve => { stop = resolve })
  const frame = {
    postMessage(data, origin, [port]) {
      assert.equal(origin, 'https://launcher.test')
      assert.equal(data.type, 'chemssh-shell:dispose-tab')
      acknowledgeFrameDisposal(port, () => work)
    }
  }
  let settled = false
  const removal = requestFrameDisposal(frame, 'https://launcher.test', 50, 1000)
    .then(result => { settled = true; return result })
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(settled, false)
  stop()
  assert.equal(await removal, 'done')
})

test('an acknowledged cleanup that cannot complete does not permit removal', async () => {
  const { requestFrameDisposal, acknowledgeFrameDisposal } = await import('../src/frameDisposal.ts')
  const frame = {
    postMessage(_data, _origin, [port]) {
      acknowledgeFrameDisposal(port, () => Promise.reject(new Error('offline')))
    }
  }
  assert.equal(await requestFrameDisposal(frame, 'https://launcher.test', 100, 100), 'pending')
})
