use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::keyring_store::read_entry_flexible;
use crate::{
    username, SecretError, SecretStore, KEY_PASSWORD, KEY_PRIVATE_PASSPHRASE, KEY_SECURITY_TOKEN,
    SERVICE_NAME,
};

const ENVELOPE_VAULT_VERSION: u32 = 1;
const ENVELOPE_ALGORITHM: &str = "aes-256-gcm";
const MASTER_KEY_USER: &str = "vault-master-key";
const MASTER_KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

#[derive(Serialize, Deserialize)]
struct EnvelopeVaultFile {
    version: u32,
    algorithm: String,
    nonce: String,
    data: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub migrated: usize,
    pub cleaned_legacy: usize,
    pub warnings: Vec<String>,
}

/// Abstracts storage of the single 256-bit root key that encrypts `secrets.vault.json`.
pub trait MasterKeyProvider: Send + Sync {
    fn load_key(&self) -> Result<Option<[u8; MASTER_KEY_LEN]>, SecretError>;
    fn store_key(&self, key: &[u8; MASTER_KEY_LEN]) -> Result<(), SecretError>;
}

/// Stores the single 256-bit vault master key in the OS credential store.
/// Once created, this entry is never overwritten, avoiding Windows Credential Manager
/// persistence-mode conflicts when individual profile passwords are updated.
#[derive(Debug, Clone)]
pub struct KeyringMasterKeyProvider {
    pub service: String,
    pub user: String,
}

