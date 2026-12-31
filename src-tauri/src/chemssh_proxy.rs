use std::convert::Infallible;
use std::future::Future;
use std::io::{self, Read};
use std::net::TcpListener;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use core_config::Profile;
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use http::header::{
    ACCEPT, ACCEPT_ENCODING, AUTHORIZATION, CONNECTION, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH,
    CONTENT_TYPE, COOKIE, HOST, LOCATION, REFERER, SET_COOKIE, TRANSFER_ENCODING, UPGRADE,
};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode, Uri};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::{Body, Frame, Incoming};
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use percent_encoding::percent_decode_str;
use rand::RngCore;
use serde::Serialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::io::copy_bidirectional;
use tokio::net::TcpStream;
#[cfg(test)]
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time::{self, Sleep};
use url::Url;

use crate::chemssh_bridge::{BridgeHttpError, ChemSshBridgeOpenRequest};
use crate::client_identity::ChemSshBridgeClientIdentity;
use crate::commands::sessions::{profile_proxy_prefix, profile_proxy_slug, profile_proxy_slug_from_path, ActiveSession};
use crate::state::AppState;

const LAUNCHER_API_TOKEN_COOKIE: &str = "chemssh_launcher_token";
const CHEMSSH_TOKEN_COOKIE: &str = "chemssh_token";
pub(crate) const AUTH_SCOPE_QUERY: &str = "launcher_auth_scope";
const HEADER_CHEMSSH_TOKEN: HeaderName = HeaderName::from_static("x-chemssh-token");
const HEADER_LAUNCHER_TOKEN: HeaderName = HeaderName::from_static("x-chemssh-launcher-token");
const CHEMSSH_PROXY_MAX_RETRIES: usize = 3;
const CHEMSSH_PROXY_RETRY_BASE_MS: u64 = 200;
const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const UPSTREAM_HEADERS_IDLE: Duration = Duration::from_secs(45);
const UPSTREAM_ARCHIVE_HEADERS_IDLE: Duration = Duration::from_secs(630);
const UPSTREAM_BODY_IDLE: Duration = Duration::from_secs(60);
const UPSTREAM_EVENT_STREAM_IDLE: Duration = Duration::from_secs(300);
const MAX_BRIDGE_REQUEST_BODY_BYTES: usize = 1024 * 1024;
const MAX_PROXIED_HTML_BYTES: usize = 16 * 1024 * 1024;

type BoxError = Box<dyn std::error::Error + Send + Sync>;
pub(crate) type ProxyBody = BoxBody<Bytes, BoxError>;

struct IdleBody {
    body: ProxyBody,
    idle: Duration,
    timer: Option<Pin<Box<Sleep>>>,
    done: bool,
}

impl Body for IdleBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        if self.done {
            return Poll::Ready(None);
        }
        if let Poll::Ready(frame) = Pin::new(&mut self.body).poll_frame(cx) {
            self.timer = None;
            self.done = !matches!(&frame, Some(Ok(_)));
            return Poll::Ready(frame);
        }
        let idle = self.idle;
        let timer = self
            .timer
            .get_or_insert_with(|| Box::pin(time::sleep(idle)));
        if timer.as_mut().poll(cx).is_ready() {
            self.done = true;
            // Release the upstream body promptly so its connection can close.
            self.body = empty_body();
            return Poll::Ready(Some(Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "ChemSSH upstream response body stalled",
            )
            .into())));
        }
        Poll::Pending
    }

    fn is_end_stream(&self) -> bool {
        self.done || self.body.is_end_stream()
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        self.body.size_hint()
    }
}

fn with_body_idle(body: Incoming, idle: Duration) -> ProxyBody {
    IdleBody {
        body: body.map_err(|e| -> BoxError { Box::new(e) }).boxed(),
        idle,
        timer: None,
        done: false,
    }
    .boxed()
}

async fn send_with_header_idle(
    sender: &mut hyper::client::conn::http1::SendRequest<ProxyBody>,
    request: Request<ProxyBody>,
    mut activity: watch::Receiver<()>,
    header_idle: Duration,
) -> Result<Result<Response<Incoming>, hyper::Error>, time::error::Elapsed> {
    let response = sender.send_request(request);
    tokio::pin!(response);
    // An active streaming upload can take longer than the header idle budget.
    // Reset that budget on upload frames, but not while the connection is stalled.
    loop {
        match time::timeout(header_idle, async {
            tokio::select! {
                biased;
                result = &mut response => Some(result),
                changed = activity.changed() => {
                    if changed.is_err() { Some((&mut response).await) } else { None }
                }
            }
        })
        .await?
        {
            Some(result) => return Ok(result),
            None => continue,
        }
    }
}

// Recover one transient module failure and a page that stayed empty after the
// WebView was resumed. The parent performs the SSH reachability check first.
const CHEMSSH_IMPORT_RELOADER_SCRIPT: &str = r#"<script>(function(){if(sessionStorage.getItem('__chemsshReloaded')){sessionStorage.removeItem('__chemsshReloaded');return;}var reloaded=false,asked=false;function reload(){if(reloaded)return;reloaded=true;try{sessionStorage.setItem('__chemsshReloaded','1');}catch(e){}try{window.location.reload();}catch(e){}}function isImportError(ev){var msg=(ev&&ev.message)||'';if(/Failed to fetch dynamically imported module/.test(msg))return true;if(ev&&ev.error&&/Failed to fetch dynamically imported module/.test(ev.error.message||''))return true;return false;}function askParent(){if(asked||reloaded||window.parent===window)return;var root=document.querySelector('#app');if(!root||root.childElementCount)return;asked=true;var channel=typeof MessageChannel==='function'?new MessageChannel():null;var target='*';try{target=new URL(document.referrer).origin||'*';}catch(e){}if(channel){channel.port1.onmessage=function(ev){if(ev.data===true)reload();};window.parent.postMessage({type:'chemssh-launcher:blank-page',url:window.location.href},target,[channel.port2]);}else{window.parent.postMessage({type:'chemssh-launcher:blank-page',url:window.location.href},target);}}window.addEventListener('error',function(ev){if(isImportError(ev))reload();},{capture:true});window.addEventListener('unhandledrejection',function(ev){var msg=(ev&&ev.reason&&(ev.reason.message||ev.reason))||'';if(/Failed to fetch dynamically imported module/.test(String(msg)))reload();});window.addEventListener('pageshow',function(){setTimeout(askParent,1500);});window.addEventListener('visibilitychange',function(){if(document.visibilityState==='visible')setTimeout(askParent,1500);});setTimeout(askParent,5000);})();</script>"#;

