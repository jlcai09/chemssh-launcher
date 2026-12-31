use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use core_config::{proxy_env_pairs, Profile, ProfileStore};
use core_secret::{SecretStore, KEY_PASSWORD, KEY_PRIVATE_PASSPHRASE, KEY_SECURITY_TOKEN};
use core_session::{
    check_port_available, probe_once, redact_health_url, suggest_free_ports, wait_for_url_with_options, HealthOptions,
};
use core_ssh::{
    assemble_local_command, fetch_local_control_identity, fetch_local_identity, fetch_owned_local_identity, local_proxy_reachable, stop_owned_local_instance,
    port_warning, remove_proxy_bridge, write_proxy_bridge, CheckPortResult, ChemSshIdentity, ConnectionProof,
    HostKeyPolicy, KnownHostsVerifier, LocalControlIdentity, LocalTunnel,
    ReverseProxyChannel, SshConnection, SshCredentials, SshError,
};
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::State;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{broadcast, watch, Mutex, OwnedMutexGuard};
use url::Url;

use crate::state::{AppState, LauncherLogStore};

const MAX_LOG_LINES: usize = 2000;
const HEALTH_TIMEOUT: Duration = Duration::from_secs(90);
const HEALTH_INTERVAL: Duration = Duration::from_millis(400);
const CLEANUP_IO_TIMEOUT: Duration = Duration::from_secs(2);
const LIVENESS_INTERVAL: Duration = Duration::from_secs(3);
const LOCAL_PROBE_TIMEOUT: Duration = Duration::from_millis(700);
const SSH_LIVENESS_TIMEOUT: Duration = Duration::from_secs(4);
const REMOTE_RECONNECT_DELAY: Duration = Duration::from_secs(5);
const REMOTE_RECONNECT_MAX_DELAY: Duration = Duration::from_secs(30);
static NEXT_OPEN_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) fn format_ssh_error(err: SshError) -> String {
    match err {
        SshError::HostKeyVerification(hk) => serde_json::json!({
            "error": hk.to_string(),
            "host_key": hk,
        })
        .to_string(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalProxyStatus {
    pub enabled: bool,
    pub active: bool,
    pub proxy_url: Option<String>,
    pub bridge: bool,
    pub bridge_path: Option<String>,
    pub error: Option<String>,
}

impl Default for LocalProxyStatus {
    fn default() -> Self {
        Self {
            enabled: false,
            active: false,
            proxy_url: None,
            bridge: false,
            bridge_path: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionStatus {
    pub profile_id: String,
    pub name: String,
    pub running: bool,
    pub forwarding: bool,
    pub forwarding_active: bool,
    pub open_seq: u64,
    pub open_browser: bool,
    pub auto_reconnected: bool,
    pub phase: String,
    pub url: String,
    pub local_url: String,
    pub warnings: Vec<String>,
    pub local_proxy: LocalProxyStatus,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogBatchEvent {
    pub profile_id: String,
    pub lines: Vec<String>,
    pub is_replay: bool,
    pub last_seq: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LogPollResponse {
    pub profile_id: String,
    pub lines: Vec<String>,
    pub last_seq: u64,
    pub reset: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub message: String,
}

const PATH_SEGMENT_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub(crate) fn encode_path_segment(value: &str) -> String {
    utf8_percent_encode(value, PATH_SEGMENT_ENCODE_SET).to_string()
}

pub(crate) fn profile_proxy_slug(profile: &Profile) -> String {
    let name = profile.name.trim();
    if !name.is_empty() {
        name.to_string()
    } else {
        profile.id.clone()
    }
}

pub(crate) fn profile_proxy_prefix(profile: &Profile) -> String {
    format!(
        "/{}/chemssh",
        encode_path_segment(&profile.id)
    )
}

pub(crate) fn normalized_proxy_path(path: &str) -> String {
    if path.is_empty() {
        "/".into()
    } else if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

pub(crate) fn session_proxy_url(proxy_base_url: &str, profile: &Profile, open_seq: u64) -> String {
    let base = proxy_base_url.trim_end_matches('/');
    if base.is_empty() {
        return profile.browser_url();
    }
    let prefix = profile_proxy_prefix(profile);
    let path = normalized_proxy_path(&profile.local_url_path);
    let mut raw = if path != "/" {
        format!("{base}{prefix}{path}")
    } else {
        format!("{base}{prefix}")
    };
    let sep = if raw.contains('?') { '&' } else { '?' };
    raw.push(sep);
    raw.push_str("profile_id=");
    raw.push_str(&encode_path_segment(&profile.id));
    raw.push('&');
    raw.push_str(crate::chemssh_proxy::AUTH_SCOPE_QUERY);
    raw.push('=');
    raw.push_str(&crate::chemssh_proxy::profile_auth_scope(profile));
    if open_seq > 0 {
        raw.push_str("&launcher_open_seq=");
        raw.push_str(&open_seq.to_string());
    }
    raw
}

pub(crate) fn profile_proxy_slug_from_path(path: &str) -> Option<String> {
    let trimmed = path.trim_start_matches('/');
    let mut parts = trimmed.split('/');
    let first = parts.next().unwrap_or("");
    if first.is_empty() || parts.next() != Some("chemssh") {
        return None;
    }
    let decoded = percent_decode_str(first).decode_utf8().ok()?;
    let slug = decoded.trim();
    if slug.is_empty() {
        None
    } else {
        Some(slug.to_string())
    }
}

pub(crate) enum SessionBackend {
    Remote {
        profile: Profile,
        connection: Arc<SshConnection>,
        tunnel: Mutex<Option<LocalTunnel>>,
        reverse_proxy: Mutex<Option<ReverseProxyChannel>>,
        proxy_bridge_path: Mutex<Option<String>>,
        security_token: Option<String>,
    },
    Local {
        profile: Profile,
        child: Mutex<Option<tokio::process::Child>>,
        security_token: Option<String>,
    },
}

#[derive(Default)]
pub(crate) struct SessionAuthentication {
    // Owner proof applies to a specific discovered instance, not just the profile.
    verified_pid: Option<u32>,
    local_control_host: Option<String>,
    dial_address: Option<SocketAddr>,
    proof: Option<ConnectionProof>,
    interactive_token: Option<String>,
}

pub(crate) struct ActiveSession {
    pub(crate) profile_id: String,
    pub(crate) profile_name: String,
    pub(crate) status: Mutex<SessionStatus>,
    pub(crate) backend: SessionBackend,
    pub(crate) stop_requested: AtomicBool,
    pub(crate) remote_pid: Mutex<u32>,
    pub(crate) workspace_root: Mutex<String>,
    pub(crate) expected_workspace_root: Mutex<Option<String>>,
    pub(crate) authentication: Mutex<SessionAuthentication>,
}

impl ActiveSession {
    pub(crate) fn profile(&self) -> &Profile {
        match &self.backend {
            SessionBackend::Remote { profile, .. } | SessionBackend::Local { profile, .. } => {
                profile
            }
        }
    }

    pub(crate) fn security_token(&self) -> Option<&str> {
        match &self.backend {
            SessionBackend::Remote { security_token, .. }
            | SessionBackend::Local { security_token, .. } => security_token.as_deref(),
        }
    }

    pub(crate) async fn local_target_host(&self) -> String {
        self.authentication.lock().await.local_control_host.clone()
            .unwrap_or_else(|| self.profile().local_host.clone())
    }

    async fn select_remote_dial(&self, dial: SocketAddr) -> bool {
        if self.profile().is_local() || dial.port() != self.profile().remote_port {
            return false;
        }
        let mut auth = self.authentication.lock().await;
        if auth.dial_address.is_some_and(|existing| existing != dial) { return false; }
        auth.dial_address = Some(dial);
        true
    }

    async fn remote_target(&self) -> (String, u16) {
        self.authentication.lock().await.dial_address
            .map(|address| (address.ip().to_string(), address.port()))
            .unwrap_or_else(|| (self.profile().remote_host.clone(), self.profile().remote_port))
    }

    pub(crate) async fn connection_proof(&self) -> Option<ConnectionProof> {
        self.authentication.lock().await.proof.clone()
    }

    pub(crate) async fn pin_owner(
        &self, pid: u32, workspace: &str, proof: ConnectionProof,
    ) -> bool {
        let mut expected = self.expected_workspace_root.lock().await;
        let mut auth = self.authentication.lock().await;
        let bound_pid = self.remote_pid.lock().await;
        let bound_workspace = self.workspace_root.lock().await;
        if pid == 0 || workspace.is_empty()
            || expected.as_deref().is_some_and(|root| root != workspace)
            || auth.verified_pid.is_some_and(|existing| existing != pid)
            || auth.dial_address.is_some_and(|existing| existing != proof.dial_address)
            || auth.proof.as_ref().is_some_and(|existing| existing != &proof)
            || (*bound_pid != 0 && *bound_pid != pid)
            || (!bound_workspace.is_empty() && bound_workspace.as_str() != workspace)
        {
            return false;
        }
        *expected = Some(workspace.into());
        auth.verified_pid = Some(pid);
        if self.profile().is_local() {
            auth.local_control_host = Some(proof.dial_address.ip().to_string());
        }
        auth.dial_address = Some(proof.dial_address);
        auth.proof = Some(proof);
        true
    }

    async fn verified_pid(&self) -> Option<u32> {
        self.authentication.lock().await.verified_pid
    }

    async fn effective_stop_token(&self) -> Option<String> {
        self.authentication.lock().await.interactive_token.clone()
            .or_else(|| self.security_token().map(str::to_owned))
    }

    pub(crate) async fn remember_verified_token(&self, token: Option<&str>) {
        if let Some(token) = token.filter(|token| Some(*token) != self.security_token()) {
            self.authentication.lock().await.interactive_token = Some(token.to_owned());
        }
    }

    pub(crate) async fn verify_presented_identity(&self, token: Option<&str>) -> Result<ChemSshIdentity, String> {
        self.check_presented_identity(token).await.map_err(|err| err.to_string())
    }

    async fn check_presented_identity(&self, token: Option<&str>) -> Result<ChemSshIdentity, SshError> {
        let profile = self.profile();
        let proof = self.connection_proof().await;
        if token.is_some() && proof.is_none() {
            return Err(SshError::Protocol("ChemSSH owner proof unavailable; no token was sent. Upgrade the ChemSSH server and reconnect this profile.".into()));
        }
        let result = if let Some(proof) = proof.as_ref() {
            if profile.is_local() {
                fetch_owned_local_identity(proof, token).await
            } else {
                self.remote_connection().ok_or_else(|| SshError::Tunnel("no active SSH connection".into()))?
                    .fetch_owned_remote_identity(proof, token).await
            }
        } else if profile.is_local() {
            fetch_local_identity(&self.local_target_host().await, profile.local_port, None).await
        } else {
            let (host, port) = self.remote_target().await;
            self.remote_connection().ok_or_else(|| SshError::Tunnel("no active SSH connection".into()))?
                .fetch_remote_identity(&host, port, None).await
        };
        let identity = result?;
        if !self.bind_identity(identity.pid, identity.workspace_root.clone()).await {
            return Err(SshError::Protocol("ChemSSH process or workspace changed".into()));
        }
        Ok(identity)
    }

    pub(crate) async fn cache_authenticated_browser_token(&self, token: &str) {
        if self.stop_requested.load(Ordering::SeqCst)
            || self.effective_stop_token().await.as_deref() == Some(token)
        {
            return;
        }
        if self.verify_presented_identity(Some(token)).await.is_ok()
            && !self.stop_requested.load(Ordering::SeqCst)
        {
            self.remember_verified_token(Some(token)).await;
        }
    }

    pub(crate) fn remote_connection(&self) -> Option<Arc<SshConnection>> {
        match &self.backend {
            SessionBackend::Remote { connection, .. } => Some(Arc::clone(connection)),
            SessionBackend::Local { .. } => None,
        }
    }

    pub(crate) async fn is_forwarding(&self) -> bool {
        self.status.lock().await.forwarding
    }

    pub(crate) async fn is_ready(&self) -> bool {
        self.status.lock().await.phase == "ready"
    }

    pub(crate) async fn workspace_root(&self) -> String {
        self.workspace_root.lock().await.clone()
    }

    pub(crate) async fn bind_identity(&self, pid: u32, workspace: String) -> bool {
        let expected = self.expected_workspace_root.lock().await;
        if let Some(root) = expected.as_ref() {
            if *root != workspace {
                return false;
            }
        }
        let verified_pid = self.verified_pid().await;
        let mut bound_pid = self.remote_pid.lock().await;
        let mut bound_workspace = self.workspace_root.lock().await;
        if pid == 0 || workspace.is_empty() || verified_pid.is_some_and(|owner| owner != pid)
            || (*bound_pid != 0 && *bound_pid != pid)
            || (!bound_workspace.is_empty() && *bound_workspace != workspace)
        {
            return false;
        }
        *bound_pid = pid;
        *bound_workspace = workspace;
        true
    }


}

#[derive(Default)]
struct ProfileLogBuffer {
    /// 1-based sequence number of the oldest retained line minus 1.
    /// Equal to the number of evicted lines; `base_seq + lines.len()` is `last_seq`.
    base_seq: u64,
    lines: VecDeque<String>,
}

impl ProfileLogBuffer {
    fn push(&mut self, line: String) -> u64 {
        while self.lines.len() >= MAX_LOG_LINES {
            self.lines.pop_front();
            self.base_seq += 1;
        }
        self.lines.push_back(line);
        self.last_seq()
    }

    fn last_seq(&self) -> u64 {
        self.base_seq + self.lines.len() as u64
    }

    fn all_lines(&self) -> Vec<String> {
        self.lines.iter().cloned().collect()
    }

    fn slice_since(&self, after_seq: u64) -> (Vec<String>, u64, bool) {
        let last_seq = self.last_seq();
        if after_seq == 0 || after_seq < self.base_seq {
            return (self.all_lines(), last_seq, true);
        }
        if after_seq >= last_seq {
            return (Vec::new(), last_seq, false);
        }
        let skip = (after_seq - self.base_seq) as usize;
        let lines = self.lines.iter().skip(skip).cloned().collect();
        (lines, last_seq, false)
    }
}

struct ProfileOperation {
    gate: Arc<Mutex<()>>,
    cancel_start: watch::Sender<u64>,
}

impl Default for ProfileOperation {
    fn default() -> Self {
        Self {
            gate: Arc::new(Mutex::new(())),
            cancel_start: watch::channel(0).0,
        }
    }
}

impl ProfileOperation {
    fn cancel(&self) {
        self.cancel_start
            .send_modify(|epoch| *epoch = epoch.wrapping_add(1));
    }
}

#[derive(Default)]
pub struct SessionManager {
    operations: Mutex<HashMap<String, Arc<ProfileOperation>>>,
    shutting_down: AtomicBool,
    sessions: Mutex<HashMap<String, Arc<ActiveSession>>>,
    active_profile_id: Mutex<Option<String>>,
    profile_logs: Mutex<HashMap<String, ProfileLogBuffer>>,
    log_txs: Mutex<HashMap<String, broadcast::Sender<(u64, String)>>>,
    log_stream_gens: Mutex<HashMap<String, Arc<AtomicU64>>>,
    last_failures: Mutex<HashMap<String, String>>,
}

impl SessionManager {
    async fn operation(&self, profile_id: &str) -> Arc<ProfileOperation> {
        self.operations
            .lock()
            .await
            .entry(profile_id.to_string())
            .or_default()
            .clone()
    }

    pub(crate) async fn lock_for_install(
        &self,
        profile_id: &str,
    ) -> Result<OwnedMutexGuard<()>, String> {
        let op = self.operation(profile_id).await;
        let guard = op
            .gate
            .clone()
            .try_lock_owned()
            .map_err(|_| "another operation is in progress".to_string())?;
        if self.shutting_down.load(Ordering::SeqCst) || self.is_profile_running(profile_id).await {
            return Err("stop the active ChemSSH session before installing".into());
        }
        Ok(guard)
    }

    pub(crate) async fn lock_for_profile_connection(
        &self,
        profile_id: &str,
    ) -> Result<OwnedMutexGuard<()>, String> {
        let op = self.operation(profile_id).await;
        let guard = op.gate.clone().try_lock_owned()
            .map_err(|_| "another profile operation is in progress".to_string())?;
        if self.shutting_down.load(Ordering::SeqCst) {
            return Err("application is closing".into());
        }
        Ok(guard)
    }

    pub(crate) async fn begin_shutdown(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        for op in self.operations.lock().await.values() {
            op.cancel();
        }
        for session in self.sessions.lock().await.values() {
            session.stop_requested.store(true, Ordering::SeqCst);
        }
    }

    async fn stop_operation(&self, profile_id: &str) -> OwnedMutexGuard<()> {
        let op = self.operation(profile_id).await;
        op.cancel();
        op.gate.clone().lock_owned().await
    }

    /// True while the profile has a ChemSSH session that is starting or running.
    pub(crate) async fn is_profile_running(&self, profile_id: &str) -> bool {
        let session = self.sessions.lock().await.get(profile_id).cloned();
        match session {
            Some(session) => session.status.lock().await.running,
            None => false,
        }
    }

    /// Non-blocking count of currently running/starting ChemSSH sessions.
    pub fn active_count(&self) -> usize {
        let Ok(sessions) = self.sessions.try_lock() else {
            return 0;
        };
        sessions
            .values()
            .filter(|session| {
                session
                    .status
                    .try_lock()
                    .map(|status| status.running)
                    .unwrap_or(true)
            })
            .count()
    }

    async fn ensure_log_tx(&self, profile_id: &str) -> broadcast::Sender<(u64, String)> {
        let mut txs = self.log_txs.lock().await;
        txs.entry(profile_id.to_string())
            .or_insert_with(|| broadcast::channel(512).0)
            .clone()
    }

    async fn next_log_stream_gen(&self, profile_id: &str) -> (Arc<AtomicU64>, u64) {
        let counter = {
            let mut gens = self.log_stream_gens.lock().await;
            gens.entry(profile_id.to_string())
                .or_insert_with(|| Arc::new(AtomicU64::new(0)))
                .clone()
        };
        let gen = counter.fetch_add(1, Ordering::SeqCst) + 1;
        (counter, gen)
    }

    pub async fn push_log(
        &self,
        profile_id: &str,
        profile_name: &str,
        launcher_logs: &LauncherLogStore,
        line: impl Into<String>,
    ) {
        let raw = line.into();
        let timestamp = LauncherLogStore::timestamp();
        let tx = self.ensure_log_tx(profile_id).await;
        let mut logs_map = self.profile_logs.lock().await;
        let buf = logs_map
            .entry(profile_id.to_string())
            .or_insert_with(|| ProfileLogBuffer {
                base_seq: 0,
                lines: VecDeque::with_capacity(256),
            });
        for line in raw.trim_end_matches('\r').lines().filter(|line| !line.is_empty()) {
            let entry = format!("{timestamp} {line}");
            let seq = buf.push(entry.clone());
            let _ = tx.send((seq, entry));
            launcher_logs.push_at(&timestamp, &format!("[{profile_name}] {line}"));
        }
    }

    pub async fn set_failure(&self, profile_id: &str, err: String) {
        self.last_failures
            .lock()
            .await
            .insert(profile_id.to_string(), err);
    }

    pub async fn clear_failure(&self, profile_id: &str) {
        self.last_failures.lock().await.remove(profile_id);
    }

    pub async fn status(&self, profile_id: &str) -> Option<SessionStatus> {
        if profile_id.is_empty() {
            let active_id = self.active_profile_id.lock().await.clone();
            if let Some(id) = active_id {
                if let Some(s) = self.sessions.lock().await.get(&id).cloned() {
                    let st = s.status.lock().await.clone();
                    if st.running {
                        return Some(st);
                    }
                }
            }
            let sessions: Vec<Arc<ActiveSession>> =
                self.sessions.lock().await.values().cloned().collect();
            for s in sessions {
                let st = s.status.lock().await.clone();
                if st.running {
                    return Some(st);
                }
            }
            return None;
        }
        let session = self.sessions.lock().await.get(profile_id).cloned()?;
        let st = session.status.lock().await.clone();
        Some(st)
    }

    pub async fn activate(&self, profile_id: &str) {
        *self.active_profile_id.lock().await = Some(profile_id.to_string());
    }

    pub async fn activate_if_none(&self, profile_id: &str) {
        let mut active = self.active_profile_id.lock().await;
        if active.is_none() {
            *active = Some(profile_id.to_string());
        }
    }

    #[cfg(test)]
    pub(crate) async fn insert_active_for_test(
        &self,
        profile_id: String,
        session: Arc<ActiveSession>,
    ) {
        self.sessions
            .lock()
            .await
            .insert(profile_id.clone(), session);
        *self.active_profile_id.lock().await = Some(profile_id);
    }

    pub(crate) async fn is_same_session(&self, target: &Arc<ActiveSession>) -> bool {
        self.sessions
            .lock()
            .await
            .get(&target.profile_id)
            .map(|current| Arc::ptr_eq(current, target))
            .unwrap_or(false)
    }

    pub(crate) async fn find_for_proxy_request(
        &self,
        query_profile_id: Option<&str>,
        req_path: &str,
        referer: Option<&str>,
    ) -> Option<Arc<ActiveSession>> {
        let sessions = self.sessions.lock().await.clone();
        let mut selected = None::<Arc<ActiveSession>>;
        let mut select = |candidate: Option<Arc<ActiveSession>>| -> Option<()> {
            let candidate = candidate?;
            if selected.as_ref().is_some_and(|old| old.profile_id != candidate.profile_id) {
                return None;
            }
            selected = Some(candidate);
            Some(())
        };
        if let Some(pid) = query_profile_id.map(str::trim).filter(|s| !s.is_empty()) {
            select(sessions.get(pid).cloned())?;
        }
        if let Some(slug) = profile_proxy_slug_from_path(req_path) {
            select(match_session_by_slug(&sessions, &slug))?;
        }
        if let Some(ref_val) = referer {
            if let Ok(parsed) = Url::parse(ref_val) {
                for (k, v) in parsed.query_pairs() {
                    if k == "profile_id" && !v.trim().is_empty() {
                        select(sessions.get(v.trim()).cloned())?;
                    }
                }
                if let Some(slug) = profile_proxy_slug_from_path(parsed.path()) {
                    select(match_session_by_slug(&sessions, &slug))?;
                }
            }
        }
        if selected.is_some() {
            return selected;
        }

        // Bare routes from older pages may lack identifiers. Never send an
        // unscoped request (possibly containing credentials) to a guessed
        // profile when more than one forwarding session exists.
        let mut eligible = None;
        for session in sessions.values() {
            if session.is_forwarding().await {
                if eligible.is_some() {
                    return None;
                }
                eligible = Some(Arc::clone(session));
            }
        }
        eligible
    }

    pub async fn all_statuses(&self) -> Vec<SessionStatus> {
        let sessions: Vec<Arc<ActiveSession>> =
            self.sessions.lock().await.values().cloned().collect();
        let mut out = Vec::with_capacity(sessions.len());
        for s in sessions {
            out.push(s.status.lock().await.clone());
        }
        out
    }

    pub async fn logs(&self, profile_id: &str) -> Vec<String> {
        self.profile_logs
            .lock()
            .await
            .get(profile_id)
            .map(ProfileLogBuffer::all_lines)
            .unwrap_or_default()
    }

    pub async fn logs_since(&self, profile_id: &str, after_seq: u64) -> LogPollResponse {
        let guard = self.profile_logs.lock().await;
        match guard.get(profile_id) {
            Some(buf) => {
                let (lines, last_seq, reset) = buf.slice_since(after_seq);
                LogPollResponse {
                    profile_id: profile_id.to_string(),
                    lines,
                    last_seq,
                    reset,
                }
            }
            None => LogPollResponse {
                profile_id: profile_id.to_string(),
                lines: Vec::new(),
                last_seq: 0,
                reset: after_seq == 0,
            },
        }
    }

    pub async fn subscribe_logs(&self, profile_id: &str) -> broadcast::Receiver<(u64, String)> {
        self.ensure_log_tx(profile_id).await.subscribe()
    }

    /// Subscribes to the live broadcast channel *before* taking the snapshot so
    /// no lines pushed concurrently are missed between replay and live delivery.
    pub async fn logs_snapshot_and_subscribe(
        &self,
        profile_id: &str,
    ) -> (Vec<String>, u64, broadcast::Receiver<(u64, String)>) {
        let rx = self.subscribe_logs(profile_id).await;
        let guard = self.profile_logs.lock().await;
        let (lines, last_seq) = guard
            .get(profile_id)
            .map(|buf| (buf.all_lines(), buf.last_seq()))
            .unwrap_or_else(|| (Vec::new(), 0));
        (lines, last_seq, rx)
    }

    /// Stops launcher-owned tunnels, reverse proxies, bridge files, SSH connections, and local
    /// child processes during application exit without terminating remote ChemSSH servers.
    pub async fn stop_all_on_exit(self: &Arc<Self>) {
        self.begin_shutdown().await;
        let operations = self.operations.lock().await.clone();
        let mut tasks = tokio::task::JoinSet::new();
        for (profile_id, op) in operations {
            let manager = Arc::clone(self);
            tasks.spawn(async move {
                let _guard = op.gate.lock().await;
                // Startup may have registered the session while shutdown was
                // waiting for this profile's operation to finish.
                let Some(session) = manager.sessions.lock().await.get(&profile_id).cloned() else {
                    return;
                };
                session.stop_requested.store(true, Ordering::SeqCst);
                match &session.backend {
                    SessionBackend::Remote { .. } => cleanup_remote_backend(&session).await,
                    SessionBackend::Local { child, .. } => {
                        if let Some(mut child) = child.lock().await.take() {
                            let _ = child.kill().await;
                        }
                    }
                }
                reset_status(&mut *session.status.lock().await, "stopped", None);
            });
        }
        while tasks.join_next().await.is_some() {}
    }
}

fn match_session_by_slug(
    sessions: &HashMap<String, Arc<ActiveSession>>,
    slug: &str,
) -> Option<Arc<ActiveSession>> {
    if let Some(found) = sessions.get(slug) {
        return Some(Arc::clone(found));
    }
    // Legacy name prefixes are supported only when unambiguous.
    let mut matches = sessions.values().filter(|session| {
        profile_proxy_slug(session.profile()).eq_ignore_ascii_case(slug)
    });
    let found = matches.next()?;
    matches.next().is_none().then(|| Arc::clone(found))
}

pub(crate) fn load_ssh_credentials_from(
    secrets: &dyn SecretStore,
    profile: &Profile,
) -> Result<SshCredentials, String> {
    let load = |enabled, key| {
        if enabled {
            secrets.get(&profile.id, key).map_err(|e| e.to_string())
        } else {
            Ok(None)
        }
    };
    let password = load(profile.has_password, KEY_PASSWORD)?;
    let private_key_passphrase = load(profile.has_private_key_passphrase, KEY_PRIVATE_PASSPHRASE)?;
    Ok(SshCredentials {
        password,
        private_key_passphrase,
    })
}

pub(crate) fn load_ssh_credentials(
    state: &AppState,
    profile: &Profile,
) -> Result<SshCredentials, String> {
    load_ssh_credentials_from(state.secrets.as_ref(), profile)
}

fn load_security_token(state: &AppState, profile: &Profile) -> Result<Option<String>, String> {
    if !profile.has_security_token {
        return Ok(None);
    }
    let token = state
        .secrets
        .get(&profile.id, KEY_SECURITY_TOKEN)
        .map_err(|e| e.to_string())?;
    if token.as_deref().map(str::trim).unwrap_or("").is_empty() {
        return Err(
            "profile enables security token, but no token is stored in the credential vault".into(),
        );
    }
    Ok(token)
}

fn build_health_check_target(profile: &Profile) -> (String, HealthOptions) {
    // Health is a reachability hint, never a place to send a credential.
    // Preserve non-auth query parameters of custom health paths.
    let raw = profile.health_url();
    let url = Url::parse(&raw).map(|mut url| {
        let pairs: Vec<_> = url.query_pairs()
            .filter(|(key, _)| !matches!(key.as_ref(), "token" | "access_token" | "chemssh_token"))
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
        url.to_string()
    }).unwrap_or(raw);
    (url, HealthOptions::default())
}

#[tauri::command]
pub async fn test_profile_connection(
    state: State<'_, AppState>,
    profile_id: String,
    host_key_policy: Option<HostKeyPolicy>,
) -> Result<ConnectionTestResult, String> {
    let profile = state.profiles.get(&profile_id).map_err(|e| e.to_string())?;
    let profile_gate = state.sessions.lock_for_profile_connection(&profile.id).await?;
    let profile = state.profiles.get(&profile.id).map_err(|e| e.to_string())?;
    if profile.is_local() {
        return Ok(ConnectionTestResult {
            ok: true,
            message: format!("Local profile targets {}", profile.browser_url()),
        });
    }
    let creds = load_ssh_credentials(&state, &profile)?;
    drop(profile_gate);
    let verifier = KnownHostsVerifier::new(
        &state.known_hosts_path,
        &profile.ssh_host,
        profile.ssh_port,
        host_key_policy.unwrap_or(HostKeyPolicy::Strict),
    );
    match SshConnection::connect(&profile, &creds, verifier).await {
        Ok(conn) => {
            conn.disconnect().await;
            Ok(ConnectionTestResult {
                ok: true,
                message: "SSH connection and authentication succeeded".into(),
            })
        }
        Err(err) => Err(format_ssh_error(err)),
    }
}

#[tauri::command]
pub async fn start_session(
    state: State<'_, AppState>,
    profile_id: String,
    host_key_policy: Option<HostKeyPolicy>,
) -> Result<SessionStatus, String> {
    let profile = state.profiles.get(&profile_id).map_err(|e| e.to_string())?;
    profile.validate().map_err(|e| e.to_string())?;

    let op = state.sessions.operation(&profile.id).await;
    let mut cancel = op.cancel_start.subscribe();
    let Ok(guard) = op.gate.clone().try_lock_owned() else {
        return match state.sessions.status(&profile.id).await {
            Some(st) if st.phase == "starting" => Ok(st),
            _ => Err("another session or installation operation is in progress".into()),
        };
    };
    if state.sessions.shutting_down.load(Ordering::SeqCst) {
        return Err("application is closing".into());
    }
    let profile = state.profiles.get(&profile.id).map_err(|e| e.to_string())?;
    profile.validate().map_err(|e| e.to_string())?;
    let existing = state
        .sessions
        .sessions
        .lock()
        .await
        .get(&profile.id)
        .cloned();
    if let Some(session) = existing {
        let snapshot = session.status.lock().await.clone();
        if snapshot.running {
            if session.profile() != &profile {
                return Err(
                    "profile settings changed; stop the existing session before using new settings"
                        .into(),
                );
            }
            if snapshot.phase == "starting" {
                state.sessions.activate(&profile.id).await;
                return Ok(snapshot);
            }
            let paused_disconnected = if snapshot.phase == "paused" {
                if let Some(conn) = session.remote_connection() {
                    !conn.probe_alive(SSH_LIVENESS_TIMEOUT).await
                } else {
                    false
                }
            } else {
                false
            };
            if should_reconnect_failed_remote_session(profile.is_local(), &snapshot) || paused_disconnected {
                state
                    .sessions
                    .push_log(
                        &profile.id,
                        &profile.name,
                        &state.launcher_logs,
                        "[session] replacing failed remote connection before retry",
                    )
                    .await;
                session.stop_requested.store(true, Ordering::SeqCst);
                let _ = tokio::time::timeout(
                    CLEANUP_IO_TIMEOUT,
                    state.chemssh_bridge.close_for_profile(
                        &profile.id,
                        &state.sftp,
                        &state.sftp_sync,
                        &state.launcher_logs,
                    ),
                )
                .await;
                cleanup_remote_backend(&session).await;
                let mut sessions = state.sessions.sessions.lock().await;
                if sessions
                    .get(&profile.id)
                    .is_some_and(|current| Arc::ptr_eq(current, &session))
                {
                    sessions.remove(&profile.id);
                }
            } else {
                return resume_or_reuse_session(&state, session.profile(), Arc::clone(&session))
                    .await;
            }
        }
    }

    let security_token = load_security_token(&state, &profile)?;
    state.sessions.clear_failure(&profile.id).await;
    if profile.is_local() {
        start_local_session(&state, profile, security_token, &mut cancel).await
    } else {
        start_remote_session(
            &state,
            profile,
            security_token,
            host_key_policy,
            guard,
            cancel,
            false,
        )
        .await
    }
}

fn should_reconnect_failed_remote_session(is_local: bool, status: &SessionStatus) -> bool {
    !is_local && status.running && status.phase == "failed"
}

const STARTUP_SSH_TIMEOUT: Duration = Duration::from_secs(5);

async fn bounded_startup_ssh<T>(
    future: impl std::future::Future<Output = Result<T, SshError>>,
) -> Result<T, String> {
    tokio::time::timeout(STARTUP_SSH_TIMEOUT, future)
        .await
        .map_err(|_| "SSH startup operation timed out".to_string())?
        .map_err(|err| err.to_string())
}

async fn resume_or_reuse_session(
    state: &AppState,
    profile: &Profile,
    session: Arc<ActiveSession>,
) -> Result<SessionStatus, String> {
    state.sessions.activate(&profile.id).await;

    let snapshot = session.status.lock().await.clone();
    if snapshot.forwarding_active && snapshot.phase == "ready" {
        let mut st = session.status.lock().await;
        st.open_seq = NEXT_OPEN_SEQ.fetch_add(1, Ordering::SeqCst);
        st.auto_reconnected = false;
        st.url = session_proxy_url(&state.proxy_base_url, profile, st.open_seq);
        st.local_url = profile.browser_url();
        let snapshot = st.clone();
        drop(st);
        state
            .sessions
            .push_log(
                &profile.id,
                &profile.name,
                &state.launcher_logs,
                "[session] reusing active ChemSSH session",
            )
            .await;
        return Ok(snapshot);
    }

    // A failed startup probe is retryable over the current tunnel; a paused
    // local session only needs to enable proxy routing again.
    if snapshot.forwarding_active || profile.is_local() {
        let snapshot = {
            let mut status = session.status.lock().await;
            prepare_health_attempt(&mut status, state, profile);
            status.clone()
        };
        let token = session.security_token().map(str::to_owned);
        spawn_health_check_task(
            state.clone(),
            session,
            profile.clone(),
            token,
            snapshot.open_seq,
        );
        return Ok(snapshot);
    }

    // Forwarding was paused while SSH connection stayed alive: resume forwarding.
    if let Err(err) = check_port_available(&profile.local_host, profile.local_port) {
        let suggestions = suggest_free_ports(&profile.local_host, profile.local_port, 3);
        let msg = format!("{err}; suggested free ports: {suggestions:?}");
        state.sessions.set_failure(&profile.id, msg.clone()).await;
        return Err(msg);
    }

    let SessionBackend::Remote {
        connection,
        tunnel,
        reverse_proxy,
        proxy_bridge_path,
        security_token,
        ..
    } = &session.backend
    else {
        let st = session.status.lock().await.clone();
        return Ok(st);
    };

    let (remote_host, remote_port) = session.remote_target().await;
    let new_tunnel = connection
        .start_local_tunnel(
            &profile.local_host,
            profile.local_port,
            remote_host,
            remote_port,
        )
        .await
        .map_err(|e| e.to_string())?;
    *tunnel.lock().await = Some(new_tunnel);

    let mut extra_warnings = Vec::new();
    let mut local_proxy_update: Option<LocalProxyStatus> = None;
    if profile.proxy_active() && reverse_proxy.lock().await.is_none() {
        let lp = profile.local_proxy.normalized();
        let mut lps = LocalProxyStatus {
            enabled: true,
            ..Default::default()
        };
        match bounded_startup_ssh(connection.start_reverse_proxy(lp.address())).await {
            Ok(ch) => {
                let url = ch.proxy_url.clone();
                lps.active = true;
                lps.proxy_url = Some(url.clone());
                match bounded_startup_ssh(connection.open_sftp()).await {
                    Ok(sftp) => {
                        match bounded_startup_ssh(write_proxy_bridge(
                            &sftp,
                            profile.remote_port,
                            &url,
                            &lp.no_proxy,
                        ))
                        .await
                        {
                            Ok(path) => {
                                lps.bridge = true;
                                lps.bridge_path = Some(path.clone());
                                *proxy_bridge_path.lock().await = Some(path);
                            }
                            Err(err) => {
                                let m = format!("proxy bridge write failed (degraded): {err}");
                                extra_warnings.push(m.clone());
                                lps.error = Some(m);
                            }
                        }
                    }
                    Err(err) => {
                        let m = format!("proxy bridge sftp open failed (degraded): {err}");
                        extra_warnings.push(m.clone());
                        lps.error = Some(m);
                    }
                }
                *reverse_proxy.lock().await = Some(ch);
            }
            Err(err) => {
                let m = format!("reverse proxy channel failed (degraded): {err}");
                extra_warnings.push(m.clone());
                lps.error = Some(m);
            }
        }
        local_proxy_update = Some(lps);
    }

    for warning in &extra_warnings {
        state.sessions.push_log(
            &profile.id, &profile.name, &state.launcher_logs, format!("[warn] {warning}"),
        ).await;
    }

    let snapshot = {
        let mut st = session.status.lock().await;
        prepare_health_attempt(&mut st, state, profile);
        for w in extra_warnings {
            st.warnings.push(w);
        }
        if let Some(lps) = local_proxy_update {
            st.local_proxy = lps;
        }
        st.clone()
    };

    state
        .sessions
        .push_log(
            &profile.id,
            &profile.name,
            &state.launcher_logs,
            "[session] resumed paused local forwarding",
        )
        .await;

    spawn_health_check_task(
        state.clone(),
        Arc::clone(&session),
        profile.clone(),
        security_token.clone(),
        snapshot.open_seq,
    );

    Ok(snapshot)
}

fn is_verified_auth_challenge(error: &SshError) -> bool {
    matches!(error, SshError::IdentityHttpStatus { status: 401 | 403, owner_verified: true })
}

fn proof_backed_identity_is_reachable(result: Result<ChemSshIdentity, SshError>) -> bool {
    match result {
        Ok(_) => true,
        Err(error) => is_verified_auth_challenge(&error),
    }
}

async fn inspect_local_endpoint(
    profile: &Profile,
    token: Option<&str>,
) -> Result<(Option<ChemSshIdentity>, Option<LocalControlIdentity>), String> {
    let owned = fetch_local_control_identity(&profile.local_host, profile.local_port).await;
    let host = owned.as_ref().map(|proof| proof.dial_address.ip().to_string())
        .unwrap_or_else(|| profile.local_host.clone());
    // A successful health probe, OR an unauthenticated identity document,
    // never grants the HTTP listener access to the stored secret.
    let proof = owned.as_ref().and_then(|owner| owner.proof.as_ref());
    let identity = match proof {
        Some(proof) => fetch_owned_local_identity(proof, token).await,
        None => fetch_local_identity(&host, profile.local_port, None).await,
    };
    match identity {
        Ok(identity) if !identity.workspace_root.is_empty() => {
            if owned.as_ref().is_some_and(|proof| {
                proof.pid != identity.pid || proof.workspace_root != identity.workspace_root
            }) {
                return Err("local ChemSSH identity does not match the owner-only endpoint".into());
            }
            if token.is_some() && proof.is_none() {
                return Err("refusing to send the configured token: local ChemSSH ownership could not be verified".into());
            }
            Ok((Some(identity), owned))
        }
        Err(error)
            if is_verified_auth_challenge(&error) && token.is_none()
                && owned.as_ref().is_some_and(|owner| owner.auth_required) =>
        {
            // Publish the login page, but no authenticated identity/bridge yet.
            Ok((None, owned))
        }
        Err(err) => Err(err.to_string()),
        Ok(_) => Err("local ChemSSH identity did not provide a workspace".into()),
    }
}

async fn start_local_session(
    state: &AppState,
    profile: Profile,
    security_token: Option<String>,
    cancel: &mut watch::Receiver<u64>,
) -> Result<SessionStatus, String> {
    state
        .chemssh_bridge
        .close_for_profile(
            &profile.id,
            &state.sftp,
            &state.sftp_sync,
            &state.launcher_logs,
        )
        .await;
    let browser_url = profile.browser_url();
    let mut warnings = profile.warnings();
    if let Some(pw) = port_warning(&profile) {
        warnings.push(pw);
    }

    state
        .sessions
        .push_log(
            &profile.id,
            &profile.name,
            &state.launcher_logs,
            format!("start requested for {}", profile.name),
        )
        .await;

    // An arbitrary HTTP 200/404 (including a custom health URL) cannot
    // identify the service already occupying the configured endpoint.
    let verified = tokio::select! {
        biased;
        _ = cancel.changed() => return Err("session start canceled".into()),
        result = tokio::time::timeout(
            LOCAL_PROBE_TIMEOUT + LOCAL_PROBE_TIMEOUT,
            inspect_local_endpoint(&profile, security_token.as_deref()),
        ) => result.ok().and_then(Result::ok),
    };
    if let Some((identity, proof)) = verified {
        state
            .sessions
            .push_log(
                &profile.id,
                &profile.name,
                &state.launcher_logs,
                format!("[session] local ChemSSH already healthy at {}; reusing existing service", redact_health_url(&browser_url)),
            )
            .await;

        let open_seq = NEXT_OPEN_SEQ.fetch_add(1, Ordering::SeqCst);
        let proxy_url = session_proxy_url(&state.proxy_base_url, &profile, open_seq);
        let ready_status = SessionStatus {
            profile_id: profile.id.clone(),
            name: profile.name.clone(),
            running: true,
            forwarding: true,
            forwarding_active: true,
            open_seq,
            open_browser: profile.open_browser,
            auto_reconnected: false,
            phase: "ready".into(),
            url: proxy_url,
            local_url: browser_url,
            warnings,
            local_proxy: LocalProxyStatus::default(),
            last_error: None,
        };
        let active = Arc::new(ActiveSession {
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            status: Mutex::new(ready_status.clone()),
            backend: SessionBackend::Local {
                profile: profile.clone(),
                child: Mutex::new(None),
                security_token: security_token.clone(),
            },
            stop_requested: AtomicBool::new(false),
            remote_pid: Mutex::new(0),
            workspace_root: Mutex::new(String::new()),
            expected_workspace_root: Mutex::new(None),
            authentication: Mutex::new(SessionAuthentication::default()),
        });
        if let Some(owner) = proof {
            if let Some(proof) = owner.proof {
                if !active.pin_owner(owner.pid, &owner.workspace_root, proof).await {
                    return Err("local ChemSSH ownership changed".into());
                }
            }
        }
        if let Some(identity) = identity {
            if !active.bind_identity(identity.pid, identity.workspace_root).await {
                return Err("local ChemSSH identity changed".into());
            }
        }
        state
            .sessions
            .sessions
            .lock()
            .await
            .insert(profile.id.clone(), Arc::clone(&active));
        state.sessions.activate(&profile.id).await;
        spawn_liveness_monitor(state.clone(), active);
        return Ok(ready_status);
    }

    if let Err(err) = check_port_available(&profile.local_host, profile.local_port) {
        let suggestions = suggest_free_ports(&profile.local_host, profile.local_port, 3);
        let msg = format!("{err}; suggested free ports: {suggestions:?}");
        state
            .sessions
            .push_log(
                &profile.id,
                &profile.name,
                &state.launcher_logs,
                format!("[error] {msg}"),
            )
            .await;
        state.sessions.set_failure(&profile.id, msg.clone()).await;
        return Err(msg);
    }

    let local_cmd = assemble_local_command(&profile);
    if local_cmd.trim().is_empty() {
        let msg = "local ChemSSH is not running and no start command is configured".to_string();
        state
            .sessions
            .push_log(
                &profile.id,
                &profile.name,
                &state.launcher_logs,
                format!("[error] {msg}"),
            )
            .await;
        state.sessions.set_failure(&profile.id, msg.clone()).await;
        return Err(msg);
    }
    let mut cmd = build_local_shell_command(&local_cmd);
    if cancel.has_changed().unwrap_or(true) || state.sessions.shutting_down.load(Ordering::SeqCst) {
        return Err("session start canceled".into());
    }
    cmd.kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            let msg = format!("failed to launch local ChemSSH command: {e}");
            state
                .sessions
                .push_log(
                    &profile.id,
                    &profile.name,
                    &state.launcher_logs,
                    format!("[error] {msg}"),
                )
                .await;
            return Err(msg);
        }
    };
    state
        .sessions
        .push_log(
            &profile.id,
            &profile.name,
            &state.launcher_logs,
            format!("starting {} at {browser_url}", profile.name),
        )
        .await;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let open_seq = NEXT_OPEN_SEQ.fetch_add(1, Ordering::SeqCst);
    let proxy_url = session_proxy_url(&state.proxy_base_url, &profile, open_seq);
    let initial_status = SessionStatus {
        profile_id: profile.id.clone(),
        name: profile.name.clone(),
        running: true,
        forwarding: true,
        forwarding_active: true,
        open_seq,
        open_browser: profile.open_browser,
        auto_reconnected: false,
        phase: "starting".into(),
        url: proxy_url,
        local_url: browser_url,
        warnings: warnings.clone(),
        local_proxy: LocalProxyStatus::default(),
        last_error: None,
    };

    let active = Arc::new(ActiveSession {
        profile_id: profile.id.clone(),
        profile_name: profile.name.clone(),
        status: Mutex::new(initial_status.clone()),
        backend: SessionBackend::Local {
            profile: profile.clone(),
            child: Mutex::new(Some(child)),
            security_token: security_token.clone(),
        },
        stop_requested: AtomicBool::new(false),
        remote_pid: Mutex::new(0),
        workspace_root: Mutex::new(String::new()),
            expected_workspace_root: Mutex::new(None),
            authentication: Mutex::new(SessionAuthentication::default()),
    });

    for w in &warnings {
        state
            .sessions
            .push_log(
                &profile.id,
                &profile.name,
                &state.launcher_logs,
                format!("[warn] {w}"),
            )
            .await;
    }

    state
        .sessions
        .sessions
        .lock()
        .await
        .insert(profile.id.clone(), Arc::clone(&active));
    state.sessions.activate(&profile.id).await;

    if let Some(out) = stdout {
        spawn_pipe_log_reader(
            out,
            profile.id.clone(),
            profile.name.clone(),
            Arc::clone(&state.sessions),
            Arc::clone(&state.launcher_logs),
        );
    }
    if let Some(err) = stderr {
        spawn_pipe_log_reader(
            err,
            profile.id.clone(),
            profile.name.clone(),
            Arc::clone(&state.sessions),
            Arc::clone(&state.launcher_logs),
        );
    }

    // Monitor local process exit
    let monitor_session = Arc::clone(&active);
    let sessions_mgr = Arc::clone(&state.sessions);
    let launcher_logs = Arc::clone(&state.launcher_logs);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if monitor_session.stop_requested.load(Ordering::SeqCst) {
                break;
            }
            let exit_res = {
                let SessionBackend::Local { child, .. } = &monitor_session.backend else {
                    break;
                };
                let mut guard = child.lock().await;
                match guard.as_mut() {
                    Some(proc_child) => match proc_child.try_wait() {
                        Ok(Some(status)) => {
                            *guard = None;
                            Some(Ok(status))
                        }
                        Ok(None) => None,
                        Err(e) => {
                            *guard = None;
                            Some(Err(e))
                        }
                    },
                    None => break,
                }
            };
            if let Some(res) = exit_res {
                let msg = match res {
                    Ok(status) => format!("[session] local process exited with status {status}"),
                    Err(ref err) => format!("[session] local process wait error: {err}"),
                };
                sessions_mgr
                    .push_log(
                        &monitor_session.profile_id,
                        &monitor_session.profile_name,
                        &launcher_logs,
                        msg.clone(),
                    )
                    .await;
                let keep_alive = match res {
                    Ok(status) if status.success() => true,
                    _ => false,
                };
                if !keep_alive {
                    let mut st = monitor_session.status.lock().await;
                    st.running = false;
                    st.forwarding = false;
                    st.forwarding_active = false;
                    st.phase = "stopped".into();
                    st.last_error = Some(msg.clone());
                    sessions_mgr
                        .set_failure(&monitor_session.profile_id, msg)
                        .await;
                }
                break;
            }
        }
    });

    spawn_health_check_task(
        state.clone(),
        Arc::clone(&active),
        profile,
        security_token,
        initial_status.open_seq,
    );
    spawn_liveness_monitor(state.clone(), active);

    Ok(initial_status)
}

async fn start_remote_session(
    state: &AppState,
    profile: Profile,
    security_token: Option<String>,
    host_key_policy: Option<HostKeyPolicy>,
    guard: OwnedMutexGuard<()>,
    mut cancel: watch::Receiver<u64>,
    auto_reconnect: bool,
) -> Result<SessionStatus, String> {
    state
        .chemssh_bridge
        .close_for_profile(
            &profile.id,
            &state.sftp,
            &state.sftp_sync,
            &state.launcher_logs,
        )
        .await;
    state
        .sessions
        .push_log(
            &profile.id,
            &profile.name,
            &state.launcher_logs,
            format!("start requested for {}", profile.name),
        )
        .await;
    if let Err(err) = check_port_available(&profile.local_host, profile.local_port) {
        let suggestions = suggest_free_ports(&profile.local_host, profile.local_port, 3);
        let msg = format!("{err}; suggested free ports: {suggestions:?}");
        state
            .sessions
            .push_log(
                &profile.id,
                &profile.name,
                &state.launcher_logs,
                format!("[error] {msg}"),
            )
            .await;
        state.sessions.set_failure(&profile.id, msg.clone()).await;
        return Err(msg);
    }

    let mut warnings = profile.warnings();
    if let Some(pw) = port_warning(&profile) {
        warnings.push(pw);
    }

    let creds = match load_ssh_credentials(state, &profile) {
        Ok(creds) => creds,
        Err(err) => {
            state
                .sessions
                .push_log(
                    &profile.id,
                    &profile.name,
                    &state.launcher_logs,
                    format!("[error] {err}"),
                )
                .await;
            return Err(err);
        }
    };
    let verifier = KnownHostsVerifier::new(
        &state.known_hosts_path,
        &profile.ssh_host,
        profile.ssh_port,
        host_key_policy.unwrap_or(HostKeyPolicy::Strict),
    );

    let connect_result = tokio::select! {
        biased;
        _ = cancel.changed() => return Err("session start canceled".into()),
        result = SshConnection::connect(&profile, &creds, verifier) => result,
    };
    let connection = match connect_result {
        Ok(conn) => Arc::new(conn),
        Err(err) => {
            state
                .sessions
                .push_log(
                    &profile.id,
                    &profile.name,
                    &state.launcher_logs,
                    format!("SSH connection failed for {}: {err}", profile.name),
                )
                .await;
            return Err(format_ssh_error(err));
        }
    };
    state
        .sessions
        .push_log(
            &profile.id,
            &profile.name,
            &state.launcher_logs,
            format!("SSH connection OK for {}", profile.name),
        )
        .await;

    // Everything past the SSH handshake runs in the background so the UI gets an
    // immediate "starting" status; the host-key prompt above stays synchronous.
    let browser_url = profile.browser_url();
    let open_seq = NEXT_OPEN_SEQ.fetch_add(1, Ordering::SeqCst);
    let proxy_url = session_proxy_url(&state.proxy_base_url, &profile, open_seq);
    let initial_status = SessionStatus {
        profile_id: profile.id.clone(),
        name: profile.name.clone(),
        running: true,
        forwarding: false,
        forwarding_active: false,
        open_seq,
        open_browser: profile.open_browser,
        auto_reconnected: auto_reconnect,
        phase: "starting".into(),
        url: proxy_url,
        local_url: browser_url,
        warnings: warnings.clone(),
        local_proxy: LocalProxyStatus {
            enabled: profile.proxy_active(),
            ..Default::default()
        },
        last_error: None,
    };

    let active = Arc::new(ActiveSession {
        profile_id: profile.id.clone(),
        profile_name: profile.name.clone(),
        status: Mutex::new(initial_status.clone()),
        backend: SessionBackend::Remote {
            profile: profile.clone(),
            connection: Arc::clone(&connection),
            tunnel: Mutex::new(None),
            reverse_proxy: Mutex::new(None),
            proxy_bridge_path: Mutex::new(None),
            security_token: security_token.clone(),
        },
        stop_requested: AtomicBool::new(false),
        remote_pid: Mutex::new(0),
        workspace_root: Mutex::new(String::new()),
            expected_workspace_root: Mutex::new(None),
            authentication: Mutex::new(SessionAuthentication::default()),
    });

    for w in &warnings {
        state
            .sessions
            .push_log(
                &profile.id,
                &profile.name,
                &state.launcher_logs,
                format!("[warn] {w}"),
            )
            .await;
    }

    state
        .sessions
        .sessions
        .lock()
        .await
        .insert(profile.id.clone(), Arc::clone(&active));
    if auto_reconnect {
        state.sessions.activate_if_none(&profile.id).await;
    } else {
        state.sessions.activate(&profile.id).await;
    }

    let state = state.clone();
    tokio::spawn(async move {
        let _guard = guard;
        finish_remote_startup(active, state, profile, security_token, cancel).await;
    });

    Ok(initial_status)
}

async fn fail_remote_startup(active: &Arc<ActiveSession>, state: &AppState, msg: String) {
    finish_failed_session_locked(state, active, msg).await;
    spawn_remote_session_reconnect(state.clone(), Arc::clone(active));
}

async fn finish_remote_startup(
    active: Arc<ActiveSession>,
    state: AppState,
    profile: Profile,
    security_token: Option<String>,
    mut cancel: watch::Receiver<u64>,
) {
    let sessions = Arc::clone(&state.sessions);
    let logs = Arc::clone(&state.launcher_logs);
    let SessionBackend::Remote {
        connection,
        tunnel,
        reverse_proxy,
        proxy_bridge_path,
        ..
    } = &active.backend
    else {
        return;
    };

    if cancel.has_changed().unwrap_or(true) || active.stop_requested.load(Ordering::SeqCst) {
        return;
    }
    // Optional local network proxy: failure must degrade with warning, never fail the session.
    let mut proxy_env = Vec::new();
    if profile.proxy_active() {
        let lp = profile.local_proxy.normalized();
        let mut local_proxy_status = LocalProxyStatus {
            enabled: true,
            ..Default::default()
        };
        let mut new_warnings: Vec<String> = Vec::new();
        match bounded_startup_ssh(connection.start_reverse_proxy(lp.address())).await {
            Ok(channel) => {
                let proxy_url = channel.proxy_url.clone();
                proxy_env = proxy_env_pairs(&proxy_url, &lp.no_proxy);
                local_proxy_status.active = true;
                local_proxy_status.proxy_url = Some(proxy_url.clone());
                sessions
                    .push_log(
                        &profile.id,
                        &profile.name,
                        &logs,
                        format!("local proxy active at {proxy_url}"),
                    )
                    .await;
                match bounded_startup_ssh(connection.open_sftp()).await {
                    Ok(sftp) => {
                        match bounded_startup_ssh(write_proxy_bridge(
                            &sftp,
                            profile.remote_port,
                            &proxy_url,
                            &lp.no_proxy,
                        ))
                        .await
                        {
                            Ok(path) => {
                                local_proxy_status.bridge = true;
                                local_proxy_status.bridge_path = Some(path.clone());
                                *proxy_bridge_path.lock().await = Some(path);
                            }
                            Err(err) => {
                                let msg = format!("proxy bridge write failed (degraded): {err}");
                                new_warnings.push(msg.clone());
                                local_proxy_status.error = Some(msg);
                            }
                        }
                    }
                    Err(err) => {
                        let msg = format!("proxy bridge sftp open failed (degraded): {err}");
                        new_warnings.push(msg.clone());
                        local_proxy_status.error = Some(msg);
                    }
                }
                *reverse_proxy.lock().await = Some(channel);
            }
            Err(err) => {
                let msg = format!("reverse proxy channel failed (degraded): {err}");
                new_warnings.push(msg.clone());
                local_proxy_status.error = Some(msg);
            }
        }
        for w in &new_warnings {
            sessions
                .push_log(&profile.id, &profile.name, &logs, format!("[warn] {w}"))
                .await;
        }
        let mut st = active.status.lock().await;
        st.warnings.extend(new_warnings);
        st.local_proxy = local_proxy_status;
    }
    if cancel.has_changed().unwrap_or(true) || active.stop_requested.load(Ordering::SeqCst) {
        return;
    }

    // Only the checked endpoint/workspace may be considered for reuse.
    // Never carry on after a failed or unrecognized port probe.
    let result = tokio::select! {
        biased;
        _ = cancel.changed() => return,
        result = connection.run_check_port_command(&profile, &proxy_env) => result,
    };
    let reusable_remote = match result {
        Ok(CheckPortResult::Available { workspace_root, dial_address }) => {
            if let Some(dial) = dial_address {
                if !active.select_remote_dial(dial).await {
                    fail_remote_startup(&active, &state, "remote check address conflicts with the profile".into()).await;
                    return;
                }
            }
            *active.expected_workspace_root.lock().await = workspace_root;
            sessions
                .push_log(
                    &profile.id,
                    &profile.name,
                    &logs,
                    "remote ChemSSH port is available; starting configured command",
                )
                .await;
            false
        }
        Ok(CheckPortResult::Reusable { workspace_root, verified_pid, proof }) => {
            *active.expected_workspace_root.lock().await = Some(workspace_root.clone());
            if let Some((pid, proof)) = verified_pid.zip(proof) {
                if !active.pin_owner(pid, &workspace_root, proof).await {
                    fail_remote_startup(&active, &state, "remote ChemSSH owner proof changed".into()).await;
                    return;
                }
            }
            let identity = tokio::select! {
                biased;
                _ = cancel.changed() => return,
                result = active.check_presented_identity(security_token.as_deref()) => result,
            };
            match identity {
                Ok(id) => {
                    sessions.push_log(&profile.id, &profile.name, &logs,
                        format!("verified reusable remote ChemSSH pid {}; opening tunnel", id.pid)).await;
                    true
                }
                Err(ref err) if security_token.is_none() && is_verified_auth_challenge(err) => {
                    sessions.push_log(&profile.id, &profile.name, &logs,
                        "verified remote endpoint is waiting for interactive authentication").await;
                    true
                }
                Err(err) => {
                    finish_failed_session_locked(
                        &state, &active,
                        format!("refusing to reuse remote port {}: {err}", profile.remote_port),
                    ).await;
                    return;
                }
            }
        }
        Ok(CheckPortResult::Rejected | CheckPortResult::OccupiedVerified { .. }) => {
            finish_failed_session_locked(
                &state, &active,
                format!("remote port check for {} rejected startup; check the workspace, port and installed ChemSSH version", profile.remote_port),
            ).await;
            return;
        }
        Err(err) => {
            fail_remote_startup(&active, &state, format!("remote port check failed: {err}")).await;
            return;
        }
    };
    if cancel.has_changed().unwrap_or(true) || active.stop_requested.load(Ordering::SeqCst) {
        return;
    }

    let (remote_host, remote_port) = active.remote_target().await;
    match connection
        .start_local_tunnel(
            &profile.local_host,
            profile.local_port,
            remote_host,
            remote_port,
        )
        .await
    {
        Ok(t) => {
            *tunnel.lock().await = Some(t);
            let mut st = active.status.lock().await;
            st.forwarding = true;
            st.forwarding_active = true;
            drop(st);
            sessions
                .push_log(
                    &profile.id,
                    &profile.name,
                    &logs,
                    format!("starting {} at {}", profile.name, redact_health_url(&profile.browser_url())),
                )
                .await;
        }
        Err(err) => {
            fail_remote_startup(&active, &state, err.to_string()).await;
            return;
        }
    }

    if cancel.has_changed().unwrap_or(true) || active.stop_requested.load(Ordering::SeqCst) {
        return;
    }
    if !reusable_remote {
        match bounded_startup_ssh(connection.start_remote_chemssh(&profile, &proxy_env)).await {
            Ok((_handle, mut out_rx, exit_rx)) => {
                let log_mgr = Arc::clone(&sessions);
                let launcher_logs = Arc::clone(&logs);
                let pid_copy = profile.id.clone();
                let pname_copy = profile.name.clone();
                tokio::spawn(async move {
                    while let Some(chunk) = out_rx.recv().await {
                        for line in chunk.lines() {
                            log_mgr
                                .push_log(&pid_copy, &pname_copy, &launcher_logs, line.to_string())
                                .await;
                        }
                    }
                });

                let watch_session = Arc::clone(&active);
                let watch_state = state.clone();
                tokio::spawn(async move {
                    let exit_res = exit_rx.await;
                    if watch_session.stop_requested.load(Ordering::SeqCst) {
                        return;
                    }
                    match exit_res {
                        Ok(Ok(Some(0))) => {
                            // Detached bootstrap exited successfully; health checks own liveness.
                            watch_state
                                .sessions
                                .push_log(
                                    &watch_session.profile_id,
                                    &watch_session.profile_name,
                                    &watch_state.launcher_logs,
                                    "[session] detached remote bootstrap exited cleanly; health checks now track ChemSSH",
                                )
                                .await;
                        }
                        other => {
                            let msg = match other {
                                Ok(Ok(Some(code))) => {
                                    format!("remote command exited with status {code}")
                                }
                                Ok(Err(reason)) => format!("remote command terminated: {reason}"),
                                Err(_) => "remote command monitor dropped".to_string(),
                                Ok(Ok(None)) => {
                                    "SSH channel closed without a remote exit status".into()
                                }
                            };
                            watch_state
                                .sessions
                                .push_log(
                                    &watch_session.profile_id,
                                    &watch_session.profile_name,
                                    &watch_state.launcher_logs,
                                    format!("[session] {msg}"),
                                )
                                .await;
                            // The service is already detached; an SSH channel failure is not
                            // authority to terminate it. Health monitoring determines liveness.
                        }
                    }
                });
            }
            Err(err) => {
                fail_remote_startup(&active, &state, err.to_string()).await;
                return;
            }
        }
    }
    if active.stop_requested.load(Ordering::SeqCst) {
        return;
    }

    let open_seq = active.status.lock().await.open_seq;
    spawn_health_check_task(
        state.clone(),
        Arc::clone(&active),
        profile,
        security_token,
        open_seq,
    );
    spawn_liveness_monitor(state, active);
}

fn prepare_health_attempt(status: &mut SessionStatus, state: &AppState, profile: &Profile) {
    status.forwarding = true;
    status.forwarding_active = true;
    status.open_seq = NEXT_OPEN_SEQ.fetch_add(1, Ordering::SeqCst);
    status.auto_reconnected = false;
    status.url = session_proxy_url(&state.proxy_base_url, profile, status.open_seq);
    status.local_url = profile.browser_url();
    status.phase = "starting".into();
    status.last_error = None;
}

fn reset_status(status: &mut SessionStatus, phase: &str, error: Option<String>) {
    status.running = false;
    status.forwarding = false;
    status.forwarding_active = false;
    status.phase = phase.into();
    status.last_error = error;
    status.local_proxy = LocalProxyStatus {
        enabled: status.local_proxy.enabled,
        ..Default::default()
    };
}

fn is_current_health_attempt(status: &SessionStatus, seq: u64) -> bool {
    status.running
        && status.forwarding_active
        && status.phase == "starting"
        && status.open_seq == seq
}

async fn remote_proxy_env(session: &ActiveSession) -> Vec<core_config::EnvPair> {
    let proxy_url = session.status.lock().await.local_proxy.proxy_url.clone();
    proxy_url.map(|url| proxy_env_pairs(&url, &session.profile().local_proxy.no_proxy))
        .unwrap_or_default()
}

async fn remote_owner(session: &ActiveSession) -> Option<(String, u32, ConnectionProof)> {
    let profile = session.profile();
    let connection = session.remote_connection()?;
    let proxy_env = remote_proxy_env(session).await;
    match connection.run_check_port_command(profile, &proxy_env).await {
        Ok(CheckPortResult::Reusable { workspace_root, verified_pid: Some(pid), proof: Some(proof) })
        | Ok(CheckPortResult::OccupiedVerified { workspace_root, verified_pid: pid, proof: Some(proof) }) =>
            Some((workspace_root, pid, proof)),
        _ => None,
    }
}

async fn confirm_ready_identity(session: &ActiveSession, token: Option<&str>) -> Result<(), String> {
    let profile = session.profile();
    if profile.is_local() {
        let (identity, owner) = inspect_local_endpoint(profile, token).await?;
        if let Some(owner) = owner {
            if let Some(proof) = owner.proof {
                if !session.pin_owner(owner.pid, &owner.workspace_root, proof).await {
                    return Err("ready local endpoint returned a different ChemSSH process or workspace".into());
                }
            }
        }
        return if let Some(identity) = identity {
            session.bind_identity(identity.pid, identity.workspace_root).await.then_some(())
                .ok_or_else(|| "ready local endpoint returned a different ChemSSH process or workspace".into())
        } else {
            Ok(())
        };
    }

    // Always capture a new server's proof, even for a tokenless profile, so
    // identity checks and later stop cannot rely on unauthenticated HTTP.
    if session.connection_proof().await.is_none() {
        if let Some((workspace, pid, proof)) = remote_owner(session).await {
            if !session.pin_owner(pid, &workspace, proof).await {
                return Err("ready remote endpoint returned a different ChemSSH process or workspace".into());
            }
        }
    }
    match session.check_presented_identity(token).await {
        Ok(_) => Ok(()),
        Err(ref err) if token.is_none() && is_verified_auth_challenge(err) => Ok(()),
        Err(err) => Err(format!("ChemSSH health endpoint is not verified: {err}")),
    }
}

fn spawn_health_check_task(
    state: AppState,
    session: Arc<ActiveSession>,
    profile: Profile,
    security_token: Option<String>,
    open_seq: u64,
) {
    tokio::spawn(async move {
        let op = state.sessions.operation(&profile.id).await;
        let mut cancel = op.cancel_start.subscribe();
        // Reachability is only a readiness hint, and never carries credentials.
        let (health_url, health_opts) = build_health_check_target(&profile);
        let result = tokio::select! {
            biased;
            _ = cancel.changed() => return,
            res = wait_for_url_with_options(&health_url, HEALTH_TIMEOUT, HEALTH_INTERVAL, &health_opts) => res,
        };
        let result = match result {
            Err(err) => Err(err.to_string()),
            Ok(()) => tokio::select! {
                biased;
                _ = cancel.changed() => return,
                result = confirm_ready_identity(&session, security_token.as_deref()) => result,
            },
        };
        let guard = op.gate.lock().await;
        if session.stop_requested.load(Ordering::SeqCst)
            || !state.sessions.is_same_session(&session).await
        {
            return;
        }
        let mut status = session.status.lock().await;
        if !is_current_health_attempt(&status, open_seq) {
            return;
        }
        match result {
            Ok(()) => {
                status.phase = "ready".into();
                status.last_error = None;
                drop(status);
                state.sessions.clear_failure(&profile.id).await;
                state
                    .sessions
                    .push_log(
                        &profile.id,
                        &profile.name,
                        &state.launcher_logs,
                        format!("[session] ready at {}", redact_health_url(&profile.health_url())),
                    )
                    .await;
                drop(guard);
                tokio::spawn(refresh_session_identity_and_warm_bridge(
                    state,
                    session,
                    profile,
                    security_token,
                ));
            }
            Err(err) => {
                let msg = err.to_string();
                status.phase = "failed".into();
                status.last_error = Some(msg.clone());
                drop(status);
                state.sessions.set_failure(&profile.id, msg.clone()).await;
                state
                    .sessions
                    .push_log(
                        &profile.id,
                        &profile.name,
                        &state.launcher_logs,
                        format!("[warn] health check: {msg}"),
                    )
                    .await;
                if session.remote_connection().is_some() {
                    finish_failed_session_locked(&state, &session, msg).await;
                    drop(guard);
                    spawn_remote_session_reconnect(state, session);
                    return;
                }
            }
        }
    });
}

async fn finish_failed_session(state: &AppState, session: &Arc<ActiveSession>, msg: String) {
    let op = state.sessions.operation(&session.profile_id).await;
    let _guard = op.gate.lock().await;
    finish_failed_session_locked(state, session, msg).await;
}

fn spawn_remote_session_reconnect(state: AppState, session: Arc<ActiveSession>) {
    if session.profile().is_local() {
        return;
    }
    tokio::spawn(async move {
        let mut attempt = 1u32;
        loop {
            let multiplier = 1u32 << attempt.saturating_sub(1).min(3);
            let delay = (REMOTE_RECONNECT_DELAY * multiplier).min(REMOTE_RECONNECT_MAX_DELAY);
            tokio::time::sleep(delay).await;
            if state.sessions.shutting_down.load(Ordering::SeqCst)
                || !state.sessions.is_same_session(&session).await
            {
                return;
            }
            let status = session.status.lock().await.clone();
            if status.running || status.phase != "failed" {
                return;
            }
            let op = state.sessions.operation(&session.profile_id).await;
            let cancel = op.cancel_start.subscribe();
            let Ok(guard) = op.gate.clone().try_lock_owned() else {
                continue;
            };
            if !state.sessions.is_same_session(&session).await
                || !state.profiles.get(&session.profile_id).is_ok_and(|current| {
                    current == *session.profile()
                })
            {
                return;
            }
            let profile = session.profile().clone();
            let security_token = session.security_token().map(str::to_owned);
            state
                .sessions
                .push_log(
                    &session.profile_id,
                    &session.profile_name,
                    &state.launcher_logs,
                    format!("[session] reconnect attempt {attempt}"),
                )
                .await;
            attempt = attempt.saturating_add(1);
            if start_remote_session(
                &state,
                profile,
                security_token,
                Some(HostKeyPolicy::Strict),
                guard,
                cancel,
                true,
            )
            .await
            .is_ok()
            {
                return;
            }
        }
    });
}

async fn finish_failed_session_locked(state: &AppState, session: &Arc<ActiveSession>, msg: String) {
    if session.stop_requested.load(Ordering::SeqCst)
        || !state.sessions.is_same_session(session).await
        || !session.status.lock().await.running
    {
        return;
    }
    session.stop_requested.store(true, Ordering::SeqCst);
    reset_status(
        &mut *session.status.lock().await,
        "failed",
        Some(msg.clone()),
    );
    state
        .sessions
        .set_failure(&session.profile_id, msg.clone())
        .await;
    state
        .sessions
        .push_log(
            &session.profile_id,
            &session.profile_name,
            &state.launcher_logs,
            format!("[error] {msg}"),
        )
        .await;
    let _ = tokio::time::timeout(
        CLEANUP_IO_TIMEOUT,
        state.chemssh_bridge.close_for_profile(
            &session.profile_id,
            &state.sftp,
            &state.sftp_sync,
            &state.launcher_logs,
        ),
    )
    .await;
    // Remote services are detached from the SSH channel; a transport/liveness failure must
    // not be treated as an explicit user stop. The user stop command kills by API identity.
    cleanup_remote_backend(session).await;
}

fn spawn_liveness_monitor(state: AppState, session: Arc<ActiveSession>) {
    tokio::spawn(async move {
        let mut failures = 0;
        loop {
            tokio::time::sleep(LIVENESS_INTERVAL).await;
            if session.stop_requested.load(Ordering::SeqCst)
                || !state.sessions.is_same_session(&session).await
            {
                return;
            }
            reconcile_reverse_proxy(&state, &session).await;
            if session.status.lock().await.phase == "paused" {
                failures = 0;
                continue;
            }
            if session
                .remote_connection()
                .is_some_and(|connection| connection.is_closed())
            {
                finish_failed_session(&state, &session, "SSH connection closed".into()).await;
                spawn_remote_session_reconnect(state.clone(), Arc::clone(&session));
                return;
            }
            if let Some(connection) = session.remote_connection() {
                if !connection.probe_alive(SSH_LIVENESS_TIMEOUT).await {
                    finish_failed_session(
                        &state,
                        &session,
                        "SSH connection is no longer responsive".into(),
                    )
                    .await;
                    spawn_remote_session_reconnect(state.clone(), Arc::clone(&session));
                    return;
                }
            }
            let snapshot = session.status.lock().await.clone();
            if !snapshot.running {
                return;
            }
            if snapshot.phase != "ready" {
                failures = 0;
                continue;
            }
            let (url, options) =
                build_health_check_target(session.profile());
            let reachable = if session.connection_proof().await.is_some() {
                proof_backed_identity_is_reachable(session.check_presented_identity(None).await)
            } else {
                probe_once(&url, LOCAL_PROBE_TIMEOUT, &options).await.is_ok()
            };
            let op = state.sessions.operation(&session.profile_id).await;
            let _guard = op.gate.lock().await;
            let current = session.status.lock().await.clone();
            if current.phase != "ready" || current.open_seq != snapshot.open_seq {
                failures = 0;
                continue;
            }
            if reachable {
                failures = 0;
                continue;
            }
            failures += 1;
            if failures >= 3 {
                finish_failed_session_locked(
                    &state,
                    &session,
                    "ChemSSH is no longer reachable".into(),
                )
                .await;
                spawn_remote_session_reconnect(state.clone(), Arc::clone(&session));
                return;
            }
        }
    });
}

async fn refresh_session_identity_and_warm_bridge(
    state: AppState,
    session: Arc<ActiveSession>,
    profile: Profile,
    security_token: Option<String>,
) {
    if !state.sessions.is_same_session(&session).await || !session.is_forwarding().await {
        return;
    }
    let res = session.verify_presented_identity(security_token.as_deref()).await;

    let identity = match res {
        Ok(id) => id,
        Err(err) => {
            let scope = if profile.is_local() { "local " } else { "" };
            state
                .sessions
                .push_log(
                    &profile.id,
                    &profile.name,
                    &state.launcher_logs,
                    format!("warning: could not read {scope}ChemSSH identity: {err}"),
                )
                .await;
            return;
        }
    };

    if !state.sessions.is_same_session(&session).await {
        return;
    }
    if !session.bind_identity(identity.pid, identity.workspace_root.clone()).await {
        state.sessions.push_log(
            &profile.id, &profile.name, &state.launcher_logs,
            "[warn] ChemSSH endpoint identity changed or has no workspace; bridge was not rebound",
        ).await;
        return;
    }
    let scope = if profile.is_local() {
        "local ChemSSH identity"
    } else {
        "ChemSSH identity"
    };
    let rt_suffix = if identity.runtime.trim().is_empty() {
        String::new()
    } else {
        format!(" ({})", identity.runtime.trim())
    };
    state
        .sessions
        .push_log(
            &profile.id,
            &profile.name,
            &state.launcher_logs,
            format!(
                "{scope} OK: pid {}, version {}{rt_suffix}",
                identity.pid, identity.project_version
            ),
        )
        .await;

    if !profile.is_local() && !identity.workspace_root.trim().is_empty() {
        state.chemssh_bridge.spawn_warm_sftp(
            state.clone(),
            session,
            profile,
            identity.workspace_root,
        );
    }
}

fn build_local_shell_command(script: &str) -> tokio::process::Command {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = tokio::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        cmd.creation_flags(0x0800_0000);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = tokio::process::Command::new("/bin/sh");
        cmd.args(["-c", script]);
        cmd
    }
}

fn spawn_pipe_log_reader<R: tokio::io::AsyncRead + Unpin + Send + 'static>(
    reader: R,
    profile_id: String,
    profile_name: String,
    sessions_mgr: Arc<SessionManager>,
    launcher_logs: Arc<LauncherLogStore>,
) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            sessions_mgr
                .push_log(&profile_id, &profile_name, &launcher_logs, line)
                .await;
        }
    });
}