impl Default for KeyringMasterKeyProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyringMasterKeyProvider {
    pub fn new() -> Self {
        Self {
            service: SERVICE_NAME.to_string(),
            user: MASTER_KEY_USER.to_string(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry, SecretError> {
        #[cfg(target_os = "windows")]
        {
            let target = format!("{}:{}", self.service, self.user);
            keyring::Entry::new_with_target(&target, &self.service, &self.user)
                .map_err(|e| SecretError::Backend(format!("master key entry init failed: {e}")))
        }
        #[cfg(not(target_os = "windows"))]
        {
            keyring::Entry::new(&self.service, &self.user)
                .map_err(|e| SecretError::Backend(format!("master key entry init failed: {e}")))
        }
    }
}

impl MasterKeyProvider for KeyringMasterKeyProvider {
    fn load_key(&self) -> Result<Option<[u8; MASTER_KEY_LEN]>, SecretError> {
        let entry = self.entry()?;
        let Some(encoded) = read_entry_flexible(&entry)? else {
            return Ok(None);
        };
        let decoded = BASE64
            .decode(encoded.trim())
            .map_err(|_| SecretError::Vault("invalid vault master key encoding".into()))?;
        let key: [u8; MASTER_KEY_LEN] = decoded
            .try_into()
            .map_err(|_| SecretError::Vault("invalid vault master key length".into()))?;
        Ok(Some(key))
    }

    fn store_key(&self, key: &[u8; MASTER_KEY_LEN]) -> Result<(), SecretError> {
        let encoded = BASE64.encode(key);
        let entry = self.entry()?;
        #[cfg(target_os = "windows")]
        {
            let _ = entry.delete_credential();
            entry
                .set_secret(encoded.as_bytes())
                .map_err(|e| SecretError::Backend(format!("master key write failed: {e}")))
        }
        #[cfg(not(target_os = "windows"))]
        {
            entry
                .set_password(&encoded)
                .map_err(|e| SecretError::Backend(format!("master key write failed: {e}")))
        }
    }
}

/// Envelope-encrypted local secret vault:
/// - All profile secrets live in a single AES-256-GCM encrypted file (`secrets.vault.json`),
///   written atomically under an internal mutex.
/// - Only one random 256-bit master key is stored in the OS credential store.
/// - Optionally migrates legacy per-profile OS keyring entries into the vault and deletes
///   the legacy entries only after the vault file is safely persisted.
pub struct EnvelopeVaultStore {
    pub path: PathBuf,
    key_provider: Arc<dyn MasterKeyProvider>,
    legacy: Option<Arc<dyn SecretStore>>,
    cached_key: Mutex<Option<[u8; MASTER_KEY_LEN]>>,
    io_lock: Mutex<()>,
}

impl EnvelopeVaultStore {
    pub fn new(
        path: impl Into<PathBuf>,
        key_provider: Arc<dyn MasterKeyProvider>,
        legacy: Option<Arc<dyn SecretStore>>,
    ) -> Self {
        Self {
            path: path.into(),
            key_provider,
            legacy,
            cached_key: Mutex::new(None),
            io_lock: Mutex::new(()),
        }
    }

    pub fn new_default(
        path: impl Into<PathBuf>,
        legacy: Option<Arc<dyn SecretStore>>,
    ) -> Self {
        Self::new(path, Arc::new(KeyringMasterKeyProvider::new()), legacy)
    }

    /// Eagerly migrates all legacy per-profile credentials for the given profile IDs
    /// into `secrets.vault.json`, then deletes each migrated legacy entry.
    /// Legacy entries are never deleted unless the vault file was persisted first.
    pub fn migrate_profiles(&self, profile_ids: &[String]) -> Result<MigrationReport, SecretError> {
        let Some(legacy) = self.legacy.as_ref() else {
            return Ok(MigrationReport::default());
        };
        if profile_ids.is_empty() {
            return Ok(MigrationReport::default());
        }

        let _guard = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut values = self.load_map_unlocked()?;
        let mut dirty = false;
        let mut migrated = 0usize;
        let mut to_delete: Vec<(String, &'static str)> = Vec::new();
        let mut warnings = Vec::new();

        for profile_id in profile_ids {
            if profile_id.trim().is_empty() {
                continue;
            }
            for key in [KEY_PASSWORD, KEY_PRIVATE_PASSPHRASE, KEY_SECURITY_TOKEN] {
                match legacy.get(profile_id, key) {
                    Ok(Some(secret)) => {
                        let map_key = username(profile_id, key);
                        if !values.contains_key(&map_key) {
                            values.insert(map_key, secret);
                            dirty = true;
                            migrated += 1;
                        }
                        to_delete.push((profile_id.clone(), key));
                    }
                    Ok(None) => {}
                    Err(err) => {
                        warnings.push(format!(
                            "legacy credential read failed for {profile_id}:{key}: {err}"
                        ));
                    }
                }
            }
        }

        if dirty {
            self.save_map_unlocked(&values)?;
        }

        let mut cleaned_legacy = 0usize;
        for (profile_id, key) in to_delete {
            match legacy.delete(&profile_id, key) {
                Ok(()) => cleaned_legacy += 1,
                Err(err) => warnings.push(format!(
                    "legacy credential cleanup failed for {profile_id}:{key}: {err}"
                )),
            }
        }

        Ok(MigrationReport {
            migrated,
            cleaned_legacy,
            warnings,
        })
    }

    fn get_or_init_master_key(&self, allow_create: bool) -> Result<Option<[u8; MASTER_KEY_LEN]>, SecretError> {
        {
            let guard = self.cached_key.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(key) = *guard {
                return Ok(Some(key));
            }
        }

        if let Some(key) = self.key_provider.load_key()? {
            let mut guard = self.cached_key.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(key);
            return Ok(Some(key));
        }

        if self.path.exists() {
            return Err(SecretError::Vault(
                "encrypted secrets vault exists, but its master key is missing from the OS credential store"
                    .into(),
            ));
        }

        if !allow_create {
            return Ok(None);
        }

        let mut key = [0u8; MASTER_KEY_LEN];
        rand::rng().fill_bytes(&mut key);
        self.key_provider.store_key(&key)?;
        let mut guard = self.cached_key.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(key);
        Ok(Some(key))
    }

    fn load_map_unlocked(&self) -> Result<HashMap<String, String>, SecretError> {
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
            Err(err) => return Err(SecretError::Io(err)),
        };
        if bytes.is_empty() {
            return Ok(HashMap::new());
        }

        let vf: EnvelopeVaultFile = serde_json::from_slice(&bytes)
            .map_err(|_| SecretError::Vault("invalid envelope vault file format".into()))?;
        if vf.version != ENVELOPE_VAULT_VERSION {
            return Err(SecretError::Vault(format!(
                "unsupported envelope vault version {}",
                vf.version
            )));
        }
        if vf.algorithm != ENVELOPE_ALGORITHM {
            return Err(SecretError::Vault(format!(
                "unsupported envelope vault algorithm {}",
                vf.algorithm
            )));
        }

        let nonce_bytes = BASE64
            .decode(&vf.nonce)
            .map_err(|_| SecretError::Vault("invalid envelope vault nonce encoding".into()))?;
        let ciphertext = BASE64
            .decode(&vf.data)
            .map_err(|_| SecretError::Vault("invalid envelope vault payload encoding".into()))?;
        if nonce_bytes.len() != NONCE_LEN {
            return Err(SecretError::Vault("invalid envelope vault nonce length".into()));
        }

        let key = self
            .get_or_init_master_key(false)?
            .ok_or_else(|| {
                SecretError::Vault(
                    "encrypted secrets vault exists, but its master key is missing from the OS credential store"
                        .into(),
                )
            })?;
        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|_| SecretError::Vault("failed to initialize envelope vault cipher".into()))?;
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&nonce_bytes), ciphertext.as_ref())
            .map_err(|_| SecretError::DecryptFailed)?;
        if plaintext.is_empty() {
            return Ok(HashMap::new());
        }
        serde_json::from_slice(&plaintext)
            .map_err(|_| SecretError::Vault("invalid decrypted envelope vault payload".into()))
    }

