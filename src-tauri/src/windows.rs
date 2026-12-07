use std::sync::Arc;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use velocity_core::engine::Engine;

fn window_bg_color(app: &AppHandle) -> Color {
    let is_light = app
        .try_state::<Arc<Engine>>()
        .and_then(|eng| eng.get_settings().ok())
        .map(|s| s.theme == "light")
        .unwrap_or(false);
    if is_light {
        Color(247, 248, 250, 255) // #f7f8fa
    } else {
        Color(11, 15, 20, 255) // #0b0f14
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub fn open_file_info(
    app: &AppHandle,
    initial_url: Option<&str>,
    initial_format: Option<&str>,
) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("file-info") {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        if let Some(f) = initial_format.filter(|s| !s.trim().is_empty()) {
            let _ = existing.emit("file-info-format", f);
        }
        if let Some(u) = initial_url.filter(|s| !s.trim().is_empty()) {
            let _ = existing.emit("file-info-url", u);
        }
        return Ok(());
    }

    let mut path = "index.html?window=file-info".to_string();
    if let Some(u) = initial_url.filter(|s| !s.trim().is_empty()) {
        let encoded = url::form_urlencoded::byte_serialize(u.as_bytes()).collect::<String>();
        path.push_str("&url=");
        path.push_str(&encoded);
    }
    if let Some(f) = initial_format.filter(|s| !s.trim().is_empty()) {
        let encoded = url::form_urlencoded::byte_serialize(f.as_bytes()).collect::<String>();
        path.push_str("&format=");
        path.push_str(&encoded);
    }

    WebviewWindowBuilder::new(app, "file-info", WebviewUrl::App(path.into()))
        .title("Download File Info — VelocityDM")
        .inner_size(600.0, 560.0)
        .min_inner_size(540.0, 500.0)
        .background_color(window_bg_color(app))
        .resizable(true)
        .center()
        .build()
        .map_err(|e| e.to_string())?;

    Ok(())
}

pub fn open_progress(app: &AppHandle, task_id: &str) -> Result<(), String> {
    let label = format!("progress-{task_id}");
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    let encoded_id = url::form_urlencoded::byte_serialize(task_id.as_bytes()).collect::<String>();
    let path = format!("index.html?window=progress&taskId={encoded_id}");

    WebviewWindowBuilder::new(app, &label, WebviewUrl::App(path.into()))
        .title("Download Progress — VelocityDM")
        .inner_size(640.0, 540.0)
        .min_inner_size(540.0, 430.0)
        .background_color(window_bg_color(app))
        .resizable(true)
        .center()
        .build()
        .map_err(|e| e.to_string())?;

    Ok(())
}

pub fn toggle_drop_basket(app: &AppHandle) -> Result<bool, String> {
    if let Some(existing) = app.get_webview_window("drop-basket") {
        let _ = existing.close();
        return Ok(false);
    }

    WebviewWindowBuilder::new(
        app,
        "drop-basket",
        WebviewUrl::App("index.html?window=drop-basket".into()),
    )
    .title("VelocityDM Drop Basket")
    .inner_size(196.0, 96.0)
    .background_color(window_bg_color(app))
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .disable_drag_drop_handler()
    .build()
    .map_err(|e| e.to_string())?;

    Ok(true)
}
