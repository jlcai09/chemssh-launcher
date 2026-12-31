mod file_io;
pub mod envelope_store;
pub mod keyring_store;
pub mod store;
pub mod vault_store;

use thiserror::Error;

pub use envelope_store::{
    EnvelopeVaultStore, KeyringMasterKeyProvider, MasterKeyProvider, MigrationReport,
};
pub use keyring_store::KeyringStore;
pub use store::{
    username, MemoryStore, SecretStore, KEY_PASSWORD, KEY_PRIVATE_PASSPHRASE, KEY_SECURITY_TOKEN,
    SERVICE_NAME,
};
pub use vault_store::VaultStore;

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("vault master password is required")]
    MissingMasterPassword,
    #[error("could not decrypt vault")]
    DecryptFailed,
    #[error("vault error: {0}")]
    Vault(String),
    #[error("secret backend error: {0}")]
    Backend(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn memory_store_roundtrip_and_delete_all() {
        let store = MemoryStore::new();
        store.set("p1", KEY_PASSWORD, "dummy-password").unwrap();
        store.set("p1", KEY_SECURITY_TOKEN, "dummy-token").unwrap();

        assert_eq!(
            store.get("p1", KEY_PASSWORD).unwrap().as_deref(),
            Some("dummy-password")
        );
        assert_eq!(store.get("p1", KEY_PRIVATE_PASSPHRASE).unwrap(), None);

        store.delete_profile_secrets("p1").unwrap();
        assert_eq!(store.get("p1", KEY_PASSWORD).unwrap(), None);
        assert_eq!(store.get("p1", KEY_SECURITY_TOKEN).unwrap(), None);
    }

    #[test]
    fn vault_store_encrypts_at_rest_and_rejects_wrong_password() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault.json");

        let store = VaultStore::new(&path, "master-pass-1");
        store.set("p1", KEY_PASSWORD, "REPLACE_ME_SECRET").unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("REPLACE_ME_SECRET"));
        assert!(!raw.contains("master-pass-1"));

        let reopened = VaultStore::new(&path, "master-pass-1");
        assert_eq!(
            reopened.get("p1", KEY_PASSWORD).unwrap().as_deref(),
            Some("REPLACE_ME_SECRET")
        );

        let wrong = VaultStore::new(&path, "wrong-master-pass");
        let err = wrong.get("p1", KEY_PASSWORD).unwrap_err();
        assert!(matches!(err, SecretError::DecryptFailed));
        assert!(!err.to_string().contains("wrong-master-pass"));
    }

    #[derive(Default)]
    struct MemoryKeyProvider {
        key: std::sync::Mutex<Option<[u8; 32]>>,
        store_calls: std::sync::atomic::AtomicUsize,
        fail_store: std::sync::atomic::AtomicBool,
    }

    impl MasterKeyProvider for MemoryKeyProvider {
        fn load_key(&self) -> Result<Option<[u8; 32]>, SecretError> {
            Ok(*self.key.lock().unwrap())
        }

        fn store_key(&self, key: &[u8; 32]) -> Result<(), SecretError> {
            if self.fail_store.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(SecretError::Backend("simulated master key store failure".into()));
            }
            self.store_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            *self.key.lock().unwrap() = Some(*key);
            Ok(())
        }
    }

    #[test]
    fn envelope_vault_encrypts_at_rest_and_writes_master_key_only_once() {
        use std::sync::{atomic::Ordering, Arc};

        let dir = tempdir().unwrap();
        let path = dir.path().join("secrets.vault.json");
        let provider = Arc::new(MemoryKeyProvider::default());

        let store = EnvelopeVaultStore::new(&path, provider.clone(), None);
        store.set("p1", KEY_PASSWORD, "PW_ONE_DUMMY").unwrap();
        store.set("p1", KEY_PASSWORD, "PW_UPDATED_DUMMY").unwrap();
        store.set("p2", KEY_SECURITY_TOKEN, "TOK_TWO_DUMMY").unwrap();

        assert_eq!(provider.store_calls.load(Ordering::SeqCst), 1);

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("PW_ONE_DUMMY"));
        assert!(!raw.contains("PW_UPDATED_DUMMY"));
        assert!(!raw.contains("TOK_TWO_DUMMY"));

        // Reopen with a fresh instance using the same master key provider.
        let reopened = EnvelopeVaultStore::new(&path, provider.clone(), None);
        assert_eq!(
            reopened.get("p1", KEY_PASSWORD).unwrap().as_deref(),
            Some("PW_UPDATED_DUMMY")
        );
        assert_eq!(
            reopened.get("p2", KEY_SECURITY_TOKEN).unwrap().as_deref(),
            Some("TOK_TWO_DUMMY")
        );
        assert_eq!(provider.store_calls.load(Ordering::SeqCst), 1);

        reopened.delete("p1", KEY_PASSWORD).unwrap();
        assert_eq!(reopened.get("p1", KEY_PASSWORD).unwrap(), None);
    }

    #[test]
    fn envelope_vault_serializes_independent_store_handles() {
        use std::sync::{atomic::Ordering, Arc, Barrier};

        let dir = tempdir().unwrap();
        let path = dir.path().join("secrets.vault.json");
        let provider = Arc::new(MemoryKeyProvider::default());
        let start = Arc::new(Barrier::new(8));
        std::thread::scope(|scope| {
            for index in 0..8 {
                let provider = Arc::clone(&provider);
                let start = Arc::clone(&start);
                let path = &path;
                scope.spawn(move || {
                    let store = EnvelopeVaultStore::new(path, provider, None);
                    start.wait();
                    store.set(&format!("p{index}"), KEY_PASSWORD, "dummy-password").unwrap();
                });
            }
        });
        let reopened = EnvelopeVaultStore::new(&path, provider.clone(), None);
        assert_eq!(provider.store_calls.load(Ordering::SeqCst), 1);
        for index in 0..8 {
            assert_eq!(reopened.get(&format!("p{index}"), KEY_PASSWORD).unwrap().as_deref(), Some("dummy-password"));
        }
    }

    #[test]
    fn envelope_vault_migrates_legacy_and_deletes_old_entries() {
        use std::sync::Arc;

        let dir = tempdir().unwrap();
        let path = dir.path().join("secrets.vault.json");
        let provider = Arc::new(MemoryKeyProvider::default());
        let legacy = Arc::new(MemoryStore::new());

        legacy.set("p1", KEY_PASSWORD, "LEGACY_PW_1").unwrap();
        legacy.set("p1", KEY_SECURITY_TOKEN, "LEGACY_TOK_1").unwrap();
        legacy.set("p2", KEY_PRIVATE_PASSPHRASE, "LEGACY_PP_2").unwrap();
        legacy.set("p3", KEY_PASSWORD, "LEGACY_PW_3").unwrap();
        legacy.set("p4", KEY_PASSWORD, "STALE_LEGACY_PW_4").unwrap();

        let store = EnvelopeVaultStore::new(&path, provider.clone(), Some(legacy.clone()));
        // Pre-write a newer password for p4 in the vault; migration must not overwrite it.
        store.set("p4", KEY_PASSWORD, "NEWER_VAULT_PW_4").unwrap();
        // `set` itself should already have cleaned legacy p4.
        assert_eq!(legacy.get("p4", KEY_PASSWORD).unwrap(), None);
        // Re-inject stale legacy p4 to verify migrate_profiles also keeps newer vault value.
        legacy.set("p4", KEY_PASSWORD, "STALE_LEGACY_PW_4").unwrap();

        let report = store
            .migrate_profiles(&["p1".into(), "p2".into(), "p4".into()])
            .unwrap();
        assert_eq!(report.migrated, 3);
        assert_eq!(report.cleaned_legacy, 4);
        assert!(report.warnings.is_empty());

        // Migrated entries exist in vault and are deleted from legacy.
        assert_eq!(store.get("p1", KEY_PASSWORD).unwrap().as_deref(), Some("LEGACY_PW_1"));
        assert_eq!(store.get("p1", KEY_SECURITY_TOKEN).unwrap().as_deref(), Some("LEGACY_TOK_1"));
        assert_eq!(store.get("p2", KEY_PRIVATE_PASSPHRASE).unwrap().as_deref(), Some("LEGACY_PP_2"));
        assert_eq!(store.get("p4", KEY_PASSWORD).unwrap().as_deref(), Some("NEWER_VAULT_PW_4"));

        assert_eq!(legacy.get("p1", KEY_PASSWORD).unwrap(), None);
        assert_eq!(legacy.get("p1", KEY_SECURITY_TOKEN).unwrap(), None);
        assert_eq!(legacy.get("p2", KEY_PRIVATE_PASSPHRASE).unwrap(), None);
        assert_eq!(legacy.get("p4", KEY_PASSWORD).unwrap(), None);

        // Lazy migration on `get` for p3 also migrates and deletes legacy.
        assert_eq!(store.get("p3", KEY_PASSWORD).unwrap().as_deref(), Some("LEGACY_PW_3"));
        assert_eq!(legacy.get("p3", KEY_PASSWORD).unwrap(), None);
    }

    #[test]
    fn envelope_vault_refuses_overwrite_when_master_key_missing_and_preserves_legacy_on_error() {
        use std::sync::{atomic::Ordering, Arc};

        let dir = tempdir().unwrap();
        let path = dir.path().join("secrets.vault.json");
        let provider = Arc::new(MemoryKeyProvider::default());
        let store = EnvelopeVaultStore::new(&path, provider.clone(), None);
        store.set("p1", KEY_PASSWORD, "KEEP_ME_SAFE").unwrap();
        let before = std::fs::read(&path).unwrap();

        // New instance with missing master key must error without touching vault file.
        let empty_provider = Arc::new(MemoryKeyProvider::default());
        let broken = EnvelopeVaultStore::new(&path, empty_provider, None);
        assert!(broken.get("p1", KEY_PASSWORD).is_err());
        assert!(broken.set("p2", KEY_PASSWORD, "NEW_PW").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);

        // Failed migration must preserve legacy credentials.
        let dir2 = tempdir().unwrap();
        let path2 = dir2.path().join("secrets.vault.json");
        let failing_provider = Arc::new(MemoryKeyProvider::default());
        failing_provider.fail_store.store(true, Ordering::SeqCst);
        let legacy = Arc::new(MemoryStore::new());
        legacy.set("p1", KEY_PASSWORD, "MUST_NOT_BE_DELETED").unwrap();
        let store2 = EnvelopeVaultStore::new(&path2, failing_provider, Some(legacy.clone()));
        assert!(store2.migrate_profiles(&["p1".into()]).is_err());
        assert_eq!(
            legacy.get("p1", KEY_PASSWORD).unwrap().as_deref(),
            Some("MUST_NOT_BE_DELETED")
        );
    }
}