/// Keep the published proxy in sync with the actual client-side listener.
/// Paused sessions may still use reverse forwarding; this does not touch the
/// local ChemSSH tunnel or change the desired forwarding state.
async fn reconcile_reverse_proxy(state: &AppState, session: &Arc<ActiveSession>) {
    let SessionBackend::Remote { connection, reverse_proxy, proxy_bridge_path, .. } = &session.backend else {
        return;
    };
    let profile = session.profile();
    if !profile.proxy_active() || connection.is_closed() {
        return;
    }
    let proxy = profile.local_proxy.normalized();
    let addr = proxy.address();
    let reachable = local_proxy_reachable(&addr).await;
    let phase = session.status.lock().await.phase.clone();
    if !matches!(phase.as_str(), "ready" | "paused") {
        return;
    }
    let op = state.sessions.operation(&session.profile_id).await;
    let Ok(_guard) = op.gate.clone().try_lock_owned() else {
        return;
    };
    if session.stop_requested.load(Ordering::SeqCst)
        || !state.sessions.is_same_session(session).await
        || !matches!(session.status.lock().await.phase.as_str(), "ready" | "paused")
    {
        return;
    }
    let mut channel = reverse_proxy.lock().await;
    let mut published_path = proxy_bridge_path.lock().await;
    if !reachable {
        let Some(mut listener) = channel.take() else { return };
        if let Some(path) = published_path.take() {
            let _ = bounded_startup_ssh(async {
                let sftp = connection.open_sftp().await?;
                remove_proxy_bridge(&sftp, &path, &listener.proxy_url).await
            }).await;
        }
        let _ = tokio::time::timeout(CLEANUP_IO_TIMEOUT, listener.close()).await;
        connection.set_reverse_proxy_target(None);
        let error = "local proxy target is unreachable; reverse proxy withdrawn";
        session.status.lock().await.local_proxy = LocalProxyStatus {
            enabled: true,
            error: Some(error.into()),
            ..Default::default()
        };
        state.sessions.push_log(&profile.id, &profile.name, &state.launcher_logs, error).await;
        return;
    }
    if channel.is_none() {
        match bounded_startup_ssh(connection.start_reverse_proxy(addr)).await {
            Ok(listener) => *channel = Some(listener),
            Err(_) => return,
        }
    }
    let Some(listener) = channel.as_ref() else { return };
    if published_path.is_some() {
        return;
    }
    let result = bounded_startup_ssh(async {
        let sftp = connection.open_sftp().await?;
        write_proxy_bridge(&sftp, profile.remote_port, &listener.proxy_url, &proxy.no_proxy).await
    }).await;
    let (bridge, error) = match result {
        Ok(path) => {
            *published_path = Some(path);
            (true, None)
        }
        Err(err) => (false, Some(format!("proxy bridge write failed (degraded): {err}"))),
    };
    session.status.lock().await.local_proxy = LocalProxyStatus {
        enabled: true,
        active: true,
        proxy_url: Some(listener.proxy_url.clone()),
        bridge,
        bridge_path: published_path.clone(),
        error,
    };
    if bridge {
        state.sessions.push_log(
            &profile.id, &profile.name, &state.launcher_logs, "local proxy recovered; bridge restored",
        ).await;
    }
}

