use core_config::EnvPair;

use crate::manifest::{Action, ArchiveFile, BackendRuntime, Manifest};
use crate::options::{InstallDir, InstallerOptions};

/// Exit status of the install script when no download source worked.
/// The caller may then download locally and upload the archive over SFTP.
pub const EXIT_DOWNLOAD_FAILED: u32 = 20;

pub struct ScriptParams<'a> {
    pub dir: &'a InstallDir,
    pub action: Action,
    pub manifest: &'a Manifest,
    pub archive: &'a ArchiveFile,
    pub urls: &'a [String],
    /// Absolute remote path of an already uploaded archive.
    pub uploaded: Option<&'a str>,
    pub options: &'a InstallerOptions,
    pub pre_start: &'a str,
    pub proxy_env: &'a [EnvPair],
}

pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// `export` lines for the reverse-proxy environment, one per line.
pub fn proxy_exports(proxy_env: &[EnvPair]) -> String {
    let mut out = String::new();
    for pair in proxy_env {
        out.push_str(&format!("export {}={}\n", pair.key, shell_quote(&pair.value)));
    }
    out
}

/// Script that reports the state of the remote install directory.
pub fn build_probe_script(dir: &InstallDir) -> String {
    format!(
        r#"CS_DIR="{dir}"
echo "HOME_DIR=$HOME"
echo "UNAME_OS=$(uname -s)"
echo "UNAME_ARCH=$(uname -m)"
if [ -x "$CS_DIR/.venv/bin/python" ] \
   && "$CS_DIR/.venv/bin/python" -c 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)' >/dev/null 2>&1 \
   && "$CS_DIR/.venv/bin/python" -m pip --version >/dev/null 2>&1; then
  echo "VENV_OK=1"
else
  echo "VENV_OK=0"
fi
APP_RUNTIME=""
APP_VER=""
if [ -f "$CS_DIR/app/chemssh" ]; then
  APP_RUNTIME="rust"
  if [ -x "$CS_DIR/app/chemssh" ]; then
    RUST_VER_LINE=$("$CS_DIR/app/chemssh" --version 2>/dev/null | head -n 1 || true)
    APP_VER=$(printf '%s' "$RUST_VER_LINE" | awk '{{print $NF}}')
  fi
  if [ -n "$APP_VER" ]; then
    echo "RUST_OK=1"
  else
    echo "RUST_OK=0"
  fi
else
  echo "RUST_OK=0"
fi
if [ -z "$APP_RUNTIME" ] && [ -f "$CS_DIR/app/backend/app/__init__.py" ]; then
  APP_RUNTIME="python"
  APP_VER=$(sed -n 's/^[[:space:]]*__version__[[:space:]]*=[[:space:]]*["'\'']\([^"'\'']*\)["'\''].*/\1/p' "$CS_DIR/app/backend/app/__init__.py" 2>/dev/null | head -n 1)
fi
echo "APP_RUNTIME=$APP_RUNTIME"
echo "APP_VERSION=$APP_VER"
echo "__RECORD__"
cat "$CS_DIR/install.json" 2>/dev/null
echo
echo "__END__"
"#,
        dir = dir.shell_expr()
    )
}

/// The full install / update script. Ordering follows the launcher convention:
/// `set -e`, proxy exports, user pre-start commands, then the installer body.
pub fn build_install_script(p: &ScriptParams<'_>) -> String {
    let mut out = String::new();
    out.push_str("set -e\n");
    out.push_str(&proxy_exports(p.proxy_env));
    if !p.pre_start.trim().is_empty() {
        out.push_str(p.pre_start.trim_end_matches(['\r', '\n']));
        out.push('\n');
    }
    out.push_str(&format!("CS_DIR=\"{}\"\n", p.dir.shell_expr()));
    out.push_str(&format!("CS_ACTION={}\n", shell_quote(p.action.script_name())));
    out.push_str(&format!("CS_VERSION={}\n", shell_quote(&p.manifest.version)));
    out.push_str(&format!("CS_TAG={}\n", shell_quote(&p.manifest.tag)));
    out.push_str(&format!("CS_RUNTIME={}\n", shell_quote(p.manifest.runtime.as_str())));
    out.push_str(&format!("CS_FILE={}\n", shell_quote(&p.archive.name)));
    out.push_str(&format!("CS_SHA={}\n", shell_quote(&p.archive.sha256.to_ascii_lowercase())));
    out.push_str(&format!(
        "CS_FPRINT={}\n",
        shell_quote(&p.manifest.deps_fingerprint.to_ascii_lowercase())
    ));
    let deps_json = serde_json::to_string(&p.manifest.dependencies).unwrap_or_else(|_| "{}".into());
    out.push_str(&format!("CS_DEPS_JSON={}\n", shell_quote(&deps_json)));
    out.push_str(&format!("CS_PYTHON={}\n", shell_quote(p.options.python())));
    out.push_str(&format!("CS_PIP_INDEX={}\n", shell_quote(p.options.pip_index())));
    out.push_str(&format!("CS_UPLOADED={}\n", shell_quote(p.uploaded.unwrap_or(""))));
    out.push_str(&format!("CS_URLS={}\n", shell_quote(&p.urls.join("\n"))));
    out.push_str(&format!("CS_EXIT_DOWNLOAD={EXIT_DOWNLOAD_FAILED}\n"));
    match p.manifest.runtime {
        BackendRuntime::Rust => {
            out.push_str(RUST_INSTALL_BODY);
            out.push_str(RUST_CONFIG_MERGE_SHELL_HEAD);
            out.push_str(CONFIG_MERGE_PY);
            out.push_str(RUST_CONFIG_MERGE_SHELL_TAIL);
        }
        BackendRuntime::Python => {
            out.push_str(INSTALL_BODY);
            out.push_str(CONFIG_MERGE_SHELL_HEAD);
            out.push_str(CONFIG_MERGE_PY);
            out.push_str(CONFIG_MERGE_SHELL_TAIL);
        }
    }
    out
}

