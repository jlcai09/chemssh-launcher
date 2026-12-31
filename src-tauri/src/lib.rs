pub mod chemssh_bridge;
pub mod chemssh_proxy;
pub mod client_identity;
pub mod commands;
pub mod state;
pub mod terminal_ws;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use core_config::{load_ui_settings_file, update_ui_settings_file, WindowBounds};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, WindowEvent};
use url::Url;

use crate::commands::WindowRevealState;
use crate::state::AppState;

struct TrayAvailableState(AtomicBool);

const DEFAULT_RESTORE_WIDTH: u32 = 1240;
const DEFAULT_RESTORE_HEIGHT: u32 = 820;

fn clamp_restore_size(preferred: u32, work_area_size: u32) -> u32 {
    if work_area_size == 0 {
        return preferred;
    }
    let mut size = if preferred == 0 {
        work_area_size * 72 / 100
    } else {
        preferred
    };
    let min_scaled = work_area_size * 78 / 100;
    if size < min_scaled {
        size = min_scaled;
    }
    let max_scaled = work_area_size * 88 / 100;
    if size > max_scaled {
        size = max_scaled;
    }
    size.max(1)
}

fn compute_default_restore_bounds(
    work_x: i32,
    work_y: i32,
    work_w: u32,
    work_h: u32,
    maximized: bool,
) -> WindowBounds {
    let width = clamp_restore_size(DEFAULT_RESTORE_WIDTH, work_w);
    let height = clamp_restore_size(DEFAULT_RESTORE_HEIGHT, work_h);
    let x = work_x + ((work_w as i32) - (width as i32)) / 2;
    let y = work_y + ((work_h as i32) - (height as i32)) / 2;
    WindowBounds {
        x,
        y,
        width,
        height,
        maximized,
    }
}

fn is_likely_maximized_snapshot(bounds: &WindowBounds, work_w: u32, work_h: u32) -> bool {
    if !bounds.maximized || work_w == 0 || work_h == 0 {
        return false;
    }
    bounds.width >= work_w * 95 / 100 && bounds.height >= work_h * 90 / 100
}

fn monitor_work_area(window: &tauri::WebviewWindow) -> Option<(i32, i32, u32, u32)> {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())?;
    let area = monitor.work_area();
    if area.size.width == 0 || area.size.height == 0 {
        return None;
    }
    Some((area.position.x, area.position.y, area.size.width, area.size.height))
}

fn window_monitor_work_area(window: &tauri::Window) -> Option<(i32, i32, u32, u32)> {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())?;
    let area = monitor.work_area();
    if area.size.width == 0 || area.size.height == 0 {
        return None;
    }
    Some((area.position.x, area.position.y, area.size.width, area.size.height))
}

fn save_window_bounds_snapshot(window: &tauri::Window) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let state = window.state::<AppState>();
    let _ = update_ui_settings_file(&state.settings_path, |settings| {
        let maximized = window.is_maximized().unwrap_or(false);
        if maximized {
            if let Some(ref mut prev) = settings.window_bounds {
                if let Some((wx, wy, ww, wh)) = window_monitor_work_area(window) {
                    if is_likely_maximized_snapshot(prev, ww, wh) {
                        *prev = compute_default_restore_bounds(wx, wy, ww, wh, true);
                    } else {
                        prev.maximized = true;
                    }
                } else {
                    prev.maximized = true;
                }
            } else if let Some((wx, wy, ww, wh)) = window_monitor_work_area(window) {
                settings.window_bounds = Some(compute_default_restore_bounds(wx, wy, ww, wh, true));
            }
        } else if let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) {
            if size.width >= 480 && size.height >= 360 {
                settings.window_bounds = Some(WindowBounds {
                    x: pos.x,
                    y: pos.y,
                    width: size.width,
                    height: size.height,
                    maximized: false,
                });
            }
        }
    });
}

fn apply_initial_window_bounds(window: &tauri::WebviewWindow, saved: Option<&WindowBounds>) {
    let work_area = monitor_work_area(window);
    let effective = match (saved, work_area) {
        (Some(bounds), Some((wx, wy, ww, wh))) if is_likely_maximized_snapshot(bounds, ww, wh) => {
            Some(compute_default_restore_bounds(wx, wy, ww, wh, bounds.maximized))
        }
        (Some(bounds), _) => Some(bounds.clone()),
        (None, Some((wx, wy, ww, wh))) => Some(compute_default_restore_bounds(wx, wy, ww, wh, true)),
        (None, None) => None,
    };

    if let Some(bounds) = effective {
        if bounds.width >= 480
            && bounds.height >= 360
            && bounds.width <= 7680
            && bounds.height <= 4320
        {
            let _ = window.set_size(PhysicalSize::new(bounds.width, bounds.height));
            if bounds.x > -4000 && bounds.x < 16000 && bounds.y > -4000 && bounds.y < 16000 {
                let _ = window.set_position(PhysicalPosition::new(bounds.x, bounds.y));
            }
        }
    }
}