const CHEMSSH_LOADING_HTML: &str = r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light">
<title>ChemSSH</title>
<style>
*{margin:0;padding:0;box-sizing:border-box}
html,body{height:100%;background:#f6f6f7;color:#1d1d1f}
body{display:flex;align-items:center;justify-content:center;
  font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text","Segoe UI","PingFang SC","Microsoft YaHei",system-ui,sans-serif}
.wrap{display:inline-flex;align-items:center;gap:10px;user-select:none}
.spinner{width:16px;height:16px;border-radius:50%;border:1.5px solid rgba(29,29,31,.12);
  border-top-color:#6e6e73;animation:spin .75s linear infinite}
.label{font-size:12.5px;font-weight:500;color:#86868b}
@keyframes spin{to{transform:rotate(360deg)}}
</style>
</head>
<body>
<div class="wrap" role="status" aria-live="polite">
  <span class="spinner" aria-hidden="true"></span>
  <span class="label">ChemSSH</span>
</div>
</body>
</html>"#;

pub fn generate_api_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn bind_proxy_listener() -> Result<(TcpListener, String), String> {
    let listener =
        TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("bind ChemSSH proxy: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("configure ChemSSH proxy listener: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("read ChemSSH proxy port: {e}"))?
        .port();
    Ok((listener, format!("http://127.0.0.1:{port}")))
}

pub fn spawn_proxy_server(std_listener: TcpListener, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        if let Err(err) = serve_proxy_listener(std_listener, state).await {
            eprintln!("chemssh proxy server stopped: {err}");
        }
    });
}

pub async fn serve_proxy_listener(
    std_listener: TcpListener,
    state: Arc<AppState>,
) -> Result<(), String> {
    let listener = tokio::net::TcpListener::from_std(std_listener)
        .map_err(|e| format!("convert proxy listener: {e}"))?;
    loop {
        let (stream, _) = listener
            .accept()
            .await
            .map_err(|e| format!("accept proxy connection: {e}"))?;
        let _ = stream.set_nodelay(true);
        let conn_state = Arc::clone(&state);
        tokio::spawn(async move {
            let io = TokioIo::new(stream);
            let service = service_fn(move |req: Request<Incoming>| {
                let s = Arc::clone(&conn_state);
                async move { Ok::<_, Infallible>(handle_request(req, s).await) }
            });
            let _ = hyper::server::conn::http1::Builder::new()
                .preserve_header_case(true)
                .serve_connection(io, service)
                .with_upgrades()
                .await;
        });
    }
}

async fn handle_request(req: Request<Incoming>, state: Arc<AppState>) -> Response<ProxyBody> {
    let path = req.uri().path();
    let scoped_bridge_path = profile_proxy_slug_from_path(path).and_then(|_| {
        let (_, scoped) = path.trim_start_matches('/').split_once('/')?;
        let scoped = scoped.strip_prefix("chemssh")?;
        scoped.starts_with("/api/chemssh-bridge/").then_some(scoped)
    });
    match scoped_bridge_path.unwrap_or(path) {
        "/api/file-icon" => handle_file_icon(&req, &state),
        "/api/terminal-ws" => crate::terminal_ws::handle_terminal_ws(req, &state).await,
        "/api/chemssh-bridge/capabilities" => handle_bridge_capabilities(&req, &state).await,
        "/api/chemssh-bridge/client-identity" => handle_bridge_client_identity(&req, &state),
        "/api/chemssh-bridge/open" => handle_bridge_open(req, &state, false).await,
        "/api/chemssh-bridge/open-text" => handle_bridge_open(req, &state, true).await,
        "/api/chemssh-bridge/open-sync-events" => {
            handle_bridge_open_sync_events(&req, &state).await
        }
        _ => proxy_to_chemssh(req, &state).await,
    }
}

pub(crate) fn empty_body() -> ProxyBody {
    Empty::<Bytes>::new()
        .map_err(|never| match never {})
        .boxed()
}

fn full_body(bytes: impl Into<Bytes>) -> ProxyBody {
    Full::new(bytes.into())
        .map_err(|never| match never {})
        .boxed()
}

fn json_response<T: Serialize>(
    status: StatusCode,
    payload: &T,
    cookie_token: Option<&str>,
) -> Response<ProxyBody> {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let mut builder = Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8");
    if let Some(tok) = cookie_token {
        builder = builder.header(SET_COOKIE, token_cookie_header_value(tok));
    }
    builder
        .body(full_body(body))
        .unwrap_or_else(|_| Response::new(empty_body()))
}

pub(crate) fn json_error(
    status: u16,
    message: impl Into<String>,
    cookie_token: Option<&str>,
) -> Response<ProxyBody> {
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let payload = serde_json::json!({
        "error": {
            "code": format!("HTTP_{}", code.as_u16()),
            "message": message.into(),
        }
    });
    let mut resp = json_response(code, &payload, cookie_token);
    set_no_store(resp.headers_mut());
    resp
}

fn token_cookie_header_value(api_token: &str) -> String {
    format!("{LAUNCHER_API_TOKEN_COOKIE}={api_token}; Path=/; SameSite=Lax")
}

fn set_no_store(headers: &mut HeaderMap) {
    headers.insert(
        HeaderName::from_static("cache-control"),
        HeaderValue::from_static("no-store, no-cache, must-revalidate, max-age=0"),
    );
    headers.insert(
        HeaderName::from_static("pragma"),
        HeaderValue::from_static("no-cache"),
    );
    headers.insert(
        HeaderName::from_static("expires"),
        HeaderValue::from_static("0"),
    );
}

pub(crate) fn query_param(uri: &Uri, key: &str) -> Option<String> {
    let query = uri.query()?;
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        if k == key {
            return Some(v.into_owned());
        }
    }
    None
}

pub(crate) fn header_str<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

async fn resolve_session(req: &Request<Incoming>, state: &AppState) -> Option<Arc<ActiveSession>> {
    let uri = req.uri();
    let query_pid = query_param(uri, "profile_id");
    let referer = header_str(req.headers(), &REFERER).filter(|referer| {
        let Some(host) = header_str(req.headers(), &HOST) else { return false };
        let (Ok(referer), Ok(origin)) = (Url::parse(referer), Url::parse(&format!("http://{host}"))) else { return false };
        referer.origin() == origin.origin()
    });
    state
        .sessions
        .find_for_proxy_request(query_pid.as_deref(), uri.path(), referer)
        .await
}

fn handle_file_icon(req: &Request<Incoming>, state: &AppState) -> Response<ProxyBody> {
    if req.method() != Method::GET {
        return json_error(405, "method not allowed", Some(&state.api_token));
    }
    let name = query_param(req.uri(), "name").unwrap_or_default();
    let is_dir = query_param(req.uri(), "is_dir")
        .map(|v| {
            let trimmed = v.trim();
            trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
        })
        .unwrap_or(false);
    let size = query_param(req.uri(), "size")
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(16);

    let icon = state.file_icons.get_icon(&name, is_dir, size);
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, icon.content_type)
        .header("cache-control", "public, max-age=86400")
        .body(full_body(icon.bytes.to_vec()))
        .unwrap_or_else(|_| Response::new(empty_body()))
}

async fn handle_bridge_capabilities(
    req: &Request<Incoming>,
    state: &AppState,
) -> Response<ProxyBody> {
    if req.method() != Method::GET {
        return json_error(405, "method not allowed", Some(&state.api_token));
    }
    let session = resolve_session(req, state).await;
    let token = match bridge_request_token(req, session.as_ref()) {
        Ok(token) => token,
        Err(response) => return response,
    };
    let caps = state
        .chemssh_bridge
        .capabilities(state, session.as_ref(), token.as_deref())
        .await;
    json_response(StatusCode::OK, &caps, Some(&state.api_token))
}

fn handle_bridge_client_identity(req: &Request<Incoming>, state: &AppState) -> Response<ProxyBody> {
    if req.method() != Method::GET {
        return json_error(405, "method not allowed", Some(&state.api_token));
    }
    match state.client_identity.ensure() {
        Ok(ident) => {
            let payload = ChemSshBridgeClientIdentity::from(&ident);
            json_response(StatusCode::OK, &payload, Some(&state.api_token))
        }
        Err(err) => json_error(500, err, Some(&state.api_token)),
    }
}

async fn handle_bridge_open(
    req: Request<Incoming>,
    state: &AppState,
    text_mode: bool,
) -> Response<ProxyBody> {
    if req.method() != Method::POST {
        return json_error(405, "method not allowed", Some(&state.api_token));
    }
    if let Err(err) = validate_bridge_write_request(req.headers(), &state.api_token) {
        return json_error(403, err, Some(&state.api_token));
    }
    let session = resolve_session(&req, state).await;
    let token = match bridge_request_token(&req, session.as_ref()) {
        Ok(token) => token,
        Err(response) => return response,
    };
    let body_bytes = match read_limited_body(req.into_body(), MAX_BRIDGE_REQUEST_BODY_BYTES).await {
        Ok(b) => b,
        Err(err) => return json_error(400, err, Some(&state.api_token)),
    };
    let parsed: ChemSshBridgeOpenRequest = match serde_json::from_slice(&body_bytes) {
        Ok(v) => v,
        Err(err) => return json_error(400, format!("invalid JSON: {err}"), Some(&state.api_token)),
    };
    match state
        .chemssh_bridge
        .open_file(state, session.as_ref(), token.as_deref(), &parsed.path, text_mode)
        .await
    {
        Ok(resp) => json_response(StatusCode::OK, &resp, Some(&state.api_token)),
        Err(BridgeHttpError { status, message }) => {
            json_error(status, message, Some(&state.api_token))
        }
    }
}

async fn handle_bridge_open_sync_events(
    req: &Request<Incoming>,
    state: &AppState,
) -> Response<ProxyBody> {
    if req.method() != Method::GET {
        return json_error(405, "method not allowed", Some(&state.api_token));
    }
    let after = query_param(req.uri(), "after")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let session = resolve_session(req, state).await;
    if let Err(response) = bridge_request_token(req, session.as_ref()) {
        return response;
    }
    let events = state
        .chemssh_bridge
        .open_sync_events(state, session.as_ref(), after)
        .await;
    let payload = serde_json::json!({ "events": events });
    json_response(StatusCode::OK, &payload, Some(&state.api_token))
}

async fn read_limited_body<B>(body: B, limit: usize) -> Result<Vec<u8>, String>
where
    B: Body<Data = Bytes> + Unpin,
    B::Error: std::fmt::Display,
{
    let mut out = Vec::new();
    let mut stream = body;
    while let Some(frame_res) = stream.frame().await {
        let frame = frame_res.map_err(|e| format!("read request body: {e}"))?;
        if let Ok(data) = frame.into_data() {
            if out.len() + data.len() > limit {
                return Err("request body too large".into());
            }
            out.extend_from_slice(&data);
        }
    }
    Ok(out)
}

pub fn validate_bridge_write_request(headers: &HeaderMap, api_token: &str) -> Result<(), String> {
    if let Some(origin) = header_str(headers, &ORIGIN_HEADER) {
        let trimmed = origin.trim();
        if !trimmed.is_empty() {
            let parsed_origin =
                Url::parse(trimmed).map_err(|_| "invalid launcher API origin".to_string())?;
            let origin_host = parsed_origin
                .host_str()
                .ok_or_else(|| "invalid launcher API origin".to_string())?;
            let host_header = header_str(headers, &HOST)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "invalid launcher API origin".to_string())?;
            let parsed_host = Url::parse(&format!("http://{host_header}"))
                .map_err(|_| "invalid launcher API origin".to_string())?;
            let req_host = parsed_host.host_str().unwrap_or("");
            if !origin_host.eq_ignore_ascii_case(req_host)
                || parsed_origin.port() != parsed_host.port()
            {
                return Err("invalid launcher API origin".into());
            }
        }
    }

    if let Some(fetch_site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        match fetch_site.trim() {
            "" | "same-origin" | "none" => {}
            _ => return Err("cross-site launcher API request rejected".into()),
        }
    }

    let header_tok = header_str(headers, &HEADER_LAUNCHER_TOKEN).unwrap_or("");
    if api_token.is_empty() || header_tok.is_empty() {
        return Err("missing launcher API token".into());
    }
    if !constant_time_eq(header_tok.as_bytes(), api_token.as_bytes()) {
        return Err("invalid launcher API token".into());
    }

    // If the launcher token cookie is present, require it to match too; do not
    // fail if WebView2 suppresses cookies inside an embedded iframe.
    if let Some(cookie_val) = extract_cookie(headers, LAUNCHER_API_TOKEN_COOKIE) {
        if !constant_time_eq(cookie_val.as_bytes(), api_token.as_bytes()) {
            return Err("invalid launcher API token".into());
        }
    }
    Ok(())
}

