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
    profile.group = profile.group.trim().to_string();
    profile.ssh_host = profile.ssh_host.trim().to_string();
    profile.ssh_user = profile.ssh_user.trim().to_string();
    profile.private_key_path = profile.private_key_path.trim().to_string();
    profile.remote_host = profile.remote_host.trim().to_string();
    profile.local_host = profile.local_host.trim().to_string();
    profile.local_url_path = profile.local_url_path.trim().to_string();
    profile.health_check_url = profile.health_check_url.trim().to_string();
    profile.local_proxy = profile.local_proxy.normalized();
    profile.x11 = profile.x11.normalized();

    let existing = (!profile.id.is_empty())
        .then(|| state.profiles.get(&profile.id).ok())
        .flatten()
        .filter(|old| old.id == profile.id);
    let is_new = existing.is_none();
    let unchanged_ssh = existing.as_ref().is_some_and(|old| {
        old.effective_kind() == profile.effective_kind()
            && old.ssh_host.eq_ignore_ascii_case(&profile.ssh_host)
            && old.ssh_port == profile.ssh_port
            && old.ssh_user == profile.ssh_user
            && old.auth_method == profile.auth_method
    });
    let unchanged_security_target = existing.as_ref().is_some_and(|old| {
        old.effective_kind() == profile.effective_kind()
            && if profile.is_local() {
                old.local_host.eq_ignore_ascii_case(&profile.local_host)
                    && old.local_port == profile.local_port
            } else {
                unchanged_ssh && old.remote_host.eq_ignore_ascii_case(&profile.remote_host)
                    && old.remote_port == profile.remote_port
            }
    });
    profile.has_password = existing.as_ref().is_some_and(|old| unchanged_ssh && old.has_password);
    profile.has_private_key_passphrase = existing.as_ref().is_some_and(|old| {
        unchanged_ssh && old.private_key_path == profile.private_key_path && old.has_private_key_passphrase
    });
    profile.has_security_token = existing.as_ref().is_some_and(|old| {
        unchanged_security_target && old.has_security_token
    });
    if is_new {
        profile.id = core_config::new_id();
    }
    profile.validate().map_err(|e| e.to_string())?;
    let warnings = profile.warnings();

    // New profiles become visible only after all requested credential writes
    // succeed. Edits changing endpoints first persist disabled old flags so
    // the old secret can never be sent to the replacement endpoint.
    let mut saved = if is_new {
        profile
    } else {
        state.profiles.save(profile).map_err(|e| e.to_string())?
    };
    let id = saved.id.clone();

    let result = (|| {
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

        if flags_changed || is_new {
            saved = state.profiles.save(saved).map_err(|e| e.to_string())?;
        }

        Ok::<_, String>(SaveProfileResponse {
            profile: saved,
            warnings,
        })
    })();
    if is_new && result.is_err() {
        let _ = state.secrets.delete_profile_secrets(&id);
    }
    result
}

pub(crate) fn delete_profile_impl(state: &AppState, id_or_name: &str) -> Result<(), String> {
    let profile = state
        .profiles
        .get(id_or_name)
        .map_err(|e| e.to_string())?;
    state
        .secrets
        .delete_profile_secrets(&profile.id)
        .map_err(|e| e.to_string())?;
    state
        .profiles
        .delete(&profile.id)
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
    // Existing IDs are also the launcher connection gates. Hold this gate
    // across the complete endpoint/credential change, including vault writes.
    let edit_gate = if request.profile.id.is_empty() {
        None
    } else {
        Some(state.sessions.lock_for_profile_connection(&request.profile.id).await?)
    };
    let app_state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _edit_gate = edit_gate;
        save_profile_impl(&app_state, request)
    })
        .await
        .map_err(|e| format!("save profile task failed: {e}"))?
}

