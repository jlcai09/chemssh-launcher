use std::collections::BTreeMap;

use core_config::proxy_env_pairs;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::SshError;

pub const PROXY_BRIDGE_VERSION: u32 = 1;
pub const PROXY_BRIDGE_DIR_NAME: &str = ".chemssh-launcher";
const MAX_BRIDGE_BYTES: u64 = 64 * 1024;
// Two profiles may target the same remote account and listening port.
static PROXY_BRIDGE_OPERATION: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyBridgeFile {
    pub version: u32,
    pub proxy_url: String,
    pub no_proxy: String,
    pub env: BTreeMap<String, String>,
}

impl ProxyBridgeFile {
    pub fn new(proxy_url: &str, no_proxy: &str) -> Self {
        let mut env = BTreeMap::new();
        for pair in proxy_env_pairs(proxy_url, no_proxy) {
            env.insert(pair.key.to_string(), pair.value);
        }
        Self {
            version: PROXY_BRIDGE_VERSION,
            proxy_url: proxy_url.to_string(),
            no_proxy: no_proxy.to_string(),
            env,
        }
    }
}

pub fn proxy_bridge_path(home: &str, remote_port: u16) -> String {
    let trimmed = home.trim_end_matches('/');
    format!("{trimmed}/{PROXY_BRIDGE_DIR_NAME}/terminal-proxy-{remote_port}.json")
}

/// Publishes `$HOME/.chemssh-launcher/terminal-proxy-<port>.json` with mode `0600` over SFTP.
pub async fn write_proxy_bridge(
    sftp: &SftpSession,
    remote_port: u16,
    proxy_url: &str,
    no_proxy: &str,
) -> Result<String, SshError> {
    let _guard = PROXY_BRIDGE_OPERATION.lock().await;
    let home = sftp
        .canonicalize(".")
        .await
        .map_err(|e| SshError::ProxyBridge(format!("resolve remote home: {e}")))?;
    if home.trim().is_empty() {
        return Err(SshError::ProxyBridge(
            "resolve remote home: empty path".into(),
        ));
    }

    let dir = format!("{}/{}", home.trim_end_matches('/'), PROXY_BRIDGE_DIR_NAME);
    if sftp.try_exists(&dir).await.unwrap_or(false) == false {
        let _ = sftp.create_dir(&dir).await;
    }

    let target = proxy_bridge_path(&home, remote_port);
    let mut payload = serde_json::to_vec_pretty(&ProxyBridgeFile::new(proxy_url, no_proxy))
        .map_err(|e| SshError::ProxyBridge(format!("serialize bridge payload: {e}")))?;
    payload.push(b'\n');

    let mut file = sftp
        .open_with_flags(
            &target,
            OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE,
        )
        .await
        .map_err(|e| SshError::ProxyBridge(format!("open {target}: {e}")))?;
    file.write_all(&payload)
        .await
        .map_err(|e| SshError::ProxyBridge(format!("write {target}: {e}")))?;
    file.shutdown()
        .await
        .map_err(|e| SshError::ProxyBridge(format!("close {target}: {e}")))?;

    let mut attrs = FileAttributes::empty();
    attrs.permissions = Some(0o600);
    let _ = sftp.set_metadata(&target, attrs).await;

    Ok(target)
}

fn bridge_matches_proxy(payload: &[u8], expected_proxy_url: &str) -> bool {
    payload.len() as u64 <= MAX_BRIDGE_BYTES
        && serde_json::from_slice::<ProxyBridgeFile>(payload).is_ok_and(|bridge| {
            bridge.version == PROXY_BRIDGE_VERSION && bridge.proxy_url == expected_proxy_url
        })
}

/// Removes only the publication still owned by the closing reverse listener.
/// Missing, unrecognized, or newer publications are left untouched.
pub async fn remove_proxy_bridge(
    sftp: &SftpSession,
    remote_path: &str,
    expected_proxy_url: &str,
) -> Result<(), SshError> {
    if remote_path.trim().is_empty() || expected_proxy_url.is_empty() {
        return Ok(());
    }
    let _guard = PROXY_BRIDGE_OPERATION.lock().await;
    let file = match sftp.open(remote_path).await {
        Ok(file) => file,
        Err(err) => {
            return match sftp.try_exists(remote_path).await {
                Ok(false) => Ok(()),
                _ => Err(SshError::ProxyBridge(format!("open {remote_path}: {err}"))),
            };
        }
    };
    let mut payload = Vec::new();
    let mut reader = file.take(MAX_BRIDGE_BYTES + 1);
    reader.read_to_end(&mut payload).await
        .map_err(|err| SshError::ProxyBridge(format!("read {remote_path}: {err}")))?;
    drop(reader);
    if !bridge_matches_proxy(&payload, expected_proxy_url) {
        return Ok(());
    }
    match sftp.remove_file(remote_path).await {
        Ok(()) => Ok(()),
        Err(err) => match sftp.try_exists(remote_path).await {
            Ok(false) => Ok(()),
            _ => Err(SshError::ProxyBridge(format!("remove {remote_path}: {err}"))),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_only_matches_the_original_listener() {
        let old = "http://127.0.0.1:42001";
        let new = "http://127.0.0.1:42002";
        let published = serde_json::to_vec(&ProxyBridgeFile::new(new, "")).unwrap();
        assert!(bridge_matches_proxy(&published, new));
        assert!(!bridge_matches_proxy(&published, old));
        assert!(!bridge_matches_proxy(b"{}", old));
    }
}
