use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::{ConfigError, Profile};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FileData {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    profiles: Vec<Profile>,
}

fn default_version() -> u32 {
    1
}

impl Default for FileData {
    fn default() -> Self {
        Self {
            version: 1,
            profiles: Vec::new(),
        }
    }
}

pub trait ProfileStore: Send + Sync {
    fn list(&self) -> Result<Vec<Profile>, ConfigError>;
    fn get(&self, id_or_name: &str) -> Result<Profile, ConfigError>;
    fn save(&self, profile: Profile) -> Result<Profile, ConfigError>;
    fn delete(&self, id_or_name: &str) -> Result<(), ConfigError>;
    fn reorder(&self, ids: &[String]) -> Result<(), ConfigError>;
}

#[derive(Debug, Clone)]
pub struct FileStore {
    pub path: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl FileStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn duplicate(&self, id_or_name: &str) -> Result<Profile, ConfigError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let _file_guard = lock_config_file(&self.path)?;
        let mut copy = self.get_unlocked(id_or_name)?;
        copy.id = new_id();
        copy.name = format!("{} (Copy)", copy.name);
        // Never claim secrets are saved on a duplicated profile; user must set them explicitly.
        copy.has_password = false;
        copy.has_private_key_passphrase = false;
        copy.has_security_token = false;
        self.save_unlocked(copy)
    }

    /// Exports profiles as JSON without any secret values (flags reset to false).
    pub fn export_json(&self) -> Result<String, ConfigError> {
        let mut profiles = self.list()?;
        for p in &mut profiles {
            p.has_password = false;
            p.has_private_key_passphrase = false;
            p.has_security_token = false;
        }
        let payload = FileData {
            version: 1,
            profiles,
        };
        let mut out = serde_json::to_string_pretty(&payload)?;
        out.push('\n');
        Ok(out)
    }

    /// Imports profiles as new records in one transaction. Imported IDs are
    /// never trusted as vault namespaces or as permission to overwrite a profile.
    pub fn import_json(&self, raw_json: &str) -> Result<Vec<Profile>, ConfigError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let parsed: FileData = serde_json::from_str(raw_json)?;
        let _file_guard = lock_config_file(&self.path)?;
        let mut data = self.load()?;
        let mut ids: HashSet<_> = data.profiles.iter().map(|p| p.id.clone()).collect();
        let mut imported = Vec::with_capacity(parsed.profiles.len());
        for mut profile in parsed.profiles {
            profile.local_proxy = profile.local_proxy.normalized();
            profile.x11 = profile.x11.normalized();
            profile.has_password = false;
            profile.has_private_key_passphrase = false;
            profile.has_security_token = false;
            loop {
                profile.id = new_id();
                if ids.insert(profile.id.clone()) {
                    break;
                }
            }
            profile.validate()?;
            imported.push(profile);
        }
        if !imported.is_empty() {
            data.profiles.extend(imported.iter().cloned());
            self.persist(data)?;
        }
        Ok(imported)
    }

    fn get_unlocked(&self, id_or_name: &str) -> Result<Profile, ConfigError> {
        let data = self.load()?;
        let mut profiles = data.profiles;
        let position = profile_position(&profiles, id_or_name)
            .ok_or_else(|| ConfigError::ProfileNotFound(id_or_name.to_string()))?;
        Ok(profiles.swap_remove(position))
    }

    fn save_unlocked(&self, mut profile: Profile) -> Result<Profile, ConfigError> {
        profile.local_proxy = profile.local_proxy.normalized();
        profile.x11 = profile.x11.normalized();
        if profile.id.is_empty() {
            profile.id = new_id();
        }

        let mut data = self.load()?;
        if let Some(existing) = data.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile.clone();
        } else {
            data.profiles.push(profile.clone());
        }
        self.persist(data)?;
        Ok(profile)
    }

    fn load(&self) -> Result<FileData, ConfigError> {
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(FileData::default()),
            Err(err) => return Err(ConfigError::Io(err)),
        };
        if bytes.is_empty() {
            return Ok(FileData::default());
        }
        let mut data: FileData = serde_json::from_slice(&bytes)?;
        if data.version == 0 {
            data.version = 1;
        }
        for profile in &mut data.profiles {
            profile.local_proxy = profile.local_proxy.normalized();
            profile.x11 = profile.x11.normalized();
        }
        Ok(data)
    }

    fn persist(&self, mut data: FileData) -> Result<(), ConfigError> {
        if data.version == 0 {
            data.version = 1;
        }
        write_json_atomic(&self.path, &data)
    }
}

