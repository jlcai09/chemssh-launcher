# ChemSSH Launcher 中文说明

[English](README.md) | 中文

> [!NOTE]
> **架构迁移提示（0.4.0+）**：从 **0.4.0** 版本开始，ChemSSH Launcher 已从 Go 迁移至 **Rust + Tauri v2**（Cargo Workspace 后端 + Vue 3 前端，使用 `pnpm` 管理前端依赖）。原有的 `profiles.json`、`known_hosts` 和 `settings.json` 保持兼容，首次启动时会自动将旧版逐条保存在系统凭据管理器中的密码迁移至新的信封加密库并清理旧条目。

ChemSSH Launcher 是 ChemSSH 的桌面启动器、SSH 终端与 SFTP 文件管理辅助工具。它可以通过 SSH 在远程服务器上安装或启动 ChemSSH，建立本地端口转发，在一体化多标签桌面窗口中打开 ChemSSH，并提供独立的终端与 SFTP 文件管理页面。

运行时它是原生 Rust + Tauri v2 桌面程序。除非你使用本地调试 profile，否则不需要本机安装 Python、Electron、系统 `ssh` 命令或 ChemSSH。

## 安装

可以直接从 GitHub Releases（或 Actions 构建产物）下载可执行文件，也可以从源码构建。

Windows 常见构建产物：

- `chemssh-launcher-tauri.exe`：独立便携单文件可执行程序（内置一键自更新）。
- NSIS / MSI 安装包（位于 `target/release/bundle/`）。

Windows 下 Tauri v2 桌面窗口依赖 Microsoft Edge WebView2 Runtime，Windows 10/11 通常已预装。

