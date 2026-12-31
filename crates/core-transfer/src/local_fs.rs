use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::TransferError;

#[derive(Debug, Clone, Serialize)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub mod_time_ms: i64,
    pub mod_time: String,
    pub mode: String,
    pub is_symlink: bool,
    pub link_target: String,
    pub link_broken: bool,
}

pub fn format_iso_utc(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let secs = (ms / 1000).max(0) as u64;
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

pub fn format_unix_mode(is_dir: bool, perm: Option<u32>) -> String {
    let p = perm.unwrap_or(if is_dir { 0o755 } else { 0o644 });
    let mut s = String::with_capacity(10);
    s.push(if is_dir { 'd' } else { '-' });
    for shift in [6, 3, 0] {
        let bits = (p >> shift) & 0b111;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    s
}

pub fn local_home() -> Result<PathBuf, TransferError> {
    let home = dirs::home_dir()
        .ok_or_else(|| TransferError::InvalidInput("cannot resolve home directory".into()))?;
    let desktop = home.join("Desktop");
    if desktop.is_dir() {
        Ok(desktop)
    } else {
        Ok(home)
    }
}

pub fn list_local_dir(path: &Path) -> Result<Vec<FsEntry>, TransferError> {
    let mut entries = Vec::new();
    for item in fs::read_dir(path)? {
        let item = item?;
        let item_path = item.path();
        let lmeta = match fs::symlink_metadata(&item_path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_symlink = lmeta.file_type().is_symlink();
        let link_target = if is_symlink {
            fs::read_link(&item_path)
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        } else {
            String::new()
        };

        let (is_dir, effective_meta, link_broken) = if is_symlink {
            match fs::metadata(&item_path) {
                Ok(target_meta) => (target_meta.is_dir(), target_meta, false),
                Err(_) => (false, lmeta, true),
            }
        } else {
            (lmeta.is_dir(), lmeta, false)
        };

        let name = item.file_name().to_string_lossy().into_owned();
        let mod_time_ms = effective_meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        #[cfg(unix)]
        let perm = {
            use std::os::unix::fs::PermissionsExt;
            Some(effective_meta.permissions().mode())
        };
        #[cfg(not(unix))]
        let perm = None;

        entries.push(FsEntry {
            name,
            path: item_path.display().to_string(),
            is_dir,
            size: if is_dir { 0 } else { effective_meta.len() },
            mod_time_ms,
            mod_time: format_iso_utc(mod_time_ms),
            mode: format_unix_mode(is_dir, perm),
            is_symlink,
            link_target,
            link_broken,
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

pub fn local_mkdir(path: &Path) -> Result<(), TransferError> {
    fs::create_dir_all(path)?;
    Ok(())
}

pub fn local_create_file(path: &Path) -> Result<(), TransferError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    Ok(())
}

/// Rename without replacing an existing destination, even if it appears
/// after the UI's conflict check.
pub fn local_rename(from: &Path, to: &Path) -> Result<(), TransferError> {
    rename_no_replace(from, to)?;
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    Ok(())
}

#[cfg(windows)]
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
        let absolute = std::path::absolute(path)?;
        let mut out: Vec<_> = absolute.as_os_str().encode_wide().collect();
        if out.contains(&0) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid path"));
        }
        out.push(0);
        Ok(out)
    }

    let from = wide_path(from)?;
    let to = wide_path(to)?;
    // Flags=0 deliberately forbids replacing the destination and moving
    // across volumes by copy-and-delete.
    let ok = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn rename_no_replace(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "safe rename is unavailable"))
}

pub fn strip_trailing_separators(path: &Path) -> PathBuf {
    // Components removes trailing native separators without converting to
    // Unicode or mistaking a POSIX backslash for a directory separator.
    path.components().collect()
}

pub fn local_delete(path: &Path) -> Result<(), TransferError> {
    let normalized = strip_trailing_separators(path);
    let path = normalized.as_path();
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        fs::remove_file(path).or_else(|_| fs::remove_dir(path))?;
    } else if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn local_copy(src: &Path, dst: &Path) -> Result<(), TransferError> {
    local_copy_with_hooks(src, dst, false, |_| Ok(()), || Ok(()))
}

/// Stage an entire copy next to the destination. The progress hook receives
/// zero at checkpoints and byte counts after writes; pre_publish is invoked
/// once, immediately before the filesystem operation that publishes the copy.
/// Only an explicitly approved file overwrite can replace an existing destination.
pub fn local_copy_with_hooks(
    src: &Path,
    dst: &Path,
    overwrite: bool,
    mut progress: impl FnMut(u64) -> Result<(), TransferError>,
    pre_publish: impl FnOnce() -> Result<(), TransferError>,
) -> Result<(), TransferError> {
    let meta = fs::metadata(src)?;
    match same_file::is_same_file(src, dst) {
        Ok(true) => return Err(TransferError::InvalidInput("cannot copy an entry onto itself".into())),
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err.into()),
        _ => {}
    }
    let parent = dst.parent().filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if meta.is_dir() {
        let source = src.canonicalize()?;
        // Check existing ancestors before creating directories or staging to
        // avoid recursing into the copy itself, including through an alias.
        if parent.ancestors().any(|ancestor| {
            let ancestor = if ancestor.as_os_str().is_empty() { Path::new(".") } else { ancestor };
            ancestor.canonicalize().is_ok_and(|dir| dir.starts_with(&source))
        }) {
            return Err(TransferError::InvalidInput("cannot copy a directory into itself".into()));
        }
    } else if !meta.is_file() {
        return Err(TransferError::InvalidInput("copy source must be a regular file or directory".into()));
    }
    if meta.is_dir() || !overwrite {
        match fs::symlink_metadata(dst) {
            Ok(_) => return Err(io::Error::new(io::ErrorKind::AlreadyExists, "destination already exists").into()),
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err.into()),
            Err(_) => {}
        }
    }
    progress(0)?;
    fs::create_dir_all(parent)?;
    if meta.is_dir() {
        let temp = tempfile::tempdir_in(parent)?;
        let staged = temp.path().join("contents");
        copy_dir_recursive(src, &staged, &mut progress)?;
        pre_publish()?;
        rename_no_replace(&staged, dst)?;
    } else {
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        copy_file(src, staged.as_file_mut(), &mut progress)?;
        pre_publish()?;
        let published = if overwrite {
            staged.persist(dst)
        } else {
            staged.persist_noclobber(dst)
        };
        published.map_err(|err| err.error)?;
    }
    Ok(())
}

fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    progress: &mut impl FnMut(u64) -> Result<(), TransferError>,
) -> Result<(), TransferError> {
    progress(0)?;
    fs::create_dir(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &target, progress)?;
        } else {
            let mut out = fs::OpenOptions::new().create_new(true).write(true).open(target)?;
            copy_file(&entry.path(), &mut out, progress)?;
        }
    }
    Ok(())
}

fn copy_file(
    src: &Path,
    out: &mut fs::File,
    progress: &mut impl FnMut(u64) -> Result<(), TransferError>,
) -> Result<(), TransferError> {
    // Check the type before opening to avoid blocking on a FIFO.
    if !fs::metadata(src)?.is_file() {
        return Err(TransferError::InvalidInput("copy source must be a regular file".into()));
    }
    let mut input = fs::File::open(src)?;
    let before = input.metadata()?;
    let mut buf = vec![0; 256 * 1024];
    let mut copied = 0_u64;
    loop {
        progress(0)?;
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        copied += n as u64;
        progress(n as u64)?;
    }
    let after = input.metadata()?;
    if copied != before.len() || after.len() != before.len() || after.modified().ok() != before.modified().ok() {
        return Err(TransferError::InvalidInput("copy source changed during transfer".into()));
    }
    out.set_permissions(before.permissions())?;
    out.sync_all()?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn delete_uses_literal_posix_backslash_not_sibling() {
        let dir = tempfile::tempdir().unwrap();
        let ordinary = dir.path().join("note");
        let marked = dir.path().join("note\\");
        fs::write(&ordinary, b"keep").unwrap();
        fs::write(&marked, b"delete").unwrap();
        local_delete(&marked).unwrap();
        assert_eq!(fs::read(&ordinary).unwrap(), b"keep");
        assert!(!marked.exists());
    }

    #[test]
    fn copy_rejects_self_and_hardlink_without_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source");
        let link = dir.path().join("hardlink");
        fs::write(&src, b"contents").unwrap();
        fs::hard_link(&src, &link).unwrap();
        assert!(local_copy(&src, &src).is_err());
        assert!(local_copy(&src, &link).is_err());
        assert_eq!(fs::read(&src).unwrap(), b"contents");
    }

    #[test]
    fn staged_copy_cancellation_and_rename_collision_preserve_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source");
        let dst = dir.path().join("existing");
        fs::write(&src, b"new bytes").unwrap();
        fs::write(&dst, b"existing bytes").unwrap();
        assert!(local_rename(&src, &dst).is_err());
        assert!(local_copy_with_hooks(&src, &dst, true, |_| Ok(()), || Err(TransferError::Cancelled)).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"existing bytes");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        assert!(local_copy(&src, &dst).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"existing bytes");
        local_copy_with_hooks(&src, &dst, true, |_| Ok(()), || Ok(())).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new bytes");
    }

    #[test]
    fn local_copy_never_clobbers_a_late_destination_without_approval() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source");
        let dst = dir.path().join("target");
        fs::write(&src, b"source").unwrap();
        let result = local_copy_with_hooks(&src, &dst, false, |_| Ok(()), || {
            fs::write(&dst, b"arrived during copy")?;
            Ok(())
        });
        assert!(matches!(result, Err(TransferError::Io(err)) if err.kind() == io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read(&dst).unwrap(), b"arrived during copy");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn rejects_directory_self_copy_and_cleans_failed_stage() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source");
        fs::create_dir(&src).unwrap();
        assert!(local_copy(&src, &src.join("nested/sub")).is_err());
        assert!(!src.join("nested").exists());
        let dst = dir.path().join("destination");
        symlink(src.join("missing"), src.join("bad_link")).unwrap();
        assert!(local_copy(&src, &dst).is_err());
        assert!(!dst.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn list_local_dir_resolves_file_dir_and_broken_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let target_dir = dir.path().join("real_dir");
        fs::create_dir_all(&target_dir).unwrap();
        let target_file = dir.path().join("real_file.txt");
        fs::write(&target_file, b"hello").unwrap();

        symlink(&target_dir, dir.path().join("link_to_dir")).unwrap();
        symlink(&target_file, dir.path().join("link_to_file")).unwrap();
        symlink(dir.path().join("does_not_exist"), dir.path().join("broken_link")).unwrap();

        let entries = list_local_dir(dir.path()).unwrap();
        let dir_link = entries.iter().find(|e| e.name == "link_to_dir").unwrap();
        assert!(dir_link.is_symlink);
        assert!(dir_link.is_dir);
        assert!(!dir_link.link_broken);
        assert!(!dir_link.link_target.is_empty());

        let file_link = entries.iter().find(|e| e.name == "link_to_file").unwrap();
        assert!(file_link.is_symlink);
        assert!(!file_link.is_dir);
        assert!(!file_link.link_broken);
        assert_eq!(file_link.size, 5);

        let broken = entries.iter().find(|e| e.name == "broken_link").unwrap();
        assert!(broken.is_symlink);
        assert!(!broken.is_dir);
        assert!(broken.link_broken);

        // Deleting a directory symlink (even with a trailing slash) removes only the link, leaving target_dir intact.
        let inner_file = target_dir.join("keep.txt");
        fs::write(&inner_file, b"important").unwrap();
        let trailing = PathBuf::from(format!("{}/", dir.path().join("link_to_dir").display()));
        local_delete(&trailing).unwrap();
        assert!(target_dir.exists());
        assert!(inner_file.exists());
        assert!(fs::symlink_metadata(dir.path().join("link_to_dir")).is_err());

        // Deleting a file symlink leaves target_file intact.
        local_delete(&dir.path().join("link_to_file")).unwrap();
        assert!(target_file.exists());
        assert!(fs::symlink_metadata(dir.path().join("link_to_file")).is_err());

        // Renaming and deleting a dangling symlink operates on the link itself without error.
        let renamed_broken = dir.path().join("broken_link_renamed");
        local_rename(&dir.path().join("broken_link"), &renamed_broken).unwrap();
        assert!(fs::symlink_metadata(&renamed_broken).is_ok());
        local_delete(&renamed_broken).unwrap();
        assert!(fs::symlink_metadata(&renamed_broken).is_err());
    }
}
