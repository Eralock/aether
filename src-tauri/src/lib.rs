//! Bootstrap Tauri v2 : plugins officiels, tray, cycle de vie.
pub mod commands;
pub mod core;
pub mod state;
pub mod win32;

use std::sync::atomic::Ordering;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use commands::audio as audio_cmd;
use commands::cleaner as cleaner_cmd;
use commands::gamer as gamer_cmd;
use commands::shortcuts as shortcuts_cmd;
use commands::telemetry as telemetry_cmd;
use commands::tools as tools_cmd;
use commands::updater as updater_cmd;
use commands::window as win_cmd;
use state::AppState;

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "toggle_main", "Afficher/Masquer Aether", true, None::<&str>)?;
    let mode = MenuItem::with_id(app, "toggle_mode", "Basculer Mode Normal / Gamer", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&toggle, &mode, &separator, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Aether")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle_main" => {
                if let Err(err) = win_cmd::toggle_main(app) {
                    eprintln!("[aether] tray toggle: {err}");
                }
            }
            "toggle_mode" => {
                let next = app.state::<AppState>().ui_mode().toggled();
                if let Err(err) = win_cmd::apply_mode(app, next, true) {
                    eprintln!("[aether] tray mode: {err}");
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if let Err(err) = win_cmd::toggle_main(tray.app_handle()) {
                    eprintln!("[aether] tray click: {err}");
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

pub fn run() {
    let result = tauri::Builder::default()
        // Doit être enregistré en premier : un 2e lancement réaffiche `main`.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Err(err) = win_cmd::show_window(app, "main") {
                eprintln!("[aether] single-instance: {err}");
            }
        }))
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(AppState::default())
        .setup(|app| {
            let handle = app.handle();
            let launched_by_autostart = std::env::args().any(|arg| arg == "--autostart");
            let start_minimized = win_cmd::load_start_minimized(handle);
            let keep_hidden = launched_by_autostart && start_minimized;

            let saved = win_cmd::load_saved_mode(handle);
            if let Err(err) = win_cmd::apply_mode(handle, saved, false) {
                eprintln!("[aether] mode initial: {err}");
            }

            if keep_hidden {
                app.state::<AppState>()
                    .main_visible
                    .store(false, Ordering::Relaxed);
                if let Some(main) = app.get_webview_window("main") {
                    let _ = main.hide();
                }
            } else if let Err(err) = win_cmd::show_window(handle, "main") {
                eprintln!("[aether] affichage initial main: {err}");
            }

            win_cmd::init_hud_window(handle);
            let _ = gamer_cmd::sync_gamer_config_internal(handle);
            gamer_cmd::recover_power_plan_on_startup(handle.clone());
            shortcuts_cmd::init_saved_hotkeys(handle);
            tools_cmd::init_clipboard_listener(handle);
            build_tray(handle)?;
            telemetry_cmd::spawn_telemetry_loop(handle.clone());
            gamer_cmd::spawn_game_watcher(handle.clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    if let Err(err) = win_cmd::hide_window(app, window.label()) {
                        eprintln!("[aether] masquage: {err}");
                    }
                }
                WindowEvent::Resized(_) if window.label() == "main" => {
                    let minimized = window.is_minimized().unwrap_or(false);
                    let visible = window.is_visible().unwrap_or(false) && !minimized;
                    let state = app.state::<AppState>();
                    state.main_visible.store(visible, Ordering::Relaxed);
                    state.telemetry_wake.notify_waiters();
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            win_cmd::set_ui_mode,
            win_cmd::set_window_visibility,
            win_cmd::set_hud_clickthrough,
            win_cmd::configure_hud,
            win_cmd::get_hud_config,
            win_cmd::get_runtime_flags,
            telemetry_cmd::get_telemetry_snapshot,
            cleaner_cmd::purge_ram,
            cleaner_cmd::close_process,
            cleaner_cmd::scan_temp_files,
            cleaner_cmd::clean_temp_files,
            shortcuts_cmd::sync_hotkeys,
            shortcuts_cmd::launch_target,
            shortcuts_cmd::run_launch_pack,
            audio_cmd::list_audio_devices,
            audio_cmd::get_audio_state,
            audio_cmd::toggle_mic_mute,
            audio_cmd::set_default_audio_output,
            gamer_cmd::run_pregame_boost,
            gamer_cmd::restore_power_plan,
            gamer_cmd::list_startup_apps,
            gamer_cmd::set_startup_app,
            gamer_cmd::sync_gamer_config,
            gamer_cmd::save_gamer_config,
            gamer_cmd::get_gamer_status,
            win_cmd::get_autostart_settings,
            win_cmd::set_autostart_settings,
            tools_cmd::get_clipboard_history,
            tools_cmd::clear_clipboard_history,
            tools_cmd::copy_clip_item,
            tools_cmd::update_normal_settings,
            tools_cmd::send_focus_notification,
            updater_cmd::check_for_updates,
            updater_cmd::install_update,
        ])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => {
            app.run(|app_handle, event| {
                if let tauri::RunEvent::Exit = event {
                    tools_cmd::shutdown_clipboard(app_handle);
                }
            });
        }
        Err(err) => {
            eprintln!("[aether] erreur fatale: {err}");
        }
    }
}
