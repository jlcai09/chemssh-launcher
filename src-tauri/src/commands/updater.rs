use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State};

use crate::commands::APP_VERSION;
use crate::state::AppState;

const LATEST_RELEASE_URL: &str = "https://github.com/jlcai09/chemssh-launcher/releases/latest";

#[tauri::command]
pub fn open_launcher_release() -> Result<(), String> {
    super::backend::open_with_system_association(LATEST_RELEASE_URL.as_ref())
}

/// Download sources in priority order: official GitHub first, then China mirror prefixes.
const SOURCE_PREFIXES: &[&str] = &[
    "",
    "https://gh-proxy.com",
    "https://ghproxy.net",
    "https://github.akams.cn",
];

#[derive(Debug, Clone, Deserialize)]
struct ReleaseManifest {
    version: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    windows_x64: Option<ManifestAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestAsset {
    #[allow(dead_code)]
    #[serde(default)]
    filename: String,
    url: String,
    sha256: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LauncherUpdateCheck {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub notes: String,
    pub published_at: String,
    pub download_url: String,
    pub sha256: String,
    pub size: u64,
    pub source: String,
    pub can_self_update: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct UpdateProgress {
    pub phase: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub source: String,
    pub message: String,
    pub error: String,
}

#[derive(Default)]
struct UpdaterInner {
    preferred_prefix: Option<String>,
    active_download_path: Option<PathBuf>,
    progress: UpdateProgress,
    prepared: Option<PreparedUpdate>,
}

struct PreparedUpdate {
    path: PathBuf,
    sha256: String,
}

#[derive(Debug, Serialize)]
pub struct DownloadResult {
    cached: bool,
}

#[derive(Default)]
pub struct UpdaterManager {
    inner: Mutex<UpdaterInner>,
    operation: tokio::sync::Mutex<()>,
}

impl UpdaterManager {
    fn mark_ready(&self, update: PreparedUpdate, cached: bool) -> DownloadResult {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.prepared = Some(update);
        inner.active_download_path = None;
        inner.progress.phase = "ready".into();
        inner.progress.percent = 100;
        inner.progress.message = "verified".into();
        DownloadResult { cached }
    }

    pub fn snapshot(&self) -> UpdateProgress {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut progress = guard.progress.clone();
        if progress.phase == "downloading" {
            if let Some(path) = guard.active_download_path.as_ref() {
                if let Ok(meta) = fs::metadata(path) {
                    progress.downloaded_bytes = meta.len();
                    if progress.total_bytes > 0 {
                        let pct = ((progress.downloaded_bytes as f64 / progress.total_bytes as f64)
                            * 100.0)
                            .clamp(0.0, 99.0) as u8;
                        progress.percent = pct;
                    }
                }
            }
        }
        progress
    }

    fn set_preferred_prefix(&self, prefix: String) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.preferred_prefix = Some(prefix);
    }

    fn ordered_prefixes(&self) -> Vec<String> {
        let preferred = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .preferred_prefix
            .clone();
        let mut out = Vec::with_capacity(SOURCE_PREFIXES.len());
        if let Some(pref) = preferred {
            out.push(pref);
        }
        for &p in SOURCE_PREFIXES {
            if !out.iter().any(|existing| existing == p) {
                out.push(p.to_string());
            }
        }
        out
    }

    fn set_progress(&self, progress: UpdateProgress, download_path: Option<PathBuf>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.progress = progress;
        guard.active_download_path = download_path;
    }
}

pub(crate) fn apply_proxy_prefix(url: &str, prefix: &str) -> String {
    let p = prefix.trim().trim_end_matches('/');
    if p.is_empty() {
        url.to_string()
    } else {
        format!("{p}/{url}")
    }
}

pub(crate) fn source_label(prefix: &str) -> String {
    let p = prefix.trim();
    if p.is_empty() {
        return "official".to_string();
    }
    url::Url::parse(p)
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_string()))
        .unwrap_or_else(|| p.to_string())
}