impl ProfileStore for FileStore {
    fn list(&self) -> Result<Vec<Profile>, ConfigError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self.load()?.profiles)
    }

    fn get(&self, id_or_name: &str) -> Result<Profile, ConfigError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.get_unlocked(id_or_name)
    }

    fn save(&self, profile: Profile) -> Result<Profile, ConfigError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let _file_guard = lock_config_file(&self.path)?;
        self.save_unlocked(profile)
    }

    fn delete(&self, id_or_name: &str) -> Result<(), ConfigError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let _file_guard = lock_config_file(&self.path)?;
        let mut data = self.load()?;
        let pos = profile_position(&data.profiles, id_or_name)
            .ok_or_else(|| ConfigError::ProfileNotFound(id_or_name.to_string()))?;
        data.profiles.remove(pos);
        self.persist(data)
    }

    fn reorder(&self, ids: &[String]) -> Result<(), ConfigError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let _file_guard = lock_config_file(&self.path)?;
        let mut data = self.load()?;
        let by_id: HashMap<String, Profile> = data
            .profiles
            .iter()
            .cloned()
            .map(|p| (p.id.clone(), p))
            .collect();
        let mut seen = HashSet::with_capacity(ids.len());
        let mut ordered = Vec::with_capacity(data.profiles.len());

        for id in ids {
            if id.is_empty() {
                return Err(ConfigError::InvalidProfile("profile id is required".into()));
            }
            if !seen.insert(id.clone()) {
                return Err(ConfigError::InvalidProfile(format!(
                    "duplicate profile id: {id}"
                )));
            }
            let profile = by_id
                .get(id)
                .ok_or_else(|| ConfigError::ProfileNotFound(id.clone()))?;
            ordered.push(profile.clone());
        }
        for profile in data.profiles {
            if !seen.contains(&profile.id) {
                ordered.push(profile);
            }
        }
        data.profiles = ordered;
        self.persist(data)
    }
}

pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn profile_position(profiles: &[Profile], id_or_name: &str) -> Option<usize> {
    profiles.iter().position(|profile| profile.id == id_or_name).or_else(|| {
        profiles.iter().position(|profile| profile.name.eq_ignore_ascii_case(id_or_name))
    })
}

fn parent_dir(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."))
}

pub(crate) fn lock_config_file(path: &Path) -> Result<fs::File, ConfigError> {
    fs::create_dir_all(parent_dir(path))?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    let mut options = fs::OpenOptions::new();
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

pub(crate) fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfigError> {
    let parent = parent_dir(path);
    fs::create_dir_all(parent)?;
    let mut content = serde_json::to_vec_pretty(value)?;
    content.push(b'\n');
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(&content)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn imports_are_atomic_and_never_reuse_credentials_namespace() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileStore::new(dir.path().join("profiles.json"));
        let mut original = Profile::remote_defaults();
        original.name = "Existing server".into();
        original.ssh_host = "original.example.com".into();
        original.ssh_user = "user".into();
        original.has_password = true;
        let original = store.save(original).unwrap();

        let mut incoming = original.clone();
        incoming.name = "Imported server".into();
        incoming.ssh_host = "imported.example.com".into();
        incoming.has_private_key_passphrase = true;
        incoming.has_security_token = true;
        let mut invalid = incoming.clone();
        invalid.name.clear();
        let failed = serde_json::json!({"profiles": [&incoming, &invalid]});
        assert!(store.import_json(&failed.to_string()).is_err());
        assert_eq!(store.list().unwrap().len(), 1);

        let valid = serde_json::json!({"profiles": [&incoming, &incoming]});
        let imported = store.import_json(&valid.to_string()).unwrap();
        assert_eq!(imported.len(), 2);
        assert_ne!(imported[0].id, imported[1].id);
        for profile in imported {
            assert_ne!(profile.id, original.id);
            assert!(!profile.has_password && !profile.has_private_key_passphrase && !profile.has_security_token);
        }
        let existing = store.get(&original.id).unwrap();
        assert_eq!(existing.ssh_host, "original.example.com");
        assert!(existing.has_password);
    }
}
