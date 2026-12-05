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

pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/jlcai09/chemssh-launcher/releases/latest/download/launcher-latest.json";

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
}

#[derive(Default)]
pub struct UpdaterManager {
    inner: Mutex<UpdaterInner>,
}

impl UpdaterManager {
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

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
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

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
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

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn compute_file_sha256(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|e| format!("failed to open downloaded file: {e}"))?;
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

async fn run_curl(args: &[String], timeout_dur: Duration) -> Result<Vec<u8>, String> {
    let mut cmd = tokio::process::Command::new("curl");
    cmd.args(args);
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

#[tauri::command]
pub async fn check_launcher_update(
    state: State<'_, AppState>,
) -> Result<LauncherUpdateCheck, String> {
    let mut last_err = String::new();
    let mut saw_not_found_prefix: Option<String> = None;
    let mut fetched: Option<(ReleaseManifest, String)> = None;

    for (idx, &prefix) in SOURCE_PREFIXES.iter().enumerate() {
        let url = apply_proxy_prefix(DEFAULT_MANIFEST_URL, prefix);
        // Official GitHub gets a short 2.5s connect timeout so users behind
        // slow/blocked networks fall back to China mirrors quickly.
        let (connect_timeout, max_time, exec_timeout) = if idx == 0 {
            ("2.5", "5", Duration::from_secs(7))
        } else {
            ("5", "10", Duration::from_secs(12))
        };
        let args = vec![
            "-fsSL".into(),
            "--connect-timeout".into(),
            connect_timeout.into(),
            "--max-time".into(),
            max_time.into(),
            url,
        ];
        match run_curl(&args, exec_timeout).await {
            Ok(bytes) => match serde_json::from_slice::<ReleaseManifest>(&bytes) {
                Ok(manifest) if !manifest.version.trim().is_empty() => {
                    fetched = Some((manifest, prefix.to_string()));
                    break;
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
                    saw_not_found_prefix = Some(prefix.to_string());
                    break;
                }
                last_err = err;
            }
        }
    }

    if fetched.is_none() {
        if let Some(prefix) = saw_not_found_prefix {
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
    }

    let (manifest, winning_prefix) = fetched.ok_or_else(|| {
        format!("failed to check launcher updates from all sources: {last_err}")
    })?;

    state.updater.set_preferred_prefix(winning_prefix.clone());
    let current = APP_VERSION.to_string();
    let latest = manifest.version.trim().trim_start_matches(['v', 'V']).to_string();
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

#[cfg(target_os = "windows")]
fn ensure_dir_writable(dir: &Path) -> Result<(), String> {
    let probe = dir.join(format!(".chemssh-update-probe-{}.tmp", std::process::id()));
    fs::write(&probe, b"ok").map_err(|e| {
        format!(
            "cannot write to launcher directory ({}): {e}. Move the executable to a user-writable folder or run as administrator.",
            dir.display()
        )
    })?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

#[cfg(target_os = "windows")]
fn spawn_windows_replace_script(
    pid: u32,
    current_exe: &Path,
    new_exe: &Path,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    let backup_exe = current_exe.with_extension("exe.old");
    let script_path = std::env::temp_dir().join(format!("chemssh-launcher-update-{pid}.cmd"));

    // Wait for the current process to exit, swap the executable with rollback on
    // failure, launch the updated binary, and clean up the backup + script.
    let script = format!(
        "@echo off\r\n\
setlocal\r\n\
set \"PID={pid}\"\r\n\
set \"TARGET={target}\"\r\n\
set \"NEWEXE={new_exe}\"\r\n\
set \"BACKUP={backup}\"\r\n\
for /L %%i in (1,1,30) do (\r\n\
  tasklist /FI \"PID eq %PID%\" 2>nul | find \"%PID%\" >nul\r\n\
  if errorlevel 1 goto :replace\r\n\
  ping -n 2 127.0.0.1 >nul\r\n\
)\r\n\
:replace\r\n\
if exist \"%BACKUP%\" del /f /q \"%BACKUP%\" >nul 2>&1\r\n\
move /y \"%TARGET%\" \"%BACKUP%\" >nul 2>&1\r\n\
if errorlevel 1 goto :cleanup\r\n\
move /y \"%NEWEXE%\" \"%TARGET%\" >nul 2>&1\r\n\
if errorlevel 1 (\r\n\
  move /y \"%BACKUP%\" \"%TARGET%\" >nul 2>&1\r\n\
  goto :cleanup\r\n\
)\r\n\
start \"\" \"%TARGET%\"\r\n\
ping -n 3 127.0.0.1 >nul\r\n\
if exist \"%BACKUP%\" del /f /q \"%BACKUP%\" >nul 2>&1\r\n\
:cleanup\r\n\
del /f /q \"%~f0\" >nul 2>&1\r\n",
        pid = pid,
        target = current_exe.display(),
        new_exe = new_exe.display(),
        backup = backup_exe.display(),
    );

    fs::write(&script_path, script)
        .map_err(|e| format!("failed to write update helper script: {e}"))?;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    std::process::Command::new("cmd.exe")
        .args(["/C", &script_path.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("failed to start update helper script: {e}"))?;

    Ok(())
}

#[tauri::command]
pub async fn install_launcher_update(
    app: AppHandle,
    state: State<'_, AppState>,
    download_url: String,
    sha256: String,
    total_size: Option<u64>,
) -> Result<(), String> {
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

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (&app, &state, total_size);
        return Err("in-place portable self-update is currently supported on Windows".into());
    }

    #[cfg(target_os = "windows")]
    {
        let current_exe = std::env::current_exe()
            .map_err(|e| format!("failed to locate current executable: {e}"))?;
        let exe_dir = current_exe
            .parent()
            .ok_or_else(|| "could not determine executable directory".to_string())?;
        ensure_dir_writable(exe_dir)?;

        let total = total_size.unwrap_or(0);
        let tmp_path = exe_dir.join(format!(
            ".chemssh-launcher-update-{}.tmp",
            std::process::id()
        ));
        let prefixes = state.updater.ordered_prefixes();
        let mut last_err = String::new();
        let mut downloaded_ok = false;

        for prefix in prefixes {
            let _ = fs::remove_file(&tmp_path);
            let source = source_label(&prefix);
            let candidate_url = apply_proxy_prefix(&trimmed_url, &prefix);
            state.updater.set_progress(
                UpdateProgress {
                    phase: "downloading".into(),
                    downloaded_bytes: 0,
                    total_bytes: total,
                    percent: 0,
                    source: source.clone(),
                    message: format!("downloading from {source}"),
                    error: String::new(),
                },
                Some(tmp_path.clone()),
            );

            let args = vec![
                "-fsSL".into(),
                "--connect-timeout".into(),
                "8".into(),
                "--speed-time".into(),
                "12".into(),
                "--speed-limit".into(),
                "1024".into(),
                "-o".into(),
                tmp_path.to_string_lossy().to_string(),
                candidate_url,
            ];

            match run_curl(&args, Duration::from_secs(600)).await {
                Ok(_) => {
                    state.updater.set_progress(
                        UpdateProgress {
                            phase: "verifying".into(),
                            downloaded_bytes: fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(total),
                            total_bytes: total,
                            percent: 99,
                            source: source.clone(),
                            message: "verifying SHA-256 checksum".into(),
                            error: String::new(),
                        },
                        None,
                    );
                    let verify_path = tmp_path.clone();
                    let actual_sha = tokio::task::spawn_blocking(move || compute_file_sha256(&verify_path))
                        .await
                        .map_err(|e| format!("checksum task failed: {e}"))??;
                    if actual_sha.eq_ignore_ascii_case(&expected_sha) {
                        state.updater.set_preferred_prefix(prefix);
                        downloaded_ok = true;
                        break;
                    }
                    let _ = fs::remove_file(&tmp_path);
                    last_err = format!(
                        "SHA-256 mismatch from {source}: expected {expected_sha}, got {actual_sha}"
                    );
                }
                Err(err) => {
                    let _ = fs::remove_file(&tmp_path);
                    last_err = format!("{source}: {err}");
                }
            }
        }

        if !downloaded_ok {
            state.updater.set_progress(
                UpdateProgress {
                    phase: "error".into(),
                    error: last_err.clone(),
                    ..Default::default()
                },
                None,
            );
            return Err(format!("update download failed: {last_err}"));
        }

        state.updater.set_progress(
            UpdateProgress {
                phase: "installing".into(),
                downloaded_bytes: total,
                total_bytes: total,
                percent: 100,
                source: String::new(),
                message: "replacing executable and restarting".into(),
                error: String::new(),
            },
            None,
        );

        spawn_windows_replace_script(std::process::id(), &current_exe, &tmp_path)?;

        // Shut down cleanly so the OS releases the lock on the running `.exe`.
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            app_handle.exit(0);
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
