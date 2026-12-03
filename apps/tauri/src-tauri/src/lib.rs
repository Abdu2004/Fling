//! Fling desktop shell.
//!
//! Owns the core node for the lifetime of the window, exposes typed commands to
//! `apps/ui`, and forwards core events as `fling://*` webview events.

#[cfg(target_os = "android")]
mod android;
pub mod commands;
pub mod dto;
mod events;
pub mod state;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Install logcat logging and the panic hook before anything else can
    // panic: without it a release-build panic aborts with no logcat trace.
    #[cfg(target_os = "android")]
    android::install();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            #[cfg(mobile)]
            app.handle().plugin(tauri_plugin_barcode_scanner::init())?;
            // Loads the Kotlin hotspot/joiner/media-scan bridge before any
            // command can call into it.
            #[cfg(target_os = "android")]
            app.handle().plugin(android::plugin())?;
            let state = state::AppState::new(app.handle())?;
            app.manage(state.clone());
            events::spawn(app.handle().clone(), state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::discover,
            commands::discovery_diagnostics,
            commands::start_receiving,
            commands::stop_receiving,
            commands::send,
            commands::pick_files,
            commands::pick_folder,
            commands::connect_scanned,
            commands::check_network_state,
            commands::connect_to_hotspot,
            commands::leave_hotspot,
            commands::list_roots,
            commands::list_directory,
            commands::list_media,
            commands::open_path,
            commands::pause_transfer,
            commands::resume_transfer,
            commands::cancel_transfer,
            commands::respond_to_request,
            commands::history,
            commands::clear_history,
            commands::get_settings,
            commands::save_settings,
            commands::plan_sync,
            commands::start_sync,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Fling");
}