const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");

fn extract_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    for raw in headers.get_all(COOKIE) {
        let Ok(s) = raw.to_str() else { continue };
        for part in s.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == name {
                    return Some(v.trim());
                }
            }
        }
    }
    None
}

pub(crate) fn profile_auth_scope(profile: &Profile) -> String {
    // Profile IDs route requests, but do not identify their current credential
    // recipient. Include both the SSH identity and the actual server address.
    let target = if profile.is_local() {
        (profile.local_host.to_ascii_lowercase(), profile.local_port)
    } else {
        (profile.remote_host.to_ascii_lowercase(), profile.remote_port)
    };
    let material = serde_json::to_vec(&(
        &profile.id, profile.effective_kind(), profile.ssh_host.to_ascii_lowercase(),
        profile.ssh_port, &profile.ssh_user, target,
    )).expect("auth scope fields are serializable");
    hex::encode(Sha256::digest(material))
}

fn scoped_cookie_name(auth_scope: &str) -> String {
    format!("chemssh_scope_{auth_scope}_token")
}

fn valid_auth_scope(uri: &Uri, headers: &HeaderMap, auth_scope: &str) -> bool {
    let mut has_explicit_credential = headers.contains_key(AUTHORIZATION)
        || headers.contains_key(HEADER_CHEMSSH_TOKEN);
    let mut checked = false;
    for (key, value) in url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes()) {
        if matches!(key.as_ref(), "token" | "access_token" | "chemssh_token") && !value.is_empty() {
            has_explicit_credential = true;
        }
        if key == AUTH_SCOPE_QUERY {
            if checked || value != auth_scope {
                return false;
            }
            checked = true;
        }
    }
    checked || !has_explicit_credential
}

fn stale_auth_scope_response() -> Response<ProxyBody> {
    let mut response = json_response(StatusCode::CONFLICT, &serde_json::json!({
        "error": {
            "code": "AUTH_SCOPE_MISMATCH",
            "message": "ChemSSH authentication target changed or is unscoped. Reopen the profile; if the issue persists, upgrade the ChemSSH server to the version paired with this Launcher before entering a token (认证目标已变更或服务端版本过旧，请重新打开配置或升级 ChemSSH 服务端)。"
        }
    }), None);
    set_no_store(response.headers_mut());
    response
}

fn unverified_credential_response() -> Response<ProxyBody> {
    let mut response = json_response(StatusCode::CONFLICT, &serde_json::json!({
        "error": {
            "code": "UPSTREAM_IDENTITY_REQUIRED",
            "message": "Launcher did not send the credential: upgrade the ChemSSH server to the version paired with this Launcher, then reconnect the profile. 未发送凭据，请升级 ChemSSH 服务端后重新连接。"
        }
    }), None);
    set_no_store(response.headers_mut());
    response
}

fn scoped_cookie<'a>(headers: &'a HeaderMap, auth_scope: &str) -> Option<&'a str> {
    extract_cookie(headers, &scoped_cookie_name(auth_scope)).filter(|token| !token.is_empty())
}

fn present_header_token(headers: &HeaderMap) -> Option<&str> {
    header_str(headers, &AUTHORIZATION)
        .and_then(|v| v.split_once(' '))
        .and_then(|(scheme, token)| scheme.eq_ignore_ascii_case("Bearer").then_some(token))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .or_else(|| header_str(headers, &HEADER_CHEMSSH_TOKEN).map(str::trim).filter(|v| !v.is_empty()))
}

fn present_query_token(query: Option<&str>) -> Option<String> {
    url::form_urlencoded::parse(query?.as_bytes())
        .find(|(key, value)| matches!(key.as_ref(), "token" | "access_token") && !value.is_empty())
        .map(|(_, value)| value.into_owned())
}

fn bridge_request_token(
    req: &Request<Incoming>,
    session: Option<&Arc<ActiveSession>>,
) -> Result<Option<String>, Response<ProxyBody>> {
    let Some(session) = session else { return Ok(None) };
    let auth_scope = profile_auth_scope(session.profile());
    if !valid_auth_scope(req.uri(), req.headers(), &auth_scope) {
        return Err(stale_auth_scope_response());
    }
    Ok(present_header_token(req.headers()).map(str::to_owned)
        .or_else(|| present_query_token(req.uri().query()))
        .or_else(|| scoped_cookie(req.headers(), &auth_scope).map(str::to_owned)))
}

