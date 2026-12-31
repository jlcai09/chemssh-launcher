import { ElMessageBox } from 'element-plus'
import { APIError, type HostKeyInfo } from './api'
import { t } from './i18n'

export type HostKeyIdentity = Pick<HostKeyInfo, 'address' | 'key_type' | 'fingerprint'>
export type HostKeyPolicy = 'strict' | { accept_new: HostKeyIdentity } | { replace_changed: HostKeyIdentity }
export interface HostKeyTrustPayload {
  host_key_policy: HostKeyPolicy
}

export function hostKeyFromError(error: unknown) {
  if (!(error instanceof APIError)) return null
  const info = error.data?.host_key
  if (!info || typeof info !== 'object') return null
  return info as HostKeyInfo
}

export async function confirmHostKey(info: HostKeyInfo): Promise<HostKeyTrustPayload> {
  const identity = { address: info.address, key_type: info.key_type, fingerprint: info.fingerprint }
  if (!info.mismatch) {
    await ElMessageBox.confirm(
      t('launcher.hostKeyConfirm', {
        address: info.address,
        keyType: info.key_type,
        fingerprint: info.fingerprint,
        path: info.known_hosts_path
      }),
      t('launcher.hostKeyTitle'),
      { type: 'warning', customClass: 'host-key-confirm-dialog' }
    )
    return { host_key_policy: { accept_new: identity } }
  }

  const previous = (info.previous_fingerprints || []).join('\n') || t('launcher.hostKeyPreviousUnknown')
  await ElMessageBox.confirm(
    t('launcher.hostKeyMismatchConfirm', {
      address: info.address,
      keyType: info.key_type,
      fingerprint: info.fingerprint,
      previous,
      path: info.known_hosts_path
    }),
    t('launcher.hostKeyMismatchTitle'),
    {
      type: 'error',
      confirmButtonText: t('launcher.hostKeyMismatchAction'),
      cancelButtonText: t('launcher.cancel'),
      confirmButtonClass: 'el-button--danger',
      customClass: 'host-key-mismatch-dialog',
      closeOnClickModal: false,
      closeOnPressEscape: false
    }
  )
  return { host_key_policy: { replace_changed: identity } }
}