#[tauri::command]
pub async fn delete_profile(state: State<'_, AppState>, id_or_name: String) -> Result<(), String> {
    let profile = state.profiles.get(&id_or_name).map_err(|err| err.to_string())?;
    let teardown_gate = super::sessions::prepare_profile_removal(&state, &profile.id).await?;
    state.terminals.close_profile(&profile.id).await;
    state.sftp.disconnect_profile(&profile.id).await;
    let app_state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _guard = teardown_gate;
        delete_profile_impl(&app_state, &profile.id)
    })
    .await
    .map_err(|err| format!("delete profile task failed: {err}"))?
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
    } else if source.auth_method == AUTH_PASSWORD && source.has_password {
        match copy_secret(KEY_PASSWORD) {
            Ok(copied) => (copied, false),
            Err(err) => {
                rollback(&dup.id);
                return Err(err);
            }
        }
    } else if source.auth_method == AUTH_PRIVATE_KEY && source.has_private_key_passphrase {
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

    let has_token = match if source.has_security_token {
        copy_secret(KEY_SECURITY_TOKEN)
    } else {
        Ok(false)
    } {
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
pub async fn duplicate_profile(
    state: State<'_, AppState>,
    id_or_name: String,
    new_name: Option<String>,
) -> Result<Profile, String> {
    let source = state.profiles.get(&id_or_name).map_err(|err| err.to_string())?;
    let source_gate = state.sessions.lock_for_profile_connection(&source.id).await?;
    let app_state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _source_gate = source_gate;
        duplicate_profile_impl(&app_state, &source.id, new_name)
    }).await.map_err(|err| format!("duplicate profile task failed: {err}"))?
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SshConfigCandidate {
    pub name: String,
    pub ssh_host: String,
    pub ssh_port: u16,
    pub ssh_user: String,
    pub auth_method: String,
    pub private_key_path: String,
    #[serde(default)]
    pub already_exists: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SshConfigCandidatesResponse {
    pub path: String,
    pub exists: bool,
    pub candidates: Vec<SshConfigCandidate>,
}

fn default_ssh_config_path() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| std::path::PathBuf::from(home).join(".ssh").join("config"))
}

fn expand_ssh_config_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            let home_path = std::path::PathBuf::from(home);
            let joined = if trimmed == "~" {
                home_path
            } else {
                home_path.join(&trimmed[2..])
            };
            return joined.to_string_lossy().into_owned();
        }
    }
    trimmed.to_string()
}