fn scope_upstream_cookies(headers: &mut HeaderMap, auth_scope: &str) {
    let expected_name = scoped_cookie_name(auth_scope);
    let cookies: Vec<HeaderValue> = headers.get_all(SET_COOKIE).iter()
        .filter_map(|raw| {
            let mut parts = raw.to_str().ok()?.split(';');
            let (name, value) = parts.next()?.split_once('=')?;
            if name.trim() != CHEMSSH_TOKEN_COOKIE {
                return None;
            }
            // For compatibility with older unscoped API URLs the cookie's path is
            // local-root. Its endpoint-scoped name, never forwarded upstream,
            // is the isolation boundary. Drop upstream Domain/Path attributes.
            let mut cookie = format!("{expected_name}={value}; Path=/; HttpOnly; SameSite=Lax");
            for attr in parts {
                let name = attr.split('=').next()?.trim();
                if name.eq_ignore_ascii_case("secure")
                    || name.eq_ignore_ascii_case("expires")
                    || name.eq_ignore_ascii_case("max-age")
                {
                    cookie.push_str("; ");
                    cookie.push_str(attr.trim());
                }
            }
            HeaderValue::from_str(&cookie).ok()
        })
        .collect();
    headers.remove(SET_COOKIE);
    for cookie in cookies {
        headers.append(SET_COOKIE, cookie);
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

async fn proxy_to_chemssh(req: Request<Incoming>, state: &AppState) -> Response<ProxyBody> {
    let Some(session) = resolve_session(&req, state).await else {
        return json_error(
            503,
            "chemssh service is not available; start forwarding first",
            None,
        );
    };
    if !session.is_forwarding().await {
        return json_error(
            503,
            "chemssh service is not available; start forwarding first",
            None,
        );
    }

    let html_wanted = wants_html(req.headers());
    if !session.is_ready().await {
        if html_wanted {
            let refresh = req.uri().path_and_query().map(|pq| pq.as_str()).unwrap_or("/");
            return loading_page_response(refresh);
        }
        return json_error(503, "ChemSSH endpoint has not been verified yet", None);
    }

    let profile = session.profile().clone();
    let auth_scope = profile_auth_scope(&profile);
    if !valid_auth_scope(req.uri(), req.headers(), &auth_scope) {
        return stale_auth_scope_response();
    }
    let presented_token = present_header_token(req.headers()).map(str::to_owned)
        .or_else(|| present_query_token(req.uri().query()))
        .or_else(|| scoped_cookie(req.headers(), &auth_scope).map(str::to_owned));
    let target_host = session.local_target_host().await;
    let target_port = profile.local_port;
    let connect_addr = format_host_port(&target_host, target_port);
    let client_id = state.client_identity.client_id();
    let sec_token = session.security_token();
    let sec_token = sec_token.filter(|_| presented_token.is_none());
    let proof = session.connection_proof().await;
    let has_credentials = sec_token.is_some() || presented_token.is_some()
        || req.headers().contains_key(AUTHORIZATION) || req.headers().contains_key(HEADER_CHEMSSH_TOKEN);
    if has_credentials && proof.is_none() {
        return unverified_credential_response();
    }
    let asset_prefix = profile_proxy_prefix(&profile);

    let is_upgrade = req.headers().contains_key(UPGRADE);
    let target_path = chemssh_proxy_target_path(req.uri().path(), &profile);
    let upstream_path_and_query = rewrite_upstream_path_and_query(
        &target_path,
        req.uri().query(),
        &client_id,
        sec_token,
    );

    if is_upgrade {
        return handle_websocket_upgrade(
            req,
            &connect_addr,
            &upstream_path_and_query,
            &client_id,
            sec_token,
            &auth_scope,
            &session,
            presented_token.as_deref(),
            proof.as_ref(),
        )
        .await;
    }

    let header_idle = match target_path.as_str() {
        "/api/files/compress" | "/api/files/extract" | "/api/files/download-archive" => {
            UPSTREAM_ARCHIVE_HEADERS_IDLE
        }
        _ => UPSTREAM_HEADERS_IDLE,
    };
    let (parts, body) = req.into_parts();
    let can_retry_after_send = matches!(parts.method, Method::GET | Method::HEAD);
    let max_attempts = if !can_retry_after_send {
        1
    } else if html_wanted {
        CHEMSSH_PROXY_MAX_RETRIES
    } else {
        2
    };

    let mut pending_body = if can_retry_after_send {
        None
    } else {
        Some(body)
    };
    let mut last_err = String::new();

    for attempt in 0..max_attempts {
        if attempt > 0 {
            let delay = CHEMSSH_PROXY_RETRY_BASE_MS * (1u64 << (attempt - 1));
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }

        // TCP connect retries before sending any body even for POST/PUT.
        let mut stream = match connect_upstream_with_retry(&connect_addr, can_retry_after_send).await {
            Ok(s) => s,
            Err(err) => {
                last_err = err;
                if can_retry_after_send && is_retriable_msg(&last_err) {
                    continue;
                }
                if html_wanted && is_retriable_msg(&last_err) {
                    let refresh = parts
                        .uri
                        .path_and_query()
                        .map(|pq| pq.as_str())
                        .unwrap_or("/");
                    return loading_page_response(refresh);
                }
                return json_error(502, last_err, None);
            }
        };

        if let Some(proof) = proof.as_ref() {
            // The challenge itself carries no token. Use the exact same TCP
            // stream for the request, never a reconnect or pooled socket.
            if let Err(err) = proof.verify(&mut stream, &connect_addr).await {
                return json_error(502, err.to_string(), Some("UPSTREAM_IDENTITY_CHANGED"));
            }
        }

        let (upload_activity, activity) = watch::channel(());
        let upstream_req = build_upstream_request(
            &parts.method,
            &parts.headers,
            &upstream_path_and_query,
            &connect_addr,
            &client_id,
            sec_token,
            &auth_scope,
            html_wanted,
            false,
            match pending_body.take() {
                Some(b) => b
                    .map_frame(move |frame| {
                        let _ = upload_activity.send(());
                        frame
                    })
                    .map_err(|e| -> BoxError { Box::new(e) })
                    .boxed(),
                None => empty_body(),
            },
        );

        let io = TokioIo::new(stream);
        let handshake = hyper::client::conn::http1::Builder::new()
            .preserve_header_case(true)
            .handshake(io)
            .await;

        let (mut sender, conn) = match handshake {
            Ok(pair) => pair,
            Err(err) => {
                last_err = err.to_string();
                if can_retry_after_send && is_retriable_msg(&last_err) {
                    continue;
                }
                return json_error(
                    502,
                    format!("proxy ChemSSH handshake failed: {last_err}"),
                    None,
                );
            }
        };

        let driver = tokio::spawn(async move {
            let _ = conn.await;
        });

        match send_with_header_idle(&mut sender, upstream_req, activity, header_idle).await {
            Ok(Ok(upstream_resp)) => {
                // A successful API request may be the first interactive login.
                // Verify identity, with owner proof, before retaining its token
                // for this session's stop operation. Never use it globally to
                // authenticate unrelated browser requests.
                if target_path.starts_with("/api/")
                    && target_path != "/api/system/health"
                    && upstream_resp.status().is_success()
                {
                    if let Some(token) = presented_token.as_deref() {
                        session.cache_authenticated_browser_token(token).await;
                    }
                }
                return transform_upstream_response(
                    upstream_resp,
                    &state.api_token,
                    &asset_prefix,
                    &target_path,
                    &target_host,
                    target_port,
                    &profile,
                )
                .await;
            }
            Ok(Err(err)) => {
                driver.abort();
                last_err = err.to_string();
                if can_retry_after_send && is_retriable_msg(&last_err) {
                    continue;
                }
                if html_wanted && is_retriable_msg(&last_err) {
                    let refresh = parts
                        .uri
                        .path_and_query()
                        .map(|pq| pq.as_str())
                        .unwrap_or("/");
                    return loading_page_response(refresh);
                }
                return json_error(
                    502,
                    format!("proxy ChemSSH request failed: {last_err}"),
                    None,
                );
            }
            Err(_) => {
                driver.abort();
                return json_error(504, "ChemSSH upstream response headers stalled", None);
            }
        }
    }

    if html_wanted && is_retriable_msg(&last_err) {
        let refresh = parts
            .uri
            .path_and_query()
            .map(|pq| pq.as_str())
            .unwrap_or("/");
        return loading_page_response(refresh);
    }
    json_error(
        502,
        format!("proxy ChemSSH request failed after {max_attempts} retries: {last_err}"),
        None,
    )
}

async fn connect_upstream_with_retry(
    addr: &str,
    single_attempt: bool,
) -> Result<TcpStream, String> {
    let attempts = if single_attempt {
        1
    } else {
        CHEMSSH_PROXY_MAX_RETRIES
    };
    let mut last_err = String::new();
    for attempt in 0..attempts {
        if attempt > 0 {
            let delay = CHEMSSH_PROXY_RETRY_BASE_MS * (1u64 << (attempt - 1));
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        match time::timeout(UPSTREAM_CONNECT_TIMEOUT, TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(err)) => {
                last_err = err.to_string();
                if !is_retriable_msg(&last_err) {
                    break;
                }
            }
            Err(_) => last_err = "ChemSSH upstream connection timed out".into(),
        }
    }
    Err(last_err)
}

#[allow(clippy::too_many_arguments)]
async fn handle_websocket_upgrade(
    mut req: Request<Incoming>,
    connect_addr: &str,
    upstream_path_and_query: &str,
    client_id: &str,
    sec_token: Option<&str>,
    auth_scope: &str,
    session: &ActiveSession,
    presented_token: Option<&str>,
    proof: Option<&core_ssh::ConnectionProof>,
) -> Response<ProxyBody> {
    let mut stream = match connect_upstream_with_retry(connect_addr, false).await {
        Ok(s) => s,
        Err(err) => return json_error(502, format!("connect ChemSSH websocket: {err}"), None),
    };
    if let Some(proof) = proof {
        if let Err(err) = proof.verify(&mut stream, connect_addr).await {
            return json_error(502, err.to_string(), Some("UPSTREAM_IDENTITY_CHANGED"));
        }
    }
    let client_upgrade = hyper::upgrade::on(&mut req);
    let upstream_req = build_upstream_request(
        req.method(),
        req.headers(),
        upstream_path_and_query,
        connect_addr,
        client_id,
        sec_token,
        auth_scope,
        false,
        true,
        empty_body(),
    );

    let io = TokioIo::new(stream);
    let (mut sender, conn) = match hyper::client::conn::http1::Builder::new()
        .preserve_header_case(true)
        .handshake(io)
        .await
    {
        Ok(pair) => pair,
        Err(err) => return json_error(502, format!("ChemSSH websocket handshake: {err}"), None),
    };
    let driver = tokio::spawn(async move {
        let _ = conn.with_upgrades().await;
    });

    let mut upstream_resp =
        match time::timeout(UPSTREAM_HEADERS_IDLE, sender.send_request(upstream_req)).await {
            Ok(Ok(resp)) => resp,
            Ok(Err(err)) => {
                driver.abort();
                return json_error(502, format!("ChemSSH websocket upstream: {err}"), None);
            }
            Err(_) => {
                driver.abort();
                return json_error(504, "ChemSSH websocket upgrade timed out", None);
            }
        };

    if upstream_resp.status() == StatusCode::SWITCHING_PROTOCOLS {
        if let Some(token) = presented_token {
            session.cache_authenticated_browser_token(token).await;
        }
        let upstream_upgrade = hyper::upgrade::on(&mut upstream_resp);
        tokio::spawn(async move {
            if let (Ok(client_io), Ok(server_io)) = tokio::join!(client_upgrade, upstream_upgrade) {
                let mut c = TokioIo::new(client_io);
                let mut s = TokioIo::new(server_io);
                let _ = copy_bidirectional(&mut c, &mut s).await;
            }
        });
    }

    let (mut resp_parts, resp_body) = upstream_resp.into_parts();
    scope_upstream_cookies(&mut resp_parts.headers, auth_scope);
    if resp_parts.status != StatusCode::SWITCHING_PROTOCOLS {
        strip_hop_by_hop_headers(&mut resp_parts.headers, false);
    }
    Response::from_parts(resp_parts, with_body_idle(resp_body, UPSTREAM_BODY_IDLE))
}

#[allow(clippy::too_many_arguments)]
fn build_upstream_request(
    method: &Method,
    orig_headers: &HeaderMap,
    path_and_query: &str,
    connect_addr: &str,
    client_id: &str,
    sec_token: Option<&str>,
    auth_scope: &str,
    html_wanted: bool,
    keep_upgrade: bool,
    body: ProxyBody,
) -> Request<ProxyBody> {
    let mut headers = orig_headers.clone();
    strip_hop_by_hop_headers(&mut headers, keep_upgrade);
    headers.remove(HEADER_LAUNCHER_TOKEN);
    headers.remove(COOKIE);
    headers.remove(REFERER);
    if let Some(token) = scoped_cookie(orig_headers, auth_scope) {
        if let Ok(mut value) = HeaderValue::from_str(&format!("{CHEMSSH_TOKEN_COOKIE}={token}")) {
            value.set_sensitive(true);
            headers.insert(COOKIE, value);
        }
    }

    if let Ok(hv) = HeaderValue::from_str(connect_addr) {
        headers.insert(HOST, hv.clone());
        headers.insert(HeaderName::from_static("x-forwarded-host"), hv);
    }
    headers.insert(
        HeaderName::from_static("x-forwarded-proto"),
        HeaderValue::from_static("http"),
    );

    if !keep_upgrade && html_wanted {
        headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("gzip"));
    }

    if !client_id.is_empty() {
        if let Ok(hv) = HeaderValue::from_str(client_id) {
            headers.insert(HeaderName::from_static("x-chemssh-client-id"), hv);
        }
    }
    if let Some(tok) = sec_token {
        let clean = tok.replace(['\r', '\n', '\0'], "");
        if !clean.is_empty() {
            if let Ok(mut hv) = HeaderValue::from_str(&clean) {
                hv.set_sensitive(true);
                headers.insert(HEADER_CHEMSSH_TOKEN, hv);
            }
        }
    }

    let uri: Uri = path_and_query
        .parse()
        .unwrap_or_else(|_| Uri::from_static("/"));
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(h) = req.headers_mut() {
        *h = headers;
    }
    req.body(body)
        .unwrap_or_else(|_| Request::new(empty_body()))
}

#[allow(clippy::too_many_arguments)]
async fn transform_upstream_response(
    resp: Response<Incoming>,
    api_token: &str,
    asset_prefix: &str,
    upstream_path: &str,
    target_host: &str,
    target_port: u16,
    profile: &Profile,
) -> Response<ProxyBody> {
    let (mut parts, body) = resp.into_parts();
    strip_hop_by_hop_headers(&mut parts.headers, false);
    let auth_scope = profile_auth_scope(profile);
    scope_upstream_cookies(&mut parts.headers, &auth_scope);

    if let Some(loc) = parts.headers.get(LOCATION).and_then(|v| v.to_str().ok()) {
        if let Some(rewritten) =
            rewrite_chemssh_location_header(loc, target_host, target_port, profile)
        {
            if let Ok(hv) = HeaderValue::from_str(&rewritten) {
                parts.headers.insert(LOCATION, hv);
            }
        }
    }

    let is_html = parts
        .headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_ascii_lowercase().contains("text/html"))
        .unwrap_or(false);
    let is_attachment = parts
        .headers
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_ascii_lowercase().contains("attachment"))
        .unwrap_or(false);
    let is_api_path = upstream_path.starts_with("/api/");

    if !is_html || is_attachment || is_api_path {
        let idle = if parts
            .headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|value| {
                value
                    .split(';')
                    .next()
                    .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"))
            }) {
            UPSTREAM_EVENT_STREAM_IDLE
        } else {
            UPSTREAM_BODY_IDLE
        };
        return Response::from_parts(parts, with_body_idle(body, idle));
    }

    let raw = match read_limited_body(
        with_body_idle(body, UPSTREAM_BODY_IDLE),
        MAX_PROXIED_HTML_BYTES,
    )
    .await
    {
        Ok(b) => b,
        Err(err) => return json_error(502, err, None),
    };

    if let Ok(hv) = HeaderValue::from_str(&token_cookie_header_value(api_token)) {
        parts.headers.append(SET_COOKIE, hv);
    }

    let encoding = parts
        .headers
        .get(CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Ok(decoded) = decode_html_body(&raw, encoding) else {
        // Unsupported encoding (e.g. brotli): keep original compressed bytes intact.
        return Response::from_parts(parts, full_body(raw));
    };

    let rewritten = rewrite_chemssh_asset_urls(&decoded, asset_prefix);
    let snippet = format!(
        "{CHEMSSH_IMPORT_RELOADER_SCRIPT}<script>window.__CHEMSSH_AUTH_SCOPE__={};</script>{}",
        serde_json::to_string(&auth_scope).expect("auth scope is JSON serializable"),
        chemssh_launcher_token_script(api_token, asset_prefix)
    );
    let injected = inject_after_head_open(&rewritten, snippet.as_bytes());

    parts.headers.remove(CONTENT_ENCODING);
    parts.headers.remove(TRANSFER_ENCODING);
    if let Ok(hv) = HeaderValue::from_str(&injected.len().to_string()) {
        parts.headers.insert(CONTENT_LENGTH, hv);
    }

    Response::from_parts(parts, full_body(injected))
}

