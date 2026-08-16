mod config;
mod controller;
mod ssh;
mod tray;
mod tunnel;
mod window;

use config::{AppConfig, ConfigStore};
use controller::TunnelController;
use std::sync::Arc;
use tauri::{Manager, State};

#[tauri::command]
fn load_config(state: State<'_, Arc<TunnelController>>) -> AppConfig {
    state.store().load().unwrap_or_default()
}

#[tauri::command]
async fn test_save_and_connect(
    config: AppConfig,
    state: State<'_, Arc<TunnelController>>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    state.test_save_and_connect(config.clone()).await?;
    tray::open_first_url(&app, &config);
    Ok(())
}

#[tauri::command]
fn current_status(state: State<'_, Arc<TunnelController>>) -> tunnel::ConnectionStatus {
    state.status()
}

#[tauri::command]
fn hide_settings(app: tauri::AppHandle) -> Result<(), String> {
    window::hide_settings(&app).map_err(|error| error.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = window::show_settings(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let store = Arc::new(ConfigStore::new(config_dir.join("config.enc")));
            let has_valid_config = store.exists() && store.load().is_ok();
            let controller = TunnelController::new(store);
            app.manage(controller.clone());
            tray::create(app, controller.clone())?;
            controller::forward_status_events(app.handle().clone(), controller.subscribe());
            controller.start_supervisor();

            let app_handle = app.handle().clone();
            let startup_controller = controller.clone();
            tauri::async_runtime::spawn(async move {
                if has_valid_config {
                    if startup_controller.connect_saved().await.is_ok() {
                        if let Some(config) = startup_controller.active_config().await {
                            tray::open_first_url(&app_handle, &config);
                        }
                    }
                    let _ = window::hide_settings(&app_handle);
                } else {
                    let _ = window::show_settings(&app_handle);
                }
            });

            let tray_app = app.handle().clone();
            let tray_controller = controller.clone();
            let mut status_rx = controller.subscribe();
            tauri::async_runtime::spawn(async move {
                while status_rx.changed().await.is_ok() {
                    let status = status_rx.borrow().clone();
                    let config = tray_controller.active_config().await;
                    tray::refresh(&tray_app, &status.label(), config.as_ref());
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window::hide_settings(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            load_config,
            test_save_and_connect,
            current_status,
            hide_settings
        ])
        .run(tauri::generate_context!())
        .expect("启动端口转发应用失败");
}