pub(crate) const CONFIG_MERGE_PY: &str = r#"import os, re, shutil, sys, yaml

def find_missing(user_obj, tpl_obj, prefix=()):
    out = []
    for k, v in tpl_obj.items():
        if k not in user_obj:
            out.append((prefix + (k,), v))
        elif isinstance(user_obj[k], dict) and isinstance(v, dict):
            out.extend(find_missing(user_obj[k], v, prefix + (k,)))
    return out

def key_re(key):
    return re.compile(r'^([ \t]*)' + re.escape(str(key)) + r'\s*:(.*)$')

def find_block(lines, path):
    start, end, min_indent = 0, len(lines), -1
    block_indent = 0
    for depth, key in enumerate(path):
        pat = key_re(key)
        found = None
        for i in range(start, end):
            line = lines[i]
            stripped = line.strip()
            if not stripped or stripped.startswith('#'):
                continue
            indent = len(line) - len(line.lstrip(' '))
            if depth > 0 and indent <= min_indent:
                break
            m = pat.match(line)
            if m and (depth == 0 and indent == 0 or depth > 0 and indent > min_indent):
                found = (i, indent)
                break
        if found is None:
            return None
        idx, indent = found
        # Find end of this key's block
        j = idx + 1
        while j < end:
            s = lines[j].strip()
            if s and not s.startswith('#'):
                ind = len(lines[j]) - len(lines[j].lstrip(' '))
                if ind <= indent:
                    break
            j += 1
        start, end, min_indent, block_indent = idx + 1, j, indent, indent
    return (start, end, block_indent)

def extract_tpl_snippet(tpl_lines, path, target_indent):
    blk = find_block(tpl_lines, path)
    if blk is None:
        return None
    body_start, body_end, orig_indent = blk
    key_idx = body_start - 1
    while body_end > body_start and not tpl_lines[body_end - 1].strip():
        body_end -= 1
    raw = tpl_lines[key_idx:body_end]
    delta = target_indent - orig_indent
    adjusted = []
    for line in raw:
        if not line.strip():
            adjusted.append('\n')
        elif delta >= 0:
            adjusted.append((' ' * delta) + line)
        else:
            cut = min(-delta, len(line) - len(line.lstrip(' ')))
            adjusted.append(line[cut:])
    return adjusted

def format_snippet(key, value, target_indent):
    dumped = yaml.safe_dump({key: value}, sort_keys=False, allow_unicode=True)
    pad = ' ' * target_indent
    return [pad + l for l in dumped.splitlines(True)]

def try_line_merge(user_text, tpl_text, missing):
    lines = user_text.splitlines(True)
    if lines and not lines[-1].endswith('\n'):
        lines[-1] += '\n'
    tpl_lines = tpl_text.splitlines(True)
    for path, value in missing:
        parent, key = path[:-1], path[-1]
        if not parent:
            snippet = extract_tpl_snippet(tpl_lines, path, 0) or format_snippet(key, value, 0)
            if lines and lines[-1].strip():
                lines.append('\n')
            lines.extend(snippet)
        else:
            blk = find_block(lines, parent)
            if blk is None:
                return None
            b_start, b_end, p_indent = blk
            child_indent = p_indent + 2
            for k in range(b_start, b_end):
                s = lines[k].strip()
                if s and not s.startswith('#'):
                    child_indent = len(lines[k]) - len(lines[k].lstrip(' '))
                    break
            insert_at = b_end
            while insert_at > b_start and not lines[insert_at - 1].strip():
                insert_at -= 1
            snippet = extract_tpl_snippet(tpl_lines, path, child_indent) or format_snippet(key, value, child_indent)
            lines[insert_at:insert_at] = snippet
    return ''.join(lines)

def deep_fill(user_obj, tpl_obj):
    for k, v in tpl_obj.items():
        if k not in user_obj:
            user_obj[k] = v
        elif isinstance(user_obj[k], dict) and isinstance(v, dict):
            deep_fill(user_obj[k], v)

def main():
    user_path, tpl_path = sys.argv[1], sys.argv[2]
    with open(user_path, 'r', encoding='utf-8') as f:
        user_text = f.read()
    with open(tpl_path, 'r', encoding='utf-8') as f:
        tpl_text = f.read()
    user_data = yaml.safe_load(user_text)
    tpl_data = yaml.safe_load(tpl_text)
    if not isinstance(user_data, dict) or not isinstance(tpl_data, dict):
        return 0
    missing = find_missing(user_data, tpl_data)
    if not missing:
        return 0
    merged_text = try_line_merge(user_text, tpl_text, missing)
    valid = False
    if merged_text is not None:
        try:
            check = yaml.safe_load(merged_text)
            if isinstance(check, dict) and not find_missing(check, tpl_data):
                valid = True
        except Exception:
            valid = False
    if not valid:
        deep_fill(user_data, tpl_data)
        merged_text = yaml.safe_dump(user_data, sort_keys=False, allow_unicode=True)
    shutil.copy2(user_path, user_path + '.bak')
    tmp_path = user_path + '.tmp'
    with open(tmp_path, 'w', encoding='utf-8') as f:
        f.write(merged_text)
    os.replace(tmp_path, user_path)
    print(', '.join('.'.join(str(p) for p in path) for path, _ in missing))
    return 0

