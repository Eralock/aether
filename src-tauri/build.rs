fn main() {
    let attributes = tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "set_ui_mode",
            "set_window_visibility",
            "set_hud_clickthrough",
            "configure_hud",
            "get_hud_config",
            "get_runtime_flags",
            "get_telemetry_snapshot",
            "purge_ram",
            "close_process",
            "scan_temp_files",
            "clean_temp_files",
            "sync_hotkeys",
            "launch_target",
            "run_launch_pack",
            "list_audio_devices",
            "get_audio_state",
            "toggle_mic_mute",
            "set_default_audio_output",
            "run_pregame_boost",
            "restore_power_plan",
            "list_startup_apps",
            "set_startup_app",
            "sync_gamer_config",
            "save_gamer_config",
            "get_gamer_status",
            "get_autostart_settings",
            "set_autostart_settings",
            "get_clipboard_history",
            "clear_clipboard_history",
            "copy_clip_item",
            "update_normal_settings",
            "send_focus_notification",
            "check_for_updates",
            "install_update",
        ]),
    );
    if let Err(err) = tauri_build::try_build(attributes) {
        eprintln!("failed to run tauri-build: {err}");
        std::process::exit(1);
    }
}
