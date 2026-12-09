mod config;
mod detect;
mod diagnose;
mod game;
mod install;
mod update;
mod util;
mod voice;
use tauri::{AppHandle, Manager};
use util::{Fail, Res};
#[tauri::command]
async fn diagnose(app: AppHandle) -> Res<Vec<diagnose::Check>> {
    tauri::async_runtime::spawn_blocking(move || diagnose::run(&detect::collect(&app)))
        .await
        .fail()
}
#[tauri::command]
async fn fix(app: AppHandle, id: String) -> Res<String> {
    diagnose::fix(&app, &id).await
}
#[tauri::command]
async fn tool(app: AppHandle, id: String) -> Res<String> {
    diagnose::tool(&app, &id).await
}
#[tauri::command]
async fn support_report(app: AppHandle) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let status = detect::collect(&app);
        let checks = diagnose::run(&status);
        diagnose::report(&app, &status, &checks)
    })
    .await
    .fail()
}
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .setup(|_| {
            update::cleanup();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            detect::status,
            game::server_status,
            game::play,
            game::clear_cache,
            install::install_fivem,
            install::install_teamspeak,
            install::install_yaca,
            install::install_discord,
            install::yaca_latest,
            diagnose,
            fix,
            tool,
            support_report,
            update::check_update,
            update::install_update
        ])
        .run(tauri::generate_context!())
        .expect("Launcher konnte nicht gestartet werden");
}