if __name__ == '__main__':
    sys.exit(main())
"#;

const CONFIG_MERGE_SHELL_HEAD: &str = r#"
if [ "$CREATED_CONFIG" != 1 ] && [ -f "$CS_DIR/config.yaml" ] && [ -f "$NEW/config.yaml" ] && [ -x "$VPY" ]; then
  ADDED=$("$VPY" - "$CS_DIR/config.yaml" "$NEW/config.yaml" <<'__CHEMSSH_MERGE_PY__'
"#;

const CONFIG_MERGE_SHELL_TAIL: &str = r#"__CHEMSSH_MERGE_PY__
  ) || {
    ADDED=""
    say "config.yaml smart merge skipped; keeping existing config"
  }
  if [ -n "$ADDED" ]; then
    say "config.yaml: added new defaults: $ADDED"
  fi
fi

VER=$(cd "$APP" && "$VPY" -c 'import backend.app as a; print(a.__version__)')
[ "$VER" = "$CS_VERSION" ] || die "installed version $VER does not match $CS_VERSION"

printf '{"version":"%s","tag":"%s","runtime":"%s","deps_fingerprint":"%s","installed_at":"%s"}\n' \
  "$CS_VERSION" "$CS_TAG" "$CS_RUNTIME" "$CS_FPRINT" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" > "$CS_DIR/install.json.tmp"
mv "$CS_DIR/install.json.tmp" "$CS_DIR/install.json"
say "ChemSSH $CS_VERSION is ready"
"#;

const RUST_INSTALL_BODY: &str = r#"
say() { printf '[installer] %s\n' "$*"; }
die() { printf '[installer] ERROR: %s\n' "$*" >&2; exit 1; }

APP="$CS_DIR/app"
STAGE="$CS_DIR/.staging"
BK="$CS_DIR/.backup"
UPLOAD_DIR="$CS_DIR/.upload"
SWAPPED=0

