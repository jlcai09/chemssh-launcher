use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The only repository releases are fetched from.
pub const GITHUB_REPO: &str = "jlcai09/chemssh";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("invalid release manifest: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct ArchiveFile {
    pub name: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub os: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub arch: String,
}

/// Backend runtime flavor of a ChemSSH release or remote installation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendRuntime {
    /// Legacy Python/FastAPI backend installed in `<dir>/.venv`.
    #[default]
    Python,
    /// Standalone compiled Rust binary (`<dir>/app/chemssh`).
    Rust,
}

impl BackendRuntime {
    pub fn as_str(self) -> &'static str {
        match self {
            BackendRuntime::Python => "python",
            BackendRuntime::Rust => "rust",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "python" => Some(BackendRuntime::Python),
            "rust" => Some(BackendRuntime::Rust),
            _ => None,
        }
    }
}

/// `latest.json` published next to each GitHub release.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub tag: String,
    /// Release backend runtime; legacy releases omit this field and default to `python`.
    #[serde(default)]
    pub runtime: BackendRuntime,
    /// Fingerprint of everything that decides whether the virtualenv needs a rebuild
    /// (dependencies, python requirement, entry points, constraints). Rust releases
    /// may publish `"rust-binary"` or omit this field.
    #[serde(default)]
    pub deps_fingerprint: String,
    /// Bundled dependency versions shipped inside a release (e.g. `{"strucio":"0.1.1"}`).
    /// Used for Rust releases where dependencies are statically linked into the binary.
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    pub files: Vec<ArchiveFile>,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let manifest: Manifest = serde_json::from_str(text.trim())
            .map_err(|e| ManifestError::Invalid(e.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if !is_safe_token(&self.version) {
            return Err(ManifestError::Invalid("version contains unsupported characters".into()));
        }
        if !is_safe_token(&self.tag) {
            return Err(ManifestError::Invalid("tag contains unsupported characters".into()));
        }
        let fp_ok = match self.runtime {
            BackendRuntime::Python => {
                self.deps_fingerprint.is_empty() || is_hex64(&self.deps_fingerprint)
            }
            BackendRuntime::Rust => {
                self.deps_fingerprint.is_empty()
                    || self.deps_fingerprint.eq_ignore_ascii_case("rust-binary")
                    || is_hex64(&self.deps_fingerprint)
            }
        };
        if !fp_ok {
            return Err(ManifestError::Invalid(match self.runtime {
                BackendRuntime::Python => "deps_fingerprint must be 64 hex characters".into(),
                BackendRuntime::Rust => {
                    "deps_fingerprint must be empty, 'rust-binary', or 64 hex characters".into()
                }
            }));
        }
        for (dep, version) in &self.dependencies {
            if !is_safe_token(dep) || !is_safe_token(version) {
                return Err(ManifestError::Invalid(format!(
                    "dependency entry contains unsupported characters: {dep}={version}"
                )));
            }
        }
        for file in &self.files {
            if !is_safe_token(&file.name) || file.name.contains('/') {
                return Err(ManifestError::Invalid(format!("unsafe file name: {}", file.name)));
            }
            if !is_hex64(&file.sha256) {
                return Err(ManifestError::Invalid(format!("bad sha256 for {}", file.name)));
            }
        }
        if !self.files.iter().any(|file| file.name.ends_with(".tar.gz")) {
            return Err(ManifestError::Invalid("no .tar.gz archive listed".into()));
        }
        Ok(())
    }

    pub fn is_rust(&self) -> bool {
        self.runtime == BackendRuntime::Rust
    }

    /// Returns `(name, installed_version, latest_version)` for each dependency listed in this
    /// manifest whose installed version is missing or differs from the manifest.
    pub fn changed_dependencies(
        &self,
        record: Option<&InstallRecord>,
    ) -> Vec<(String, Option<String>, String)> {
        let installed = record.map(|r| &r.dependencies);
        self.dependencies
            .iter()
            .filter_map(|(name, latest)| {
                let current = installed.and_then(|deps| deps.get(name));
                if current.map(String::as_str) != Some(latest.as_str()) {
                    Some((name.clone(), current.cloned(), latest.clone()))
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn dependencies_changed(&self, record: Option<&InstallRecord>) -> bool {
        !self.changed_dependencies(record).is_empty()
    }

    /// First archive for legacy callers. Installers must use `archive_for_remote`.
    pub fn archive(&self) -> Result<&ArchiveFile, ManifestError> {
        self.files
            .iter()
            .find(|f| f.name.ends_with(".tar.gz"))
            .ok_or_else(|| ManifestError::Invalid("no .tar.gz archive listed".into()))
    }
    /// Choose an archive for the *remote* system, never the launcher's
    /// platform or the first file in a multi-architecture manifest.
    pub fn archive_for_remote(&self, probe: &RemoteProbe) -> Result<&ArchiveFile, ManifestError> {
        let os = probe.os.to_ascii_lowercase();
        let arch = match probe.arch.to_ascii_lowercase().as_str() {
            "x86_64" | "amd64" => "x86_64",
            "aarch64" | "arm64" => "aarch64",
            _ => "",
        };
        let target = match (os.as_str(), arch) {
            ("linux", "x86_64") => "x86_64-unknown-linux-musl",
            ("linux", "aarch64") => "aarch64-unknown-linux-musl",
            ("darwin", "x86_64") => "x86_64-apple-darwin",
            ("darwin", "aarch64") => "aarch64-apple-darwin",
            _ => return Err(ManifestError::Invalid(format!(
                "unsupported remote platform: {} {}", probe.os, probe.arch
            ))),
        };
        let platform = if os == "darwin" { "macos" } else { "linux" };
        let suffix = format!("-{target}.tar.gz");
        let mut archives = self.files.iter().filter(|file| {
            file.name.ends_with(".tar.gz")
                && (file.target == target || (file.target.is_empty() && file.name.ends_with(&suffix))
                    || (file.target.is_empty() && file.os == platform && file.arch == arch))
                && (file.os.is_empty() || file.os == platform)
                && (file.arch.is_empty() || file.arch == arch)
        });
        if let Some(archive) = archives.next() {
            if archives.next().is_none() {
                return Ok(archive);
            }
            return Err(ManifestError::Invalid(format!("multiple archives for {target}")));
        }
        // The old Python release tarball is a platform-neutral source bundle.
        // Restrict this fallback to the exact unqualified legacy filename.
        if self.runtime == BackendRuntime::Python {
            let generic = format!("chemssh-{}.tar.gz", self.version);
            if let Some(file) = self.files.iter().find(|file| {
                file.name == generic && file.target.is_empty() && file.os.is_empty() && file.arch.is_empty()
            }) {
                return Ok(file);
            }
        }
        Err(ManifestError::Invalid(format!("no .tar.gz archive for remote target {target}")))
    }

}

/// `install.json` written on the remote machine after each successful install or update.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct InstallRecord {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub runtime: BackendRuntime,
    #[serde(default)]
    pub deps_fingerprint: String,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    #[serde(default)]
    pub installed_at: String,
}

/// What a probe of the remote install directory found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteProbe {
    pub home: String,
    pub os: String,
    pub arch: String,
    pub venv_ok: bool,
    pub rust_ok: bool,
    pub app_runtime: Option<BackendRuntime>,
    pub app_version: String,
    pub record: Option<InstallRecord>,
}

impl RemoteProbe {
    pub fn parse(output: &str) -> Self {
        let mut probe = RemoteProbe::default();
        let mut in_record = false;
        let mut record_text = String::new();
        for line in output.lines() {
            let line = line.trim_end_matches('\r');
            if in_record {
                if line == "__END__" {
                    in_record = false;
                } else {
                    record_text.push_str(line);
                    record_text.push('\n');
                }
                continue;
            }
            if line == "__RECORD__" {
                in_record = true;
            } else if let Some(v) = line.strip_prefix("HOME_DIR=") {
                probe.home = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("UNAME_OS=") {
                probe.os = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("UNAME_ARCH=") {
                probe.arch = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("VENV_OK=") {
                probe.venv_ok = v.trim() == "1";
            } else if let Some(v) = line.strip_prefix("RUST_OK=") {
                probe.rust_ok = v.trim() == "1";
            } else if let Some(v) = line.strip_prefix("APP_RUNTIME=") {
                probe.app_runtime = BackendRuntime::parse(v);
            } else if let Some(v) = line.strip_prefix("APP_VERSION=") {
                probe.app_version = v.trim().to_string();
            }
        }
        if !record_text.trim().is_empty() {
            probe.record = serde_json::from_str(record_text.trim()).ok();
        }
        probe
    }

    /// The installed version on the server: prefers the actual deployed `app` code
    /// or binary version over `install.json` so manual overlay deployments are detected accurately.
    pub fn effective_version(&self) -> Option<&str> {
        let app = self.app_version.trim();
        if !app.is_empty() {
            return Some(app);
        }
        self.record
            .as_ref()
            .map(|r| r.version.trim())
            .filter(|v| !v.is_empty())
    }

    /// The installed runtime on the server: prefers the probed deployment over `install.json`.
    pub fn effective_runtime(&self) -> Option<BackendRuntime> {
        if let Some(rt) = self.app_runtime {
            return Some(rt);
        }
        self.record.as_ref().map(|r| r.runtime)
    }

    pub fn is_healthy(&self, runtime: BackendRuntime) -> bool {
        match runtime {
            BackendRuntime::Python => self.venv_ok,
            BackendRuntime::Rust => self.rust_ok,
        }
    }

    pub fn is_installed(&self) -> bool {
        self.record.is_some()
            || !self.app_version.trim().is_empty()
            || self.app_runtime.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Nothing installed yet.
    Install,
    /// Rebuild the virtualenv from scratch and reinstall everything.
    Repair,
    /// Dependencies unchanged: replace frontend/backend files only.
    UpdateFast,
    /// Dependencies changed (or unknown): replace files and reinstall dependencies.
    UpdateFull,
    UpToDate,
    /// Installed server version is newer than the latest published release.
    Ahead,
}

impl Action {
    pub fn script_name(self) -> &'static str {
        match self {
            Action::Install => "install",
            Action::Repair => "repair",
            Action::UpdateFast => "update_fast",
            Action::UpdateFull => "update_full",
            Action::UpToDate => "up_to_date",
            Action::Ahead => "ahead",
        }
    }
}

/// Decides what to do from a remote probe. `force_repair` always repairs/reinstalls.
pub fn plan_probe(probe: &RemoteProbe, manifest: &Manifest, force_repair: bool) -> Action {
    if force_repair {
        return Action::Repair;
    }
    let Some(installed_version) = probe.effective_version() else {
        return Action::Install;
    };
    let installed_runtime = probe.effective_runtime().unwrap_or(BackendRuntime::Python);
    let version_cmp = compare_versions(&manifest.version, installed_version);
    if installed_runtime != manifest.runtime {
        return match version_cmp {
            std::cmp::Ordering::Less => Action::Ahead,
            std::cmp::Ordering::Equal | std::cmp::Ordering::Greater => {
                // Switching back to Python requires a working virtualenv; if the Rust install
                // has no healthy `.venv`, run `Repair` so the installer creates/recreates it.
                if manifest.runtime == BackendRuntime::Python && !probe.venv_ok {
                    Action::Repair
                } else {
                    Action::UpdateFull
                }
            }
        };
    }
    if !probe.is_healthy(manifest.runtime) {
        return Action::Repair;
    }
    match version_cmp {
        std::cmp::Ordering::Less => Action::Ahead,
        std::cmp::Ordering::Equal => match manifest.runtime {
            BackendRuntime::Rust if manifest.dependencies_changed(probe.record.as_ref()) => {
                Action::UpdateFull
            }
            _ => Action::UpToDate,
        },
        std::cmp::Ordering::Greater => match manifest.runtime {
            // Compiled Rust releases are self-contained binaries with no Python virtualenv to rebuild;
            // still surface bundled dependency changes (e.g. `strucio`) as `UpdateFull`.
            BackendRuntime::Rust => {
                if manifest.dependencies_changed(probe.record.as_ref()) {
                    Action::UpdateFull
                } else {
                    Action::UpdateFast
                }
            }
            BackendRuntime::Python => {
                let record_fp = probe
                    .record
                    .as_ref()
                    .map(|r| r.deps_fingerprint.as_str())
                    .unwrap_or("");
                let same_deps = !manifest.deps_fingerprint.is_empty()
                    && manifest.deps_fingerprint.eq_ignore_ascii_case(record_fp);
                if same_deps {
                    Action::UpdateFast
                } else {
                    Action::UpdateFull
                }
            }
        },
    }
}

/// Decides what to do. `force_repair` always rebuilds the virtualenv.
pub fn plan(
    record: Option<&InstallRecord>,
    venv_ok: bool,
    manifest: &Manifest,
    force_repair: bool,
) -> Action {
    let probe = RemoteProbe {
        venv_ok,
        record: record.cloned(),
        ..Default::default()
    };
    plan_probe(&probe, manifest, force_repair)
}

/// Numeric dotted comparison; a leading `v` and any `-`/`+` suffix are ignored.
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    fn parts(v: &str) -> Vec<u64> {
        let core = v.trim().trim_start_matches(['v', 'V']);
        let core = core.split(['-', '+']).next().unwrap_or("");
        core.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect()
    }
    let (mut pa, mut pb) = (parts(a), parts(b));
    let len = pa.len().max(pb.len());
    pa.resize(len, 0);
    pb.resize(len, 0);
    pa.cmp(&pb)
}

pub fn manifest_url() -> String {
    format!("https://github.com/{GITHUB_REPO}/releases/latest/download/latest.json")
}

/// Candidate URLs for `latest.json`: official GitHub URL first, then the optional proxy-prefixed one.
pub fn manifest_urls(proxy_prefix: &str) -> Vec<String> {
    let official = manifest_url();
    let mut urls = vec![official.clone()];
    let prefix = proxy_prefix.trim().trim_end_matches('/');
    if !prefix.is_empty() {
        urls.push(format!("{prefix}/{official}"));
    }
    urls
}

/// Download candidates for an archive: official URL first, then the optional proxy-prefixed one.
/// The URL is always built from the tag and file name, never taken from the manifest.
pub fn archive_urls(tag: &str, name: &str, proxy_prefix: &str) -> Vec<String> {
    let official = format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}/{name}");
    let mut urls = vec![official.clone()];
    let prefix = proxy_prefix.trim().trim_end_matches('/');
    if !prefix.is_empty() {
        urls.push(format!("{prefix}/{official}"));
    }
    urls
}

pub(crate) fn is_safe_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
        && !s.starts_with('.')
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    const FP_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const FP_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn manifest(version: &str, fp: &str) -> Manifest {
        Manifest {
            version: version.into(),
            tag: format!("v{version}"),
            runtime: BackendRuntime::Python,
            deps_fingerprint: fp.into(),
            dependencies: BTreeMap::new(),
            files: vec![ArchiveFile {
                name: format!("chemssh-{version}.tar.gz"),
                sha256: FP_A.into(),
                target: String::new(),
                os: String::new(),
                arch: String::new(),
            }],
        }
    }

    fn rust_manifest(version: &str, fp: &str) -> Manifest {
        Manifest {
            version: version.into(),
            tag: format!("v{version}"),
            runtime: BackendRuntime::Rust,
            deps_fingerprint: fp.into(),
            dependencies: BTreeMap::new(),
            files: vec![ArchiveFile {
                name: format!("chemssh-{version}.tar.gz"),
                sha256: FP_A.into(),
                target: String::new(),
                os: String::new(),
                arch: String::new(),
            }],
        }
    }

    fn record(version: &str, fp: &str) -> InstallRecord {
        InstallRecord {
            version: version.into(),
            deps_fingerprint: fp.into(),
            ..Default::default()
        }
    }

    #[test]
    fn parses_valid_manifest() {
        let text = format!(
            r#"{{"version":"0.3.11","tag":"v0.3.11","deps_fingerprint":"{FP_A}",
            "files":[{{"name":"chemssh-0.3.11.tar.gz","sha256":"{FP_B}"}},
                     {{"name":"chemssh-0.3.11.zip","sha256":"{FP_B}"}}]}}"#
        );
        let m = Manifest::parse(&text).unwrap();
        assert_eq!(m.archive().unwrap().name, "chemssh-0.3.11.tar.gz");
    }

    #[test]
    fn selects_tarball_for_remote_platform_not_first_entry() {
        let files = [
            ("x86_64-unknown-linux-musl", "linux", "x86_64"),
            ("aarch64-unknown-linux-musl", "linux", "aarch64"),
            ("aarch64-apple-darwin", "macos", "aarch64"),
        ].into_iter().map(|(target, os, arch)| ArchiveFile {
            name: format!("chemssh-0.4.2-{target}.tar.gz"),
            sha256: FP_A.into(),
            target: target.into(),
            os: os.into(),
            arch: arch.into(),
        }).collect::<Vec<_>>();
        let mut manifest = rust_manifest("0.4.2", "rust-binary");
        manifest.files = files;
        let arm = RemoteProbe::parse("UNAME_OS=Linux\nUNAME_ARCH=aarch64\n");
        assert_eq!(manifest.archive_for_remote(&arm).unwrap().target, "aarch64-unknown-linux-musl");
        let mac = RemoteProbe::parse("UNAME_OS=Darwin\nUNAME_ARCH=arm64\n");
        assert_eq!(manifest.archive_for_remote(&mac).unwrap().target, "aarch64-apple-darwin");
        let intel_mac = RemoteProbe::parse("UNAME_OS=Darwin\nUNAME_ARCH=x86_64\n");
        assert!(manifest.archive_for_remote(&intel_mac).is_err());
        let linux = RemoteProbe::parse("UNAME_OS=Linux\nUNAME_ARCH=x86_64\n");
        assert_eq!(manifest.archive_for_remote(&linux).unwrap().target, "x86_64-unknown-linux-musl");
    }

    #[test]
    fn forced_repair_wins_without_existing_version() {
        let manifest = rust_manifest("0.4.2", "rust-binary");
        assert_eq!(plan_probe(&RemoteProbe::default(), &manifest, true), Action::Repair);
    }

    #[test]
    fn rejects_unsafe_or_incomplete_manifest() {
        assert!(Manifest::parse("not json").is_err());
        let traversal = format!(
            r#"{{"version":"1","tag":"v1","files":[{{"name":"../x.tar.gz","sha256":"{FP_A}"}}]}}"#
        );
        assert!(Manifest::parse(&traversal).is_err());
        let bad_sha = r#"{"version":"1","tag":"v1","files":[{"name":"a.tar.gz","sha256":"zz"}]}"#;
        assert!(Manifest::parse(bad_sha).is_err());
        let no_archive = format!(
            r#"{{"version":"1","tag":"v1","files":[{{"name":"a.zip","sha256":"{FP_A}"}}]}}"#
        );
        assert!(Manifest::parse(&no_archive).is_err());
        let shell = format!(
            r#"{{"version":"1;rm","tag":"v1","files":[{{"name":"a.tar.gz","sha256":"{FP_A}"}}]}}"#
        );
        assert!(Manifest::parse(&shell).is_err());
    }

    #[test]
    fn version_comparison() {
        assert_eq!(compare_versions("0.3.11", "0.3.10"), Ordering::Greater);
        assert_eq!(compare_versions("v0.4", "0.4.0"), Ordering::Equal);
        assert_eq!(compare_versions("0.3.9", "0.3.10"), Ordering::Less);
        assert_eq!(compare_versions("1.0.0-rc1", "1.0.0"), Ordering::Equal);
    }

    #[test]
    fn plan_covers_all_actions() {
        let m = manifest("0.3.11", FP_A);
        assert_eq!(plan(None, false, &m, false), Action::Install);
        assert_eq!(plan(Some(&record("0.3.10", FP_A)), true, &m, false), Action::UpdateFast);
        assert_eq!(plan(Some(&record("0.3.10", FP_B)), true, &m, false), Action::UpdateFull);
        assert_eq!(plan(Some(&record("0.3.10", "")), true, &m, false), Action::UpdateFull);
        assert_eq!(plan(Some(&record("0.3.11", FP_A)), true, &m, false), Action::UpToDate);
        assert_eq!(plan(Some(&record("0.3.12", FP_A)), true, &m, false), Action::Ahead);
        assert_eq!(plan(Some(&record("0.3.10", FP_A)), false, &m, false), Action::Repair);
        assert_eq!(plan(Some(&record("0.3.11", FP_A)), true, &m, true), Action::Repair);
        assert_eq!(plan(Some(&record("0.3.12", FP_A)), true, &m, true), Action::Repair);
    }

    #[test]
    fn probe_prefers_deployed_app_version_and_detects_ahead_of_release() {
        let out = "HOME_DIR=/home/user\nVENV_OK=1\nAPP_VERSION=0.3.17\n__RECORD__\n{\"version\":\"0.3.16\",\"tag\":\"v0.3.16\",\"deps_fingerprint\":\"aaaa\"}\n__END__\n";
        let probe = RemoteProbe::parse(out);
        assert_eq!(probe.app_version, "0.3.17");
        assert_eq!(probe.effective_version(), Some("0.3.17"));
        assert!(probe.is_installed());

        let m = manifest("0.3.16", FP_A);
        assert_eq!(plan_probe(&probe, &m, false), Action::Ahead);
        assert_eq!(plan_probe(&probe, &m, true), Action::Repair);

        // Falls back to install.json when APP_VERSION is absent.
        let legacy = RemoteProbe::parse(
            "HOME_DIR=/home/user\nVENV_OK=1\n__RECORD__\n{\"version\":\"0.3.16\"}\n__END__\n",
        );
        assert_eq!(legacy.effective_version(), Some("0.3.16"));
        assert_eq!(plan_probe(&legacy, &m, false), Action::UpToDate);
    }

    #[test]
    fn plan_without_manifest_fingerprint_is_full_update() {
        let m = manifest("0.3.11", "");
        assert_eq!(plan(Some(&record("0.3.10", "")), true, &m, false), Action::UpdateFull);
    }

    #[test]
    fn archive_urls_are_built_from_tag_and_name() {
        let urls = archive_urls("v1.0.0", "chemssh-1.0.0.tar.gz", "");
        assert_eq!(
            urls,
            vec!["https://github.com/jlcai09/chemssh/releases/download/v1.0.0/chemssh-1.0.0.tar.gz"]
        );
        let urls = archive_urls("v1.0.0", "chemssh-1.0.0.tar.gz", "https://proxy.example.com/");
        assert_eq!(urls.len(), 2);
        assert!(urls[1].starts_with("https://proxy.example.com/https://github.com/"));
    }

    #[test]
    fn manifest_urls_include_optional_proxy_prefix() {
        let urls = manifest_urls("");
        assert_eq!(
            urls,
            vec!["https://github.com/jlcai09/chemssh/releases/latest/download/latest.json"]
        );
        let urls = manifest_urls("https://proxy.example.com/");
        assert_eq!(urls.len(), 2);
        assert_eq!(
            urls[1],
            "https://proxy.example.com/https://github.com/jlcai09/chemssh/releases/latest/download/latest.json"
        );
    }

    #[test]
    fn parses_probe_output() {
        let out = "HOME_DIR=/home/user\nVENV_OK=1\n__RECORD__\n{\"version\":\"0.3.10\",\"deps_fingerprint\":\"x\"}\n__END__\n";
        let p = RemoteProbe::parse(out);
        assert_eq!(p.home, "/home/user");
        assert!(p.venv_ok);
        assert_eq!(p.effective_runtime(), Some(BackendRuntime::Python));
        assert_eq!(p.record.unwrap().version, "0.3.10");
        let empty = RemoteProbe::parse("HOME_DIR=/h\nVENV_OK=0\nRUST_OK=0\n__RECORD__\n\n__END__\n");
        assert!(empty.record.is_none() && !empty.venv_ok && !empty.rust_ok);
    }

    #[test]
    fn parses_rust_manifest_and_validates_fingerprint_by_runtime() {
        let text = format!(
            r#"{{"version":"0.4.0","tag":"v0.4.0","runtime":"rust","deps_fingerprint":"rust-binary",
            "files":[{{"name":"chemssh-0.4.0.tar.gz","sha256":"{FP_A}"}}]}}"#
        );
        let m = Manifest::parse(&text).unwrap();
        assert_eq!(m.runtime, BackendRuntime::Rust);
        assert!(m.is_rust());

        // Legacy Python manifest rejects non-hex deps_fingerprint.
        let bad_py = format!(
            r#"{{"version":"0.3.17","tag":"v0.3.17","deps_fingerprint":"rust-binary",
            "files":[{{"name":"chemssh-0.3.17.tar.gz","sha256":"{FP_A}"}}]}}"#
        );
        assert!(Manifest::parse(&bad_py).is_err());

        // Legacy Python manifest omits runtime and defaults to Python.
        let ok_py = format!(
            r#"{{"version":"0.3.17","tag":"v0.3.17","deps_fingerprint":"{FP_B}",
            "files":[{{"name":"chemssh-0.3.17.tar.gz","sha256":"{FP_A}"}}]}}"#
        );
        assert_eq!(Manifest::parse(&ok_py).unwrap().runtime, BackendRuntime::Python);
    }

    #[test]
    fn plan_handles_python_to_rust_and_rust_updates() {
        let py_0317 = RemoteProbe::parse(
            "HOME_DIR=/home/user\nVENV_OK=1\nRUST_OK=0\nAPP_RUNTIME=python\nAPP_VERSION=0.3.17\n__RECORD__\n{\"version\":\"0.3.17\"}\n__END__\n",
        );
        let rust_040 = rust_manifest("0.4.0", "rust-binary");
        assert_eq!(plan_probe(&py_0317, &rust_040, false), Action::UpdateFull);
        assert_eq!(plan_probe(&py_0317, &rust_040, true), Action::Repair);

        // Same version switching runtime also triggers UpdateFull.
        let rust_0317 = rust_manifest("0.3.17", "rust-binary");
        assert_eq!(plan_probe(&py_0317, &rust_0317, false), Action::UpdateFull);

        // Healthy Rust 0.4.0 -> Rust 0.4.1 is fast binary swap.
        let installed_rust = RemoteProbe::parse(
            "HOME_DIR=/home/user\nVENV_OK=0\nRUST_OK=1\nAPP_RUNTIME=rust\nAPP_VERSION=0.4.0\n__RECORD__\n{\"version\":\"0.4.0\",\"runtime\":\"rust\"}\n__END__\n",
        );
        assert_eq!(installed_rust.effective_runtime(), Some(BackendRuntime::Rust));
        assert_eq!(installed_rust.effective_version(), Some("0.4.0"));
        assert_eq!(plan_probe(&installed_rust, &rust_040, false), Action::UpToDate);
        let rust_041 = rust_manifest("0.4.1", "rust-binary");
        assert_eq!(plan_probe(&installed_rust, &rust_041, false), Action::UpdateFast);

        // Broken Rust binary requires Repair even when versions match.
        let broken_rust = RemoteProbe::parse(
            "HOME_DIR=/home/user\nVENV_OK=0\nRUST_OK=0\nAPP_RUNTIME=rust\nAPP_VERSION=\n__RECORD__\n{\"version\":\"0.4.0\",\"runtime\":\"rust\"}\n__END__\n",
        );
        assert_eq!(plan_probe(&broken_rust, &rust_040, false), Action::Repair);

        // Server running Rust 0.4.0 is Ahead of a legacy Python 0.3.17 manifest.
        let py_manifest_0317 = manifest("0.3.17", FP_A);
        assert_eq!(plan_probe(&installed_rust, &py_manifest_0317, false), Action::Ahead);

        // Same-version Rust -> Python with a healthy `.venv` switches via UpdateFull;
        // without `.venv`, it must use Repair so the installer creates the virtualenv.
        let py_manifest_040 = manifest("0.4.0", FP_A);
        let installed_rust_with_venv = RemoteProbe::parse(
            "HOME_DIR=/home/user\nVENV_OK=1\nRUST_OK=1\nAPP_RUNTIME=rust\nAPP_VERSION=0.4.0\n__RECORD__\n{\"version\":\"0.4.0\",\"runtime\":\"rust\",\"deps_fingerprint\":\"rust-binary\"}\n__END__\n",
        );
        assert_eq!(
            plan_probe(&installed_rust_with_venv, &py_manifest_040, false),
            Action::UpdateFull
        );
        assert_eq!(
            plan_probe(&installed_rust, &py_manifest_040, false),
            Action::Repair
        );
        let after_py_switch = RemoteProbe::parse(
            "HOME_DIR=/home/user\nVENV_OK=1\nRUST_OK=0\nAPP_RUNTIME=python\nAPP_VERSION=0.4.0\n__RECORD__\n{\"version\":\"0.4.0\",\"runtime\":\"python\",\"deps_fingerprint\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}\n__END__\n",
        );
        assert_eq!(after_py_switch.effective_runtime(), Some(BackendRuntime::Python));
        assert_eq!(after_py_switch.effective_version(), Some("0.4.0"));
        assert_eq!(plan_probe(&after_py_switch, &py_manifest_040, false), Action::UpToDate);
    }

    #[test]
    fn validates_and_plans_rust_dependency_updates() {
        let valid = format!(
            r#"{{"version":"0.4.0","tag":"v0.4.0","runtime":"rust","deps_fingerprint":"rust-binary",
            "dependencies":{{"strucio":"0.1.1"}},
            "files":[{{"name":"chemssh-0.4.0.tar.gz","sha256":"{FP_A}"}}]}}"#
        );
        let m_040_strucio_011 = Manifest::parse(&valid).unwrap();
        assert_eq!(
            m_040_strucio_011.dependencies.get("strucio").map(String::as_str),
            Some("0.1.1")
        );

        let bad_dep = format!(
            r#"{{"version":"0.4.0","tag":"v0.4.0","runtime":"rust","deps_fingerprint":"rust-binary",
            "dependencies":{{"strucio":"0.1.1;rm -rf /"}},
            "files":[{{"name":"chemssh-0.4.0.tar.gz","sha256":"{FP_A}"}}]}}"#
        );
        assert!(Manifest::parse(&bad_dep).is_err());

        // Legacy install.json without `dependencies` triggers UpdateFull against manifest declaring strucio.
        let legacy_rust_040 = RemoteProbe::parse(
            "HOME_DIR=/home/user\nVENV_OK=0\nRUST_OK=1\nAPP_RUNTIME=rust\nAPP_VERSION=0.4.0\n__RECORD__\n{\"version\":\"0.4.0\",\"runtime\":\"rust\"}\n__END__\n",
        );
        assert_eq!(
            plan_probe(&legacy_rust_040, &m_040_strucio_011, false),
            Action::UpdateFull
        );

        // Matching recorded dependency is UpToDate.
        let matched_rust_040 = RemoteProbe::parse(
            "HOME_DIR=/home/user\nVENV_OK=0\nRUST_OK=1\nAPP_RUNTIME=rust\nAPP_VERSION=0.4.0\n__RECORD__\n{\"version\":\"0.4.0\",\"runtime\":\"rust\",\"dependencies\":{\"strucio\":\"0.1.1\"}}\n__END__\n",
        );
        assert_eq!(
            plan_probe(&matched_rust_040, &m_040_strucio_011, false),
            Action::UpToDate
        );

        // Newer version with unchanged deps is UpdateFast; with changed deps is UpdateFull.
        let mut m_041_same_dep = rust_manifest("0.4.1", "rust-binary");
        m_041_same_dep.dependencies.insert("strucio".into(), "0.1.1".into());
        assert_eq!(
            plan_probe(&matched_rust_040, &m_041_same_dep, false),
            Action::UpdateFast
        );
        let mut m_041_new_dep = rust_manifest("0.4.1", "rust-binary");
        m_041_new_dep.dependencies.insert("strucio".into(), "0.1.2".into());
        assert_eq!(
            plan_probe(&matched_rust_040, &m_041_new_dep, false),
            Action::UpdateFull
        );

        // Older manifest without `dependencies` stays UpToDate (no spurious reinstall).
        let legacy_manifest_040 = rust_manifest("0.4.0", "rust-binary");
        assert_eq!(
            plan_probe(&matched_rust_040, &legacy_manifest_040, false),
            Action::UpToDate
        );

        // Newer installed version remains Ahead even when dependency differs.
        assert_eq!(
            plan_probe(&matched_rust_040, &rust_manifest("0.3.9", "rust-binary"), false),
            Action::Ahead
        );
    }
}
