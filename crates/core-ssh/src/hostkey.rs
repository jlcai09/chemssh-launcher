use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::engine::general_purpose::STANDARD_NO_PAD as BASE64_NO_PAD;
use base64::Engine;
use russh::keys::{Algorithm, EcdsaCurve, HashAlg, PublicKey};
use russh::Preferred;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::SshError;

static KNOWN_HOSTS_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostKeyPolicy {
    #[default]
    Strict,
    AcceptNew(ExpectedHostKey),
    ReplaceChanged(ExpectedHostKey),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectedHostKey {
    pub address: String,
    pub key_type: String,
    pub fingerprint: String,
}

impl ExpectedHostKey {
    #[cfg(test)]
    pub(crate) fn for_key(host: &str, port: u16, key: &PublicKey) -> Self {
        Self {
            address: normalize_host_address(host, port),
            key_type: key_type_name(key),
            fingerprint: fingerprint_sha256(key),
        }
    }

    fn matches(&self, observed: &HostKeyVerificationError) -> bool {
        self.address == observed.address
            && self.key_type == observed.key_type
            && self.fingerprint == observed.fingerprint
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostKeyVerificationError {
    pub host: String,
    pub address: String,
    pub key_type: String,
    pub fingerprint: String,
    pub known_hosts_path: String,
    pub previous_fingerprints: Vec<String>,
    pub mismatch: bool,
}

impl std::fmt::Display for HostKeyVerificationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.mismatch {
            write!(
                f,
                "ssh host key mismatch for {} ({} {}); possible man-in-the-middle attack or server reinstallation. Check {} before trusting this host again",
                self.address, self.key_type, self.fingerprint, self.known_hosts_path
            )
        } else {
            write!(
                f,
                "unknown ssh host key for {} ({} {}). Confirm this fingerprint with the server administrator, then trust it to save it in {}",
                self.address, self.key_type, self.fingerprint, self.known_hosts_path
            )
        }
    }
}

pub fn normalize_host_address(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    let bare = trimmed.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(trimmed);
    if port == 22 {
        bare.to_string()
    } else {
        format!("[{bare}]:{port}")
    }
}

pub fn fingerprint_sha256(key: &PublicKey) -> String {
    if let Ok(openssh) = key.to_openssh() {
        let mut parts = openssh.split_whitespace();
        let _algo = parts.next();
        if let Some(b64) = parts.next() {
            if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64) {
                let digest = Sha256::digest(&raw);
                return format!("SHA256:{}", BASE64_NO_PAD.encode(digest));
            }
        }
    }
    key.fingerprint(russh::keys::HashAlg::Sha256).to_string()
}

pub fn key_type_name(key: &PublicKey) -> String {
    key.algorithm().as_str().to_string()
}

#[derive(Debug, Clone)]
pub struct KnownHostsVerifier {
    pub path: PathBuf,
    pub host: String,
    pub port: u16,
    pub policy: HostKeyPolicy,
}

impl KnownHostsVerifier {
    pub fn new(path: impl Into<PathBuf>, host: impl Into<String>, port: u16, policy: HostKeyPolicy) -> Self {
        Self {
            path: path.into(),
            host: host.into(),
            port,
            policy,
        }
    }

    /// Returns a host-key algorithm preference list that prioritizes key types
    /// already recorded for this host in `known_hosts`. This prevents false
    /// "host key changed" warnings when switching between SSH implementations
    /// with different default algorithm orders (e.g. Go's `x/crypto/ssh`
    /// negotiating `ecdsa-sha2-nistp256` vs `russh` defaulting to `ssh-ed25519`).
    pub fn preferred_key_algorithms(&self) -> Option<Vec<Algorithm>> {
        let content = fs::read_to_string(&self.path).ok()?;
        let address = normalize_host_address(&self.host, self.port);
        let mut known_types = Vec::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = trimmed.split_whitespace().collect();
            if fields.len() < 3 {
                continue;
            }
            if host_matches(fields[0], &address) && !known_types.contains(&fields[1]) {
                known_types.push(fields[1]);
            }
        }
        if known_types.is_empty() {
            return None;
        }