pub(crate) fn parse_ssh_config_str(content: &str) -> Vec<SshConfigCandidate> {
    #[derive(Default, Clone)]
    struct Block {
        aliases: Vec<String>,
        is_wildcard_all: bool,
        hostname: Option<String>,
        user: Option<String>,
        port: Option<u16>,
        identity_file: Option<String>,
    }

    let mut blocks: Vec<Block> = Vec::new();
    let mut current: Option<Block> = None;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Strip inline comments only outside quotes.
        let mut clean = String::with_capacity(trimmed.len());
        let mut in_quotes = false;
        for ch in trimmed.chars() {
            if ch == '"' {
                in_quotes = !in_quotes;
            } else if ch == '#' && !in_quotes {
                break;
            }
            clean.push(ch);
        }
        let line = clean.trim();
        if line.is_empty() {
            continue;
        }

        let (key, val) = if let Some(idx) = line.find(|c: char| c.is_ascii_whitespace() || c == '=') {
            let k = &line[..idx];
            let rest = line[idx..].trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '=');
            (k.to_ascii_lowercase(), rest.trim())
        } else {
            continue;
        };
        if val.is_empty() {
            continue;
        }

        if key == "host" {
            if let Some(prev) = current.take() {
                blocks.push(prev);
            }
            let tokens: Vec<String> = val.split_whitespace().map(|s| s.to_string()).collect();
            let is_wildcard_all = tokens.iter().any(|t| t == "*");
            let concrete: Vec<String> = tokens
                .into_iter()
                .filter(|t| !t.contains('*') && !t.contains('?') && !t.starts_with('!'))
                .collect();
            current = Some(Block {
                aliases: concrete,
                is_wildcard_all,
                ..Block::default()
            });
            continue;
        }
        if key == "match" {
            if let Some(prev) = current.take() {
                blocks.push(prev);
            }
            current = None;
            continue;
        }

        let Some(block) = current.as_mut() else {
            continue;
        };
        let unquoted = val.trim_matches('"').trim_matches('\'');
        match key.as_str() {
            "hostname" if block.hostname.is_none() => {
                block.hostname = Some(unquoted.to_string());
            }
            "user" if block.user.is_none() => {
                block.user = Some(unquoted.to_string());
            }
            "port" if block.port.is_none() => {
                if let Ok(p) = unquoted.parse::<u16>() {
                    if p > 0 {
                        block.port = Some(p);
                    }
                }
            }
            "identityfile" if block.identity_file.is_none() => {
                block.identity_file = Some(expand_ssh_config_path(unquoted));
            }
            _ => {}
        }
    }
    if let Some(prev) = current {
        blocks.push(prev);
    }

    let mut default_user: Option<String> = None;
    let mut default_port: Option<u16> = None;
    let mut default_key: Option<String> = None;
    for block in &blocks {
        if block.is_wildcard_all {
            if default_user.is_none() {
                default_user = block.user.clone();
            }
            if default_port.is_none() {
                default_port = block.port;
            }
            if default_key.is_none() {
                default_key = block.identity_file.clone();
            }
        }
    }

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for block in blocks {
        for alias in block.aliases {
            if !seen.insert(alias.clone()) {
                continue;
            }
            let ssh_host = block.hostname.clone().unwrap_or_else(|| alias.clone());
            let ssh_port = block.port.or(default_port).unwrap_or(22);
            let ssh_user = block.user.clone().or_else(|| default_user.clone()).unwrap_or_default();
            let private_key_path = block
                .identity_file
                .clone()
                .or_else(|| default_key.clone())
                .unwrap_or_default();
            let auth_method = if private_key_path.is_empty() {
                AUTH_PASSWORD.to_string()
            } else {
                AUTH_PRIVATE_KEY.to_string()
            };
            out.push(SshConfigCandidate {
                name: alias,
                ssh_host,
                ssh_port,
                ssh_user,
                auth_method,
                private_key_path,
                already_exists: false,
            });
        }
    }
    out
}