    fn save_map_unlocked(&self, values: &HashMap<String, String>) -> Result<(), SecretError> {
        let key = self
            .get_or_init_master_key(true)?
            .ok_or_else(|| SecretError::Vault("failed to obtain vault master key".into()))?;

        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::rng().fill_bytes(&mut nonce_bytes);

        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|_| SecretError::Vault("failed to initialize envelope vault cipher".into()))?;
        let plaintext = serde_json::to_vec(values)
            .map_err(|_| SecretError::Vault("failed to encode envelope vault payload".into()))?;
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
            .map_err(|_| SecretError::Vault("failed to encrypt envelope vault payload".into()))?;

        let vf = EnvelopeVaultFile {
            version: ENVELOPE_VAULT_VERSION,
            algorithm: ENVELOPE_ALGORITHM.to_string(),
            nonce: BASE64.encode(nonce_bytes),
            data: BASE64.encode(ciphertext),
        };
        let mut out = serde_json::to_vec_pretty(&vf)
            .map_err(|_| SecretError::Vault("failed to serialize envelope vault file".into()))?;
        out.push(b'\n');

        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }

        let mut suffix = [0u8; 8];
        rand::rng().fill_bytes(&mut suffix);
        let tmp_name = format!(
            ".{}.{}.tmp",
            self.path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("secrets.vault.json"),
            BASE64
                .encode(suffix)
                .replace(['/', '+', '='], "")
        );
        let tmp_path = self.path.with_file_name(tmp_name);
        fs::write(&tmp_path, &out)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp_path, &self.path)?;
        Ok(())
    }
}

impl SecretStore for EnvelopeVaultStore {
    fn set(&self, profile_id: &str, key: &str, value: &str) -> Result<(), SecretError> {
        let _guard = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut values = self.load_map_unlocked()?;
        values.insert(username(profile_id, key), value.to_string());
        self.save_map_unlocked(&values)?;
        if let Some(legacy) = self.legacy.as_ref() {
            let _ = legacy.delete(profile_id, key);
        }
        Ok(())
    }

    fn get(&self, profile_id: &str, key: &str) -> Result<Option<String>, SecretError> {
        let _guard = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut values = self.load_map_unlocked()?;
        let map_key = username(profile_id, key);
        if let Some(val) = values.get(&map_key) {
            return Ok(Some(val.clone()));
        }

        if let Some(legacy) = self.legacy.as_ref() {
            if let Some(legacy_val) = legacy.get(profile_id, key)? {
                values.insert(map_key, legacy_val.clone());
                self.save_map_unlocked(&values)?;
                let _ = legacy.delete(profile_id, key);
                return Ok(Some(legacy_val));
            }
        }
        Ok(None)
    }

    fn delete(&self, profile_id: &str, key: &str) -> Result<(), SecretError> {
        let _guard = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.path.exists() {
            let mut values = self.load_map_unlocked()?;
            if values.remove(&username(profile_id, key)).is_some() {
                self.save_map_unlocked(&values)?;
            }
        }
        if let Some(legacy) = self.legacy.as_ref() {
            let _ = legacy.delete(profile_id, key);
        }
        Ok(())
    }
}
