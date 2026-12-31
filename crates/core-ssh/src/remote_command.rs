use core_config::{EnvPair, Profile, DEFAULT_START_COMMAND};
use regex::Regex;

/// Assembles the remote shell script executed over SSH.
/// Ordering invariant: `set -e` -> proxy exports -> `pre_start_commands` -> managed start command.
pub fn assemble_remote_command(profile: &Profile, proxy_env: &[EnvPair]) -> String {
    let mut out = String::new();
    out.push_str("set -e\n");
    // Keep bootstrap in portable sh, but choose the same shell for both the
    // detached process and the foreground check. The workload must run in one
    // shell so unexported variables, functions and shell options are retained.
    out.push_str(SELECT_WORKLOAD_SHELL);
    out.push_str("__chemssh_launcher_log=$(umask 077; mktemp \"${TMPDIR:-/tmp}/chemssh-launcher.XXXXXX\")\n");
    out.push_str(&detached_command(&remote_workload(
        profile, proxy_env, &effective_start_command(profile),
    )));
    out.push_str("__chemssh_launcher_pid=$!\n");
    out.push_str("printf 'ChemSSH detached pid=%s log=%s\\n' \"$__chemssh_launcher_pid\" \"$__chemssh_launcher_log\"\n");
    out.push_str("exit 0\n");
    out
}