#[tauri::command]
pub fn list_ssh_config_candidates(
    state: State<'_, AppState>,
) -> Result<SshConfigCandidatesResponse, String> {
    let Some(path) = default_ssh_config_path() else {
        return Ok(SshConfigCandidatesResponse {
            path: String::new(),
            exists: false,
            candidates: Vec::new(),
        });
    };
    let path_str = path.to_string_lossy().into_owned();
    let raw = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(SshConfigCandidatesResponse {
                path: path_str,
                exists: false,
                candidates: Vec::new(),
            });
        }
        Err(err) => return Err(format!("failed to read {}: {err}", path_str)),
    };

    let existing = state.profiles.list().unwrap_or_default();
    let mut candidates = parse_ssh_config_str(&raw);
    for cand in &mut candidates {
        cand.already_exists = existing.iter().any(|p| {
            p.name.eq_ignore_ascii_case(&cand.name)
                || (!p.ssh_host.is_empty()
                    && p.ssh_host.eq_ignore_ascii_case(&cand.ssh_host)
                    && p.ssh_port == cand.ssh_port
                    && (cand.ssh_user.is_empty() || p.ssh_user == cand.ssh_user))
        });
    }
    Ok(SshConfigCandidatesResponse {
        path: path_str,
        exists: true,
        candidates,
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportSshConfigRequest {
    pub candidates: Vec<SshConfigCandidate>,
    #[serde(default)]
    pub group: String,
}

#[tauri::command]
pub fn import_ssh_config_candidates(
    state: State<'_, AppState>,
    request: ImportSshConfigRequest,
) -> Result<Vec<Profile>, String> {
    let mut created = Vec::new();
    let group = request.group.trim().to_string();
    for cand in request.candidates {
        let mut profile = Profile::remote_defaults();
        profile.name = cand.name.trim().to_string();
        profile.group = group.clone();
        profile.ssh_host = cand.ssh_host.trim().to_string();
        profile.ssh_port = if cand.ssh_port == 0 { 22 } else { cand.ssh_port };
        profile.ssh_user = if cand.ssh_user.trim().is_empty() {
            "user".to_string()
        } else {
            cand.ssh_user.trim().to_string()
        };
        if !cand.private_key_path.trim().is_empty() {
            profile.auth_method = AUTH_PRIVATE_KEY.to_string();
            profile.private_key_path = cand.private_key_path.trim().to_string();
        } else {
            profile.auth_method = AUTH_PASSWORD.to_string();
        }
        if profile.name.is_empty() || profile.ssh_host.is_empty() {
            continue;
        }
        let saved = state.profiles.save(profile).map_err(|e| e.to_string())?;
        created.push(saved);
    }
    Ok(created)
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
    fn editing_a_profiles_endpoint_does_not_reuse_detached_credentials() {
        let (_dir, state) = test_state();
        let mut profile = Profile::remote_defaults();
        profile.name = "Example".into();
        profile.ssh_host = "example.com".into();
        profile.ssh_user = "user".into();
        let mut profile = save_profile_impl(&state, SaveProfileRequest {
            profile, password: Some("password".into()), security_token: Some("token".into()),
            ..Default::default()
        }).unwrap().profile;
        profile.ssh_host = "example.org".into();
        let updated = save_profile_impl(&state, SaveProfileRequest { profile, ..Default::default() })
            .unwrap().profile;
        assert!(!updated.has_password);
        assert!(!updated.has_security_token);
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
        let mut new_profile = Profile::remote_defaults();
        new_profile.name = "New profile".into();
        new_profile.ssh_host = "example.com".into();
        new_profile.ssh_user = "user".into();
        assert!(save_profile_impl(
            &state,
            SaveProfileRequest {
                profile: new_profile,
                password: Some("password".into()),
                ..Default::default()
            },
        ).is_err());
        assert_eq!(state.profiles.list().unwrap().len(), 1);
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

    #[test]
    fn parse_ssh_config_extracts_concrete_hosts_with_wildcard_defaults() {
        let raw = r#"
# Global defaults
Host *
    User default-user
    Port 2200

Host hpc-login gpu-node
    HostName example.com
    User user
    Port 2222
    IdentityFile /home/user/.ssh/id_ed25519

Host *.internal !excluded
    HostName ignored.example.com

Host fallback-host
    HostName fallback.example.com
"#;
        let parsed = parse_ssh_config_str(raw);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].name, "hpc-login");
        assert_eq!(parsed[0].ssh_host, "example.com");
        assert_eq!(parsed[0].ssh_user, "user");
        assert_eq!(parsed[0].ssh_port, 2222);
        assert_eq!(parsed[0].auth_method, AUTH_PRIVATE_KEY);
        assert_eq!(parsed[0].private_key_path, "/home/user/.ssh/id_ed25519");

        assert_eq!(parsed[1].name, "gpu-node");
        assert_eq!(parsed[1].ssh_host, "example.com");

        assert_eq!(parsed[2].name, "fallback-host");
        assert_eq!(parsed[2].ssh_host, "fallback.example.com");
        assert_eq!(parsed[2].ssh_user, "default-user");
        assert_eq!(parsed[2].ssh_port, 2200);
        assert_eq!(parsed[2].auth_method, AUTH_PASSWORD);
    }
}