async fn cleanup_remote_backend(session: &ActiveSession) {
    let SessionBackend::Remote {
        connection,
        tunnel,
        reverse_proxy,
        proxy_bridge_path,
        ..
    } = &session.backend
    else {
        return;
    };

    if let Some(t) = tunnel.lock().await.take() {
        t.close().await;
    }
    let proxy = reverse_proxy.lock().await.take();
    let path = proxy_bridge_path.lock().await.take();
    let owned_proxy_url = proxy.as_ref().map(|channel| channel.proxy_url.clone());
    let close_proxy = async {
        if let Some(mut proxy) = proxy {
            proxy.close().await;
        }
    };
    let remove_bridge = async {
        if let (Some(path), Some(url)) = (path, owned_proxy_url) {
            if let Ok(sftp) = connection.open_sftp().await {
                let _ = remove_proxy_bridge(&sftp, &path, &url).await;
            }
        }
    };
    let _ = tokio::time::timeout(CLEANUP_IO_TIMEOUT, async {
        tokio::join!(close_proxy, remove_bridge);
    })
    .await;
    let _ = tokio::time::timeout(Duration::from_millis(250), connection.disconnect()).await;
}

#[tauri::command]
pub async fn activate_session(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<(), String> {
    state.sessions.activate(&profile_id).await;
    Ok(())
}

/// Pauses local forwarding while keeping the remote reverse proxy channel and bridge file alive.
#[tauri::command]
pub async fn pause_forwarding(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<SessionStatus, String> {
    let op = state.sessions.operation(&profile_id).await;
    let _guard = op.gate.lock().await;
    let session = state
        .sessions
        .sessions
        .lock()
        .await
        .get(&profile_id)
        .cloned()
        .ok_or_else(|| format!("session not found: {profile_id}"))?;

    if let SessionBackend::Remote { tunnel, .. } = &session.backend {
        if let Some(t) = tunnel.lock().await.take() {
            t.close().await;
        }
    }
    let mut status = session.status.lock().await;
    status.forwarding = false;
    status.forwarding_active = false;
    status.phase = "paused".into();
    let snapshot = status.clone();
    drop(status);

    state
        .chemssh_bridge
        .close_for_profile(
            &profile_id,
            &state.sftp,
            &state.sftp_sync,
            &state.launcher_logs,
        )
        .await;

    state
        .sessions
        .push_log(
            &session.profile_id,
            &session.profile_name,
            &state.launcher_logs,
            "[session] paused local forwarding",
        )
        .await;
    Ok(snapshot)
}

/// Full stop: stops ChemSSH process via `/api/system/identity` PID + process handle, closes tunnel,
/// closes reverse proxy channel, removes remote bridge file, and disconnects SSH.
#[tauri::command]
pub async fn stop_session(state: State<'_, AppState>, profile_id: String) -> Result<(), String> {
    let _guard = state.sessions.stop_operation(&profile_id).await;
    stop_session_locked(&state, &profile_id).await
}

/// Hold the same gate across teardown and deletion so concurrent starts cannot
/// leave an orphan between stopping the service and removing its profile.
pub(crate) async fn prepare_profile_removal(
    state: &AppState,
    profile_id: &str,
) -> Result<OwnedMutexGuard<()>, String> {
    let guard = state.sessions.stop_operation(profile_id).await;
    stop_session_locked(state, profile_id).await?;
    state.sessions.sessions.lock().await.remove(profile_id);
    let mut active = state.sessions.active_profile_id.lock().await;
    if active.as_deref() == Some(profile_id) {
        *active = None;
    }
    Ok(guard)
}

async fn stop_session_locked(state: &AppState, profile_id: &str) -> Result<(), String> {
    let session = state
        .sessions
        .sessions
        .lock()
        .await
        .get(profile_id)
        .cloned();
    state
        .chemssh_bridge
        .close_for_profile(
            &profile_id,
            &state.sftp,
            &state.sftp_sync,
            &state.launcher_logs,
        )
        .await;
    let Some(session) = session else {
        return Ok(());
    };

    let was_running = session.status.lock().await.running;
    session.stop_requested.store(true, Ordering::SeqCst);
    let mut stop_error = None;

    match &session.backend {
        SessionBackend::Remote { connection, .. } => {
            if was_running {
                let pinned = session.connection_proof().await;
                let still_owned = match (pinned.as_ref(), remote_owner(&session).await) {
                    (Some(pinned), Some((workspace, pid, current))) if *pinned == current => {
                        let exact = current.clone();
                        session.pin_owner(pid, &workspace, current).await.then_some((pid, exact))
                    }
                    _ => None,
                };
                if let Some((pid, proof)) = still_owned {
                    state.sessions.push_log(
                        &session.profile_id, &session.profile_name, &state.launcher_logs,
                        format!("[session] stopping remote ChemSSH pid {pid}"),
                    ).await;
                    let proxy_env = remote_proxy_env(&session).await;
                    if connection.stop_owned_remote(session.profile(), &proxy_env, &proof).await.is_err() {
                        stop_error = Some("remote ChemSSH stop failed; launcher forwarding was closed".to_owned());
                    }
                } else {
                    stop_error = Some(
                        "could not verify the remote process is this session's ChemSSH; no remote PID was killed and forwarding was closed".into(),
                    );
                }
            }
            cleanup_remote_backend(&session).await;
        }
        SessionBackend::Local { profile, child, .. } => {
            let proof = session.connection_proof().await;
            let current_owner = if was_running && proof.is_some() {
                fetch_local_control_identity(&profile.local_host, profile.local_port).await
            } else {
                None
            };
            let mut stopped_child = None;
            if let Some(mut proc_child) = child.lock().await.take() {
                let pid = proc_child.id();
                if proc_child.kill().await.is_ok() { stopped_child = pid; }
            }
            if let Some(owner) = current_owner.filter(|owner| owner.proof == proof) {
                if Some(owner.pid) != stopped_child {
                    state.sessions.push_log(
                        &session.profile_id, &session.profile_name, &state.launcher_logs,
                        format!("[session] stopping owner-verified local ChemSSH pid {}", owner.pid),
                    ).await;
                    if stop_owned_local_instance(&owner).await.is_err() {
                        stop_error = Some("local ChemSSH did not acknowledge owner-verified stop; forwarding was closed".into());
                    }
                }
            } else if was_running && stopped_child.is_none() {
                stop_error = Some("local ChemSSH owner could not be verified; launcher forwarding was closed".into());
            }
        }
    }

    let mut status = session.status.lock().await;
    reset_status(&mut status, "stopped", stop_error.clone());
    drop(status);

    state.sessions.push_log(
        &session.profile_id, &session.profile_name, &state.launcher_logs,
        stop_error.as_deref().unwrap_or("[session] stopped"),
    ).await;
    stop_error.map_or(Ok(()), Err)
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionReloadCheck {
    Local,
    Reachable,
    Unreachable,
    Inactive,
}

fn remote_reload_blocker(status: &SessionStatus) -> Option<SessionReloadCheck> {
    match status.phase.as_str() {
        "paused" | "stopped" => Some(SessionReloadCheck::Inactive),
        // The waiting page polls the launcher before the tunnel is ready.
        "starting" if status.running => None,
        "ready" if status.running && status.forwarding => None,
        _ => Some(SessionReloadCheck::Unreachable),
    }
}

/// Only a manual reload probes the transport. Status polling stays cheap and
/// the liveness monitor retains ownership of teardown and reconnection.
#[tauri::command]
pub async fn check_session_reload(
    state: State<'_, AppState>,
    profile_id: String,
    offline: bool,
) -> Result<SessionReloadCheck, String> {
    let sessions = &state.sessions;
    let session = sessions.sessions.lock().await.get(&profile_id).cloned();
    let Some(session) = session else {
        return Ok(SessionReloadCheck::Inactive);
    };
    let Some(connection) = session.remote_connection() else {
        return Ok(SessionReloadCheck::Local);
    };
    if offline {
        return Ok(SessionReloadCheck::Unreachable);
    }
    if let Some(reason) = remote_reload_blocker(&*session.status.lock().await) {
        return Ok(reason);
    }
    if !connection.probe_alive(SSH_LIVENESS_TIMEOUT).await
        || !sessions.is_same_session(&session).await
        || session.stop_requested.load(Ordering::SeqCst)
    {
        return Ok(SessionReloadCheck::Unreachable);
    }
    let status = session.status.lock().await;
    Ok(remote_reload_blocker(&status).unwrap_or(SessionReloadCheck::Reachable))
}

#[tauri::command]
pub async fn get_session_status(
    state: State<'_, AppState>,
    profile_id: Option<String>,
) -> Result<Option<SessionStatus>, String> {
    Ok(state
        .sessions
        .status(profile_id.as_deref().unwrap_or(""))
        .await)
}

#[tauri::command]
pub async fn list_session_statuses(
    state: State<'_, AppState>,
) -> Result<Vec<SessionStatus>, String> {
    Ok(state.sessions.all_statuses().await)
}

#[tauri::command]
pub async fn get_session_logs(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<String>, String> {
    Ok(state.sessions.logs(&profile_id).await)
}

#[tauri::command]
pub async fn poll_session_logs(
    state: State<'_, AppState>,
    profile_id: String,
    after_seq: Option<u64>,
) -> Result<LogPollResponse, String> {
    Ok(state
        .sessions
        .logs_since(&profile_id, after_seq.unwrap_or(0))
        .await)
}

#[tauri::command]
pub async fn stream_session_logs(
    state: State<'_, AppState>,
    profile_id: String,
    on_event: Channel<LogBatchEvent>,
) -> Result<(), String> {
    let (gen_counter, my_gen) = state.sessions.next_log_stream_gen(&profile_id).await;
    let (snapshot, mut last_sent_seq, mut rx) = state
        .sessions
        .logs_snapshot_and_subscribe(&profile_id)
        .await;
    let _ = on_event.send(LogBatchEvent {
        profile_id: profile_id.clone(),
        lines: snapshot,
        is_replay: true,
        last_seq: last_sent_seq,
    });
    tokio::spawn(async move {
        let mut batch = Vec::new();
        let mut tick = tokio::time::interval(Duration::from_millis(80));
        loop {
            if gen_counter.load(Ordering::SeqCst) != my_gen {
                break;
            }
            tokio::select! {
                res = rx.recv() => {
                    match res {
                        Ok((seq, line)) => {
                            if seq > last_sent_seq {
                                last_sent_seq = seq;
                                batch.push(line);
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = tick.tick(), if !batch.is_empty() => {
                    if gen_counter.load(Ordering::SeqCst) != my_gen {
                        break;
                    }
                    let lines = std::mem::take(&mut batch);
                    if on_event.send(LogBatchEvent {
                        profile_id: profile_id.clone(),
                        lines,
                        is_replay: false,
                        last_seq: last_sent_seq,
                    }).is_err() {
                        break;
                    }
                }
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_proof_backed_auth_challenge_is_healthy_without_a_token() {
        for status in [401, 403] {
            let verified = SshError::IdentityHttpStatus { status, owner_verified: true };
            assert!(is_verified_auth_challenge(&verified));
            assert!(proof_backed_identity_is_reachable(Err(verified)));
            let unverified = SshError::IdentityHttpStatus { status, owner_verified: false };
            assert!(!is_verified_auth_challenge(&unverified));
            assert!(!proof_backed_identity_is_reachable(Err(unverified)));
        }
        assert!(!proof_backed_identity_is_reachable(Err(SshError::IdentityHttpStatus {
            status: 404, owner_verified: true,
        })));
        assert!(!proof_backed_identity_is_reachable(Err(SshError::Protocol(
            "identity endpoint returned HTTP 401".into(),
        ))));
    }

    #[tokio::test]
    async fn unrelated_local_listener_gets_no_profile_token_and_is_never_ready() {
        use tokio::io::{AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut profile = Profile::local_defaults();
        profile.local_port = listener.local_addr().unwrap().port();
        let mock = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut header = String::new();
            loop {
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" { break; }
                header.push_str(&line);
            }
            assert!(header.starts_with("GET /api/system/identity "));
            assert!(!header.to_ascii_lowercase().contains("x-chemssh-token"));
            assert!(!header.contains("test-profile-token"));
            stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
        });
        let result = inspect_local_endpoint(&profile, Some("test-profile-token")).await;
        assert!(matches!(result, Err(message) if message.contains("HTTP 404")));
        mock.await.unwrap();
    }


    #[tokio::test]
    async fn stop_cancels_start_before_waiting_for_its_resources() {
        let manager = Arc::new(SessionManager::default());
        let op = manager.operation("profile").await;
        let startup_guard = op.gate.clone().lock_owned().await;
        let mut cancellation = op.cancel_start.subscribe();
        let stop_manager = manager.clone();
        let stop = tokio::spawn(async move { stop_manager.stop_operation("profile").await });
        tokio::time::timeout(Duration::from_secs(1), cancellation.changed())
            .await
            .expect("stop signaled startup before waiting for the gate")
            .expect("operation still exists");
        assert!(!stop.is_finished());
        drop(startup_guard);
        let _stop_guard = tokio::time::timeout(Duration::from_secs(1), stop)
            .await
            .expect("stop acquired the gate after startup completed")
            .unwrap();
        assert!(manager.lock_for_install("profile").await.is_err());
        assert!(manager.lock_for_install("other-profile").await.is_ok());
    }

    #[tokio::test]
    async fn shutdown_cancels_pending_session_operations_and_blocks_new_install() {
        let manager = SessionManager::default();
        let op = manager.operation("profile").await;
        let cancellation = op.cancel_start.subscribe();
        manager.begin_shutdown().await;
        assert!(cancellation.has_changed().unwrap());
        assert!(manager.lock_for_install("other-profile").await.is_err());
    }

    fn failed_remote_status() -> SessionStatus {
        SessionStatus {
            profile_id: "profile".into(),
            name: "example-server".into(),
            running: true,
            forwarding: true,
            forwarding_active: true,
            open_seq: 1,
            open_browser: false,
            auto_reconnected: false,
            phase: "failed".into(),
            url: String::new(),
            local_url: String::new(),
            warnings: Vec::new(),
            local_proxy: LocalProxyStatus::default(),
            last_error: Some("probe failed".into()),
        }
    }

    #[test]
    fn reload_distinguishes_lost_transport_from_paused_and_starting_sessions() {
        let mut status = failed_remote_status();
        reset_status(&mut status, "failed", Some("SSH connection closed".into()));
        assert_eq!(
            remote_reload_blocker(&status),
            Some(SessionReloadCheck::Unreachable)
        );
        status.phase = "stopped".into();
        assert_eq!(
            remote_reload_blocker(&status),
            Some(SessionReloadCheck::Inactive)
        );
        status.running = true;
        status.phase = "paused".into();
        assert_eq!(
            remote_reload_blocker(&status),
            Some(SessionReloadCheck::Inactive)
        );
        status.phase = "starting".into();
        assert_eq!(remote_reload_blocker(&status), None);
        status.phase = "ready".into();
        status.forwarding = true;
        assert_eq!(remote_reload_blocker(&status), None);
    }

    #[test]
    fn failed_remote_session_is_replaced_on_retry() {
        let failed_remote = failed_remote_status();
        assert!(should_reconnect_failed_remote_session(false, &failed_remote));
        assert!(!should_reconnect_failed_remote_session(true, &failed_remote));

        let mut starting = failed_remote.clone();
        starting.phase = "starting".into();
        assert!(!should_reconnect_failed_remote_session(false, &starting));

        let mut stopped = failed_remote;
        stopped.running = false;
        assert!(!should_reconnect_failed_remote_session(false, &stopped));
    }

    fn log_message(line: &str) -> &str {
        let (stamp, message) = line.split_once("] ").unwrap();
        assert_eq!(stamp.len(), 24);
        chrono::NaiveDateTime::parse_from_str(stamp, "[%Y-%m-%d %H:%M:%S%.3f").unwrap();
        message
    }

    #[tokio::test]
    async fn session_logs_share_timestamps_with_background_and_replay() {
        let mgr = SessionManager::default();
        let logs = LauncherLogStore::default();
        logs.push("standalone\r\n");
        mgr.push_log("p1", "example-server", &logs, "first\r\nsecond\n").await;
        let background = logs.snapshot();
        assert_eq!(log_message(&background[0]), "standalone");
        let session = mgr.logs("p1").await;
        assert_eq!(session.len(), 2);
        assert_eq!(session, mgr.logs_since("p1", 0).await.lines);
        for (index, message) in ["first", "second"].iter().enumerate() {
            assert_eq!(log_message(&session[index]), *message);
            assert_eq!(background[index + 1], session[index].replace("] ", "] [example-server] "));
        }
    }

    #[tokio::test]
    async fn session_logs_poll_initial_incremental_and_caught_up() {
        let mgr = SessionManager::default();
        let launcher_logs = LauncherLogStore::default();

        let empty = mgr.logs_since("p1", 0).await;
        assert!(empty.lines.is_empty());
        assert_eq!(empty.last_seq, 0);
        assert!(empty.reset);

        mgr.push_log("p1", "example-server", &launcher_logs, "line-1")
            .await;
        mgr.push_log("p1", "example-server", &launcher_logs, "line-2")
            .await;

        let initial = mgr.logs_since("p1", 0).await;
        assert_eq!(initial.lines.len(), 2);
        assert_eq!(log_message(&initial.lines[0]), "line-1");
        assert_eq!(log_message(&initial.lines[1]), "line-2");
        assert_eq!(initial.last_seq, 2);
        assert!(initial.reset);

        let caught_up = mgr.logs_since("p1", 2).await;
        assert!(caught_up.lines.is_empty());
        assert_eq!(caught_up.last_seq, 2);
        assert!(!caught_up.reset);

        mgr.push_log("p1", "example-server", &launcher_logs, "line-3")
            .await;
        let delta = mgr.logs_since("p1", 2).await;
        assert_eq!(delta.lines.len(), 1);
        assert_eq!(log_message(&delta.lines[0]), "line-3");
        assert_eq!(delta.last_seq, 3);
        assert!(!delta.reset);
    }

    #[tokio::test]
    async fn session_logs_snapshot_and_subscribe_has_no_gap() {
        let mgr = SessionManager::default();
        let launcher_logs = LauncherLogStore::default();

        mgr.push_log("p2", "example-server", &launcher_logs, "before")
            .await;
        let (snapshot, last_seq, mut rx) = mgr.logs_snapshot_and_subscribe("p2").await;
        assert_eq!(log_message(&snapshot[0]), "before");
        assert_eq!(last_seq, 1);

        mgr.push_log("p2", "example-server", &launcher_logs, "after")
            .await;
        let (seq, line) = rx.recv().await.expect("live line received");
        assert_eq!(seq, 2);
        assert_eq!(log_message(&line), "after");
        assert_eq!(mgr.logs("p2").await, vec![snapshot[0].clone(), line]);
    }

    #[test]
    fn profile_log_buffer_resets_cursor_after_ring_eviction() {
        let mut buf = ProfileLogBuffer::default();
        for i in 1..=(MAX_LOG_LINES + 5) {
            buf.push(format!("line-{i}"));
        }
        assert_eq!(buf.base_seq, 5);
        assert_eq!(buf.last_seq(), (MAX_LOG_LINES + 5) as u64);

        let (lines, last_seq, reset) = buf.slice_since(2);
        assert!(reset);
        assert_eq!(lines.len(), MAX_LOG_LINES);
        assert_eq!(lines.first().map(String::as_str), Some("line-6"));
        assert_eq!(last_seq, (MAX_LOG_LINES + 5) as u64);

        let (delta, delta_seq, delta_reset) = buf.slice_since((MAX_LOG_LINES + 3) as u64);
        assert!(!delta_reset);
        assert_eq!(
            delta,
            vec![
                format!("line-{}", MAX_LOG_LINES + 4),
                format!("line-{}", MAX_LOG_LINES + 5)
            ]
        );
        assert_eq!(delta_seq, (MAX_LOG_LINES + 5) as u64);
    }

    #[test]
    fn reusable_port_requires_live_identity_in_requested_workspace() {
        let expected = "/home/user/project";
        let mut verified = ChemSshIdentity {
            app: "chemssh".into(),
            runtime: "rust".into(),
            project_version: "0.4.0".into(),
            pid: 4321,
            workspace_root: expected.into(),
            ..Default::default()
        };
        assert_eq!(
            checked_port_identity(expected, Ok(verified.clone())).unwrap(),
            verified
        );
        verified.workspace_root = "/home/user/other".into();
        assert!(checked_port_identity(expected, Ok(verified)).is_err());
        assert!(checked_port_identity(expected, Err("unrecognized service".into())).is_err());
    }

    #[test]
    fn health_checks_never_carry_a_credential() {
        let mut profile = Profile::local_defaults();
        profile.health_check_url = "http://127.0.0.1:8888/ping?token=ignored&check=1".into();
        let (url, options) = build_health_check_target(&profile);
        assert_eq!(url, "http://127.0.0.1:8888/ping?check=1");
        assert!(options.headers.is_empty());
    }

    #[test]
    fn credential_loading_respects_profile_flags() {
        let mut profile = Profile::remote_defaults();
        profile.id = "example".into();
        let secrets = core_secret::MemoryStore::new();
        secrets.set(&profile.id, KEY_PASSWORD, "password").unwrap();
        secrets.set(&profile.id, KEY_PRIVATE_PASSPHRASE, "passphrase").unwrap();
        let disabled = load_ssh_credentials_from(&secrets, &profile).unwrap();
        assert!(disabled.password.is_none() && disabled.private_key_passphrase.is_none());
        profile.has_password = true;
        profile.has_private_key_passphrase = true;
        let enabled = load_ssh_credentials_from(&secrets, &profile).unwrap();
        assert!(enabled.password.is_some() && enabled.private_key_passphrase.is_some());
    }
}

#[cfg(test)]
fn checked_port_identity(
    expected_workspace_root: &str,
    identity: Result<ChemSshIdentity, String>,
) -> Result<ChemSshIdentity, String> {
    let identity = identity?;
    if !expected_workspace_root.starts_with('/')
        || identity.workspace_root != expected_workspace_root
        || identity.pid == 0
    {
        return Err("remote identity does not match the checked ChemSSH workspace".into());
    }
    Ok(identity)
}