fn setup_system_tray(app: &tauri::App) -> bool {
    let Ok(show_item) = MenuItem::with_id(app, "tray_show", "Show ChemSSH Launcher", true, None::<&str>) else {
        return false;
    };
    let Ok(quit_item) = MenuItem::with_id(app, "tray_quit", "Quit", true, None::<&str>) else {
        return false;
    };
    let Ok(menu) = Menu::with_items(app, &[&show_item, &quit_item]) else {
        return false;
    };
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("ChemSSH Launcher")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray_show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "tray_quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if let Some(window) = tray.app_handle().get_webview_window("main") {
                    if window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false) {
                        let _ = window.set_focus();
                    } else {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app).is_ok()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    commands::updater::wait_for_previous_launcher();
    let app_state = AppState::new_default().expect("failed to initialize launcher state");
    let reveal_state = WindowRevealState::default();
    let fallback_flag = Arc::clone(&reveal_state.revealed);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .manage(reveal_state)
        .manage(TrayAvailableState(AtomicBool::new(false)))
        .register_uri_scheme_protocol("fileicon", |ctx, request| {
            if request.method() == tauri::http::Method::OPTIONS {
                return tauri::http::Response::builder()
                    .status(204)
                    .header("Access-Control-Allow-Origin", "*")
                    .header("Access-Control-Allow-Methods", "GET, OPTIONS")
                    .header("Access-Control-Allow-Headers", "*")
                    .body(Vec::new())
                    .unwrap_or_default();
            }

            let uri = request.uri().to_string();
            let parsed = Url::parse(&uri).ok();
            let mut name = String::new();
            let mut is_dir = false;
            let mut size = 16u32;

            if let Some(url) = parsed {
                for (k, v) in url.query_pairs() {
                    match k.as_ref() {
                        "name" => name = v.into_owned(),
                        "is_dir" => {
                            let val = v.trim().to_ascii_lowercase();
                            is_dir = val == "1" || val == "true";
                        }
                        "size" => {
                            if let Ok(parsed_size) = v.trim().parse::<u32>() {
                                size = parsed_size;
                            }
                        }
                        _ => {}
                    }
                }
            }

            let state = ctx.app_handle().state::<AppState>();
            let icon = state.file_icons.get_icon(&name, is_dir, size);
            tauri::http::Response::builder()
                .status(200)
                .header("Content-Type", icon.content_type)
                .header("Cache-Control", "public, max-age=86400")
                .header("Access-Control-Allow-Origin", "*")
                .body(icon.bytes.to_vec())
                .unwrap_or_default()
        })
        .setup(move |app| {
            let proxy_state = app.state::<AppState>().inner().clone();
            Arc::clone(&proxy_state.terminals)
                .spawn_sleep_wake_monitor(Arc::clone(&proxy_state.launcher_logs));
            if let Some(listener) = proxy_state
                .proxy_listener
                .lock()
                .ok()
                .and_then(|mut guard| guard.take())
            {
                chemssh_proxy::spawn_proxy_server(listener, Arc::new(proxy_state));
            }

            // Build configured windows manually with `enable_clipboard_access()` so
            // WebView2 (Windows) auto-grants `clipboard-read` without prompting on
            // every random loopback proxy port and WebKitGTK (Linux) allows
            // `navigator.clipboard` inside embedded ChemSSH iframes.
            let saved_bounds = load_ui_settings_file(&app.state::<AppState>().settings_path)
                .ok()
                .and_then(|s| s.window_bounds);
            for window_config in app.config().app.windows.iter() {
                if app.get_webview_window(&window_config.label).is_none() {
                    let built = tauri::WebviewWindowBuilder::from_config(app.handle(), window_config)?
                        .enable_clipboard_access()
                        .build()?;
                    if window_config.label == "main" {
                        apply_initial_window_bounds(&built, saved_bounds.as_ref());
                        #[cfg(target_os = "windows")]
                        install_webview2_reload_guard(&built);
                    }
                }
            }

            let tray_ok = setup_system_tray(app);
            app.state::<TrayAvailableState>()
                .0
                .store(tray_ok, Ordering::SeqCst);

            let handle = app.handle().clone();
            let fallback_maximize = saved_bounds.as_ref().map(|b| b.maximized).unwrap_or(true);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if !fallback_flag.swap(true, Ordering::SeqCst) {
                    if let Some(window) = handle.get_webview_window("main") {
                        if fallback_maximize {
                            let _ = window.maximize();
                        }
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                if window.label() == "main" && window.is_visible().unwrap_or(false) {
                    save_window_bounds_snapshot(window);
                }
            }
            WindowEvent::CloseRequested { api, .. } => {
                if window.label() == "main" {
                    save_window_bounds_snapshot(window);
                }
                let state = window.state::<AppState>();
                let settings = load_ui_settings_file(&state.settings_path).unwrap_or_default();
                let tray_available = window
                    .state::<TrayAvailableState>()
                    .0
                    .load(Ordering::SeqCst);
                if settings.close_to_tray && tray_available {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
                let active_transfers = state.transfers.active_count();
                let active_drags = state.drag_jobs.active_count();
                let active_sessions = state.sessions.active_count();
                let active_terminals = state.terminals.active_count();
                let should_confirm = active_transfers > 0
                    || active_drags > 0
                    || (settings.confirm_close_active
                        && (active_sessions > 0 || active_terminals > 0));
                if should_confirm {
                    api.prevent_close();
                    let _ = window.emit(
                        "app://close-requested",
                        commands::dragout::ActiveWorkSummary {
                            active_transfers,
                            active_drag_jobs: active_drags,
                            active_sessions,
                            active_terminals,
                        },
                    );
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::ping,
            commands::window_ready,
            commands::demo_channel_stream,
            commands::profiles::list_profiles,
            commands::profiles::get_profile,
            commands::profiles::save_profile,
            commands::profiles::delete_profile,
            commands::profiles::reorder_profiles,
            commands::profiles::duplicate_profile,
            commands::profiles::profile_defaults,
            commands::profiles::check_local_port,
            commands::profiles::list_ssh_config_candidates,
            commands::profiles::import_ssh_config_candidates,
            commands::backend::get_version,
            commands::backend::get_ui_settings,
            commands::backend::save_ui_settings,
            commands::backend::patch_ui_settings,
            commands::backend::get_backend_info,
            commands::backend::get_launcher_logs,
            commands::backend::open_config_dir,
            commands::backend::open_downloads_panel,
            commands::backend::close_downloads_panel,
            commands::backend::pick_local_file,
            commands::backend::open_sftp_cache_dir,
            commands::backend::clear_cache,
            commands::backend::export_profiles,
            commands::backend::import_profiles,
            commands::sessions::test_profile_connection,
            commands::installer::installer_check,
            commands::installer::installer_run,
            commands::installer::installer_status,
            commands::installer::installer_apply_profile,
            commands::updater::check_launcher_update,
            commands::updater::open_launcher_release,
            commands::updater::get_launcher_update_progress,
            commands::updater::download_launcher_update,
            commands::updater::install_launcher_update,
            commands::sessions::start_session,
            commands::sessions::activate_session,
            commands::sessions::pause_forwarding,
            commands::sessions::stop_session,
            commands::sessions::check_session_reload,
            commands::sessions::get_session_status,
            commands::sessions::list_session_statuses,
            commands::sessions::get_session_logs,
            commands::sessions::poll_session_logs,
            commands::sessions::stream_session_logs,
            commands::terminal::open_terminal,
            commands::terminal::poll_terminal_events,
            commands::terminal::get_terminal_cwd,
            commands::terminal::send_terminal_input,
            commands::terminal::resize_terminal,
            commands::terminal::close_terminal,
            commands::terminal::probe_terminal_sessions,
            commands::local_fs::get_local_home,
            commands::local_fs::local_list,
            commands::local_fs::local_mkdir_cmd,
            commands::local_fs::local_create_file_cmd,
            commands::local_fs::local_rename_cmd,
            commands::local_fs::local_delete_cmd,
            commands::local_fs::local_copy_cmd,
            commands::local_fs::local_open_cmd,
            commands::local_fs::local_open_text_cmd,
            commands::local_fs::local_archive_tools,
            commands::local_fs::local_compress,
            commands::local_fs::local_extract,
            commands::transfer::get_transfer_progress,
            commands::transfer::list_transfers,
            commands::transfer::get_transfer_count,
            commands::transfer::control_transfer,
            commands::transfer::stream_transfer_progress,
            commands::transfer::stop_transfer_progress,
            commands::transfer::pick_sftp_download_path,
            commands::transfer::pick_sftp_download_dir,
            commands::sftp::sftp_connect,
            commands::sftp::sftp_reconnect,
            commands::sftp::sftp_disconnect,
            commands::sftp::sftp_list,
            commands::sftp::sftp_realpath,
            commands::sftp::sftp_mkdir,
            commands::sftp::sftp_mkdirs,
            commands::sftp::sftp_create_file,
            commands::sftp::sftp_rename,
            commands::sftp::sftp_delete,
            commands::sftp::sftp_open_file,
            commands::sftp::sftp_open_sync_events,
            commands::sftp::sftp_server_copy_support,
            commands::sftp::sftp_copy_on_server,
            commands::sftp::sftp_upload_local,
            commands::sftp::sftp_download_local,
            commands::sftp::sftp_upload_bytes_begin,
            commands::sftp::sftp_upload_bytes_chunk,
            commands::sftp::sftp_upload_bytes_finish,
            commands::sftp::sftp_copy_remote,
            commands::sftp::sftp_archive_tools,
            commands::sftp::sftp_compress,
            commands::sftp::sftp_extract,
            commands::dragout::is_native_drag_supported,
            commands::dragout::list_native_drag_jobs,
            commands::dragout::control_native_drag_job,
            commands::dragout::has_active_work,
            commands::dragout::force_close_app,
            commands::dragout::start_native_drag_out,
        ])
        .build(tauri::generate_context!())
        .expect("error while building ChemSSH Launcher Tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            let state = app_handle.state::<AppState>();
            let downloads = Arc::clone(&state.download_workers);
            downloads.close();
            state.transfers.cancel_all(Some("application closing"));
            state.drag_jobs.cancel_all(Some("application closing"));
            let bridge = Arc::clone(&state.chemssh_bridge);
            let sessions = Arc::clone(&state.sessions);
            let terminals = Arc::clone(&state.terminals);
            let sftp = Arc::clone(&state.sftp);
            let sftp_sync = Arc::clone(&state.sftp_sync);
            let launcher_logs = Arc::clone(&state.launcher_logs);
            tauri::async_runtime::block_on(async move {
                sessions.begin_shutdown().await;
                let sessions_cleanup =
                    tokio::time::timeout(Duration::from_secs(4), sessions.stop_all_on_exit());
                let terminals_cleanup =
                    tokio::time::timeout(Duration::from_secs(3), terminals.close_all());
                let sftp_cleanup = async {
                    let _ = tokio::time::timeout(Duration::from_secs(2), downloads.drain()).await;
                    // Bridge cleanup still needs its SFTP connections; it must not delay the other managers.
                    let _ = tokio::time::timeout(
                        Duration::from_secs(2),
                        bridge.close_all(&sftp, &sftp_sync, &launcher_logs),
                    )
                    .await;
                    let _ =
                        tokio::time::timeout(Duration::from_secs(2), sftp.disconnect_all()).await;
                };
                let _ = tokio::join!(sessions_cleanup, terminals_cleanup, sftp_cleanup);
            });
        }
    });
}

#[cfg(any(target_os = "windows", test))]
const VK_R: u32 = 0x52;
#[cfg(any(target_os = "windows", test))]
const VK_F5: u32 = 0x74;
#[cfg(target_os = "windows")]
const VK_SHIFT_KEY: i32 = 0x10;
#[cfg(target_os = "windows")]
const VK_CONTROL_KEY: i32 = 0x11;
#[cfg(target_os = "windows")]
const VK_MENU_KEY: i32 = 0x12;

#[cfg(any(target_os = "windows", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReloadShortcutAction {
    Pass,
    BlockOnly,
    ReloadActiveTab,
}