pub fn assemble_kill_pid_command(pid: u32) -> String {
    let pid_val = shell_quote(&pid.to_string());
    [
        "set +e".to_string(),
        format!("__chemssh_launcher_pid={pid_val}"),
        "test \"$__chemssh_launcher_pid\" -gt 1 || exit 1".to_string(),
        "kill -TERM \"$__chemssh_launcher_pid\" 2>/dev/null || exit 1".to_string(),
        "i=0".to_string(),
        "while kill -0 \"$__chemssh_launcher_pid\" 2>/dev/null && [ \"$i\" -lt 5 ]; do".to_string(),
        "  i=$((i + 1))".to_string(),
        "  sleep 1".to_string(),
        "done".to_string(),
        "! kill -0 \"$__chemssh_launcher_pid\" 2>/dev/null".to_string(),
        String::new(),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_command_quotes_start_script_and_redirects_all_stdio() {
        let command =
            detached_command("source .venv/bin/activate\nchemssh --config 'custom config.yaml'");
        assert!(command.starts_with("nohup setsid \"$__chemssh_launcher_shell\" -c "));
        assert!(command.contains("</dev/null >\"$__chemssh_launcher_log\" 2>&1 &"));
        assert!(command.contains("'\"'\"'"));
        assert!(command.ends_with('\n'));
    }

    #[test]
    fn remote_start_and_check_share_workload_shell_and_setup() {
        let mut profile = Profile::remote_defaults();
        profile.pre_start_commands = "cd /opt/chemssh\nsource .venv/bin/activate".into();
        profile.start_command = "chemssh --config config.yaml".into();

        let command = assemble_remote_command(&profile, &[]);
        let detached = command.find("nohup setsid \"$__chemssh_launcher_shell\" -c ").unwrap();
        let private_log = command
            .find("$(umask 077; mktemp \"${TMPDIR:-/tmp}/chemssh-launcher.XXXXXX\")")
            .unwrap();
        assert!(private_log < detached);
        assert!(command.find("source .venv/bin/activate").unwrap() > detached);
        assert!(command.find("set -e\n").unwrap() < private_log);
        let check = assemble_check_port_command(&profile, &[]);
        for value in [&command, &check] {
            assert!(value.contains(SELECT_WORKLOAD_SHELL));
            assert!(value.contains("set -e\ncd /opt/chemssh\nsource .venv/bin/activate\nchemssh"));
        }
        assert!(!command.contains("trap "));
        assert!(command.contains("</dev/null >\"$__chemssh_launcher_log\" 2>&1 &"));
    }
}

pub fn assemble_check_port_command(profile: &Profile, proxy_env: &[EnvPair]) -> String {
    let mut script = remote_workload(profile, proxy_env, &effective_check_port_command(profile));
    script = format!("export CHEMSSH_LAUNCHER_TARGET={}\n{script}", shell_quote(&profile.remote_address()));
    format!("{SELECT_WORKLOAD_SHELL}exec \"$__chemssh_launcher_shell\" -c {}\n", shell_quote(&script))
}

const SELECT_WORKLOAD_SHELL: &str = "if command -v bash >/dev/null 2>&1; then __chemssh_launcher_shell=bash; else __chemssh_launcher_shell=sh; fi\n";

fn remote_workload(profile: &Profile, proxy_env: &[EnvPair], command: &str) -> String {
    let mut out = String::from("set -e\n");
    write_proxy_exports(&mut out, proxy_env);
    if !profile.pre_start_commands.trim().is_empty() {
        out.push_str(profile.pre_start_commands.trim_end_matches(['\r', '\n']));
        out.push('\n');
    }
    out.push_str(command.trim_end_matches(['\r', '\n']));
    out.push('\n');
    out
}

pub fn effective_check_port_command(profile: &Profile) -> String {
    let command = effective_start_command(profile);
    let mut lines: Vec<String> = command.split('\n').map(ToString::to_string).collect();
    if let Some(last) = lines.iter().rposition(|l| !l.trim().is_empty()) {
        if !has_flag(&lines[last], "check-port") {
            lines[last].push_str(" --check-port");
        }
    }
    lines.join("\n")
}

pub fn effective_start_command(profile: &Profile) -> String {
    let trimmed = profile.start_command.trim_end_matches(['\r', '\n']);
    let command = if trimmed.trim().is_empty() {
        DEFAULT_START_COMMAND
    } else {
        trimmed
    };
    append_start_command_address(command, &profile.remote_host, profile.remote_port)
}

pub fn effective_local_start_command(profile: &Profile) -> String {
    let trimmed = profile.start_command.trim_end_matches(['\r', '\n']);
    if trimmed.trim().is_empty() {
        return trimmed.to_string();
    }
    append_start_command_address(trimmed, &profile.local_host, profile.local_port)
}

pub fn assemble_local_command(profile: &Profile) -> String {
    let mut parts = Vec::new();
    if !profile.pre_start_commands.trim().is_empty() {
        parts.push(
            profile
                .pre_start_commands
                .trim_end_matches(['\r', '\n'])
                .to_string(),
        );
    }
    let start = effective_local_start_command(profile);
    if !start.trim().is_empty() {
        parts.push(start);
    }
    parts.join("\n").trim().to_string()
}

pub fn port_warning(profile: &Profile) -> Option<String> {
    if profile.remote_port == 0 || profile.start_command.is_empty() {
        return None;
    }
    let re = Regex::new(r"(?i)(--port[= ]+|:)(\d{2,5})").ok()?;
    for cap in re.captures_iter(&profile.start_command) {
        if let Some(m) = cap.get(2) {
            if let Ok(port) = m.as_str().parse::<u16>() {
                if port != profile.remote_port {
                    return Some(format!(
                        "start command appears to use port {} while profile remote port is {}",
                        m.as_str(),
                        profile.remote_port
                    ));
                }
            }
        }
    }
    None
}

pub fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    if value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b':' | b'-'))
    {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

/// Wraps a POSIX `sh` script with `/bin/sh -c <quoted>` so SSH `exec` succeeds
/// even when the remote login shell is non-POSIX (e.g. `fish`, `csh`, `tcsh`).
/// Scripts already wrapped with `sh -c` or `/bin/sh -c` are left unchanged.
pub fn wrap_posix_sh(script: &str) -> String {
    let trimmed = script.trim_start();
    if trimmed.starts_with("/bin/sh -c ")
        || trimmed.starts_with("sh -c ")
        || trimmed.starts_with("exec /bin/sh -c ")
        || trimmed.starts_with("exec sh -c ")
    {
        return script.to_string();
    }
    format!("/bin/sh -c {}", shell_quote(script))
}

fn append_start_command_address(command: &str, host: &str, port: u16) -> String {
    let mut lines: Vec<String> = command.split('\n').map(ToString::to_string).collect();
    let Some(last) = lines.iter().rposition(|l| !l.trim().is_empty()) else {
        return command.to_string();
    };
    if !has_flag(&lines[last], "host") {
        lines[last].push_str(" --host ");
        lines[last].push_str(&shell_quote(host));
    }
    if !has_flag(&lines[last], "port") {
        lines[last].push_str(" --port ");
        lines[last].push_str(&port.to_string());
    }
    lines.join("\n")
}

fn has_flag(command: &str, name: &str) -> bool {
    let pattern = format!(r"(^|\s)--{}($|\s|=)", regex::escape(name));
    Regex::new(&pattern)
        .map(|re| re.is_match(command))
        .unwrap_or(false)
}

fn write_proxy_exports(out: &mut String, proxy_env: &[EnvPair]) {
    for pair in proxy_env {
        out.push_str("export ");
        out.push_str(pair.key);
        out.push('=');
        out.push_str(&shell_quote(&pair.value));
        out.push('\n');
    }
}

fn detached_command(command: &str) -> String {
    let command = command.trim_end_matches(['\r', '\n']);
    format!(
        "nohup setsid \"$__chemssh_launcher_shell\" -c {} </dev/null >\"$__chemssh_launcher_log\" 2>&1 &\n",
        shell_quote(command)
    )
}