pub(crate) fn compare_versions(a: &str, b: &str) -> Ordering {
    let parse = |raw: &str| -> Vec<u64> {
        let core = raw
            .trim()
            .trim_start_matches(['v', 'V'])
            .split(['-', '+'])
            .next()
            .unwrap_or("");
        core.split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let va = parse(a);
    let vb = parse(b);
    let len = va.len().max(vb.len());
    for i in 0..len {
        let na = *va.get(i).unwrap_or(&0);
        let nb = *vb.get(i).unwrap_or(&0);
        match na.cmp(&nb) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    Ordering::Equal
}

pub(crate) fn is_valid_sha256(value: &str) -> bool {
    let s = value.trim();
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn compute_file_sha256(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file =
        fs::File::open(path).map_err(|e| format!("failed to open downloaded file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("failed to read downloaded file: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn build_curl_args(base_args: &[String], use_proxy: bool) -> Vec<String> {
    let mut args = Vec::with_capacity(base_args.len() + 2);
    if !use_proxy {
        args.push("--noproxy".into());
        args.push("*".into());
    }
    args.extend_from_slice(base_args);
    args
}

async fn run_curl(args: &[String], timeout_dur: Duration) -> Result<Vec<u8>, String> {
    let mut cmd = tokio::process::Command::new("curl");
    cmd.args(args).kill_on_drop(true);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = tokio::time::timeout(timeout_dur, cmd.output())
        .await
        .map_err(|_| format!("curl timed out after {}s", timeout_dur.as_secs()))?
        .map_err(|e| format!("failed to run curl: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "curl exited with {}: {}",
            output.status.code().unwrap_or(-1),
            if stderr.is_empty() {
                "request failed".to_string()
            } else {
                stderr
            }
        ));
    }
    Ok(output.stdout)
}

enum ManifestFetchOutcome {
    Found {
        manifest: ReleaseManifest,
        prefix: String,
    },
    NotFound {
        prefix: String,
    },
}

async fn check_manifest_direct_then_proxy<F, Fut>(
    manifest_url: &str,
    mut fetch: F,
) -> Result<ManifestFetchOutcome, String>
where
    F: FnMut(String, bool, usize) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, String>>,
{
    let mut direct_err = String::new();
    let mut proxy_err = String::new();

    for use_proxy in [false, true] {
        let mut last_err = String::new();
        for (idx, &prefix) in SOURCE_PREFIXES.iter().enumerate() {
            let url = apply_proxy_prefix(manifest_url, prefix);
            match fetch(url, use_proxy, idx).await {
                Ok(bytes) => match serde_json::from_slice::<ReleaseManifest>(&bytes) {
                    Ok(manifest) if !manifest.version.trim().is_empty() => {
                        return Ok(ManifestFetchOutcome::Found {
                            manifest,
                            prefix: prefix.to_string(),
                        });
                    }
                    Ok(_) => {
                        last_err = "manifest missing version field".into();
                    }
                    Err(e) => {
                        last_err = format!("invalid manifest JSON: {e}");
                    }
                },
                Err(err) => {
                    // HTTP 404 means the server is reachable, but the latest GitHub Release
                    // does not publish `launcher-latest.json` yet (e.g. only legacy 0.3.x releases exist).
                    if err.contains("404") {
                        return Ok(ManifestFetchOutcome::NotFound {
                            prefix: prefix.to_string(),
                        });
                    }
                    last_err = err;
                }
            }
        }
        if use_proxy {
            proxy_err = last_err;
        } else {
            direct_err = last_err;
        }
    }

    Err(format!(
        "failed to check launcher updates from all sources (direct: {direct_err}; proxy: {proxy_err})"
    ))
}

#[tauri::command]
pub async fn check_launcher_update(
    state: State<'_, AppState>,
) -> Result<LauncherUpdateCheck, String> {
    let manifest_url = format!("{LATEST_RELEASE_URL}/download/launcher-latest.json");
    let outcome = check_manifest_direct_then_proxy(&manifest_url, |url, use_proxy, idx| async move {
        // Official GitHub gets a short 2.5s connect timeout so users behind
        // slow/blocked networks fall back to China mirrors quickly.
        let (connect_timeout, max_time, exec_timeout) = if idx == 0 {
            ("2.5", "5", Duration::from_secs(7))
        } else {
            ("5", "10", Duration::from_secs(12))
        };
        let base_args = vec![
            "-fsSL".into(),
            "--connect-timeout".into(),
            connect_timeout.into(),
            "--max-time".into(),
            max_time.into(),
            url,
        ];
        let args = build_curl_args(&base_args, use_proxy);
        run_curl(&args, exec_timeout).await
    })
    .await?;

    let (manifest, winning_prefix) = match outcome {
        ManifestFetchOutcome::NotFound { prefix } => {
            state.updater.set_preferred_prefix(prefix.clone());
            let current = APP_VERSION.to_string();
            return Ok(LauncherUpdateCheck {
                current_version: current.clone(),
                latest_version: current,
                update_available: false,
                notes: String::new(),
                published_at: String::new(),
                download_url: String::new(),
                sha256: String::new(),
                size: 0,
                source: source_label(&prefix),
                can_self_update: false,
            });
        }
        ManifestFetchOutcome::Found { manifest, prefix } => (manifest, prefix),
    };

    state.updater.set_preferred_prefix(winning_prefix.clone());
    let current = APP_VERSION.to_string();
    let latest = manifest
        .version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let update_available = compare_versions(&latest, &current) == Ordering::Greater;
    let (download_url, sha256, size, has_win_asset) = match manifest.windows_x64 {
        Some(asset) => (asset.url, asset.sha256, asset.size, true),
        None => (String::new(), String::new(), 0, false),
    };

    Ok(LauncherUpdateCheck {
        current_version: current,
        latest_version: latest,
        update_available,
        notes: manifest.notes,
        published_at: manifest.published_at,
        download_url,
        sha256,
        size,
        source: source_label(&winning_prefix),
        can_self_update: cfg!(target_os = "windows") && has_win_asset,
    })
}

#[tauri::command]
pub fn get_launcher_update_progress(state: State<'_, AppState>) -> UpdateProgress {
    state.updater.snapshot()
}

#[tauri::command]
pub async fn download_launcher_update(
    state: State<'_, AppState>,
    download_url: String,
    sha256: String,
    total_size: Option<u64>,
) -> Result<DownloadResult, String> {
    if !cfg!(target_os = "windows") {
        return Err("in-place portable self-update is currently supported on Windows".into());
    }
    let updater = &state.updater;
    let _operation = updater
        .operation
        .try_lock()
        .map_err(|_| "update already in progress")?;
    if updater.snapshot().phase == "installing" {
        return Err("update already installing".into());
    }
    updater
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .prepared = None;
    let cache_dir = state.config_dir.join("update-cache");
    let result = download_verified(
        updater,
        &cache_dir,
        download_url,
        sha256,
        total_size,
        fetch_update,
    )
    .await;
    if let Err(error) = &result {
        updater.set_progress(
            UpdateProgress {
                phase: "error".into(),
                error: error.clone(),
                ..Default::default()
            },
            None,
        );
    }
    result
}

async fn fetch_update(candidate_url: String, path: PathBuf, use_proxy: bool) -> Result<(), String> {
    let base_args = vec![
        "-fsSL".into(),
        "--connect-timeout".into(),
        "8".into(),
        "--speed-time".into(),
        "12".into(),
        "--speed-limit".into(),
        "1024".into(),
        "-o".into(),
        path.to_string_lossy().to_string(),
        candidate_url,
    ];
    let args = build_curl_args(&base_args, use_proxy);
    run_curl(&args, Duration::from_secs(600)).await.map(|_| ())
}

async fn download_verified<F: std::future::Future<Output = Result<(), String>>>(
    updater: &UpdaterManager,
    cache_dir: &Path,
    download_url: String,
    sha256: String,
    total_size: Option<u64>,
    mut fetch: impl FnMut(String, PathBuf, bool) -> F,
) -> Result<DownloadResult, String> {
    let trimmed_url = download_url.trim().to_string();
    if trimmed_url.is_empty()
        || (!trimmed_url.starts_with("https://") && !trimmed_url.starts_with("http://"))
    {
        return Err("invalid update download URL".into());
    }
    let expected_sha = sha256.trim().to_ascii_lowercase();
    if !is_valid_sha256(&expected_sha) {
        return Err("invalid update SHA-256 checksum".into());
    }

    // A single cache slot survives restarts. Only a verified replacement can evict it.
    let cache_path = cache_dir.join("launcher.bin");
    let total = total_size.unwrap_or(0);
    if let Ok(meta) = fs::metadata(&cache_path) {
        if meta.is_file() && (total == 0 || meta.len() == total) {
            updater.set_progress(
                UpdateProgress {
                    phase: "verifying".into(),
                    source: "cache".into(),
                    downloaded_bytes: meta.len(),
                    total_bytes: meta.len(),
                    ..Default::default()
                },
                None,
            );
            let path = cache_path.clone();
            let hash = tokio::task::spawn_blocking(move || compute_file_sha256(&path))
                .await
                .map_err(|e| format!("checksum task failed: {e}"))??;
            if hash == expected_sha {
                return Ok(updater.mark_ready(
                    PreparedUpdate {
                        path: cache_path,
                        sha256: expected_sha,
                    },
                    true,
                ));
            }
        }
    }
    fs::create_dir_all(cache_dir).map_err(|e| format!("cannot create update cache: {e}"))?;
    let tmp = tempfile::Builder::new()
        .prefix(".chemssh-update-")
        .suffix(".tmp")
        .tempfile_in(cache_dir)
        .map_err(|e| format!("cannot write to update cache: {e}"))?
        .into_temp_path();
    let tmp_path = tmp.to_path_buf();
    let prefixes = updater.ordered_prefixes();
    let mut direct_err = String::new();
    let mut proxy_err = String::new();

    for use_proxy in [false, true] {
        let mut last_err = String::new();
        for prefix in &prefixes {
            let source = source_label(prefix);
            let display_source = if use_proxy {
                format!("{source} (proxy)")
            } else {
                source.clone()
            };
            let candidate_url = apply_proxy_prefix(&trimmed_url, prefix);
            updater.set_progress(
                UpdateProgress {
                    phase: "downloading".into(),
                    downloaded_bytes: 0,
                    total_bytes: total,
                    percent: 0,
                    source: display_source.clone(),
                    message: format!("downloading from {display_source}"),
                    error: String::new(),
                },
                Some(tmp_path.clone()),
            );

            match fetch(candidate_url, tmp_path.clone(), use_proxy).await {
                Ok(_) => {
                    updater.set_progress(
                        UpdateProgress {
                            phase: "verifying".into(),
                            downloaded_bytes: fs::metadata(&tmp_path)
                                .map(|m| m.len())
                                .unwrap_or(total),
                            total_bytes: total,
                            percent: 99,
                            source: display_source.clone(),
                            message: "verifying SHA-256 checksum".into(),
                            error: String::new(),
                        },
                        None,
                    );
                    let verify_path = tmp_path.clone();
                    let actual_sha =
                        tokio::task::spawn_blocking(move || compute_file_sha256(&verify_path))
                            .await
                            .map_err(|e| format!("checksum task failed: {e}"))??;
                    if actual_sha.eq_ignore_ascii_case(&expected_sha) {
                        tmp.persist(&cache_path)
                            .map_err(|e| format!("cannot cache verified update: {e}"))?;
                        updater.set_preferred_prefix(prefix.clone());
                        return Ok(updater.mark_ready(
                            PreparedUpdate {
                                path: cache_path,
                                sha256: expected_sha,
                            },
                            false,
                        ));
                    }
                    last_err = format!(
                        "SHA-256 mismatch from {display_source}: expected {expected_sha}, got {actual_sha}"
                    );
                }
                Err(err) => {
                    last_err = format!("{display_source}: {err}");
                }
            }
        }
        if use_proxy {
            proxy_err = last_err;
        } else {
            direct_err = last_err;
        }
    }

    Err(format!(
        "update download failed (direct: {direct_err}; proxy: {proxy_err})"
    ))
}

fn backup_path(exe: &Path, pid: u32) -> PathBuf {
    exe.with_extension(format!("exe.{pid}.old"))
}

// Rename the running image on the same volume. Keep the original process
// alive until CreateProcess succeeds so errors reach the update dialog.
fn replace_and_launch(
    exe: &Path,
    update: PreparedUpdate,
    launch: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    // Stage on the executable's volume. Rollback must never consume the cache.
    let dir = exe
        .parent()
        .ok_or("could not determine executable directory")?;
    let staged = tempfile::NamedTempFile::new_in(dir)
        .map_err(|e| format!("cannot write to launcher directory: {e}"))?
        .into_temp_path();
    fs::copy(&update.path, &staged).map_err(|e| format!("cannot stage cached update: {e}"))?;
    if compute_file_sha256(&staged)? != update.sha256 {
        return Err("downloaded update changed after verification".into());
    }
    let backup = backup_path(exe, std::process::id());
    if backup.exists() {
        return Err(format!("backup already exists: {}", backup.display()));
    }
    fs::rename(exe, &backup).map_err(|e| format!("cannot move the current executable: {e}"))?;
    let result = staged
        .persist(exe)
        .map_err(|e| e.error)
        .and_then(|_| launch(exe));
    if let Err(error) = result {
        fs::rename(&backup, exe).map_err(|restore| {
            format!(
                "update failed: {error}. Restore failed: {restore}. Original: {}",
                backup.display()
            )
        })?;
        return Err(format!("update failed, original restored: {error}"));
    }
    Ok(())
}

#[tauri::command]
pub async fn install_launcher_update(
    app: AppHandle,
    state: State<'_, AppState>,
    sha256: String,
) -> Result<(), String> {
    let updater = &state.updater;
    let _operation = updater
        .operation
        .try_lock()
        .map_err(|_| "update already in progress")?;
    let update = {
        let mut inner = updater.inner.lock().unwrap_or_else(|e| e.into_inner());
        let expected = sha256.trim().to_ascii_lowercase();
        if inner.progress.phase != "ready"
            || inner.prepared.as_ref().map(|u| &u.sha256) != Some(&expected)
        {
            return Err("download and verify this update first".into());
        }
        inner.progress.phase = "installing".into();
        inner.prepared.take().unwrap()
    };
    let result = tokio::task::spawn_blocking(move || {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        replace_and_launch(&exe, update, |path| {
            std::process::Command::new(path)
                .arg("--wait-for-launcher")
                .arg(std::process::id().to_string())
                .spawn()
                .map(|_| ())
        })
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    if let Err(error) = result {
        updater.set_progress(
            UpdateProgress {
                phase: "error".into(),
                error: error.clone(),
                ..Default::default()
            },
            None,
        );
        return Err(error);
    }
    app.exit(0);
    Ok(())
}

#[cfg(target_os = "windows")]
pub(crate) fn wait_for_previous_launcher() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--wait-for-launcher")) {
        return;
    }
    let Some(pid) = args
        .next()
        .and_then(|arg| arg.to_str()?.parse::<u32>().ok())
    else {
        return;
    };
    wait_and_clean_backup(pid);
}

#[cfg(target_os = "windows")]
fn wait_and_clean_backup(pid: u32) {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    // SAFETY: The handle belongs to this process and is closed once after waiting.
    let exited = unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            std::io::Error::last_os_error().raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32)
        } else {
            let result = WaitForSingleObject(handle, 30_000);
            CloseHandle(handle);
            result == WAIT_OBJECT_0
        }
    };
    if exited {
        if let Ok(exe) = std::env::current_exe() {
            let _ = fs::remove_file(backup_path(&exe, pid));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staged_update(dir: &Path) -> PreparedUpdate {
        let path = dir.join("launcher.bin");
        fs::write(&path, b"new").unwrap();
        let sha256 = compute_file_sha256(&path).unwrap();
        PreparedUpdate { path, sha256 }
    }

    #[tokio::test]
    async fn failed_restart_reuses_verified_download_across_launcher_runs() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("update-cache");
        let exe = dir.path().join("launcher.exe");
        fs::write(&exe, b"old").unwrap();
        let sha = hex::encode(Sha256::digest(b"new"));
        let mut requests = 0;
        for retry in [false, true] {
            let manager = UpdaterManager::default();
            let result = download_verified(
                &manager,
                &cache,
                "https://example.com/update.exe".into(),
                sha.clone(),
                Some(3),
                |_, path, _| {
                    requests += 1;
                    std::future::ready(fs::write(path, b"new").map_err(|e| e.to_string()))
                },
            )
            .await
            .unwrap();
            assert_eq!(result.cached, retry);
            assert_eq!(manager.snapshot().phase, "ready");
            let update = manager.inner.lock().unwrap().prepared.take().unwrap();
            let result = replace_and_launch(&exe, update, |_| {
                if retry {
                    Ok(())
                } else {
                    Err(std::io::Error::other("failed to start"))
                }
            });
            assert_eq!(result.is_ok(), retry);
            assert_eq!(fs::read(&exe).unwrap(), if retry { b"new" } else { b"old" });
        }
        assert_eq!(requests, 1);
    }

    #[tokio::test]
    async fn invalid_download_preserves_cache_and_same_size_corruption_triggers_download() {
        let dir = tempfile::tempdir().unwrap();
        let cached = staged_update(dir.path());
        let manager = UpdaterManager::default();
        let url = "https://example.com/update.exe";
        let result = download_verified(
            &manager,
            dir.path(),
            url.into(),
            hex::encode(Sha256::digest(b"v2!")),
            Some(3),
            |_, path, _| async move { fs::write(path, b"bad").map_err(|e| e.to_string()) },
        )
        .await;
        assert!(result.is_err());
        assert_eq!(fs::read(&cached.path).unwrap(), b"new");
        fs::write(&cached.path, b"bad").unwrap();
        let result = download_verified(
            &manager,
            dir.path(),
            url.into(),
            cached.sha256,
            Some(3),
            |_, path, _| async move { fs::write(path, b"new").map_err(|e| e.to_string()) },
        )
        .await
        .unwrap();
        assert!(!result.cached);
        assert_eq!(fs::read(&cached.path).unwrap(), b"new");
    }

    // Run the test harness from a private copy so the running image really is
    // locked by Windows. Only that copy can enter the replacement branch.
    #[cfg(target_os = "windows")]
    #[test]
    fn windows_replaces_running_launcher_and_starts_successor() {
        use std::process::Command;
        const TEST: &str =
            "commands::updater::tests::windows_replaces_running_launcher_and_starts_successor";
        const NAME: &str = "便携版 & 100%.exe";
        let exe = std::env::current_exe().unwrap();
        if exe.file_name() == Some(std::ffi::OsStr::new(NAME)) {
            let dir = exe.parent().unwrap();
            if let Ok(pid) = std::env::var("CHEMSSH_TEST_PREVIOUS_PID") {
                let pid = pid.parse().unwrap();
                wait_and_clean_backup(pid);
                assert!(!backup_path(&exe, pid).exists());
                fs::write(dir.join("restarted"), b"ok").unwrap();
                return;
            }
            let mut update = staged_update(dir);
            fs::copy(&exe, &update.path).unwrap();
            update.sha256 = compute_file_sha256(&update.path).unwrap();
            replace_and_launch(&exe, update, |target| {
                Command::new(target)
                    .args(["--exact", TEST])
                    .env("CHEMSSH_TEST_PREVIOUS_PID", std::process::id().to_string())
                    .spawn()?;
                Ok(())
            })
            .unwrap();
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(NAME);
        fs::copy(exe, &target).unwrap();
        let status = Command::new(&target)
            .args(["--exact", TEST])
            .env_remove("CHEMSSH_TEST_PREVIOUS_PID")
            .status()
            .unwrap();
        assert!(status.success());
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while !dir.path().join("restarted").exists() {
            assert!(std::time::Instant::now() < deadline, "restart timed out");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(target.is_file());
    }

    #[test]
    fn update_launches_original_path_and_keeps_backup_until_exit() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("启动器 & 100%.exe");
        fs::write(&exe, b"old").unwrap();
        replace_and_launch(&exe, staged_update(dir.path()), |target| {
            assert_eq!(target, exe);
            assert_eq!(fs::read(target)?, b"new");
            assert_eq!(fs::read(backup_path(target, std::process::id()))?, b"old");
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(exe).unwrap(), b"new");
    }

    #[test]
    fn failed_launch_restores_the_previous_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("launcher.exe");
        fs::write(&exe, b"old").unwrap();
        let error = replace_and_launch(&exe, staged_update(dir.path()), |_| {
            Err(std::io::Error::other("launch denied"))
        })
        .unwrap_err();
        assert!(error.contains("launch denied"));
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        assert!(!backup_path(&exe, std::process::id()).exists());
    }

    #[test]
    fn changed_download_is_rejected_before_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("launcher.exe");
        fs::write(&exe, b"old").unwrap();
        let update = staged_update(dir.path());
        fs::write(&update.path, b"modified").unwrap();
        assert!(replace_and_launch(&exe, update, |_| panic!("unexpected launch")).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
    }

    #[test]
    fn compare_versions_handles_semver_and_prefix() {
        assert_eq!(compare_versions("0.4.1", "0.4.0"), Ordering::Greater);
        assert_eq!(compare_versions("v0.4.1", "0.4.0"), Ordering::Greater);
        assert_eq!(compare_versions("0.10.0", "0.4.9"), Ordering::Greater);
        assert_eq!(compare_versions("0.4.0", "v0.4.0"), Ordering::Equal);
        assert_eq!(compare_versions("0.3.10", "0.4.0"), Ordering::Less);
    }

    #[test]
    fn apply_proxy_prefix_and_source_label_work() {
        let url = "https://github.com/jlcai09/chemssh-launcher/releases/latest/download/launcher-latest.json";
        assert_eq!(apply_proxy_prefix(url, ""), url);
        assert_eq!(
            apply_proxy_prefix(url, "https://gh-proxy.com/"),
            format!("https://gh-proxy.com/{url}")
        );
        assert_eq!(source_label(""), "official");
        assert_eq!(source_label("https://gh-proxy.com"), "gh-proxy.com");
    }

    #[test]
    fn updater_manager_orders_preferred_prefix_first() {
        let mgr = UpdaterManager::default();
        assert_eq!(mgr.ordered_prefixes()[0], "");
        mgr.set_preferred_prefix("https://gh-proxy.com".into());
        let ordered = mgr.ordered_prefixes();
        assert_eq!(ordered[0], "https://gh-proxy.com");
        assert!(ordered.contains(&"".to_string()));
        assert_eq!(ordered.len(), SOURCE_PREFIXES.len());
    }

    #[test]
    fn sha256_validation_and_file_hash_work() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sample.bin");
        fs::write(&file, b"abc").unwrap();
        let hash = compute_file_sha256(&file).unwrap();
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(is_valid_sha256(&hash));
        assert!(!is_valid_sha256("not-a-hash"));
    }

    #[test]
    fn build_curl_args_sets_noproxy_only_for_direct_mode() {
        let base = vec!["-fsSL".to_string(), "https://example.com".to_string()];
        let direct = build_curl_args(&base, false);
        assert_eq!(&direct[..2], ["--noproxy", "*"]);
        assert_eq!(&direct[2..], base.as_slice());

        let proxied = build_curl_args(&base, true);
        assert_eq!(proxied, base);
    }

    #[tokio::test]
    async fn check_manifest_tries_all_direct_sources_before_proxy() {
        let manifest_url = "https://github.com/jlcai09/chemssh-launcher/releases/latest/download/launcher-latest.json";
        let mut calls = Vec::new();
        let outcome = check_manifest_direct_then_proxy(manifest_url, |url, use_proxy, idx| {
            calls.push((use_proxy, idx, url));
            let res = if use_proxy && idx == 0 {
                Ok(br#"{"version":"0.4.5"}"#.to_vec())
            } else {
                Err("connect failed".to_string())
            };
            std::future::ready(res)
        })
        .await
        .unwrap();

        match outcome {
            ManifestFetchOutcome::Found { manifest, prefix } => {
                assert_eq!(manifest.version, "0.4.5");
                assert_eq!(prefix, "");
            }
            ManifestFetchOutcome::NotFound { .. } => panic!("expected Found"),
        }
        assert_eq!(calls.len(), SOURCE_PREFIXES.len() + 1);
        assert!(calls[..SOURCE_PREFIXES.len()].iter().all(|(p, _, _)| !p));
        assert!(calls[SOURCE_PREFIXES.len()].0);
    }

    #[tokio::test]
    async fn check_manifest_reports_both_direct_and_proxy_errors_when_all_fail() {
        let manifest_url = "https://github.com/jlcai09/chemssh-launcher/releases/latest/download/launcher-latest.json";
        let err = check_manifest_direct_then_proxy(manifest_url, |_, use_proxy, _| {
            std::future::ready(Err(if use_proxy {
                "proxy refused".to_string()
            } else {
                "direct timeout".to_string()
            }))
        })
        .await
        .err()
        .unwrap();
        assert!(err.contains("direct: direct timeout"));
        assert!(err.contains("proxy: proxy refused"));
    }

    #[tokio::test]
    async fn check_manifest_stops_on_404_without_trying_proxy() {
        let manifest_url = "https://github.com/jlcai09/chemssh-launcher/releases/latest/download/launcher-latest.json";
        let mut calls = 0;
        let outcome = check_manifest_direct_then_proxy(manifest_url, |_, use_proxy, _| {
            calls += 1;
            assert!(!use_proxy);
            std::future::ready(Err("curl exited with 22: 404 Not Found".to_string()))
        })
        .await
        .unwrap();
        assert!(matches!(outcome, ManifestFetchOutcome::NotFound { .. }));
        assert_eq!(calls, 1);
    }
}
