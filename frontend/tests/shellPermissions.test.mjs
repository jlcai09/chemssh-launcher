import assert from 'node:assert/strict'
import { test } from 'node:test'
import { iframeAllowForURL } from '../src/shellPermissions.ts'

const CLIPBOARD_ALLOW = 'clipboard-read; clipboard-write'

test('grants clipboard permissions to same-origin launcher tabs', () => {
  assert.equal(iframeAllowForURL('/terminal', 'http://tauri.localhost'), CLIPBOARD_ALLOW)
  assert.equal(iframeAllowForURL('http://tauri.localhost/sftp', 'http://tauri.localhost'), CLIPBOARD_ALLOW)
  assert.equal(iframeAllowForURL('tauri://localhost/', 'tauri://localhost'), CLIPBOARD_ALLOW)
})

test('grants clipboard permissions to cross-origin loopback ChemSSH tabs', () => {
  assert.equal(
    iframeAllowForURL('http://127.0.0.1:54321/example-server/chemssh?profile_id=abc', 'http://tauri.localhost'),
    CLIPBOARD_ALLOW
  )
  assert.equal(
    iframeAllowForURL('http://127.0.0.1:8888/', 'tauri://localhost'),
    CLIPBOARD_ALLOW
  )
  assert.equal(
    iframeAllowForURL('http://localhost:8888/chemssh', 'http://tauri.localhost'),
    CLIPBOARD_ALLOW
  )
  assert.equal(
    iframeAllowForURL('http://[::1]:8888/', 'http://tauri.localhost'),
    CLIPBOARD_ALLOW
  )
})

test('withholds clipboard permissions for external sites and blank tabs', () => {
  assert.equal(iframeAllowForURL('about:blank', 'http://tauri.localhost'), undefined)
  assert.equal(iframeAllowForURL('', 'http://tauri.localhost'), undefined)
  assert.equal(iframeAllowForURL('https://example.com/app', 'http://tauri.localhost'), undefined)
  assert.equal(iframeAllowForURL('http://192.168.1.10:8888/', 'http://tauri.localhost'), undefined)
  assert.equal(iframeAllowForURL('javascript:alert(1)', 'http://tauri.localhost'), undefined)
})