        let mut prioritized = Vec::new();
        for kt in known_types {
            match kt {
                "ssh-ed25519" => prioritized.push(Algorithm::Ed25519),
                "ecdsa-sha2-nistp256" => prioritized.push(Algorithm::Ecdsa {
                    curve: EcdsaCurve::NistP256,
                }),
                "ecdsa-sha2-nistp384" => prioritized.push(Algorithm::Ecdsa {
                    curve: EcdsaCurve::NistP384,
                }),
                "ecdsa-sha2-nistp521" => prioritized.push(Algorithm::Ecdsa {
                    curve: EcdsaCurve::NistP521,
                }),
                "ssh-rsa" | "rsa-sha2-256" | "rsa-sha2-512" => {
                    prioritized.push(Algorithm::Rsa {
                        hash: Some(HashAlg::Sha512),
                    });
                    prioritized.push(Algorithm::Rsa {
                        hash: Some(HashAlg::Sha256),
                    });
                    prioritized.push(Algorithm::Rsa { hash: None });
                }
                _ => {}
            }
        }
        if prioritized.is_empty() {
            return None;
        }
        for default_alg in Preferred::DEFAULT.key.iter() {
            if !prioritized.contains(default_alg) {
                prioritized.push(default_alg.clone());
            }
        }
        Some(prioritized)
    }

    pub fn verify(&self, key: &PublicKey) -> Result<(), SshError> {
        let _guard = KNOWN_HOSTS_LOCK
            .lock()
            .map_err(|_| SshError::HostKeyInternal("known_hosts lock poisoned".into()))?;
        ensure_known_hosts_file(&self.path)?;

        let address = normalize_host_address(&self.host, self.port);
        let key_type = key_type_name(key);
        let fingerprint = fingerprint_sha256(key);
        let openssh_key = key
            .to_openssh()
            .map_err(|e| SshError::HostKeyInternal(format!("encode public key: {e}")))?;
        let key_parts: Vec<&str> = openssh_key.split_whitespace().collect();
        if key_parts.len() < 2 {
            return Err(SshError::HostKeyInternal("malformed openssh public key".into()));
        }
        let target_key_body = format!("{} {}", key_parts[0], key_parts[1]);

        let content = fs::read_to_string(&self.path)?;
        let mut previous_fingerprints = Vec::new();
        let mut matched_exact = false;

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = trimmed.split_whitespace().collect();
            if fields.len() < 3 {
                continue;
            }
            let hosts_field = fields[0];
            if !host_matches(hosts_field, &address) {
                continue;
            }
            let entry_key = format!("{} {}", fields[1], fields[2]);
            if entry_key == target_key_body {
                matched_exact = true;
                break;
            }
            if let Ok(parsed) = PublicKey::from_openssh(&entry_key) {
                previous_fingerprints.push(fingerprint_sha256(&parsed));
            }
        }

        let mismatch = !previous_fingerprints.is_empty();
        let verification_err = HostKeyVerificationError {
            host: self.host.clone(),
            address: address.clone(),
            key_type,
            fingerprint,
            known_hosts_path: self.path.display().to_string(),
            previous_fingerprints,
            mismatch,
        };

        // Confirmation is specific to the key shown in the dialog, including
        // the endpoint and key type. Check before accepting even a known key
        // if the request claims to approve a different observed key.
        let approved = match &self.policy {
            HostKeyPolicy::Strict => None,
            HostKeyPolicy::AcceptNew(expected) | HostKeyPolicy::ReplaceChanged(expected) => {
                Some(expected)
            }
        };
        if approved.is_some_and(|expected| !expected.matches(&verification_err)) {
            return Err(SshError::HostKeyVerification(verification_err));
        }
        if matched_exact {
            return Ok(());
        }
        match &self.policy {
            HostKeyPolicy::AcceptNew(_) if !mismatch => {
                append_known_host(&self.path, &address, &target_key_body)
            }
            HostKeyPolicy::ReplaceChanged(_) if mismatch => {
                replace_known_host(&self.path, &address, key_parts[0], &target_key_body)
            }
            _ => Err(SshError::HostKeyVerification(verification_err)),
        }
    }
}

fn host_matches(hosts_field: &str, target: &str) -> bool {
    hosts_field
        .split(',')
        .any(|entry| entry.eq_ignore_ascii_case(target))
}

fn ensure_known_hosts_file(path: &Path) -> Result<(), SshError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let _ = OpenOptions::new().create(true).append(true).open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn append_known_host(path: &Path, address: &str, key_body: &str) -> Result<(), SshError> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{address} {key_body}")?;
    Ok(())
}

fn replace_known_host(
    path: &Path,
    address: &str,
    key_type: &str,
    key_body: &str,
) -> Result<(), SshError> {
    let content = fs::read_to_string(path)?;
    let same_type_exists = content.lines().any(|line| {
        let mut fields = line.split_whitespace();
        match (fields.next(), fields.next()) {
            (Some(hosts), Some(kind)) => {
                !hosts.starts_with('#') && host_matches(hosts, address) && kind == key_type
            }
            _ => false,
        }
    });
    let mut kept = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim_start();
        if let Some((hosts, rest)) = trimmed.split_once(char::is_whitespace) {
            if !hosts.starts_with('#') && host_matches(hosts, address) {
                let kind = rest.split_whitespace().next();
                if kind.is_some() && (kind == Some(key_type) || !same_type_exists) {
                    let remaining = hosts
                        .split(',')
                        .filter(|entry| !entry.eq_ignore_ascii_case(address))
                        .collect::<Vec<_>>()
                        .join(",");
                    if !remaining.is_empty() {
                        let indent = &line[..line.len() - trimmed.len()];
                        kept.push(format!("{indent}{remaining} {rest}"));
                    }
                    continue;
                }
            }
        }
        kept.push(line.to_string());
    }
    kept.push(format!("{address} {key_body}"));
    let mut out = kept.join("\n");
    out.push('\n');
    fs::write(path, out)?;
    Ok(())
}
