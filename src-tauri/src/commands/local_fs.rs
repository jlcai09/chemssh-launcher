use std::path::PathBuf;

use core_transfer::{
    build_compress_step, build_extract_step, detect_local_tools, list_local_dir,
    local_create_file, local_home, local_mkdir, local_rename, next_archive_name,
    run_local_step, ArchiveTools, FsEntry,
};
use core_transfer::local_fs::{local_copy_with_hooks, strip_trailing_separators};
use tauri::State;

use crate::commands::backend::{open_path_in_system, open_text_file_in_system};
use crate::state::AppState;

#[tauri::command]
pub fn get_local_home() -> Result<String, String> {
    local_home()
        .map(|p| p.display().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn local_list(path: String) -> Result<Vec<FsEntry>, String> {
    list_local_dir(&PathBuf::from(path)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn local_mkdir_cmd(path: String) -> Result<(), String> {
    local_mkdir(&PathBuf::from(path)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn local_create_file_cmd(path: String) -> Result<(), String> {
    local_create_file(&PathBuf::from(path)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn local_rename_cmd(from: String, to: String) -> Result<(), String> {
    local_rename(&PathBuf::from(from), &PathBuf::from(to)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn local_delete_cmd(path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let target = strip_trailing_separators(&PathBuf::from(path));
        if target.file_name().is_none() {
            return Err("invalid path for trash".into());
        }
        std::fs::symlink_metadata(&target).map_err(|err| err.to_string())?;
        move_to_trash(&target).map_err(|err| format!("could not move to trash: {err}"))
    })
    .await
    .map_err(|e| format!("local delete task join error: {e}"))?
}

#[cfg(target_os = "windows")]
fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    win_native::move_to_trash(path)
}

#[cfg(target_os = "linux")]
fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    use gio::prelude::FileExt;
    gio::File::for_path(path)
        .trash(None::<&gio::Cancellable>)
        .map_err(|err| err.to_string())
}

#[cfg(target_os = "macos")]
fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    // Call Foundation's trash operation; no Finder automation nor shell
    // interpolation of the selected path is needed.
    const SCRIPT: &str = r#"
        ObjC.import('Foundation');
        function run(argv) {
            const url = $.NSURL.fileURLWithPath(argv[0]);
            const error = Ref();
            if (!$.NSFileManager.defaultManager.trashItemAtURLResultingItemURLError(url, null, error)) {
                throw new Error(ObjC.unwrap(error[0].localizedDescription));
            }
        }
    "#;
    let path = std::path::absolute(path).map_err(|err| err.to_string())?;
    let out = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", SCRIPT, "--"])
        .arg(path)
        .output()
        .map_err(|err| err.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn move_to_trash(_path: &std::path::Path) -> Result<(), String> {
    Err("trash is unavailable on this platform".into())
}

#[tauri::command]
pub async fn local_copy_cmd(
    state: State<'_, AppState>,
    src: String,
    dst: String,
    transfer_id: Option<String>,
    overwrite: Option<bool>,
) -> Result<(), String> {
    let transfers = std::sync::Arc::clone(&state.transfers);
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let src_path = PathBuf::from(&src);
        let dst_path = PathBuf::from(&dst);
        let tid = transfer_id.unwrap_or_default();
        let total = std::fs::metadata(&src_path)
            .map(|m| if m.is_file() { m.len() } else { 0 })
            .map_err(|err| err.to_string())?;
        transfers.begin(&tid, total, false).map_err(|err| err.to_string())?;
        let result = local_copy_with_hooks(
            &src_path,
            &dst_path,
            overwrite.unwrap_or(false),
            |bytes| {
                transfers.add_loaded(&tid, bytes);
                runtime.block_on(transfers.wait_if_paused(&tid))
            },
            || runtime.block_on(transfers.begin_commit(&tid)),
        );
        transfers.finish(&tid, result.as_ref().err().map(ToString::to_string));
        result.map_err(|err| err.to_string())
    })
    .await
    .map_err(|e| format!("local copy task join error: {e}"))?
}

#[tauri::command]
pub fn local_open_cmd(path: String) -> Result<(), String> {
    open_path_in_system(&PathBuf::from(path))
}

#[tauri::command]
pub fn local_open_text_cmd(path: String) -> Result<(), String> {
    open_text_file_in_system(&PathBuf::from(path))
}

#[tauri::command]
pub async fn local_archive_tools() -> ArchiveTools {
    detect_local_tools().await
}

#[tauri::command]
pub async fn local_compress(
    cwd: String,
    format: String,
    archive_name: Option<String>,
    entries: Vec<String>,
) -> Result<String, String> {
    let cwd_path = PathBuf::from(&cwd);
    let final_name = next_archive_name(&format, &entries, archive_name.as_deref(), |candidate| {
        cwd_path.join(candidate).symlink_metadata().is_ok()
    })
    .map_err(|e| e.to_string())?;
    let step = build_compress_step(&format, &final_name, &entries).map_err(|e| e.to_string())?;
    run_local_step(&cwd_path, &step)
        .await
        .map_err(|e| e.to_string())?;
    Ok(final_name)
}

#[tauri::command]
pub async fn local_extract(
    cwd: String,
    archive_name: String,
    dest_dir: String,
) -> Result<(), String> {
    let step = build_extract_step(&archive_name, &dest_dir).map_err(|e| e.to_string())?;
    run_local_step(&PathBuf::from(cwd), &step)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_compress_appends_new_suffix_instead_of_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().display().to_string();
        std::fs::write(dir.path().join("a.txt"), b"alpha").unwrap();
        std::fs::write(dir.path().join("b.txt"), b"beta").unwrap();

        let entries = vec!["a.txt".to_string(), "b.txt".to_string()];
        let first = local_compress(cwd.clone(), "tar".into(), None, entries.clone())
            .await
            .unwrap();
        assert_eq!(first, "archive.tar");
        let original_bytes = std::fs::read(dir.path().join(&first)).unwrap();

        // Modify a.txt before creating the second archive; the first archive must remain intact.
        std::fs::write(dir.path().join("a.txt"), b"alpha-v2").unwrap();
        let second = local_compress(cwd.clone(), "tar".into(), None, entries.clone())
            .await
            .unwrap();
        assert_eq!(second, "archive_new.tar");
        assert_eq!(
            std::fs::read(dir.path().join(&first)).unwrap(),
            original_bytes,
            "existing archive.tar must never be overwritten"
        );

        let third = local_compress(
            cwd,
            "tar".into(),
            Some("archive.tar".into()),
            entries,
        )
        .await
        .unwrap();
        assert_eq!(third, "archive_new_new.tar");
        assert!(dir.path().join(&third).is_file());
    }
}
