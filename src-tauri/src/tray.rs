use crate::{controller::TunnelController, window};
use std::sync::Arc;
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder},
    tray::TrayIconBuilder,
    App, AppHandle, Manager,
};
use tauri_plugin_opener::OpenerExt;

const TRAY_ID: &str = "main-tray";

pub fn create(app: &App, controller: Arc<TunnelController>) -> tauri::Result<()> {
    let menu = build_menu(app.handle(), &controller.status().label(), None)?;
    let icon = app
        .default_window_icon()
        .cloned()
        .expect("应用图标必须存在");
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .icon_as_template(false)
        .tooltip("Forward in Tray")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(move |app, event| handle_menu_event(app, event.id().as_ref()))
        .build(app)?;
    Ok(())
}

pub fn refresh(app: &AppHandle, status: &str, config: Option<&crate::config::AppConfig>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    if let Ok(menu) = build_menu(app, status, config) {
        let _ = tray.set_menu(Some(menu));
        let _ = tray.set_tooltip(Some(format!("Forward in Tray - {status}")));
    }
}

pub fn open_first_url(app: &AppHandle, config: &crate::config::AppConfig) {
    if let Some(url) = first_forward_url(config) {
        let _ = app.opener().open_url(url, None::<String>);
    }
}

fn first_forward_url(config: &crate::config::AppConfig) -> Option<String> {
    config
        .mappings
        .first()
        .map(|mapping| format!("http://127.0.0.1:{}", mapping.local_port))
}

fn build_menu(
    app: &AppHandle,
    status: &str,
    config: Option<&crate::config::AppConfig>,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let status_item = MenuItemBuilder::with_id("status", format!("状态：{status}"))
        .enabled(false)
        .build(app)?;
    let mut open_builder = SubmenuBuilder::with_id(app, "open", "打开网页");
    if let Some(config) = config {
        for mapping in &config.mappings {
            open_builder = open_builder.text(
                format!("open:{}", mapping.local_port),
                format!("本地端口 {}", mapping.local_port),
            );
        }
    } else {
        open_builder = open_builder.enabled(false);
    }
    let open_menu = open_builder.build()?;
    MenuBuilder::new(app)
        .item(&status_item)
        .separator()
        .item(&open_menu)
        .text("settings", "设置")
        .separator()
        .text("quit", "退出")
        .build()
}

fn handle_menu_event(app: &AppHandle, id: &str) {
    match id {
        "settings" => {
            let _ = window::show_settings(app);
        }
        "quit" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                app.state::<Arc<TunnelController>>().shutdown().await;
                app.exit(0);
            });
        }
        _ if id.starts_with("open:") => {
            if let Some(port) = id.strip_prefix("open:") {
                let _ = app
                    .opener()
                    .open_url(format!("http://127.0.0.1:{port}"), None::<String>);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    #[test]
    fn first_forward_url_uses_the_first_local_port() {
        let config = AppConfig::default();
        assert_eq!(
            first_forward_url(&config).as_deref(),
            Some("http://127.0.0.1:5173")
        );
    }
}
