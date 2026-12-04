use core_config::{Profile, ProfileStore, AUTH_PASSWORD, AUTH_PRIVATE_KEY};
use core_secret::{KEY_PASSWORD, KEY_PRIVATE_PASSPHRASE, KEY_SECURITY_TOKEN};
use core_session::{is_port_available, suggest_free_ports};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::state::AppState;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct SaveProfileRequest {
    pub profile: Profile,
    pub password: Option<String>,
    pub clear_password: bool,
    pub private_key_passphrase: Option<String>,
    pub clear_private_key_passphrase: bool,
    pub security_token: Option<String>,
    pub clear_security_token: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveProfileResponse {
    pub profile: Profile,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileDefaultsResponse {
    pub remote: Profile,
    pub local: Profile,
}

#[derive(Debug, Clone, Serialize)]
pub struct PortCheckResponse {
    pub host: String,
    pub port: u16,
    pub available: bool,
    pub suggested_ports: Vec<u16>,
}

pub(crate) fn save_profile_impl(
    state: &AppState,
    req: SaveProfileRequest,
) -> Result<SaveProfileResponse, String> {
    let mut profile = req.profile;
    profile.name = profile.name.trim().to_string();
    profile.ssh_host = profile.ssh_host.trim().to_string();
    profile.ssh_user = profile.ssh_user.trim().to_string();
    profile.private_key_path = profile.private_key_path.trim().to_string();
    profile.remote_host = profile.remote_host.trim().to_string();
    profile.local_host = profile.local_host.trim().to_string();
    profile.local_url_path = profile.local_url_path.trim().to_string();
    profile.health_check_url = profile.health_check_url.trim().to_string();
    profile.local_proxy = profile.local_proxy.normalized();
    profile.x11 = profile.x11.normalized();

    // Preserve existing secret flags when updating an existing profile.
    if !profile.id.is_empty() {
        if let Ok(existing) = state.profiles.get(&profile.id) {
            profile.has_password = existing.has_password;
            profile.has_private_key_passphrase = existing.has_private_key_passphrase;
            profile.has_security_token = existing.has_security_token;
        }
    }

    profile.validate().map_err(|e| e.to_string())?;
    let warnings = profile.warnings();

    // Persist once so a newly created profile receives a stable ID before storing secrets.
    let mut saved = state.profiles.save(profile).map_err(|e| e.to_string())?;
    let id = saved.id.clone();

    let mut flags_changed = false;

    if req.clear_password {
        state
            .secrets
            .delete(&id, KEY_PASSWORD)
            .map_err(|e| e.to_string())?;
        saved.has_password = false;
        flags_changed = true;
    } else if let Some(pw) = req.password.as_deref().filter(|s| !s.is_empty()) {
        state
            .secrets
            .set(&id, KEY_PASSWORD, pw)
            .map_err(|e| e.to_string())?;
        saved.has_password = true;
        flags_changed = true;
    }

    if req.clear_private_key_passphrase {
        state
            .secrets
            .delete(&id, KEY_PRIVATE_PASSPHRASE)
            .map_err(|e| e.to_string())?;
        saved.has_private_key_passphrase = false;
        flags_changed = true;
    } else if let Some(pp) = req
        .private_key_passphrase
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        state
            .secrets
            .set(&id, KEY_PRIVATE_PASSPHRASE, pp)
            .map_err(|e| e.to_string())?;
        saved.has_private_key_passphrase = true;
        flags_changed = true;
    }

    if req.clear_security_token {
        state
            .secrets
            .delete(&id, KEY_SECURITY_TOKEN)
            .map_err(|e| e.to_string())?;
        saved.has_security_token = false;
        flags_changed = true;
    } else if let Some(tok) = req.security_token.as_deref().filter(|s| !s.is_empty()) {
        state
            .secrets
            .set(&id, KEY_SECURITY_TOKEN, tok)
            .map_err(|e| e.to_string())?;
        saved.has_security_token = true;
        flags_changed = true;
    }

    if flags_changed {
        saved = state.profiles.save(saved).map_err(|e| e.to_string())?;
    }

    Ok(SaveProfileResponse {
        profile: saved,
        warnings,
    })
}

pub(crate) fn delete_profile_impl(state: &AppState, id_or_name: &str) -> Result<(), String> {
    let profile = state
        .profiles
        .get(id_or_name)
        .map_err(|e| e.to_string())?;
    state
        .profiles
        .delete(&profile.id)
        .map_err(|e| e.to_string())?;
    state
        .secrets
        .delete_profile_secrets(&profile.id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_profiles(state: State<'_, AppState>) -> Result<Vec<Profile>, String> {
    let store = state.profiles.clone();
    tokio::task::spawn_blocking(move || store.list().map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("list profiles task failed: {e}"))?
}

#[tauri::command]
pub async fn get_profile(
    state: State<'_, AppState>,
    id_or_name: String,
) -> Result<Profile, String> {
    let store = state.profiles.clone();
    tokio::task::spawn_blocking(move || store.get(&id_or_name).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("get profile task failed: {e}"))?
}

#[tauri::command]
pub async fn save_profile(
    state: State<'_, AppState>,
    request: SaveProfileRequest,
) -> Result<SaveProfileResponse, String> {
    let app_state = state.inner().clone();
    tokio::task::spawn_blocking(move || save_profile_impl(&app_state, request))
        .await
        .map_err(|e| format!("save profile task failed: {e}"))?
}

#[tauri::command]
pub fn delete_profile(state: State<'_, AppState>, id_or_name: String) -> Result<(), String> {
    delete_profile_impl(&state, &id_or_name)
}

#[tauri::command]
pub fn reorder_profiles(state: State<'_, AppState>, ids: Vec<String>) -> Result<(), String> {
    state.profiles.reorder(&ids).map_err(|e| e.to_string())
}

pub(crate) fn duplicate_profile_impl(
    state: &AppState,
    id_or_name: &str,
    new_name: Option<String>,
) -> Result<Profile, String> {
    let source = state.profiles.get(id_or_name).map_err(|e| e.to_string())?;
    let mut dup = state
        .profiles
        .duplicate(id_or_name)
        .map_err(|e| e.to_string())?;
    if let Some(name) = new_name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        dup.name = name;
    }

    let rollback = |dup_id: &str| {
        let _ = state.secrets.delete_profile_secrets(dup_id);
        let _ = state.profiles.delete(dup_id);
    };

    let copy_secret = |key: &str| -> Result<bool, String> {
        match state.secrets.get(&source.id, key) {
            Ok(Some(val)) => {
                state
                    .secrets
                    .set(&dup.id, key, &val)
                    .map_err(|e| e.to_string())?;
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    };

    let (has_password, has_passphrase) = if source.is_local() {
        (false, false)
    } else if source.auth_method == AUTH_PASSWORD {
        match copy_secret(KEY_PASSWORD) {
            Ok(copied) => (copied, false),
            Err(err) => {
                rollback(&dup.id);
                return Err(err);
            }
        }
    } else if source.auth_method == AUTH_PRIVATE_KEY {
        match copy_secret(KEY_PRIVATE_PASSPHRASE) {
            Ok(copied) => (false, copied),
            Err(err) => {
                rollback(&dup.id);
                return Err(err);
            }
        }
    } else {
        (false, false)
    };

    let has_token = match copy_secret(KEY_SECURITY_TOKEN) {
        Ok(copied) => copied,
        Err(err) => {
            rollback(&dup.id);
            return Err(err);
        }
    };

    dup.has_password = has_password;
    dup.has_private_key_passphrase = has_passphrase;
    dup.has_security_token = has_token;

    let dup_id = dup.id.clone();
    match state.profiles.save(dup) {
        Ok(saved) => Ok(saved),
        Err(err) => {
            rollback(&dup_id);
            Err(err.to_string())
        }
    }
}

#[tauri::command]
pub fn duplicate_profile(
    state: State<'_, AppState>,
    id_or_name: String,
    new_name: Option<String>,
) -> Result<Profile, String> {
    duplicate_profile_impl(&state, &id_or_name, new_name)
}

#[tauri::command]
pub fn profile_defaults() -> ProfileDefaultsResponse {
    ProfileDefaultsResponse {
        remote: Profile::remote_defaults(),
        local: Profile::local_defaults(),
    }
}

#[tauri::command]
pub fn check_local_port(host: String, port: u16, suggest_count: Option<usize>) -> PortCheckResponse {
    let available = is_port_available(&host, port);
    let suggested_ports = if available {
        Vec::new()
    } else {
        suggest_free_ports(&host, port, suggest_count.unwrap_or(5))
    };
    PortCheckResponse {
        host,
        port,
        available,
        suggested_ports,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use core_secret::MemoryStore;
    use tempfile::tempdir;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::new_custom(
            dir.path().to_path_buf(),
            dir.path().join("profiles.json"),
            dir.path().join("settings.json"),
            dir.path().join("sftp-cache"),
            Arc::new(MemoryStore::new()),
        );
        (dir, state)
    }

    #[test]
    fn saved_secret_is_never_written_to_profile_json_and_cleaned_on_delete() {
        let (_dir, state) = test_state();
        let mut p = Profile::remote_defaults();
        p.name = "Example Server".into();
        p.ssh_host = "example.com".into();
        p.ssh_user = "user".into();

        let resp = save_profile_impl(
            &state,
            SaveProfileRequest {
                profile: p,
                password: Some("SUPER_SECRET_DUMMY".into()),
                ..Default::default()
            },
        )
        .unwrap();

        assert!(resp.profile.has_password);
        let id = resp.profile.id.clone();

        // Profile JSON on disk must not contain plaintext password.
        let disk_json = std::fs::read_to_string(&state.profiles.path).unwrap();
        assert!(!disk_json.contains("SUPER_SECRET_DUMMY"));

        // SecretStore holds the password under the profile ID.
        assert_eq!(
            state.secrets.get(&id, KEY_PASSWORD).unwrap().as_deref(),
            Some("SUPER_SECRET_DUMMY")
        );

        // Editing profile without providing a new password preserves `has_password`.
        let mut updated = resp.profile.clone();
        updated.name = "Example Server Renamed".into();
        let resp2 = save_profile_impl(
            &state,
            SaveProfileRequest {
                profile: updated,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(resp2.profile.has_password);

        // Clearing password removes it from SecretStore and clears flag.
        let resp3 = save_profile_impl(
            &state,
            SaveProfileRequest {
                profile: resp2.profile,
                clear_password: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!resp3.profile.has_password);
        assert_eq!(state.secrets.get(&id, KEY_PASSWORD).unwrap(), None);

        // Set again then delete profile -> secret must be removed too.
        save_profile_impl(
            &state,
            SaveProfileRequest {
                profile: resp3.profile,
                security_token: Some("TOKEN_DUMMY".into()),
                ..Default::default()
            },
        )
        .unwrap();
        delete_profile_impl(&state, &id).unwrap();
        assert_eq!(state.secrets.get(&id, KEY_SECURITY_TOKEN).unwrap(), None);
    }

    #[test]
    fn duplicate_profile_syncs_secret_flags_and_isolates_password_updates() {
        let (_dir, state) = test_state();
        let mut p = Profile::remote_defaults();
        p.name = "  Primary Server  ".into();
        p.ssh_host = "  example.com  ".into();
        p.ssh_user = "  user  ".into();

        let source = save_profile_impl(
            &state,
            SaveProfileRequest {
                profile: p,
                password: Some("ORIG_PW_DUMMY".into()),
                security_token: Some("ORIG_TOK_DUMMY".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .profile;

        assert_eq!(source.name, "Primary Server");
        assert_eq!(source.ssh_host, "example.com");
        assert_eq!(source.ssh_user, "user");

        let dup = duplicate_profile_impl(&state, &source.id, Some("  Copied Server  ".into()))
            .unwrap();
        assert_ne!(dup.id, source.id);
        assert_eq!(dup.name, "Copied Server");
        assert!(dup.has_password);
        assert!(dup.has_security_token);
        assert!(!dup.has_private_key_passphrase);

        // Reload from disk to confirm flags were persisted.
        let reloaded_dup = state.profiles.get(&dup.id).unwrap();
        assert!(reloaded_dup.has_password);
        assert!(reloaded_dup.has_security_token);
        assert_eq!(
            state.secrets.get(&dup.id, KEY_PASSWORD).unwrap().as_deref(),
            Some("ORIG_PW_DUMMY")
        );
        assert_eq!(
            state
                .secrets
                .get(&dup.id, KEY_SECURITY_TOKEN)
                .unwrap()
                .as_deref(),
            Some("ORIG_TOK_DUMMY")
        );

        // Changing the duplicated profile's password must not affect the source profile.
        save_profile_impl(
            &state,
            SaveProfileRequest {
                profile: reloaded_dup,
                password: Some("NEW_DUP_PW_DUMMY".into()),
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(
            state.secrets.get(&dup.id, KEY_PASSWORD).unwrap().as_deref(),
            Some("NEW_DUP_PW_DUMMY")
        );
        assert_eq!(
            state
                .secrets
                .get(&source.id, KEY_PASSWORD)
                .unwrap()
                .as_deref(),
            Some("ORIG_PW_DUMMY")
        );
    }

    #[test]
    fn duplicate_profile_rolls_back_when_secret_copy_fails() {
        use core_secret::{SecretError, SecretStore};
        use std::sync::atomic::{AtomicBool, Ordering};

        struct FailOnWriteStore {
            inner: MemoryStore,
            fail_writes: AtomicBool,
        }

        impl SecretStore for FailOnWriteStore {
            fn set(&self, profile_id: &str, key: &str, value: &str) -> Result<(), SecretError> {
                if self.fail_writes.load(Ordering::SeqCst) {
                    return Err(SecretError::Backend("simulated keyring failure".into()));
                }
                self.inner.set(profile_id, key, value)
            }
            fn get(&self, profile_id: &str, key: &str) -> Result<Option<String>, SecretError> {
                self.inner.get(profile_id, key)
            }
            fn delete(&self, profile_id: &str, key: &str) -> Result<(), SecretError> {
                self.inner.delete(profile_id, key)
            }
        }

        let dir = tempdir().unwrap();
        let store = Arc::new(FailOnWriteStore {
            inner: MemoryStore::new(),
            fail_writes: AtomicBool::new(false),
        });
        let state = AppState::new_custom(
            dir.path().to_path_buf(),
            dir.path().join("profiles.json"),
            dir.path().join("settings.json"),
            dir.path().join("sftp-cache"),
            store.clone(),
        );

        let mut p = Profile::remote_defaults();
        p.name = "Source".into();
        p.ssh_host = "example.com".into();
        p.ssh_user = "user".into();
        let source = save_profile_impl(
            &state,
            SaveProfileRequest {
                profile: p,
                password: Some("ORIG_PW_DUMMY".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .profile;

        store.fail_writes.store(true, Ordering::SeqCst);
        let err = duplicate_profile_impl(&state, &source.id, None).unwrap_err();
        assert!(err.contains("simulated keyring failure"));

        // Rollback must remove the half-created duplicate while preserving source.
        let list = state.profiles.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, source.id);
        assert_eq!(
            state
                .secrets
                .get(&source.id, KEY_PASSWORD)
                .unwrap()
                .as_deref(),
            Some("ORIG_PW_DUMMY")
        );
    }
}