#[cfg(any(target_os = "windows", test))]
fn classify_reload_shortcut(vkey: u32, ctrl: bool, shift: bool, alt: bool) -> ReloadShortcutAction {
    if alt {
        return ReloadShortcutAction::Pass;
    }
    if vkey == VK_F5 {
        return ReloadShortcutAction::ReloadActiveTab;
    }
    if vkey == VK_R && ctrl {
        return if shift {
            ReloadShortcutAction::ReloadActiveTab
        } else {
            ReloadShortcutAction::BlockOnly
        };
    }
    ReloadShortcutAction::Pass
}

#[cfg(target_os = "windows")]
fn install_webview2_reload_guard(window: &tauri::WebviewWindow) {
    use tauri::Emitter;
    use webview2_com::AcceleratorKeyPressedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;

    let emit_window = window.clone();
    let _ = window.with_webview(move |webview| {
        let controller = webview.controller();
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_ctrl, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND(0);
            let mut vkey = 0u32;
            unsafe {
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                args.VirtualKey(&mut vkey)?;
                let ctrl = GetKeyState(VK_CONTROL_KEY) < 0;
                let shift = GetKeyState(VK_SHIFT_KEY) < 0;
                let alt = GetKeyState(VK_MENU_KEY) < 0;
                match classify_reload_shortcut(vkey, ctrl, shift, alt) {
                    ReloadShortcutAction::Pass => {}
                    ReloadShortcutAction::BlockOnly => {
                        args.SetHandled(true)?;
                    }
                    ReloadShortcutAction::ReloadActiveTab => {
                        args.SetHandled(true)?;
                        let _ = emit_window.emit("chemssh-shell:reload-active-tab", ());
                    }
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            let _ = controller.add_AcceleratorKeyPressed(&handler, &mut token);
        }
    });
}

#[cfg(test)]
mod window_bounds_tests {
    use super::*;

    #[test]
    fn clamp_restore_size_matches_go_78_to_88_percent_policy() {
        // 1920x1040 work area: 1240 < 78% (1497) -> 1497; 820 in [811, 915] -> 820
        assert_eq!(clamp_restore_size(DEFAULT_RESTORE_WIDTH, 1920), 1497);
        assert_eq!(clamp_restore_size(DEFAULT_RESTORE_HEIGHT, 1040), 820);

        // 2560x1400 work area: both scaled up to 78%
        assert_eq!(clamp_restore_size(DEFAULT_RESTORE_WIDTH, 2560), 1996);
        assert_eq!(clamp_restore_size(DEFAULT_RESTORE_HEIGHT, 1400), 1092);

        // 1366x728 work area: both clamped down to 88%
        assert_eq!(clamp_restore_size(DEFAULT_RESTORE_WIDTH, 1366), 1202);
        assert_eq!(clamp_restore_size(DEFAULT_RESTORE_HEIGHT, 728), 640);

        // Zero work area falls back to preferred
        assert_eq!(clamp_restore_size(DEFAULT_RESTORE_WIDTH, 0), DEFAULT_RESTORE_WIDTH);
    }

    #[test]
    fn compute_default_restore_bounds_centers_in_work_area() {
        let bounds = compute_default_restore_bounds(100, 40, 2560, 1400, true);
        assert_eq!(bounds.width, 1996);
        assert_eq!(bounds.height, 1092);
        assert_eq!(bounds.x, 100 + (2560 - 1996) / 2);
        assert_eq!(bounds.y, 40 + (1400 - 1092) / 2);
        assert!(bounds.maximized);
    }

    #[test]
    fn detects_poisoned_maximized_snapshot_without_affecting_normal_bounds() {
        let poisoned = WindowBounds {
            x: -8,
            y: -8,
            width: 1920,
            height: 1009,
            maximized: true,
        };
        assert!(is_likely_maximized_snapshot(&poisoned, 1920, 1040));

        // Non-maximized large window chosen intentionally by user is preserved
        let normal_large = WindowBounds {
            maximized: false,
            ..poisoned.clone()
        };
        assert!(!is_likely_maximized_snapshot(&normal_large, 1920, 1040));

        // Normal restore bounds under maximized state are preserved
        let healthy = compute_default_restore_bounds(0, 0, 1920, 1040, true);
        assert!(!is_likely_maximized_snapshot(&healthy, 1920, 1040));
    }

    #[test]
    fn classifies_reload_shortcuts_for_webview_guard() {
        assert_eq!(
            classify_reload_shortcut(VK_F5, false, false, false),
            ReloadShortcutAction::ReloadActiveTab
        );
        assert_eq!(
            classify_reload_shortcut(VK_F5, true, false, false),
            ReloadShortcutAction::ReloadActiveTab
        );
        assert_eq!(
            classify_reload_shortcut(VK_R, true, true, false),
            ReloadShortcutAction::ReloadActiveTab
        );
        assert_eq!(
            classify_reload_shortcut(VK_R, true, false, false),
            ReloadShortcutAction::BlockOnly
        );
        assert_eq!(
            classify_reload_shortcut(VK_R, false, false, false),
            ReloadShortcutAction::Pass
        );
        assert_eq!(
            classify_reload_shortcut(VK_F5, false, false, true),
            ReloadShortcutAction::Pass
        );
    }
}