[源码构建（开发者）](#development-guide)：Rust、Node.js/`pnpm` 环境准备与 Tauri v2 构建命令请查看后面的开发指南。

## 启动

直接双击可执行文件（Windows 下为 `chemssh-launcher-tauri.exe`），或在终端中运行。

启动后会直接进入多标签 `/shell` 桌面工作区，第一个固定标签页为启动器页面。页面中可以创建 profile、保存加密 SSH 凭据、一键安装/更新远端 ChemSSH、测试连接、启动 ChemSSH、停止转发或远程服务、打开 SSH 终端与 SFTP、查看日志、导入/导出 profile、检查启动器更新以及管理配置和缓存目录。

## 第一次使用

1. 打开 Launcher。
2. 新建远程 profile，填写 SSH host、port、user 和认证方式。
3. 按需要调整 ChemSSH 的远程监听地址，默认是 `127.0.0.1:8888`。
4. 本地 tunnel 建议继续绑定 `127.0.0.1`，除非你明确想暴露给其他机器。
5. 点击 Test SSH。首次连接未知主机时，Launcher 会要求确认 host key 指纹。
6. 点击 Start。Launcher 会在需要时启动远程 ChemSSH，建立 SSH tunnel，等待 health URL 可访问，然后按 profile 设置打开 ChemSSH 页面。

如果远程 ChemSSH 端口上已经有可复用的 ChemSSH 服务，Launcher 可以只建立转发，而不重复启动一个服务。

## 核心功能

- 通过 SSH 启动远程 ChemSSH，支持密码和私钥认证。
- 在同一个远程 shell session 中执行多行 pre-start/start 命令。
- SSH 本地端口转发、本地/远程端口检查、本地可用端口建议。
- 可选反向通道：让远程机器使用本机运行的网络代理，包括 ChemSSH 自己的终端标签页（见 [本机网络代理](#本机网络代理)）。
- 原生 Tauri v2 桌面宿主与多标签 `/shell` 工作区，第一个固定标签页即启动器页面；点击 `+` 打开空白标签页，并提供启动器、终端、SFTP、后台四个入口。
- 远端一键安装、更新与修复 ChemSSH（来自 GitHub Release，支持 pip 镜像源预设默认阿里云、GitHub 下载加速前缀、SHA-256 校验，并按系统支持情况顺带尝试安装可选 `flashtraj`）。
- 内置 Windows 便携版自更新器：支持启动自动检查更新（可在后台页关闭）、官方直连短超时自动探测与加速源回退、SHA-256 校验及退出后原子替换重启。
- 信封加密本地凭据库（`secrets.vault.json`，AES-256-GCM），系统凭据管理器仅托管单个随机根密钥，启动时自动迁移并清理旧版逐条系统凭据；配套 OpenSSH 兼容 `known_hosts`。
- 独立 SSH 终端 `/terminal`（从启动器打开时自动复用已有终端标签页），采用类似 Xshell 的服务器侧栏与左下角内嵌 SFTP 侧栏（支持拖动调整「名称 / 大小 / 修改时间」三列列宽）。
- 从系统文件管理器拖拽文件/文件夹到 SSH 终端，或使用底部状态栏的上传按钮，通过 SFTP 上传并显示进度环。
- 独立 SFTP 页面 `/sftp`。
- 类似 Xftp 的左右双窗格文件管理，每个窗格可打开本地或远程多标签，支持把多选的文件和文件夹直接拖到系统。
- 文件操作：列目录、打开、用文本编辑器打开、新建文件、新建目录、重命名、删除、复制路径。
- 本地/远程、远程/远程、本地/本地之间传输文件。
- 传输队列、进度、速度/ETA、文件夹分组、暂停、继续、取消、断点续传与自动重试。
- 远程文件打开到本地缓存，本地编辑后自动同步回远程。
- 支持系统文件图标，无法获取时使用 fallback 图标。
- Backend 页面可查看界面语言和版本、配置/缓存路径，导入/导出 profile、清理缓存。
- 界面语言默认跟随系统，也可以固定为中文或 English；设置会在下次启动时保留。

## Profile

Profile 保存在本机，分为远程 profile 和本地 profile。保存后的配置以卡片形式显示在启动器左侧：拖拽卡片可以调整顺序，新顺序会随 profile 存储一起持久化。右键卡片可以复制配置（包括已保存的 secret）、删除配置，或将该服务器用 SFTP 打开；用 SFTP 打开会复用已经显示 SFTP 页面的 `/shell` 标签页，把该服务器作为窗格标签页追加进去，只有当前没有打开的 SFTP 标签页时才会新建一个。本地 profile 不支持该操作。

`复制配置` 会在不暴露明文的前提下复制连接设置以及已保存的密码、私钥口令和安全令牌；副本会追加到列表末尾并自动选中以便编辑。

### 远程 Profile

远程 profile 通过 SSH 连接服务器，并可以在服务器上启动 ChemSSH。

重要字段：

- `SSH Host`、`SSH Port`、`SSH User`：SSH 目标。
- `Auth Method`：`Password` 或 `Private Key`。选择 `Password` 时，Launcher 会同时发送 RFC 4252 `password` 和 RFC 4256 `keyboard-interactive` 两种认证方式，因此仅允许 `keyboard-interactive` 的服务器（常见于 HPC 登录节点）无需额外配置即可认证。
- `Remote Host`、`Remote Port`：ChemSSH 在远程机器上的监听地址。
- `Local Host`、`Local Port`：本地 tunnel 的监听地址。
- `Local URL Path`：本地浏览器打开的路径。
- `Local Network Proxy`：把本机运行的网络代理反向转发到远端回环，供远端进程使用（见 [本机网络代理](#本机网络代理)）。
- `Pre-start Commands`：启动前执行的可选命令。
- `Start Command`：启动 ChemSSH 的命令。
- `Health Check URL`：可选覆盖值；留空时检查本地浏览器 URL。
- `Open ChemSSH tab after start`：启动成功后是否自动打开 ChemSSH。
- `Security Token`：ChemSSH 安全令牌，用于启用了 token 认证的 ChemSSH 实例。配置后，Launcher 会在代理的 API 请求、终端 WebSocket 连接和 health/identity 检查中自动注入令牌，无需每次手动输入。

已保存的 secret 只显示为 `*******`。每个 secret 都有 `保持` / `替换` / `清除` 三个动作：留空并选择 `保持` 时不变，输入新值会自动切到 `替换`，只有选择 `清除` 并保存才会删除已保存的 secret（留空 + `替换` 会写入一个空值）。

### 本地 Profile

本地 profile 用于本机 ChemSSH 调试。它不使用 SSH，不创建 SFTP session，也不创建 SSH tunnel。

本地 profile 中，`Local Host`、`Local Port`、`Local URL Path`、`Pre-start Commands` 和 `Start Command` 描述本机 ChemSSH 进程。如果 health URL 已经可访问，Launcher 会直接复用；否则会用 Windows PowerShell 或 Unix-like 系统的 `sh -c` 执行配置的本地启动命令。

## 一键安装与更新 ChemSSH

打开已保存的远程 Profile，在 **ChemSSH 安装与更新** 区域操作。启动器通过 SSH 连接服务器，读取 ChemSSH 仓库最新 GitHub Release 中的 `latest.json`，并在服务器上运行安装脚本：

```text
~/.chemssh/
  app/           程序文件（backend、frontend/dist、plugins），原地覆盖
  .venv/         虚拟环境，只创建一次，不会被移动
  config.yaml    你的配置，永不覆盖
  install.json   已安装版本与依赖指纹
```

- **安装**：下载 Release 压缩包并校验 sha256，创建 `.venv` 并安装依赖（`pip install -e .`）。
- **更新**：`latest.json` 中的依赖指纹与已安装版本一致时，只替换程序文件；否则在现有 `.venv` 中重装依赖。更新失败会恢复原文件。只保留一个版本。
- **修复**：从零重建 `.venv`。虚拟环境绑定其绝对路径，不能改名或搬运。
- 更新前请先停止该 Profile 上运行的 ChemSSH。点击 **应用到此服务器** 可把前置命令和启动命令指向已安装的副本，修改前会先确认。

下载顺序：服务器直接从 GitHub 下载（Profile 启用本机网络代理时走代理）；可额外配置下载加速前缀作为第二来源；服务器完全无法下载时，启动器在本机下载压缩包（需要 `curl`）并通过 SFTP 上传。校验值始终来自官方 GitHub Release。

## 默认启动命令

默认远程 `Start Command` 假设服务器有 `bash`、项目 `.venv` 和可用的 `chemssh` 命令：

```bash
source .venv/bin/activate
unset PS1
export CONDA_CHANGEPS1=false
export VIRTUAL_ENV_DISABLE_PROMPT=1
chemssh --config config.yaml
```

Launcher 会检查启动命令的**最后一行**：如果该行还没有 `--host` 或 `--port`，就把参数追加到该行：

```bash
--host <Remote Host> --port <Remote Port>
```

## SSH 调试终端

终端页面为远程 profile 提供不依赖 ChemSSH 的基础交互式 SSH shell：

```text
/terminal
```

可以在安装 ChemSSH 之前用它查看服务器、检查路径、加载模块或执行简单命令。Launcher 会建立独立的 SSH 连接并申请远程 PTY（`xterm-256color`）；认证和 host key 校验沿用 profile 与 `known_hosts` 策略。终端尺寸变化会同步到远程，断开连接、删除 profile 或退出 Launcher 时会关闭会话。本地 profile 不提供 SSH 终端。

终端页面采用类似 Xshell 的布局：左侧服务器栏列出已保存的远程 profile，单击选中，双击连接；栏目标题右侧的刷新按钮可重新拉取 profile 列表，因此在启动器页面新增、改名或删除的配置无需刷新整个终端页即可生效。双击总是新建标签页，即使该服务器已有连接的会话也如此；只有当前标签页尚未连接过时才会直接在其中连接，避免占位标签页留在新会话旁边。窗口较窄时服务器栏会收成小图标列。清屏、上传按钮以及 `ssh://user@host:port` 地址和连接状态位于终端底部的状态栏。

左侧栏分为上下两个可折叠区块：服务器列表，以及当前终端标签页的 SFTP 浏览器，点击各自的标题即可折叠或展开。拖动侧栏与终端之间的分隔条可以调整侧栏宽度；宽度、服务器列表的折叠状态和 SFTP 同步偏好都会记住。每个新建的终端标签页默认收起 SFTP 浏览器，不会自行额外建立 SFTP 通道：展开时才为该标签页建立（或复用）SFTP 会话，收起时若没有正在进行的上传就释放该通道。浏览器标题栏的同步按钮会在两个方向建立联动：在终端里切换目录会刷新浏览器，而在浏览器里进入目录（双击、上一级按钮或手动输入路径）会把对应的 `cd` 发送给终端。双击文件的行为与 SFTP 页面的“打开”一致：Launcher 会把文件缓存到本地并用系统关联程序打开，每次保存都会自动回传到远程路径；即使收起浏览器，这条通道也会保留到终端标签页关闭为止；超过 100 MB 的文件与 SFTP 页面一样不支持这种打开方式。路径左侧的箭头按访问历史返回上一个目录，列表顶部的 `..` 一行双击进入上一级。把条目拖到资源管理器或桌面会通过系统拖拽目标把该文件保存到本地（Chromium 只接受一个 `DownloadURL`，因此一次只带一个文件）；把系统里的文件或文件夹拖到面板上，会直接上传到当前显示的目录。窗口较窄或进入纵向布局时，侧栏只保留服务器列。

每个标签页各自维护独立的 SSH shell 与传输会话。点击标签栏中的 `+` 新建标签页，右键标签页可以复制、打开 SFTP、关闭或全部关闭，双击标签页也会直接复制。复制标签页会用同一个 profile 建立新连接，并进入原标签页所在的目录，方便在同一位置并行操作。**打开 SFTP**（或 `Ctrl+Alt+F`）会为该 profile 打开 SFTP 页面并直接进入当前 shell 所在目录，而不是服务器栏和启动器入口使用的远程主目录；按快捷键时总是新建标签页，即使同一目录已经打开着也照常新建。向左或向右拖拽标签页可以调整它们的顺序。

可以从系统文件管理器将文件或文件夹拖到终端上，通过 SFTP 上传，也可以点击底部状态栏左侧的上传按钮手动选择文件；上传时按钮外圈会显示进度环和百分比数字。Launcher 会从提示符标记跟踪 shell 当前工作目录（无法获取时回退到远程主目录），因此上传会跟随当前所在目录；缺少的相对子目录会自动创建，遇到同名项目会先询问。终端使用的 SFTP 会话与当前连接绑定，断开终端时释放。

Launcher 还会在远程 shell 的 `PATH` 中安装临时的 `sz`/`rz` shim，与 ChemSSH 本体的终端集成逻辑一致：执行 `rz` 会打开本地文件选择器并上传到当前目录，执行 `sz <文件>` 会通过 SFTP 下载这些文件。shim 发出传输标记后立即退出，因此不会让终端停在等待状态。如果无法安装 shell 集成，则会拦截原生 ZMODEM 特征并发送 Ctrl-C，保证终端仍可使用。临时的 `vi`/`vim` wrapper 会绕开 shim 目录找到真实的编辑器，并关闭 Vim 的终端能力查询，与 ChemSSH 本体一致，避免编辑器在浏览器终端中卡住。拖拽和 SFTP 页面仍是推荐的传输方式。

### 转发 X11 到本机 X Server

远程 profile 可为新开的 Launcher SSH 终端启用 **X11 转发**。Rust SSH 后端（`russh`）在启动 shell 前申请转发，校验传入的 X11 认证，并把图形通信送到本机 X Server。远端 SSH 服务负责设置 `DISPLAY`，无需在预启动命令中硬编码。图形窗口由 VcXsrv 或其他本机 X Server 显示，不会嵌在终端画布内。

请先自行启动 VcXsrv 或其他本机 X Server，再打开 Launcher SSH 终端。Launcher 只向已运行的 X Server 转发，不启动或管理 X Server。勾选 **X11 转发**，并将本机 TCP Display 设为服务器实际使用的显示地址（默认 `127.0.0.1:0`）。X Server 需在该地址接受来自 Launcher 的 TCP 连接。

**Xauthority 文件**为可选项。留空时尝试 `XAUTHORITY` 或默认主目录认证文件；若服务器使用 `MIT-MAGIC-COOKIE-1`，也可指定匹配的认证文件。如果 X Server 的现有访问策略允许本机无 cookie 连接，同样可以转发。无需输入 cookie，profile 只保存认证文件路径。请按本机访问需要维持现有服务器访问控制和防火墙限制。这是受信任的 X11 转发，仅对信任的远程机器和图形程序启用。

远端需要安装 `xauth`，SSH 服务需允许 `X11Forwarding`。保存 profile 后断开并新开 Launcher 终端，已存在的 shell 不会自动获得转发。终端会显示 X11 是否就绪或启动失败原因。可以执行 `echo "$DISPLAY"`，然后运行 `ase gui example.traj` 或 `xclock`。如果 SSH 服务接受请求但登录脚本清除了 `DISPLAY`，应修改脚本，不要手工猜显示号。若程序运行在另一台计算节点或容器内，还需为该环境配置显示与认证的路由。

X11 启动失败时文本终端仍可使用；关闭终端会关闭其 X11 通道。本设置作用于 Launcher 自身的 SSH 终端，ChemSSH 另外创建的终端进程不会自动继承此转发。

## SFTP 与本地文件

SFTP 页面与 ChemSSH 启动流程解耦，可以从 Launcher 打开，也可以访问：

```text
/sftp
```

在远程标签页先用 Ctrl/Shift 或框选选中文件与文件夹，再在选中的行上按住鼠标左键约半秒后拖动。Windows WebView2 桌面版通过 Windows 原生 OLE 异步拖放，将单个文件、多个文件和文件夹交给支持异步提取的系统目标。目标接收后，松开鼠标即可继续操作 Launcher；后台作业通过 SFTP 递归缓存，再由系统复制到它接收拖放的目标位置。目标位置由系统拖放协议决定。

拖拽任务统一显示在 SFTP 页面下方的传输任务栏，不再弹出右上角提示；列表显示实际缓存字节、进度、速度和耗时。文件夹总大小随遍历发现文件逐步增加。右键选中任务可暂停、继续或取消后台缓存，也可与普通传输一起多选控制；暂停在读取检查点生效，已在途的一块数据可能仍会完成。回到 SFTP 页面按 Esc 可取消最新的缓存任务、中断 SFTP 并清理未完成副本。缓存完成后任务显示“系统交付中”，由系统负责复制，此时 Launcher 不再提供暂停或取消；只有系统报告交付结束才标为完成。目标路径显示为“系统拖放目标位置”，不会把临时缓存目录冒充为最终位置。已结束任务通过任务栏现有清理按钮移除。关闭 Launcher 会中断尚未完成的后台缓存。目标不支持异步提取时会报告失败；不会同步等待大文件缓存。

拖到另一侧窗格或文件夹则在 Launcher 内部传输。普通浏览器模式的单文件拖出沿用浏览器下载，多文件/文件夹拖出到系统需要 Windows WebView2 桌面版。快速按住行移动用于范围选择，长按后移动用于拖动当前选区。

页面左右两侧各自维护多个标签页。每个标签页可以浏览本地文件系统，或通过已保存远程 profile 建立 SSH/SFTP 连接。远程 SFTP 标签页需要远程 profile 和 host key 校验，但不会启动 ChemSSH、执行 start command、创建 tunnel，也不依赖 ChemSSH health check。右键标签页可以复制、关闭或全部关闭，双击标签页也会直接复制；复制远程标签页会重新连接同一个 profile 并打开相同目录。向左或向右拖拽标签页可以调整顺序，把标签页拖到另一侧窗口的标签栏或文件区域即可移动到另一侧。全部关闭后可通过 `+` 重新打开。`+` 菜单是一个扁平列表，包含本地文件系统与所有已保存的远程服务器；点击任意一项即在当前侧打开对应标签页，本地从用户主目录开始、远程从远程主目录开始，不需要输入路径或二次确认。启动器中的“用 SFTP 打开”会复用已打开的 `/sftp` shell 标签页，在其右侧窗格追加该服务器的远程标签页并自动连接远程主目录；若该服务器已有标签页则直接切到前台，没有打开的 SFTP 标签页时才访问 `/sftp?profile=<id>&name=<name>` 新建一个。终端标签页右键的“打开 SFTP”（快捷键 `Ctrl+Alt+F`）会额外带上 `&path=<目录>`（或通过消息传递同一个 `path`），让标签页直接进入该 shell 所在目录；右键菜单在该服务器已有标签页正好停在这个目录时直接切到前台，否则在右侧窗格追加一个新标签页，而 `Ctrl+Alt+F` 总是新建右侧窗格标签页，即使同一目录已经打开也不会切过去，原标签页位置保持不变。页面尚未就绪时请求会排队，就绪后再发送。

选中文件或目录后按 `Delete` 可以直接删除：本地标签页会把选中项移入系统回收站且不弹确认框，远程标签页的行为与右键删除一致，会先弹出确认。

路径栏始终显示绝对路径：输入 `.`、`user/data` 这类相对路径时，会先通过服务器解析为绝对路径再列目录；右键复制文件路径同样得到绝对路径。

列目录时会解析符号链接：指向目录的链接显示为带链接角标的文件夹图标，可双击进入，鼠标悬停会在提示中显示链接目标。删除链接只会删除链接本身，不会影响其指向的目标。

支持的传输方向：

- 本地到远程。
- 远程到本地。
- 远程到远程，通过 Launcher 中继。
- 本地到本地，通过 Launcher 复制。
- 从系统文件管理器拖拽文件/文件夹上传到远程标签页。

单个文件的复制（本地↔远程、远程↔远程、本地↔本地）按字节断点续传：Launcher 只记录已经确认写入的偏移，传输中断时会自动重连 SSH 并按指数退避重试（最多 5 次，单次等待不超过 15 秒），每次重试都从上次确认的偏移继续，而不是从头再拷。重试期间传输行显示“重试 n/5”，速度和 ETA 暂置为等待数据；权限不足、目标不存在、磁盘写满、源文件被改动等错误不会重试，重试用尽后该行变为失败，可以在传输面板右键（或多选后右键）选择“重试”再次从断点续传。传输过程中源文件大小或修改时间发生变化时，Launcher 会停止并报错，避免拼出损坏的文件；手动重试时若源已改变，则自动从头重传。取消过的任务再次重试会从头开始。浏览器“选择文件”上传和浏览器下载这两条路径不经过该队列（请求体和响应流无法重放），因此不支持断点续传与自动重试，中断后需要重新发起。

右键菜单的 `Open` 作用于整个选中范围：多选后打开会逐个打开所有选中的文件，而不是只打开右键点击的那一个，菜单项会显示待打开的数量。

通过 `Open` 或 `Open in text editor` 打开的远程文件会先下载到本地缓存目录，再使用系统文件关联打开；`Open in text editor` 在 Windows 使用记事本、macOS 使用 TextEdit、Linux 使用系统默认应用（xdg-open）。只要 SFTP session 仍保持连接，Launcher 会监控缓存文件变化并同步上传回原远程路径。缓存是临时的，Launcher 退出时会尽量清理。

目录传输通过前端展开为文件任务实现。部分后端路径仍只支持单文件复制，因此这类传输会直接报"不支持目录传输"的错误，而不是自动展开。

## 本机网络代理

ChemSSH 在远端只监听 `127.0.0.1`，因此只存在于本机的代理在远端无法直接访问。在远程 profile 中勾选 `Local Network Proxy`，Launcher 会用反向端口转发沿已建立的 SSH 连接把它送过去：

```text
远端 127.0.0.1:<服务器分配端口>  ->  ssh  ->  本机 <Proxy Host>:<Proxy Port>
```

Launcher 向 SSH 服务器申请一个只绑定服务器回环的监听端口（端口传 `0`，由服务器分配），两端都不会绑定 `0.0.0.0`。得到的 `http://127.0.0.1:<服务器分配端口>` 就是远端程序使用的代理地址。

字段：

- `Local Network Proxy`：是否启用反向通道。仅远程 profile 可用；本地 profile 没有可承载它的 SSH 连接。
- `Proxy Host`、`Proxy Port`：本机代理地址。默认 `127.0.0.1` 和 `7890`。
- `No Proxy`：`no_proxy` 与 `NO_PROXY` 的值。默认 `localhost,127.0.0.1,::1`；清空后不再输出这两个变量。

通道建立后，以下变量指向反向监听端口：`http_proxy`、`https_proxy`、`all_proxy`、`HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY`，以及 `no_proxy` / `NO_PROXY`。远端已有的同名变量会被覆盖，而不是追加。

谁继承这些变量：

- ChemSSH 端口探测命令和启动命令：`export` 写在 `set -e` 之后、你的 pre-start 命令之前，因此 `cd`、`source`、`conda activate`、`module load` 都会保留它们。
- Launcher 的 SSH 调试终端：每个 shell 单独建立一条反向监听。`bash` 走 `--rcfile`，`export` 追加在 `/etc/profile` 和 `~/.bash_profile` 之后执行，因此优先级高于登录 profile。非 bash 登录 shell 通过启动前的 `env` 获得变量，其登录 profile 仍可能覆盖。
- ChemSSH 的终端标签页（包括复用已有 ChemSSH 后再新开的标签页）：通过下面的桥接文件。

### ChemSSH 终端桥接文件

每个 session 会通过 SFTP 写一个文件，权限 `0600`：

```text
$HOME/.chemssh-launcher/terminal-proxy-<chemssh 端口>.json
```

内容为 v1 JSON：

```json
{
  "version": 1,
  "proxy_url": "http://127.0.0.1:<服务器分配端口>",
  "no_proxy": "localhost,127.0.0.1,::1",
  "env": {
    "http_proxy": "http://127.0.0.1:<服务器分配端口>",
    "https_proxy": "http://127.0.0.1:<服务器分配端口>",
    "all_proxy": "http://127.0.0.1:<服务器分配端口>",
    "HTTP_PROXY": "http://127.0.0.1:<服务器分配端口>",
    "HTTPS_PROXY": "http://127.0.0.1:<服务器分配端口>",
    "ALL_PROXY": "http://127.0.0.1:<服务器分配端口>",
    "no_proxy": "localhost,127.0.0.1,::1",
    "NO_PROXY": "localhost,127.0.0.1,::1"
  }
}
```

文件名用的是 ChemSSH 实际监听的端口，可能来自 `--port` 而不是配置文件。ChemSSH 每次创建终端 session 时读取并校验：版本必须为 `1`，`proxy_url` 必须是 http 且主机为回环地址、端口在 `1-65535`，端点必须能建立 TCP 连接，env 键只允许上面这些变量，值不得含 NUL 字符。任何一项不通过都按"没有代理"处理——终端照常启动，不报错。

生命周期：

- 暂停转发（远端 ChemSSH 仍在运行）时保留反向监听和桥接文件。
- 停止 session、停止 Launcher 资源、远端进程异常退出时，关闭监听、删除桥接文件（`.chemssh-launcher` 目录本身保留）、关闭 SSH 连接。
- 桥接文件写失败只记 warning，session 仍会变为就绪：远程命令和 Launcher 终端拿到代理，但 ChemSSH 自己的终端不会同步。
- 反向通道完全建不起来时，session 仍然正常启动（不做反向转发），警告会出现在 profile 日志、会话卡片和终端页面。

## ChemSSH Bridge

Launcher 为 ChemSSH 暴露 bridge 接口：

```text
/api/chemssh-bridge/*
```

这些接口让通过代理打开的 ChemSSH 页面可以发现 Launcher 能力，请求系统文件图标，用本地应用打开 workspace 文件，用文本编辑器打开文件，并轮询本地编辑后的同步事件。

Bridge 能力有条件：

- ChemSSH 必须通过当前 Launcher 的代理打开（自动打开的是 `/<profile-name>/chemssh`，裸 `/chemssh` 也可用）。
- 当前 session 必须仍在 forwarding。
- Launcher 必须能读取 ChemSSH identity，并且 identity 中要包含 workspace root。
- 远程 bridge open 会为当前远程 profile 建立专用 SFTP session。
- 本地 profile 只能打开本地 ChemSSH workspace 内的文件，不提供 SFTP bridge open。

Bridge 会限制在当前 ChemSSH workspace 内；workspace 外路径会被拒绝。

## WebView2 与浏览器模式

浏览器模式会用系统浏览器打开 Launcher 本地 URL。

WebView2 模式会在内嵌窗口中打开 `/shell`。普通 WebView2 模式会禁用 DevTools 快捷键并拦截 `Ctrl+Shift+C`；只有调试时才应使用 `--devtools`。如果仍有传输任务运行，WebView2 关闭拦截可以提示用户。

`/shell` 是标签页工作区，而不是另一个应用页面：第一个固定标签页加载 `/` 启动器，`/shell` 不会在标签页内再次打开。点击 `+` 会打开空白标签页，并提供启动器、终端、SFTP、后台四个入口，也可以在地址栏输入应用路径或外部地址。界面语言在 Backend → 界面中设置。

WebView2 模式下，ChemSSH 通过 Launcher 同源代理打开：

```text
http://127.0.0.1:<launcher-port>/<profile-name>/chemssh
```

而不是直接打开：

```text
http://127.0.0.1:8888
```

这样可以避开 WebView2 跨源 iframe 的拖拽限制，也让 Launcher 代理参与 ChemSSH 文件操作。

## 存储位置

非 secret 的 profile 配置保存为 JSON：

- Windows: `%AppData%\ChemSSHLauncher\profiles.json`
- macOS: `~/Library/Application Support/ChemSSHLauncher/profiles.json`
- Linux: `~/.config/chemssh-launcher/profiles.json`

密码、私钥 passphrase 和安全令牌绝不会写入 `profiles.json`。从 0.4.0 起采用**信封加密**方案：

- 所有凭据统一使用 **AES-256-GCM** 加密并原子写入独立的本地加密库文件：
  - Windows: `%AppData%\ChemSSHLauncher\secrets.vault.json`
  - macOS: `~/Library/Application Support/ChemSSHLauncher/secrets.vault.json`
  - Linux: `~/.config/chemssh-launcher/secrets.vault.json`
- 系统凭据管理器中仅保存 **1 个随机 256-bit 根密钥**（`chemssh-launcher:vault-master-key`），首次生成后永不覆写。
- 启动时（以及按需读取时）会自动将旧版 Go / 0.3.x 保存在系统凭据管理器中的逐条凭据（`chemssh-launcher:<profile-id>:<key>`）迁移到 `secrets.vault.json`，确认落盘后再删除旧条目。

SSH host key 保存为 OpenSSH 兼容格式：

- Windows: `%AppData%\ChemSSHLauncher\known_hosts`
- macOS: `~/Library/Application Support/ChemSSHLauncher/known_hosts`
- Linux: `~/.config/chemssh-launcher/known_hosts`

配置目录中还保存 `client_identity.json`（代理 ChemSSH 时通过 `X-ChemSSH-Client-Id` 头发送的稳定客户端 ID）以及 `settings.json`（界面语言、终端字号/回滚行数、`auto_check_updates` 等偏好设置）。

WebView2 数据目录和临时 SFTP 打开缓存目录可以在 Backend 页面查看。Windows 上缓存清理可能被文件锁阻塞；Launcher 会记录 pending marker，并在下次启动时继续尝试。

## 安全说明

ChemSSH Launcher 依赖 SSH 完成认证、加密、host key 校验和本地端口转发。Launcher 自身负责 profile 存储、secret 查询、远程/本地进程启动、SFTP session 和本地 HTTP 代理。

首次连接服务器时，GUI/CLI 会显示 host key 类型和 SHA256 指纹。请只在你已经通过可信来源确认后再信任，例如服务器管理员或一台已经信任该服务器的 SSH 客户端。如果已保存的 host key 后续变化，GUI 会阻止连接并同时显示旧指纹和新指纹；只有在你核对新指纹并明确确认后，才会替换 `known_hosts` 中的旧密钥。CLI 仍会拒绝指纹变化的连接。

如果把 `Local Host` 绑定到非 loopback 地址，例如 `0.0.0.0`，可能会把 tunnel 或本地 ChemSSH 目标暴露给其他机器。Launcher 会在 tunnel 表单里给出提示，在会话启动时写入 profile 日志，CLI 保存配置时也会打印警告；但这个设置仍由使用者负责。

反向代理通道与 `Local Host` 无关：监听建在远端回环上、端口由服务器分配，不会暴露给其他机器，也不会静默绑定 `0.0.0.0`。注入的环境里只有不带凭据的 `http://127.0.0.1:<port>`，Launcher 不保存任何代理密码。建议保留 `No Proxy`，让回环和内部地址继续直连。

Launcher 的本地 GUI API 对写操作（非 GET 请求）有额外保护：每次启动生成随机 token 写入 `chemssh_launcher_token` cookie，写请求必须同时携带匹配的 `X-ChemSSH-Launcher-Token` 头，并校验 Origin/Sec-Fetch-Site。Launcher 自带前端会自行带上该头；通过代理打开的 ChemSSH 页面由 Launcher 注入的脚本从 cookie 读取并补头，因此 bridge 写接口（例如本地打开文件）无需额外配置。

---

<details>
<summary>架构概览（开发者）</summary>

从 0.4.0 开始，项目采用 **Rust Cargo Workspace + Tauri v2** 桌面宿主搭配 Vue 3 前端：

```text
chemssh-launcher-tauri 可执行程序（Tauri v2 + Rust）
  Vue 3 前端（由 pnpm + Vite 构建到 frontend/dist）
    页面：/（启动器）、/shell、/terminal、/sftp、/launcher-logs（后台）
    IPC 桥接：frontend/src/tauriBridge.ts -> Tauri invoke() 与 Channel 推流
  Rust 核心 Crates（Cargo Workspace）
    core-config:    Profile、默认值、路径、UI 设置与原子写入 FileStore
    core-secret:    EnvelopeVaultStore（AES-256-GCM）+ 系统根密钥 + 旧凭据自动迁移
    core-ssh:       russh 异步 SSH、host-key、PTY、正向/反向隧道、X11、代理桥接
    core-transfer:  russh-sftp 文件操作、断点续传/重试队列、跨服直拷、压缩解压
    core-session:   端口占用检测、健康检查与会话状态
    core-installer: 远端 ChemSSH 一键安装/更新/修复（含可选 flashtraj）
    win-native:     Windows OLE 异步拖出与系统文件图标
  Tauri v2 桌面壳（src-tauri/）
    Profile、会话、终端、SFTP、安装器与自更新器命令层
    内嵌 ChemSSH 本地回环 HTTP 反向代理（/<profile-name>/chemssh）
```

</details>

<details>
<summary>目录结构（开发者）</summary>

```text
Cargo.toml                Rust Workspace 根配置
crates/core-config/       Profile、默认值、路径、UI 设置与 FileStore
crates/core-secret/       EnvelopeVaultStore、系统 KeyringStore、VaultStore、MemoryStore
crates/core-ssh/          russh 客户端、host-key、PTY shell、隧道、X11 与代理桥接
crates/core-transfer/     SFTP 操作、传输队列、压缩解压与打开缓存同步
crates/core-session/      端口检查与健康探测
crates/core-installer/    远端 ChemSSH 清单、选项与 POSIX 安装脚本
crates/win-native/        Windows OLE 异步拖出与系统文件图标
src-tauri/                Tauri v2 桌面壳、IPC 命令、ChemSSH 代理与自更新器
frontend/                 Vue 3 + TypeScript + Vite + Element Plus + xterm.js（pnpm）
docs/                     设计与迁移规范文档（如 tauri-0.4.0-spec.md）
.github/workflows/        CI（tauri-ci.yml）与 GitHub Release（tauri-release.yml）
cmd/, internal/           旧版 Go（0.3.x）实现，保留作为行为参考
```

</details>

<a id="development-guide"></a>

## 开发指南（开发者）

### 构建前准备

- 安装 **Rust** stable 工具链（`rustup` / `cargo`）、**Node.js** 22+ 与 **pnpm**（11.x）。
- Windows：需安装 Microsoft Visual Studio C++ Build Tools 和 Microsoft Edge WebView2 Runtime（Windows 10/11 通常已预装）。
- Linux：需安装 Tauri v2 系统依赖（`build-essential`、`pkg-config`、`libssl-dev`、`libwebkit2gtk-4.1-dev`、`libayatana-appindicator3-dev`、`librsvg2-dev`、`libxdo-dev`）。

### 构建与测试命令

以下命令均从**仓库根目录**执行：

```bash
# 1. 安装锁定版本的前端依赖
pnpm --dir frontend install --frozen-lockfile

# 2. 前端类型检查、生产构建与单元测试
pnpm --dir frontend run build
pnpm --dir frontend test

# 3. Rust Workspace 检查与单元测试
cargo check --workspace
cargo test --workspace

# 4. 打包 Tauri v2 桌面程序（产物在 target/release/ 与 target/release/bundle/）
pnpm --dir frontend exec tauri build
```

本地热重载开发：

```bash
pnpm --dir frontend exec tauri dev
```

<details>
<summary>版本与发布管理（开发者）</summary>

升级发布版本号时，同步更新以下两处：

- `Cargo.toml`（`[workspace.package].version`）
- `src-tauri/tauri.conf.json`（`version`）

推送 `v*` Tag（或在 GitHub Actions 手动运行 `.github/workflows/tauri-release.yml`）会自动构建 Windows 便携 `.exe` 与安装包、计算 SHA-256 并生成 `launcher-latest.json`，一并发布到 GitHub Release 供启动器内置自更新器拉取。

</details>

<details>
<summary>已知限制和注意事项</summary>

- 运行时为原生 Tauri v2 可执行程序；Node.js/`pnpm` 与 Rust 仅在源码构建时需要。
- SFTP 只适用于远程 profile。本地 profile 用于本地 ChemSSH 调试，不提供 SSH/SFTP。
- 内置一键自更新当前面向 Windows 便携单文件版（`chemssh-launcher-tauri.exe`）。
- Bridge 文件打开依赖当前活跃的 ChemSSH 代理会话，以及可读的 `workspace_root`。
- 临时 SFTP 打开缓存清理在 Windows 上可能受文件锁影响，程序会在下次启动时重试。
- `Cargo.lock` 与 `frontend/pnpm-lock.yaml` 已提交到仓库，用于锁定依赖版本确保构建可复现。

</details>
