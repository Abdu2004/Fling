//! Fling desktop shell.
//!
//! Owns the core node for the lifetime of the window, exposes typed commands to
//! `apps/ui`, and forwards core events as `fling://*` webview events.

mod commands;
mod dto;
mod events;
mod state;

use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let state = state::AppState::new(app.handle())?;
            app.manage(state.clone());
            events::spawn(app.handle().clone(), state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::discover,
            commands::start_receiving,
            commands::stop_receiving,
            commands::send,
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