restore_app() {
  if [ "$SWAPPED" = 1 ] && [ -d "$BK" ]; then
    say "restoring previous files"
    for f in "$BK"/* "$BK"/.[!.]*; do
      [ -e "$f" ] || [ -L "$f" ] || continue
      n=$(basename "$f")
      if [ "$n" = "plugins" ] && [ -d "$f" ]; then
        mkdir -p "$APP/plugins"
        for pf in "$f"/* "$f"/.[!.]*; do
          [ -e "$pf" ] || [ -L "$pf" ] || continue
          pn=$(basename "$pf")
          rm -rf "$APP/plugins/$pn"
          mv "$pf" "$APP/plugins/$pn"
        done
      else
        rm -rf "$APP/$n"
        mv "$f" "$APP/$n"
      fi
    done
  fi
}

cleanup() {
  rc=$?
  set +e
  if [ "$rc" -ne 0 ]; then
    restore_app
  fi
  rm -rf "$BK" "$STAGE" "$UPLOAD_DIR"
  exit "$rc"
}
trap cleanup EXIT

command -v tar >/dev/null 2>&1 || die "tar is required on the server"
mkdir -p "$CS_DIR"

rm -rf "$STAGE" "$BK"
mkdir -p "$STAGE" "$BK"
ARCHIVE="$STAGE/$CS_FILE"

if [ -n "$CS_UPLOADED" ]; then
  [ -f "$CS_UPLOADED" ] || die "uploaded archive is missing"
  say "using uploaded archive"
  cp "$CS_UPLOADED" "$ARCHIVE"
else
  ok=0
  for url in $CS_URLS; do
    say "downloading $url"
    if command -v curl >/dev/null 2>&1; then
      if curl -fsSL --connect-timeout 10 --max-time 600 -o "$ARCHIVE" "$url"; then ok=1; fi
    elif command -v wget >/dev/null 2>&1; then
      if wget -q --timeout=15 -O "$ARCHIVE" "$url"; then ok=1; fi
    else
      printf '[installer] curl or wget is required on the server\n' >&2
      exit "$CS_EXIT_DOWNLOAD"
    fi
    if [ "$ok" = 1 ]; then break; fi
    say "download failed, trying next source"
  done
  if [ "$ok" != 1 ]; then
    printf '[installer] all download sources failed\n' >&2
    exit "$CS_EXIT_DOWNLOAD"
  fi
fi

if command -v sha256sum >/dev/null 2>&1; then
  GOT=$(sha256sum "$ARCHIVE" | awk '{print $1}')
elif command -v shasum >/dev/null 2>&1; then
  GOT=$(shasum -a 256 "$ARCHIVE" | awk '{print $1}')
elif command -v openssl >/dev/null 2>&1; then
  GOT=$(openssl dgst -sha256 "$ARCHIVE" | awk '{print $NF}')
else
  die "no sha256 tool (sha256sum, shasum or openssl) available"
fi
GOT=$(printf '%s' "$GOT" | tr 'A-F' 'a-f')
[ "$GOT" = "$CS_SHA" ] || die "sha256 mismatch for $CS_FILE; refusing to install"
say "checksum verified"

tar -xzf "$ARCHIVE" -C "$STAGE"
NEW="$STAGE/chemssh-$CS_VERSION"
[ -f "$NEW/chemssh" ] || die "unexpected Rust archive layout (missing chemssh binary)"
chmod +x "$NEW/chemssh"
VER_LINE=$("$NEW/chemssh" --version 2>/dev/null | head -n 1 || true)
BIN_VER=$(printf '%s' "$VER_LINE" | awk '{print $NF}')
[ -n "$BIN_VER" ] || die "downloaded chemssh binary cannot run on this server (check CPU architecture or glibc)"
[ "$BIN_VER" = "$CS_VERSION" ] || die "archive binary version $BIN_VER does not match $CS_VERSION"

say "replacing application files (Rust binary)"
mkdir -p "$APP"
SWAPPED=1
for item in chemssh frontend docs README.md README.zh-CN.md LICENSE; do
  [ -e "$NEW/$item" ] || continue
  if [ -e "$APP/$item" ]; then mv "$APP/$item" "$BK/$item"; fi
  mv "$NEW/$item" "$APP/$item"
done
if [ -d "$NEW/plugins" ]; then
  mkdir -p "$APP/plugins" "$BK/plugins"
  for pentry in "$NEW/plugins"/*; do
    [ -e "$pentry" ] || continue
    pname=$(basename "$pentry")
    if [ -e "$APP/plugins/$pname" ]; then
      mv "$APP/plugins/$pname" "$BK/plugins/$pname"
    fi
    mv "$pentry" "$APP/plugins/$pname"
    if [ -f "$BK/plugins/$pname/.chemssh-plugin-state.json" ] && [ -d "$APP/plugins/$pname" ]; then
      cp "$BK/plugins/$pname/.chemssh-plugin-state.json" "$APP/plugins/$pname/.chemssh-plugin-state.json"
    fi
  done
fi
CREATED_CONFIG=0
if [ ! -f "$CS_DIR/config.yaml" ] && [ -f "$NEW/config.yaml" ]; then
  cp "$NEW/config.yaml" "$CS_DIR/config.yaml"
  CREATED_CONFIG=1
  say "created default config.yaml"
fi
"#;

const RUST_CONFIG_MERGE_SHELL_HEAD: &str = r#"
MERGE_PY=""
for cand in "$CS_DIR/.venv/bin/python" python3 python; do
  if command -v "$cand" >/dev/null 2>&1 || [ -x "$cand" ]; then
    if "$cand" -c 'import yaml' >/dev/null 2>&1; then
      MERGE_PY="$cand"
      break
    fi
  fi
done
if [ "$CREATED_CONFIG" != 1 ] && [ -f "$CS_DIR/config.yaml" ] && [ -f "$NEW/config.yaml" ]; then
  if [ -n "$MERGE_PY" ]; then
    ADDED=$("$MERGE_PY" - "$CS_DIR/config.yaml" "$NEW/config.yaml" <<'__CHEMSSH_MERGE_PY__'
"#;

const RUST_CONFIG_MERGE_SHELL_TAIL: &str = r#"__CHEMSSH_MERGE_PY__
    ) || {
      ADDED=""
      say "config.yaml smart merge skipped; keeping existing config"
    }
    if [ -n "$ADDED" ]; then
      say "config.yaml: added new defaults: $ADDED"
    fi
  else
    say "config.yaml smart merge skipped (python with PyYAML unavailable); keeping existing config"
  fi
fi

VER=$("$APP/chemssh" --version 2>/dev/null | head -n 1 | awk '{print $NF}')
[ "$VER" = "$CS_VERSION" ] || die "installed version $VER does not match $CS_VERSION"

DEPS_JSON="$CS_DEPS_JSON"
[ -n "$DEPS_JSON" ] || DEPS_JSON='{}'
printf '{"version":"%s","tag":"%s","runtime":"rust","deps_fingerprint":"%s","dependencies":%s,"installed_at":"%s"}\n' \
  "$CS_VERSION" "$CS_TAG" "$CS_FPRINT" "$DEPS_JSON" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" > "$CS_DIR/install.json.tmp"
mv "$CS_DIR/install.json.tmp" "$CS_DIR/install.json"
say "ChemSSH $CS_VERSION (Rust) is ready"
"#;

const INSTALL_BODY: &str = r#"
say() { printf '[installer] %s\n' "$*"; }
die() { printf '[installer] ERROR: %s\n' "$*" >&2; exit 1; }

APP="$CS_DIR/app"
STAGE="$CS_DIR/.staging"
BK="$CS_DIR/.backup"
UPLOAD_DIR="$CS_DIR/.upload"
VPY="$CS_DIR/.venv/bin/python"
SWAPPED=0
VENV_NEW=0
FREEZE=""

restore_app() {
  if [ "$SWAPPED" = 1 ] && [ -d "$BK" ]; then
    say "restoring previous files"
    for f in "$BK"/* "$BK"/.[!.]*; do
      [ -e "$f" ] || [ -L "$f" ] || continue
      n=$(basename "$f")
      if [ "$n" = "plugins" ] && [ -d "$f" ]; then
        mkdir -p "$APP/plugins"
        for pf in "$f"/* "$f"/.[!.]*; do
          [ -e "$pf" ] || [ -L "$pf" ] || continue
          pn=$(basename "$pf")
          rm -rf "$APP/plugins/$pn"
          mv "$pf" "$APP/plugins/$pn"
        done
      else
        rm -rf "$APP/$n"
        mv "$f" "$APP/$n"
      fi
    done
  fi
}

cleanup() {
  rc=$?
  set +e
  if [ "$rc" -ne 0 ]; then
    restore_app
    if [ "$VENV_NEW" = 1 ]; then
      rm -rf "$CS_DIR/.venv"
    elif [ -n "$FREEZE" ] && [ -s "$FREEZE" ] && [ "$CS_ACTION" = "update_full" ]; then
      say "restoring previous Python packages"
      if [ -n "$CS_PIP_INDEX" ]; then
        "$VPY" -m pip install -q -i "$CS_PIP_INDEX" -r "$FREEZE" >/dev/null 2>&1 || say "could not restore packages; run repair"
      else
        "$VPY" -m pip install -q -r "$FREEZE" >/dev/null 2>&1 || say "could not restore packages; run repair"
      fi
    fi
  fi
  rm -rf "$BK" "$STAGE" "$UPLOAD_DIR"
  [ -z "$FREEZE" ] || rm -f "$FREEZE"
  exit "$rc"
}
trap cleanup EXIT

command -v tar >/dev/null 2>&1 || die "tar is required on the server"
mkdir -p "$CS_DIR"
case "$CS_ACTION" in
  update_fast|update_full)
    [ -x "$VPY" ] || die "virtualenv missing; run repair"
    ;;
esac

PY=""
REUSE_VENV=0
if [ "$CS_ACTION" = install ] && [ -e "$CS_DIR/.venv" ]; then
  [ -x "$VPY" ] || die "existing .venv is incomplete; run repair to recreate it"
  "$VPY" -c 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)' >/dev/null 2>&1 \
    || die "existing .venv requires Python 3.10+; run repair to recreate it"
  if ! "$VPY" -m pip --version >/dev/null 2>&1; then
    say "pip is missing from the existing virtualenv; trying ensurepip"
    "$VPY" -m ensurepip --upgrade >/dev/null 2>&1 \
      || die "existing .venv has no pip and ensurepip is unavailable; recreate it with pip seeded or run repair"
    "$VPY" -m pip --version >/dev/null 2>&1 \
      || die "could not initialize pip in existing .venv; run repair"
  fi
  REUSE_VENV=1
  say "reusing existing virtualenv: $CS_DIR/.venv"
fi

if [ "$CS_ACTION" = repair ] || { [ "$CS_ACTION" = install ] && [ "$REUSE_VENV" != 1 ]; }; then NEED_PY=1; else NEED_PY=0; fi
if [ "$NEED_PY" = 1 ]; then
  if [ -n "$CS_PYTHON" ]; then
    cands="$CS_PYTHON"
  else
    cands="python3.12 python3.11 python3.10 python3 python"
  fi
  for c in $cands; do
    p=$(command -v "$c" 2>/dev/null || true)
    [ -n "$p" ] || continue
    if [ -z "$CS_PYTHON" ] && [ -n "${VIRTUAL_ENV:-}" ]; then
      case "$p" in
        "$VIRTUAL_ENV"/*) continue ;;
      esac
    fi
    if "$p" -c 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)' >/dev/null 2>&1; then
      PY="$p"
      break
    fi
  done
  [ -n "$PY" ] || die "Python 3.10+ not found (set a python path in the installer settings)"
  "$PY" -c 'import venv, ensurepip' >/dev/null 2>&1 || die "python venv/ensurepip module is missing for $PY"
  say "using python: $PY"
fi

rm -rf "$STAGE" "$BK"
mkdir -p "$STAGE" "$BK"
ARCHIVE="$STAGE/$CS_FILE"

if [ -n "$CS_UPLOADED" ]; then
  [ -f "$CS_UPLOADED" ] || die "uploaded archive is missing"
  say "using uploaded archive"
  cp "$CS_UPLOADED" "$ARCHIVE"
else
  ok=0
  for url in $CS_URLS; do
    say "downloading $url"
    if command -v curl >/dev/null 2>&1; then
      if curl -fsSL --connect-timeout 10 --max-time 600 -o "$ARCHIVE" "$url"; then ok=1; fi
    elif command -v wget >/dev/null 2>&1; then
      if wget -q --timeout=15 -O "$ARCHIVE" "$url"; then ok=1; fi
    else
      printf '[installer] curl or wget is required on the server\n' >&2
      exit "$CS_EXIT_DOWNLOAD"
    fi
    if [ "$ok" = 1 ]; then break; fi
    say "download failed, trying next source"
  done
  if [ "$ok" != 1 ]; then
    printf '[installer] all download sources failed\n' >&2
    exit "$CS_EXIT_DOWNLOAD"
  fi
fi

if command -v sha256sum >/dev/null 2>&1; then
  GOT=$(sha256sum "$ARCHIVE" | awk '{print $1}')
elif command -v shasum >/dev/null 2>&1; then
  GOT=$(shasum -a 256 "$ARCHIVE" | awk '{print $1}')
elif command -v openssl >/dev/null 2>&1; then
  GOT=$(openssl dgst -sha256 "$ARCHIVE" | awk '{print $NF}')
else
  die "no sha256 tool (sha256sum, shasum or openssl) available"
fi
GOT=$(printf '%s' "$GOT" | tr 'A-F' 'a-f')
[ "$GOT" = "$CS_SHA" ] || die "sha256 mismatch for $CS_FILE; refusing to install"
say "checksum verified"

tar -xzf "$ARCHIVE" -C "$STAGE"
NEW="$STAGE/chemssh-$CS_VERSION"
[ -f "$NEW/backend/app/__init__.py" ] || die "unexpected archive layout"
grep -Fq "__version__ = \"$CS_VERSION\"" "$NEW/backend/app/__init__.py" || die "archive version does not match $CS_VERSION"

if [ "$CS_ACTION" = update_full ]; then
  FREEZE="$CS_DIR/.freeze.txt"
  "$VPY" -m pip freeze > "$FREEZE" 2>/dev/null || rm -f "$FREEZE"
fi

say "replacing application files"
mkdir -p "$APP"
SWAPPED=1
if [ -e "$APP/chemssh" ] || [ -L "$APP/chemssh" ]; then
  mv "$APP/chemssh" "$BK/chemssh"
fi
for item in backend frontend docs pyproject.toml README.md README.zh-CN.md constraints-oldlinux.txt LICENSE; do
  [ -e "$NEW/$item" ] || continue
  if [ -e "$APP/$item" ]; then mv "$APP/$item" "$BK/$item"; fi
  mv "$NEW/$item" "$APP/$item"
done
if [ -d "$NEW/plugins" ]; then
  mkdir -p "$APP/plugins" "$BK/plugins"
  for pentry in "$NEW/plugins"/*; do
    [ -e "$pentry" ] || continue
    pname=$(basename "$pentry")
    if [ -e "$APP/plugins/$pname" ]; then
      mv "$APP/plugins/$pname" "$BK/plugins/$pname"
    fi
    mv "$pentry" "$APP/plugins/$pname"
    if [ -f "$BK/plugins/$pname/.chemssh-plugin-state.json" ] && [ -d "$APP/plugins/$pname" ]; then
      cp "$BK/plugins/$pname/.chemssh-plugin-state.json" "$APP/plugins/$pname/.chemssh-plugin-state.json"
    fi
  done
fi
CREATED_CONFIG=0
if [ ! -f "$CS_DIR/config.yaml" ] && [ -f "$NEW/config.yaml" ]; then
  cp "$NEW/config.yaml" "$CS_DIR/config.yaml"
  CREATED_CONFIG=1
  say "created default config.yaml"
fi

case "$CS_ACTION" in
  install)
    if [ "$REUSE_VENV" != 1 ]; then
      say "creating virtualenv"
      "$PY" -m venv "$CS_DIR/.venv"
      VENV_NEW=1
    fi
    ;;
  repair)
    rm -rf "$CS_DIR/.venv"
    say "creating virtualenv"
    "$PY" -m venv "$CS_DIR/.venv"
    VENV_NEW=1
    ;;
esac

OFFICIAL_PYPI="https://pypi.org/simple"
PIP_CONSTRAINTS=""

is_official_pypi() {
  case "${1%/}" in
    ""|"https://pypi.org/simple"|"https://pypi.python.org/simple") return 0 ;;
    *) return 1 ;;
  esac
}

pip_install_with_fallback() {
  if [ -n "$PIP_CONSTRAINTS" ]; then
    set -- -c "$PIP_CONSTRAINTS" "$@"
  fi
  if [ -n "$CS_PIP_INDEX" ]; then
    if (cd "$APP" && "$VPY" -m pip install -i "$CS_PIP_INDEX" "$@"); then
      return 0
    fi
    if ! is_official_pypi "$CS_PIP_INDEX"; then
      say "mirror install failed, retrying with official PyPI ($OFFICIAL_PYPI)"
      if (cd "$APP" && "$VPY" -m pip install -i "$CS_PIP_INDEX" --extra-index-url "$OFFICIAL_PYPI" "$@"); then
        return 0
      fi
      (cd "$APP" && "$VPY" -m pip install -i "$OFFICIAL_PYPI" "$@")
      return $?
    fi
    return 1
  else
    (cd "$APP" && "$VPY" -m pip install "$@")
  fi
}

case "$CS_ACTION" in
  install|repair|update_full)
    PYOK=$("$VPY" -c 'import sys; print(1 if sys.version_info < (3, 13) else 0)' 2>/dev/null || echo 0)
    GLIBC=$(ldd --version 2>&1 | head -n 1 | sed -n 's/.* \([0-9][0-9]*\.[0-9][0-9]*\)$/\1/p')
    if [ "$PYOK" = 1 ] && [ -n "$GLIBC" ] && [ -f "$APP/constraints-oldlinux.txt" ] \
       && awk -v v="$GLIBC" 'BEGIN{split(v,a,"."); exit !(a[1]+0 < 2 || (a[1]+0 == 2 && a[2]+0 < 28))}'; then
      say "old glibc $GLIBC detected, using constraints-oldlinux.txt"
      PIP_CONSTRAINTS="$APP/constraints-oldlinux.txt"
    fi
    say "installing Python dependencies (this can take a few minutes)"
    if [ -n "$CS_PIP_INDEX" ]; then
      "$VPY" -m pip install --upgrade pip -i "$CS_PIP_INDEX" >/dev/null 2>&1 || say "pip upgrade skipped"
    else
      "$VPY" -m pip install --upgrade pip >/dev/null 2>&1 || say "pip upgrade skipped"
    fi
    pip_install_with_fallback -e .
    [ -e "$CS_DIR/.venv/bin/chemssh" ] || die "chemssh entry point was not installed"
    say "trying optional flashtraj package"
    if pip_install_with_fallback --only-binary flashtraj "flashtraj>=0.1.0"; then
      say "optional flashtraj installed"
    else
      say "optional flashtraj skipped (unsupported or unavailable on this system)"
    fi
    ;;
  update_fast)
    if ! "$VPY" -c 'import flashtraj' >/dev/null 2>&1; then
      say "trying optional flashtraj package"
      if pip_install_with_fallback --only-binary flashtraj "flashtraj>=0.1.0"; then
        say "optional flashtraj installed"
      else
        say "optional flashtraj skipped (unsupported or unavailable on this system)"
      fi
    fi
    ;;
esac
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{ArchiveFile, Manifest};

    fn fixture() -> (Manifest, InstallerOptions, InstallDir) {
        let m = Manifest {
            version: "0.3.11".into(),
            tag: "v0.3.11".into(),
            runtime: BackendRuntime::Python,
            deps_fingerprint: "a".repeat(64),
            dependencies: std::collections::BTreeMap::new(),
            files: vec![ArchiveFile { name: "chemssh-0.3.11.tar.gz".into(), sha256: "b".repeat(64), target: String::new(), os: String::new(), arch: String::new() }],
        };
        (m, InstallerOptions::default(), InstallDir::parse("~/.chemssh").unwrap())
    }

    fn rust_fixture() -> (Manifest, InstallerOptions, InstallDir) {
        let m = Manifest {
            version: "0.4.0".into(),
            tag: "v0.4.0".into(),
            runtime: BackendRuntime::Rust,
            deps_fingerprint: "rust-binary".into(),
            dependencies: std::collections::BTreeMap::from([("strucio".into(), "0.1.1".into())]),
            files: vec![ArchiveFile { name: "chemssh-0.4.0.tar.gz".into(), sha256: "b".repeat(64), target: String::new(), os: String::new(), arch: String::new() }],
        };
        (m, InstallerOptions::default(), InstallDir::parse("~/.chemssh").unwrap())
    }

    fn script(action: Action, pre: &str, env: &[EnvPair]) -> String {
        let (m, o, d) = fixture();
        let urls = vec!["https://example.com/a.tar.gz".to_string()];
        build_install_script(&ScriptParams {
            dir: &d,
            action,
            manifest: &m,
            archive: m.archive().unwrap(),
            urls: &urls,
            uploaded: None,
            options: &o,
            pre_start: pre,
            proxy_env: env,
        })
    }

    #[test]
    fn proxy_exports_follow_set_e_and_precede_pre_start() {
        let env = vec![EnvPair { key: "http_proxy", value: "http://127.0.0.1:40000".into() }];
        let s = script(Action::Install, "module load python\nconda activate base", &env);
        let set_e = s.find("set -e\n").unwrap();
        let proxy = s.find("export http_proxy='http://127.0.0.1:40000'").unwrap();
        let pre = s.find("module load python\nconda activate base\n").unwrap();
        let body = s.find("CS_DIR=").unwrap();
        assert!(set_e < proxy && proxy < pre && pre < body);
    }

    #[test]
    fn no_proxy_exports_when_not_enabled() {
        let s = script(Action::UpdateFast, "", &[]);
        assert!(!s.contains("export http_proxy"));
        assert!(s.contains("CS_ACTION='update_fast'"));
    }

    #[test]
    fn values_are_quoted_and_config_is_never_overwritten() {
        let s = script(Action::UpdateFull, "", &[]);
        assert!(s.contains(&format!("CS_SHA='{}'", "b".repeat(64))));
        assert!(s.contains("CS_DIR=\"$HOME/.chemssh\""));
        // config.yaml is only created when missing
        assert!(s.contains("[ ! -f \"$CS_DIR/config.yaml\" ]"));
        // a repair always recreates the virtualenv
        assert!(s.contains("repair)\n    rm -rf \"$CS_DIR/.venv\""));
    }

    #[test]
    fn install_reuses_a_valid_existing_venv_but_repair_recreates_it() {
        let install = script(Action::Install, "", &[]);
        let reuse = install.find("reusing existing virtualenv").unwrap();
        let python_search = install.find("Python 3.10+ not found").unwrap();
        let install_branch = install.find("if [ \"$REUSE_VENV\" != 1 ]; then").unwrap();
        assert!(reuse < python_search, "existing venv is checked before global Python discovery");
        assert!(python_search < install_branch);
        assert!(install.contains("existing .venv is incomplete; run repair to recreate it"));
        assert!(install.contains("existing .venv has no pip"));

        let repair = script(Action::Repair, "", &[]);
        assert!(repair.contains("CS_ACTION='repair'"));
        assert!(repair.contains("repair)\n    rm -rf \"$CS_DIR/.venv\""));
    }

    #[test]
    fn quote_escapes_single_quotes() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn body_is_valid_posix_shell() {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let s = script(Action::Install, "", &[]);
        assert!(s.contains("--only-binary flashtraj \"flashtraj>=0.1.0\""));
        assert!(s.contains("optional flashtraj skipped"));
        assert!(s.contains("pip_install_with_fallback"));
        assert!(s.contains("https://pypi.org/simple"));
        assert!(s.contains("--extra-index-url"));
        if let Ok(mut child) = Command::new("sh")
            .arg("-n")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(s.as_bytes()).unwrap();
            }
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        }
    }

    #[test]
    fn rust_install_script_persists_dependencies_in_install_json() {
        let (m, o, d) = rust_fixture();
        let urls = vec!["https://example.com/chemssh-0.4.0.tar.gz".to_string()];
        let s = build_install_script(&ScriptParams {
            dir: &d,
            action: Action::UpdateFull,
            manifest: &m,
            archive: m.archive().unwrap(),
            urls: &urls,
            uploaded: None,
            options: &o,
            pre_start: "",
            proxy_env: &[],
        });
        assert!(s.contains(r#"CS_DEPS_JSON='{"strucio":"0.1.1"}'"#), "{s}");
        assert!(s.contains(r#""dependencies":%s"#), "{s}");
    }

    #[test]
    fn probe_reads_install_json() {
        let d = InstallDir::parse("~/.chemssh").unwrap();
        let s = build_probe_script(&d);
        assert!(s.contains("$CS_DIR/install.json"));
        assert!(s.contains("$CS_DIR/app/chemssh"));
        assert!(s.contains("RUST_OK="));
        assert!(s.contains("APP_RUNTIME="));
        assert!(s.contains("sys.version_info >= (3, 10)"));
        assert!(s.contains("-m pip --version"));
        assert!(s.contains("__RECORD__") && s.contains("__END__"));
    }

    #[test]
    fn rust_install_script_is_valid_posix_and_skips_python_venv() {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let (m, o, d) = rust_fixture();
        let urls = vec!["https://example.com/chemssh-0.4.0.tar.gz".to_string()];
        let env = vec![EnvPair { key: "http_proxy", value: "http://127.0.0.1:40000".into() }];
        let s = build_install_script(&ScriptParams {
            dir: &d,
            action: Action::UpdateFull,
            manifest: &m,
            archive: m.archive().unwrap(),
            urls: &urls,
            uploaded: None,
            options: &o,
            pre_start: "",
            proxy_env: &env,
        });
        let set_e = s.find("set -e\n").unwrap();
        let proxy = s.find("export http_proxy='http://127.0.0.1:40000'").unwrap();
        let body = s.find("CS_DIR=").unwrap();
        assert!(set_e < proxy && proxy < body);
        assert!(s.contains("CS_RUNTIME='rust'"));
        assert!(s.contains("\"$NEW/chemssh\" --version"));
        assert!(s.contains("\"runtime\":\"rust\""));
        assert!(!s.contains("pip install"));
        assert!(!s.contains("flashtraj"));
        assert!(!s.contains("backend/app/__init__.py"));
        if let Ok(mut child) = Command::new("sh")
            .arg("-n")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(s.as_bytes()).unwrap();
            }
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        }
    }

    #[test]
    fn python_install_moves_rust_binary_into_backup_for_clean_switch() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let s = script(Action::UpdateFull, "", &[]);
        assert!(s.contains("if [ -e \"$APP/chemssh\" ] || [ -L \"$APP/chemssh\" ]; then"));
        assert!(s.contains("mv \"$APP/chemssh\" \"$BK/chemssh\""));
        assert!(s.contains("[ -e \"$f\" ] || [ -L \"$f\" ] || continue"));
        assert!(s.contains("[ -e \"$pf\" ] || [ -L \"$pf\" ] || continue"));
        assert!(s.contains("CS_RUNTIME='python'"));
        assert!(s.contains("\"runtime\":\"%s\""));
        assert!(s.contains("\"$CS_RUNTIME\""));
        if let Ok(mut child) = Command::new("sh")
            .arg("-n")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(s.as_bytes()).unwrap();
            }
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        }
    }

    fn python_with_yaml() -> Option<&'static str> {
        for cand in ["python3", "python"] {
            if let Ok(out) = std::process::Command::new(cand)
                .args(["-c", "import yaml"])
                .output()
            {
                if out.status.success() {
                    return Some(cand);
                }
            }
        }
        None
    }

    #[test]
    fn smart_config_merge_adds_missing_keys_preserving_values_and_comments() {
        let Some(py) = python_with_yaml() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!(
            "chemssh-merge-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let user_cfg = dir.join("config.yaml");
        let tpl_cfg = dir.join("tpl.yaml");

        std::fs::write(
            &user_cfg,
            r#"# My custom server config
server:
  host: 127.0.0.1
  port: 9999
  idle_shutdown_seconds: 0 # keep alive forever

viewer:
  default_style: ball
  ase:
    enabled: false
"#,
        )
        .unwrap();

        std::fs::write(
            &tpl_cfg,
            r#"server:
  host: 127.0.0.1
  port: 8888
  idle_shutdown_seconds: 10800

viewer:
  default_style: stick
  max_file_size_mb: 200
  ase:
    enabled: true
    cache_ttl_minutes: 30

client_cache:
  enabled: true
  cleanup_offline_days: 14
"#,
        )
        .unwrap();

        let out = std::process::Command::new(py)
            .args([
                "-c",
                CONFIG_MERGE_PY,
                user_cfg.to_str().unwrap(),
                tpl_cfg.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "merge failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("viewer.max_file_size_mb"), "{stdout}");
        assert!(stdout.contains("viewer.ase.cache_ttl_minutes"), "{stdout}");
        assert!(stdout.contains("client_cache"), "{stdout}");

        let merged = std::fs::read_to_string(&user_cfg).unwrap();
        // Existing user values and comments must remain intact.
        assert!(merged.contains("# My custom server config"));
        assert!(merged.contains("port: 9999"));
        assert!(merged.contains("idle_shutdown_seconds: 0 # keep alive forever"));
        assert!(merged.contains("default_style: ball"));
        assert!(merged.contains("enabled: false"));
        // New keys must be present.
        assert!(merged.contains("max_file_size_mb: 200"));
        assert!(merged.contains("cache_ttl_minutes: 30"));
        assert!(merged.contains("client_cache:"));
        assert!(merged.contains("cleanup_offline_days: 14"));
        // Backup of original config must exist.
        assert!(dir.join("config.yaml.bak").exists());

        // Second run must be a complete no-op.
        let out2 = std::process::Command::new(py)
            .args([
                "-c",
                CONFIG_MERGE_PY,
                user_cfg.to_str().unwrap(),
                tpl_cfg.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(out2.status.success());
        assert!(String::from_utf8_lossy(&out2.stdout).trim().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