fn strip_hop_by_hop_headers(headers: &mut HeaderMap, keep_upgrade: bool) {
    let extra: Vec<HeaderName> = headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(','))
        .filter_map(|tok| HeaderName::from_bytes(tok.trim().as_bytes()).ok())
        .collect();

    if !keep_upgrade {
        headers.remove(CONNECTION);
        headers.remove(UPGRADE);
        for name in extra {
            headers.remove(&name);
        }
    }
    headers.remove(HeaderName::from_static("proxy-connection"));
    headers.remove(HeaderName::from_static("keep-alive"));
    headers.remove(HeaderName::from_static("proxy-authenticate"));
    headers.remove(HeaderName::from_static("proxy-authorization"));
    headers.remove(HeaderName::from_static("te"));
    headers.remove(HeaderName::from_static("trailer"));
    headers.remove(TRANSFER_ENCODING);
}

fn wants_html(headers: &HeaderMap) -> bool {
    header_str(headers, &ACCEPT)
        .map(|v| v.contains("text/html"))
        .unwrap_or(false)
}

fn loading_page_response(refresh_uri: &str) -> Response<ProxyBody> {
    let safe_refresh = refresh_uri.replace(['\r', '\n'], "");
    let mut builder = Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .header("refresh", format!("2;url={safe_refresh}"));
    if let Some(h) = builder.headers_mut() {
        set_no_store(h);
    }
    builder
        .body(full_body(CHEMSSH_LOADING_HTML))
        .unwrap_or_else(|_| Response::new(empty_body()))
}

fn is_retriable_msg(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("connection refused")
        || lower.contains("forcibly closed")
        || lower.contains("connection reset")
        || lower.contains("wsarecv")
        || lower.contains("wsasend")
        || lower.contains("broken pipe")
        || lower.contains("unexpected eof")
        || lower.contains("eof")
        || lower.contains("timed out")
        || lower.contains("timeout")
}

fn format_host_port(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    if trimmed.contains(':') && !trimmed.starts_with('[') {
        format!("[{trimmed}]:{port}")
    } else {
        format!("{trimmed}:{port}")
    }
}

pub fn chemssh_proxy_target_path(path: &str, profile: &Profile) -> String {
    let slug = profile_proxy_slug(profile);
    let trimmed = path.trim_start_matches('/');
    if let Some((seg0, rest)) = trimmed.split_once('/') {
        let decoded_seg0 = percent_decode_str(seg0)
            .decode_utf8()
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| seg0.to_string());
        if decoded_seg0.eq_ignore_ascii_case(&slug) || decoded_seg0 == profile.id {
            if rest == "chemssh" || rest == "chemssh/" {
                return "/".into();
            }
            if let Some(tail) = rest.strip_prefix("chemssh/") {
                return if tail.is_empty() {
                    "/".into()
                } else {
                    format!("/{tail}")
                };
            }
            return if rest.is_empty() {
                "/".into()
            } else {
                format!("/{rest}")
            };
        }
    }

    if path == "/chemssh" || path == "/chemssh/" {
        "/".into()
    } else if let Some(tail) = path.strip_prefix("/chemssh/") {
        if tail.is_empty() {
            "/".into()
        } else {
            format!("/{tail}")
        }
    } else if path.is_empty() {
        "/".into()
    } else {
        path.to_string()
    }
}

pub fn is_terminal_websocket_path(path: &str) -> bool {
    path == "/api/terminal/ws" || path.starts_with("/api/terminal/ws/")
}

pub fn rewrite_upstream_path_and_query(
    target_path: &str,
    orig_query: Option<&str>,
    client_id: &str,
    security_token: Option<&str>,
) -> String {
    let is_ws = is_terminal_websocket_path(target_path);
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    if let Some(q) = orig_query {
        for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
            if k == "profile_id" || k == "launcher_open_seq" || k == AUTH_SCOPE_QUERY || k == "chemssh_token" {
                continue;
            }
            if is_ws && !client_id.is_empty() && k == "client_id" {
                continue;
            }
            ser.append_pair(&k, &v);
        }
    }
    if is_ws {
        if !client_id.is_empty() {
            ser.append_pair("client_id", client_id);
        }
        if let Some(tok) = security_token.filter(|_| present_query_token(orig_query).is_none()) {
            let clean = tok.replace(['\r', '\n', '\0'], "");
            if !clean.is_empty() {
                ser.append_pair("token", &clean);
            }
        }
    }
    let query_str = ser.finish();
    if query_str.is_empty() {
        target_path.to_string()
    } else {
        format!("{target_path}?{query_str}")
    }
}

pub fn chemssh_launcher_token_script(api_token: &str, asset_prefix: &str) -> String {
    let fallback_json = serde_json::to_string(api_token).unwrap_or_else(|_| "\"\"".to_string());
    let scope = serde_json::to_string(asset_prefix).expect("str is JSON serializable");
    format!(
        r#"<script>(function(){{
var C='chemssh_launcher_token',H='X-ChemSSH-Launcher-Token',P='/api/chemssh-bridge/',S={scope},F={fallback_json};
function token(){{var parts=document.cookie?document.cookie.split(';'):[];for(var i=0;i<parts.length;i++){{var item=parts[i].trim();if(item.indexOf(C+'=')===0){{return decodeURIComponent(item.slice(C.length+1));}}}}return F||'';}}
function origin(){{try{{return window.location.origin||(window.location.protocol+'//'+window.location.host);}}catch(e){{return '';}}}}
function inScope(url){{try{{var target=new URL(url,window.location.href);return target.origin===origin()&&(target.pathname.indexOf(P)===0||target.pathname.indexOf(S+P)===0);}}catch(e){{return false;}}}}
var originalFetch=window.fetch;
if(typeof originalFetch!=='function'){{return;}}
window.fetch=function(input,init){{
try{{
var url=typeof input==='string'?input:(input&&input.url)||'';
var value=token();
if(value&&inScope(url)){{
var headers=new Headers((init&&init.headers)||(input&&input.headers)||undefined);
if(!headers.has(H)){{headers.set(H,value);var next=Object.assign({{}},init||{{}});next.headers=headers;return originalFetch.call(this,input,next);}}
}}
}}catch(e){{}}
return originalFetch.call(this,input,init);
}};
}})();</script>"#
    )
}

