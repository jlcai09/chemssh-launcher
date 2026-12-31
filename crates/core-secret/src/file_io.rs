use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::SecretError;

fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// Lock a stable sibling, never the vault inode that is atomically replaced.
/// Keep this handle alive across the complete read/modify/write transaction.
pub(super) fn lock_vault(path: &Path) -> Result<File, SecretError> {
    fs::create_dir_all(parent_dir(path))?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path.with_file_name(name))?;
    file.lock()?;
    Ok(file)
}

/// Publish only a complete, flushed ciphertext. A failed write or rename
/// leaves the previous file unchanged and cleans up the temporary file.
pub(super) fn write_vault(path: &Path, bytes: &[u8]) -> Result<(), SecretError> {
    let parent = parent_dir(path);
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    #[cfg(unix)]
    {
        // Best effort where directory fsync is not supported.
        let _ = File::open(parent).and_then(|directory| directory.sync_all());
    }
    Ok(())
}
