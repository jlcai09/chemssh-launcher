//! Private same-user ChemSSH instance discovery and stop transport on Windows.
use super::{ConnectionProof, LocalControlIdentity, SshError, IDENTITY_RESPONSE_MAX_BYTES};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;
use std::{
    io, mem,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    ptr,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{
        lookup_host,
        windows::named_pipe::{ClientOptions, NamedPipeClient},
    },
    time::{sleep, timeout},
};
use windows_sys::Win32::{
    Foundation::{LocalFree, ERROR_PIPE_BUSY, HANDLE},
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenUser, TOKEN_QUERY,
        TOKEN_USER,
    },
    Storage::FileSystem::SECURITY_IDENTIFICATION,
    System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

#[derive(Deserialize)]
struct ControlReport {
    app: String,
    address: SocketAddr,
    pid: u32,
    workspace_root: String,
    auth_required: bool,
    connection_key: Option<String>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

fn process_sid(process: HANDLE) -> io::Result<String> {
    let mut raw = ptr::null_mut();
    // SAFETY: process is a live borrowed process handle (or the current-process pseudo-handle).
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut raw) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcessToken returned a fresh owned handle.
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut length = 0;
    // SAFETY: a null query buffer is the documented size query.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            ptr::null_mut(),
            0,
            &mut length,
        )
    };
    if !(mem::size_of::<TOKEN_USER>()..=65536).contains(&(length as usize)) {
        return Err(invalid("invalid Windows token user information"));
    }
    // TOKEN_USER contains a pointer, so give the API an adequately aligned buffer.
    let mut data = vec![0usize; (length as usize).div_ceil(mem::size_of::<usize>())];
    // SAFETY: data is aligned and contains at least length bytes.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            data.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut text = ptr::null_mut();
    // SAFETY: the successful TokenUser query initialized the structure (including its SID),
    // and data remains alive during conversion.
    if unsafe { ConvertSidToStringSidW((*data.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: ConvertSidToStringSidW returns an allocated, null-terminated UTF-16 string.
    let sid = unsafe {
        let mut units = 0;
        while *text.add(units) != 0 {
            units += 1;
        }
        let sid = String::from_utf16(std::slice::from_raw_parts(text, units));
        LocalFree(text.cast());
        sid
    };
    sid.map_err(io::Error::other)
}

fn current_sid() -> io::Result<String> {
    // SAFETY: this only obtains the current process pseudo-handle; it is never closed.
    process_sid(unsafe { GetCurrentProcess() })
}

fn pipe_path(sid: &str, address: SocketAddr) -> Option<PathBuf> {
    let ip = match address {
        SocketAddr::V4(v4) => hex::encode(v4.ip().octets()),
        SocketAddr::V6(v6) if v6.scope_id() == 0 => hex::encode(v6.ip().octets()),
        SocketAddr::V6(_) => return None,
    };
    Some(PathBuf::from(format!(
        r"\\.\pipe\chemssh-control-v1-{sid}-tcp-{ip}-{}",
        address.port()
    )))
}

fn verify_pipe_server(stream: &NamedPipeClient, expected_sid: &str) -> io::Result<u32> {
    let read_pid = || -> io::Result<u32> {
        let mut pid = 0;
        // SAFETY: stream owns the named-pipe handle; the output points to a valid u32.
        if unsafe { GetNamedPipeServerProcessId(stream.as_raw_handle(), &mut pid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if pid == 0 {
            return Err(invalid(
                "Windows ChemSSH control pipe did not identify its server",
            ));
        }
        Ok(pid)
    };
    let pid = read_pid()?;
    // SAFETY: the operation only opens a query handle to the kernel-reported process.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcess returned a fresh owned handle.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    if process_sid(process.as_raw_handle())? != expected_sid || read_pid()? != pid {
        return Err(invalid(
            "Windows ChemSSH control pipe is not owned by the current user",
        ));
    }
    Ok(pid)
}

async fn connect(path: &Path, sid: &str) -> io::Result<(NamedPipeClient, u32)> {
    let stream = loop {
        // Do not allow a pipe server to impersonate the launcher even when it squats on the name.
        match ClientOptions::new()
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(path)
        {
            Ok(stream) => break stream,
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                sleep(Duration::from_millis(20)).await;
            }
            Err(err) => return Err(err),
        }
    };
    let pid = verify_pipe_server(&stream, sid)?;
    Ok((stream, pid))
}

async fn read_report(
    stream: &mut BufReader<NamedPipeClient>,
    pid: u32,
    address: SocketAddr,
) -> io::Result<ControlReport> {
    let mut line = Vec::new();
    stream
        .take((IDENTITY_RESPONSE_MAX_BYTES + 1) as u64)
        .read_until(b'\n', &mut line)
        .await?;
    if line.len() > IDENTITY_RESPONSE_MAX_BYTES || !line.ends_with(b"\n") {
        return Err(invalid("invalid Windows ChemSSH control reply length"));
    }
    let report: ControlReport = serde_json::from_slice(&line)?;
    if report.app != "chemssh"
        || report.address != address
        || report.pid != pid
        || !Path::new(&report.workspace_root).is_absolute()
    {
        return Err(invalid(
            "Windows ChemSSH control identity did not match its process or address",
        ));
    }
    Ok(report)
}

pub async fn fetch_local_control_identity(host: &str, port: u16) -> Option<LocalControlIdentity> {
    let sid = current_sid().ok()?;
    timeout(Duration::from_millis(650), async {
        let host = match host.trim_matches(['[', ']']) {
            "0.0.0.0" => "127.0.0.1",
            "::" => "::1",
            value => value,
        };
        let targets = lookup_host((host, port)).await.ok()?;
        for target in targets.filter(|addr| addr.ip().is_loopback()) {
            let wildcard = match target {
                SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
                SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
            };
            for address in [target, SocketAddr::new(wildcard, port)] {
                let Some(path) = pipe_path(&sid, address) else {
                    continue;
                };
                let Ok((stream, pid)) = connect(&path, &sid).await else {
                    continue;
                };
                let Ok(report) = read_report(&mut BufReader::new(stream), pid, address).await
                else {
                    continue;
                };
                let Some(proof) = report
                    .connection_key
                    .as_deref()
                    .and_then(|key| ConnectionProof::from_key(target, key))
                else {
                    continue;
                };
                return Some(LocalControlIdentity {
                    dial_address: target,
                    pid,
                    workspace_root: report.workspace_root,
                    auth_required: report.auth_required,
                    proof: Some(proof),
                    control_socket: path,
                    control_address: address,
                });
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

pub async fn stop_owned_local_instance(owner: &LocalControlIdentity) -> Result<(), SshError> {
    let changed =
        || SshError::Protocol("local ChemSSH instance changed or did not acknowledge stop".into());
    let proof = owner.proof.as_ref().ok_or_else(changed)?;
    let key = URL_SAFE_NO_PAD.encode(proof.key);
    let sid = current_sid()?;
    timeout(Duration::from_secs(1), async {
        let (stream, pid) = connect(&owner.control_socket, &sid).await?;
        if pid != owner.pid {
            return Err(changed());
        }
        let mut stream = BufReader::new(stream);
        let report = read_report(&mut stream, pid, owner.control_address).await?;
        if report.workspace_root != owner.workspace_root
            || report.auth_required != owner.auth_required
            || report.connection_key.as_deref() != Some(key.as_str())
        {
            return Err(changed());
        }
        stream
            .get_mut()
            .write_all(format!("stop {key}\n").as_bytes())
            .await?;
        let mut ack = Vec::new();
        stream.take(16).read_until(b'\n', &mut ack).await?;
        if ack != b"stopping\n" {
            return Err(changed());
        }
        Ok(())
    })
    .await
    .map_err(|_| changed())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::{windows::named_pipe::ServerOptions, TcpListener};

    #[tokio::test]
    async fn accepts_same_owner_report_and_stops_over_verified_pipe() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let pid = std::process::id();
        let key = URL_SAFE_NO_PAD.encode([9; 32]);
        let workspace = std::env::temp_dir().to_string_lossy().into_owned();
        let path = pipe_path(&current_sid().unwrap(), address).unwrap();
        let mut pipe = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&path)
            .unwrap();
        let report = format!(
            "{}\n",
            serde_json::json!({
                "app": "chemssh", "address": address, "pid": pid,
                "workspace_root": workspace, "auth_required": true, "connection_key": key
            })
        );
        let stop = format!("stop {key}\n");
        let handler = tokio::spawn(async move {
            pipe.connect().await.unwrap();
            pipe.write_all(report.as_bytes()).await.unwrap();
            // Wait for discovery to drop its stream before reusing this pipe instance.
            let mut request = String::new();
            let read = BufReader::new(&mut pipe).read_line(&mut request).await;
            assert!(matches!(read, Ok(0)) || read.is_err());
            pipe.disconnect().unwrap();
            pipe.connect().await.unwrap();
            pipe.write_all(report.as_bytes()).await.unwrap();
            BufReader::new(&mut pipe)
                .read_line(&mut request)
                .await
                .unwrap();
            assert_eq!(request, stop);
            pipe.write_all(b"stopping\n").await.unwrap();
            // Keep the instance alive until the client reads and closes the acknowledgement.
            let _ = timeout(Duration::from_millis(250), pipe.read_u8()).await;
        });

        let owned = fetch_local_control_identity("127.0.0.1", address.port())
            .await
            .unwrap();
        assert!(owned.auth_required);
        assert_eq!(owned.dial_address, address);
        assert_eq!(owned.workspace_root, workspace);
        stop_owned_local_instance(&owned).await.unwrap();
        handler.await.unwrap();
    }

    #[tokio::test]
    async fn rejects_pipe_report_whose_pid_or_address_does_not_match_the_connection() {
        for (wrong_pid, wrong_address) in [(true, false), (false, true)] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let pid = std::process::id();
            let path = pipe_path(&current_sid().unwrap(), address).unwrap();
            let mut pipe = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(&path)
                .unwrap();
            let report = format!(
                "{}\n",
                serde_json::json!({
                    "app": "chemssh",
                    "address": if wrong_address { SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), address.port()) } else { address },
                    "pid": if wrong_pid { pid ^ 1 } else { pid },
                    "workspace_root": std::env::temp_dir(),
                    "auth_required": true,
                    "connection_key": URL_SAFE_NO_PAD.encode([9; 32]),
                })
            );
            let handler = tokio::spawn(async move {
                pipe.connect().await.unwrap();
                pipe.write_all(report.as_bytes()).await.unwrap();
                let _ = timeout(Duration::from_millis(250), pipe.read_u8()).await;
            });
            assert!(fetch_local_control_identity("127.0.0.1", address.port())
                .await
                .is_none());
            handler.await.unwrap();
        }
    }
}