pub fn rewrite_chemssh_asset_urls(body: &[u8], asset_prefix: &str) -> Vec<u8> {
    if asset_prefix.is_empty() {
        return body.to_vec();
    }
    let double_from = b"\"/assets/";
    let double_to = format!("\"{asset_prefix}/assets/");
    let single_from = b"'/assets/";
    let single_to = format!("'{asset_prefix}/assets/");
    let step1 = replace_bytes(body, double_from, double_to.as_bytes());
    replace_bytes(&step1, single_from, single_to.as_bytes())
}

fn replace_bytes(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return haystack.to_vec();
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if haystack[i..].starts_with(needle) {
            out.extend_from_slice(replacement);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out
}

pub fn inject_after_head_open(body: &[u8], snippet: &[u8]) -> Vec<u8> {
    let lower: Vec<u8> = body.iter().map(|b| b.to_ascii_lowercase()).collect();
    if let Some(head_idx) = lower.windows(5).position(|w| w == b"<head") {
        if let Some(close_rel) = body[head_idx..].iter().position(|&b| b == b'>') {
            let insert_at = head_idx + close_rel + 1;
            let mut out = Vec::with_capacity(body.len() + snippet.len());
            out.extend_from_slice(&body[..insert_at]);
            out.extend_from_slice(snippet);
            out.extend_from_slice(&body[insert_at..]);
            return out;
        }
    }
    let mut out = Vec::with_capacity(body.len() + snippet.len());
    out.extend_from_slice(snippet);
    out.extend_from_slice(body);
    out
}

pub fn decode_html_body(raw: &[u8], encoding: &str) -> Result<Vec<u8>, String> {
    let norm = encoding.trim().to_ascii_lowercase();
    match norm.as_str() {
        "" | "identity" => Ok(raw.to_vec()),
        "gzip" => {
            let mut dec = GzDecoder::new(raw);
            let mut out = Vec::new();
            dec.read_to_end(&mut out)
                .map_err(|e| format!("decode gzip HTML: {e}"))?;
            Ok(out)
        }
        "deflate" => {
            let mut zdec = ZlibDecoder::new(raw);
            let mut out = Vec::new();
            if zdec.read_to_end(&mut out).is_ok() {
                return Ok(out);
            }
            out.clear();
            let mut rdec = DeflateDecoder::new(raw);
            rdec.read_to_end(&mut out)
                .map_err(|e| format!("decode deflate HTML: {e}"))?;
            Ok(out)
        }
        other => Err(format!("unsupported content encoding: {other}")),
    }
}

pub fn rewrite_chemssh_location_header(
    location: &str,
    target_host: &str,
    target_port: u16,
    profile: &Profile,
) -> Option<String> {
    let prefix = profile_proxy_prefix(profile);
    if let Ok(parsed) = Url::parse(location) {
        let parsed_host = parsed.host_str().unwrap_or("");
        let parsed_port = parsed.port_or_known_default();
        if !parsed_host.eq_ignore_ascii_case(target_host) || parsed_port != Some(target_port) {
            return None;
        }
        let mut out = if parsed.path() == "/" {
            prefix
        } else if parsed.path().starts_with('/') && !parsed.path().starts_with(&prefix) {
            format!("{prefix}{}", parsed.path())
        } else {
            parsed.path().to_string()
        };
        if let Some(q) = parsed.query() {
            out.push('?');
            out.push_str(q);
        }
        if let Some(f) = parsed.fragment() {
            out.push('#');
            out.push_str(f);
        }
        return Some(out);
    }

    // Relative URL reference starting with '/'.
    if location.starts_with("//") {
        return None;
    }
    let (path_part, suffix) = match location.find(['?', '#']) {
        Some(idx) => (&location[..idx], &location[idx..]),
        None => (location, ""),
    };
    let new_path = if path_part == "/" {
        prefix
    } else if path_part.starts_with('/') && !path_part.starts_with(&prefix) {
        format!("{prefix}{path_part}")
    } else {
        path_part.to_string()
    };
    Some(format!("{new_path}{suffix}"))
}

#[cfg(test)]
struct ChannelStreamBody {
    rx: mpsc::Receiver<Result<Bytes, BoxError>>,
}

#[cfg(test)]
impl Body for ChannelStreamBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match self.rx.poll_recv(cx) {
            std::task::Poll::Ready(Some(Ok(bytes))) => {
                std::task::Poll::Ready(Some(Ok(Frame::data(bytes))))
            }
            std::task::Poll::Ready(Some(Err(err))) => std::task::Poll::Ready(Some(Err(err))),
            std::task::Poll::Ready(None) => std::task::Poll::Ready(None),
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::sessions::{
        session_proxy_url, ActiveSession, LocalProxyStatus, SessionBackend, SessionStatus,
    };
    use core_secret::MemoryStore;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    use std::sync::atomic::AtomicBool;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::Mutex;

    #[tokio::test]
    async fn stalled_upstream_body_reports_timeout_and_ends() {
        // Keep the sender alive so the source stays pending instead of producing EOF.
        let (_tx, rx) = mpsc::channel(1);
        let mut body = IdleBody {
            body: ChannelStreamBody { rx }.boxed(),
            idle: Duration::ZERO,
            timer: None,
            done: false,
        };
        let error = body.frame().await.unwrap().unwrap_err();
        assert_eq!(error.downcast_ref::<io::Error>().unwrap().kind(), io::ErrorKind::TimedOut);
        assert!(body.frame().await.is_none());
    }

    #[tokio::test]
    async fn response_body_delivers_available_data_even_after_a_long_consumer_pause() {
        let (tx, rx) = mpsc::channel(2);
        let mut body = IdleBody {
            body: ChannelStreamBody { rx }.boxed(),
            idle: Duration::ZERO,
            timer: None,
            done: false,
        };
        for value in [Bytes::from_static(b"first"), Bytes::from_static(b"second")] {
            tx.send(Ok(value.clone())).await.unwrap();
            assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), value);
            assert!(body.timer.is_none());
        }
        drop(tx);
        assert!(body.frame().await.is_none());
    }

    fn test_profile() -> Profile {
        let mut p = Profile::remote_defaults();
        p.id = "remote-1".into();
        p.name = "team box".into();
        p.local_host = "127.0.0.1".into();
        p.local_port = 8888;
        p
    }

    #[test]
    fn endpoint_edit_changes_cookie_scope_and_rejects_stale_browser_tokens() {
        let mut profile = test_profile();
        profile.ssh_host = "old.example".into();
        profile.ssh_user = "user".into();
        let old = profile_auth_scope(&profile);
        profile.ssh_host = "new.example".into();
        let new = profile_auth_scope(&profile);
        assert_ne!(old, new);
        let mut incoming = HeaderMap::new();
        incoming.insert(COOKIE, HeaderValue::from_str(
            &format!("{}=test-old-token", scoped_cookie_name(&old)),
        ).unwrap());
        assert!(scoped_cookie(&incoming, &new).is_none());
        incoming.insert(AUTHORIZATION, HeaderValue::from_static("Bearer test-old-token"));
        let stale: Uri = format!("/api/x?launcher_auth_scope={old}").parse().unwrap();
        let current: Uri = format!("/api/x?launcher_auth_scope={new}").parse().unwrap();
        let absent = Uri::from_static("/api/x");
        assert!(!valid_auth_scope(&stale, &incoming, &new));
        assert!(!valid_auth_scope(&absent, &incoming, &new));
        assert!(valid_auth_scope(&current, &incoming, &new));
        assert_eq!(rewrite_upstream_path_and_query("/api/x", current.query(), "", None), "/api/x");
        assert!(!valid_auth_scope(&Uri::from_static("/api/x?token=old"), &HeaderMap::new(), &new));
    }

    #[tokio::test]
    async fn older_web_authentication_has_actionable_upgrade_message() {
        let stale = stale_auth_scope_response();
        assert_eq!(stale.status(), StatusCode::CONFLICT);
        let bytes = stale.into_body().collect().await.unwrap().to_bytes();
        let error: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error["error"]["code"], "AUTH_SCOPE_MISMATCH");
        assert!(error["error"]["message"].as_str().unwrap().contains("upgrade the ChemSSH server"));
        let no_proof = unverified_credential_response();
        assert_eq!(no_proof.status(), StatusCode::CONFLICT);
        let bytes = no_proof.into_body().collect().await.unwrap().to_bytes();
        let error: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error["error"]["code"], "UPSTREAM_IDENTITY_REQUIRED");
        assert!(error["error"]["message"].as_str().unwrap().contains("did not send the credential"));
    }

    #[test]
    fn proxy_keeps_only_the_selected_profiles_cookie_and_strips_launcher_token() {
        let a = scoped_cookie_name("example-a");
        let b = scoped_cookie_name("example-b");
        let mut incoming = HeaderMap::new();
        incoming.insert(
            COOKIE,
            HeaderValue::from_str(&format!(
                "chemssh_launcher_token=launcher; chemssh_token=old; {a}=token-a; {b}=token-b"
            )).unwrap(),
        );
        incoming.insert(HEADER_LAUNCHER_TOKEN, HeaderValue::from_static("launcher"));
        incoming.insert(REFERER, HeaderValue::from_static("http://127.0.0.1/"));
        let req = build_upstream_request(
            &Method::GET, &incoming, "/api/system/identity", "127.0.0.1:8888",
            "client", None, "example-b", false, false, empty_body(),
        );
        assert_eq!(req.headers().get(COOKIE).unwrap(), "chemssh_token=token-b");
        assert!(req.headers().get(HEADER_LAUNCHER_TOKEN).is_none());
        assert!(req.headers().get(REFERER).is_none());

        let mut response = HeaderMap::new();
        response.append(SET_COOKIE, HeaderValue::from_static("chemssh_token=token-b; Path=/api"));
        response.append(SET_COOKIE, HeaderValue::from_static("chemssh_launcher_token=ignored"));
        scope_upstream_cookies(&mut response, "example-b");
        let cookies: Vec<_> = response.get_all(SET_COOKIE).iter().collect();
        assert_eq!(cookies.len(), 1);
        assert_eq!(
            cookies[0].to_str().unwrap(),
            format!("{b}=token-b; Path=/; HttpOnly; SameSite=Lax"),
        );
    }

    #[test]
    fn websocket_prefers_explicit_auth_query_to_profile_fallback() {
        let path = rewrite_upstream_path_and_query(
            "/api/terminal/ws/id",
            Some("profile_id=example&token=interactive-token&client_id=browser"),
            "launcher-client", Some("old-token"),
        );
        assert_eq!(path, "/api/terminal/ws/id?token=interactive-token&client_id=launcher-client");
    }

    #[test]
    fn rewrites_target_paths_for_escaped_and_bare_prefixes() {
        let p = test_profile();
        assert_eq!(chemssh_proxy_target_path("/team%20box/chemssh", &p), "/");
        assert_eq!(
            chemssh_proxy_target_path("/team%20box/chemssh/assets/app.js", &p),
            "/assets/app.js"
        );
        assert_eq!(
            chemssh_proxy_target_path("/chemssh/api/system/identity", &p),
            "/api/system/identity"
        );
        assert_eq!(
            rewrite_chemssh_location_header("/assets/app.js", "127.0.0.1", 8888, &p).as_deref(),
            Some("/remote-1/chemssh/assets/app.js")
        );
    }

    #[test]
    fn rewrites_html_assets_and_injects_scripts_plain_and_gzip() {
        let body = br#"<!doctype html><html><head data-x="1"><script type="module" src="/assets/index.js"></script></head><body></body></html>"#;
        let scoped = rewrite_chemssh_asset_urls(body, "/team%20box/chemssh");
        let snippet = format!(
            "{CHEMSSH_IMPORT_RELOADER_SCRIPT}{}",
            chemssh_launcher_token_script("tok-123", "/team%20box/chemssh")
        );
        let injected = inject_after_head_open(&scoped, snippet.as_bytes());
        let text = String::from_utf8(injected).unwrap();
        assert!(text.contains(r#"src="/team%20box/chemssh/assets/index.js""#));
        assert!(text.contains("__chemsshReloaded"));
        assert!(text.contains("X-ChemSSH-Launcher-Token"));
        assert!(text.contains("tok-123"));

        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(body).unwrap();
        let gz = enc.finish().unwrap();
        let decoded = decode_html_body(&gz, "gzip").unwrap();
        assert_eq!(decoded, body);
        assert!(decode_html_body(&[1, 2, 3], "br").is_err());
    }

    #[test]
    fn write_validation_enforces_token_origin_and_fetch_site() {
        let mut headers = HeaderMap::new();
        headers.insert(HOST, HeaderValue::from_static("127.0.0.1:4567"));
        assert!(validate_bridge_write_request(&headers, "secret-1").is_err());

        headers.insert(
            HeaderName::from_static("x-chemssh-launcher-token"),
            HeaderValue::from_static("wrong"),
        );
        assert!(validate_bridge_write_request(&headers, "secret-1").is_err());

        headers.insert(
            HeaderName::from_static("x-chemssh-launcher-token"),
            HeaderValue::from_static("secret-1"),
        );
        headers.insert(
            ORIGIN_HEADER,
            HeaderValue::from_static("http://evil.example:4567"),
        );
        assert!(validate_bridge_write_request(&headers, "secret-1").is_err());

        headers.insert(
            ORIGIN_HEADER,
            HeaderValue::from_static("http://127.0.0.1:4567"),
        );
        headers.insert(
            HeaderName::from_static("sec-fetch-site"),
            HeaderValue::from_static("cross-site"),
        );
        assert!(validate_bridge_write_request(&headers, "secret-1").is_err());

        headers.insert(
            HeaderName::from_static("sec-fetch-site"),
            HeaderValue::from_static("same-origin"),
        );
        assert!(validate_bridge_write_request(&headers, "secret-1").is_ok());

        // Cookie matching is enforced if present, and tolerated when absent.
        headers.insert(
            COOKIE,
            HeaderValue::from_static("chemssh_launcher_token=other"),
        );
        assert!(validate_bridge_write_request(&headers, "secret-1").is_err());
        headers.insert(
            COOKIE,
            HeaderValue::from_static("chemssh_launcher_token=secret-1"),
        );
        assert!(validate_bridge_write_request(&headers, "secret-1").is_ok());
    }

    #[tokio::test]
    async fn end_to_end_proxy_forwards_html_bridge_icons_and_websocket() {
        let upstream = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_addr = upstream.local_addr().unwrap();

        const KEY: [u8; 32] = [9; 32];

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = upstream.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
                    use hmac::{Hmac, KeyInit, Mac};
                    let challenge = String::from_utf8_lossy(&buf[..n]);
                    assert!(challenge.starts_with("HEAD /__chemssh_launcher_proof "));
                    assert!(!challenge.contains("sec-tok-9"));
                    let nonce = challenge.lines().find_map(|line| {
                        let (name, val) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("x-chemssh-launcher-nonce").then(|| val.trim())
                    }).unwrap();
                    let mut mac = Hmac::<sha2_proof::Sha256>::new_from_slice(&KEY).unwrap();
                    mac.update(b"chemssh-proxy-connection-v1\0");
                    mac.update(&URL_SAFE_NO_PAD.decode(nonce).unwrap());
                    let tag = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
                    sock.write_all(format!("HTTP/1.1 204 No Content\r\nX-ChemSSH-Launcher-Signature: {tag}\r\n\r\n").as_bytes()).await.unwrap();
                    let Ok(n) = sock.read(&mut buf).await else { return };
                    let req_text = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let first_line = req_text.lines().next().unwrap_or("");

                    if first_line.starts_with("GET /api/terminal/ws") {
                        assert!(!first_line.contains("profile_id="));
                        assert!(first_line.contains("client_id=client_launcher_"));
                        assert!(first_line.contains("token=sec-tok-9"));
                        assert!(
                            req_text.contains("X-ChemSSH-Client-Id: client_launcher_")
                                || req_text.contains("x-chemssh-client-id: client_launcher_")
                        );
                        let resp = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n";
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let mut ws_buf = [0u8; 64];
                        if let Ok(m) = sock.read(&mut ws_buf).await {
                            if m > 0 {
                                let _ = sock.write_all(&ws_buf[..m]).await;
                            }
                        }
                        return;
                    }

                    // HTML page response validating stripped launcher query & injected headers
                    assert!(!first_line.contains("profile_id="));
                    assert!(!first_line.contains("launcher_open_seq="));
                    let has_cid = req_text
                        .to_ascii_lowercase()
                        .contains("x-chemssh-client-id: client_launcher_");
                    let has_tok = req_text
                        .to_ascii_lowercase()
                        .contains("x-chemssh-token: sec-tok-9");
                    assert!(has_cid && has_tok, "missing injected headers:\n{req_text}");

                    let html = r#"<html><head><script src="/assets/app.js"></script></head><body>ok</body></html>"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
                        html.len(),
                        html
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let dir = TempDir::new().unwrap();
        let ws_root = dir.path().join("workspace");
        std::fs::create_dir_all(&ws_root).unwrap();
        let mut state = AppState::new_custom(
            dir.path().to_path_buf(),
            dir.path().join("profiles.json"),
            dir.path().join("settings.json"),
            dir.path().join("cache"),
            Arc::new(MemoryStore::new()),
        );
        let (listener, proxy_base) = bind_proxy_listener().unwrap();
        state.proxy_base_url = proxy_base.clone();
        let state = Arc::new(state);
        let serve_state = Arc::clone(&state);
        tokio::spawn(async move {
            let _ = serve_proxy_listener(listener, serve_state).await;
        });

        let mut profile = Profile::local_defaults();
        profile.id = "local-ws".into();
        profile.name = "Local Lab".into();
        profile.local_host = "127.0.0.1".into();
        profile.local_port = upstream_addr.port();

        let status = SessionStatus {
            profile_id: profile.id.clone(),
            name: profile.name.clone(),
            running: true,
            forwarding: true,
            forwarding_active: true,
            open_seq: 3,
            open_browser: true,
            auto_reconnected: false,
            phase: "ready".into(),
            url: session_proxy_url(&proxy_base, &profile, 3),
            local_url: profile.browser_url(),
            warnings: Vec::new(),
            local_proxy: LocalProxyStatus::default(),
            last_error: None,
        };
        let active = Arc::new(ActiveSession {
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            status: Mutex::new(status),
            backend: SessionBackend::Local {
                profile: profile.clone(),
                child: Mutex::new(None),
                security_token: Some("sec-tok-9".into()),
            },
            stop_requested: AtomicBool::new(false),
            remote_pid: Mutex::new(123),
            workspace_root: Mutex::new(ws_root.to_string_lossy().into_owned()),
            expected_workspace_root: Mutex::new(None),
            authentication: Mutex::new(Default::default()),
        });
        {
            use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
            let proof = core_ssh::ConnectionProof::from_key(upstream_addr, &URL_SAFE_NO_PAD.encode(KEY)).unwrap();
            assert!(active.pin_owner(123, &ws_root.to_string_lossy(), proof).await);
        }
        state
            .sessions
            .insert_active_for_test(profile.id.clone(), active)
            .await;

        let proxy_port: u16 = Url::parse(&proxy_base).unwrap().port().unwrap();
        let proxy_host = format!("127.0.0.1:{proxy_port}");

        // 1. HTML proxy request
        let html_resp = raw_http_request(
            &proxy_host,
            &format!(
                "GET /Local%20Lab/chemssh?profile_id=local-ws&launcher_open_seq=3 HTTP/1.1\r\nHost: {proxy_host}\r\nAccept: text/html\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(html_resp.contains("200 OK"), "{html_resp}");
        assert!(html_resp.contains("/local-ws/chemssh/assets/app.js"));
        assert!(html_resp.contains("X-ChemSSH-Launcher-Token"));
        assert!(html_resp.contains(&format!("window.__CHEMSSH_AUTH_SCOPE__=\"{}\"", profile_auth_scope(&profile))));
        assert!(
            html_resp
                .to_ascii_lowercase()
                .contains("set-cookie: chemssh_launcher_token="),
            "{html_resp}"
        );

        // 2. Capabilities + client identity + file icon
        let caps_resp = raw_http_request(
            &proxy_host,
            &format!(
                "GET /api/chemssh-bridge/capabilities HTTP/1.1\r\nHost: {proxy_host}\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(caps_resp.contains(r#""enabled":true"#), "{caps_resp}");
        assert!(caps_resp.contains(r#""open_default":true"#), "{caps_resp}");

        let id_resp = raw_http_request(
            &proxy_host,
            &format!(
                "GET /api/chemssh-bridge/client-identity HTTP/1.1\r\nHost: {proxy_host}\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(id_resp.contains("client_launcher_"), "{id_resp}");

        let icon_resp = raw_http_request(
            &proxy_host,
            &format!(
                "GET /api/file-icon?name=input.inp&is_dir=0&size=16 HTTP/1.1\r\nHost: {proxy_host}\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(icon_resp.contains("200 OK"), "{icon_resp}");

        // 3. Bridge open write auth enforcement (403 without token; valid token reaches workspace check)
        let unauth = raw_http_request(
            &proxy_host,
            &format!(
                "POST /api/chemssh-bridge/open HTTP/1.1\r\nHost: {proxy_host}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            ),
        )
        .await;
        assert!(unauth.contains("403 Forbidden"), "{unauth}");
        assert!(unauth.contains(r#""code":"HTTP_403""#), "{unauth}");
        assert!(unauth.contains(r#""message":"missing launcher API token""#), "{unauth}");

        let outside_body = r#"{"path":"/outside-workspace-path"}"#;
        let authed_outside = raw_http_request(
            &proxy_host,
            &format!(
                "POST /api/chemssh-bridge/open HTTP/1.1\r\nHost: {proxy_host}\r\nOrigin: http://{proxy_host}\r\nX-ChemSSH-Launcher-Token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                state.api_token,
                outside_body.len(),
                outside_body
            ),
        )
        .await;
        assert!(
            authed_outside.contains("outside the active ChemSSH workspace"),
            "{authed_outside}"
        );

        // 4. WebSocket upgrade forwarding (with profile_id stripped before upstream)
        let mut ws_stream = TcpStream::connect(&proxy_host).await.unwrap();
        let ws_req = format!(
            "GET /Local%20Lab/chemssh/api/terminal/ws/s1?profile_id=local-ws&client_id=rand_1 HTTP/1.1\r\nHost: {proxy_host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        );
        ws_stream.write_all(ws_req.as_bytes()).await.unwrap();
        let mut hs_buf = [0u8; 512];
        let hs_n = ws_stream.read(&mut hs_buf).await.unwrap();
        assert!(String::from_utf8_lossy(&hs_buf[..hs_n]).contains("101 Switching Protocols"));
        ws_stream.write_all(b"PING").await.unwrap();
        let mut echo = [0u8; 8];
        let en = ws_stream.read(&mut echo).await.unwrap();
        assert_eq!(&echo[..en], b"PING");
    }

    #[tokio::test]
    async fn proxy_skips_html_rewriting_for_attachments_and_api_paths() {
        let upstream = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_addr = upstream.local_addr().unwrap();
        let raw_html = r#"<html><head><script src="/assets/report.js"></script></head><body>report</body></html>"#;

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = upstream.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    let req_text = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req_text.lines().next().unwrap_or("");
                    let resp = if first_line.starts_with("GET /download-attachment") {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Disposition: Attachment; filename=\"report.html\"\r\nContent-Length: {}\r\n\r\n{}",
                            raw_html.len(),
                            raw_html
                        )
                    } else if first_line.starts_with("GET /api/files/download") {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
                            raw_html.len(),
                            raw_html
                        )
                    } else {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
                    };
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let dir = TempDir::new().unwrap();
        let mut state = AppState::new_custom(
            dir.path().to_path_buf(),
            dir.path().join("profiles.json"),
            dir.path().join("settings.json"),
            dir.path().join("cache"),
            Arc::new(MemoryStore::new()),
        );
        let (listener, proxy_base) = bind_proxy_listener().unwrap();
        state.proxy_base_url = proxy_base.clone();
        let state = Arc::new(state);
        let serve_state = Arc::clone(&state);
        tokio::spawn(async move {
            let _ = serve_proxy_listener(listener, serve_state).await;
        });

        let mut profile = Profile::local_defaults();
        profile.id = "local-dl".into();
        profile.name = "Local Lab".into();
        profile.local_host = "127.0.0.1".into();
        profile.local_port = upstream_addr.port();

        let status = SessionStatus {
            profile_id: profile.id.clone(),
            name: profile.name.clone(),
            running: true,
            forwarding: true,
            forwarding_active: true,
            open_seq: 1,
            open_browser: true,
            auto_reconnected: false,
            phase: "ready".into(),
            url: session_proxy_url(&proxy_base, &profile, 1),
            local_url: profile.browser_url(),
            warnings: Vec::new(),
            local_proxy: LocalProxyStatus::default(),
            last_error: None,
        };
        let active = Arc::new(ActiveSession {
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            status: Mutex::new(status),
            backend: SessionBackend::Local {
                profile: profile.clone(),
                child: Mutex::new(None),
                security_token: None,
            },
            stop_requested: AtomicBool::new(false),
            remote_pid: Mutex::new(0),
            workspace_root: Mutex::new(String::new()),
            expected_workspace_root: Mutex::new(None),
            authentication: Mutex::new(Default::default()),
        });
        state
            .sessions
            .insert_active_for_test(profile.id.clone(), active)
            .await;

        let proxy_port: u16 = Url::parse(&proxy_base).unwrap().port().unwrap();
        let proxy_host = format!("127.0.0.1:{proxy_port}");

        for req_path in [
            "/Local%20Lab/chemssh/download-attachment?profile_id=local-dl",
            "/Local%20Lab/chemssh/api/files/download?path=report.html&profile_id=local-dl",
        ] {
            let resp = raw_http_request(
                &proxy_host,
                &format!(
                    "GET {req_path} HTTP/1.1\r\nHost: {proxy_host}\r\nAccept: text/html\r\nConnection: close\r\n\r\n"
                ),
            )
            .await;
            assert!(resp.contains("200 OK"), "{resp}");
            let (_, body) = resp.split_once("\r\n\r\n").unwrap();
            assert_eq!(body, raw_html, "unexpected HTML rewrite for {req_path}: {resp}");
            assert!(!resp.contains(&state.api_token), "api_token leaked for {req_path}");
            assert!(!resp.contains("X-ChemSSH-Launcher-Token"), "script injected for {req_path}");
            assert!(
                !resp.to_ascii_lowercase().contains("set-cookie: chemssh_launcher_token="),
                "token cookie set for {req_path}"
            );
        }
    }

    async fn raw_http_request(addr: &str, raw_req: &str) -> String {
        let mut sock = TcpStream::connect(addr).await.unwrap();
        sock.write_all(raw_req.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        let _ = sock.read_to_end(&mut out).await;
        String::from_utf8_lossy(&out).into_owned()
    }
}
